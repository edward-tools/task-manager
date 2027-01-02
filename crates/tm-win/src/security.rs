//! 資安提醒要另外查的東西。全部只讀、一般使用者權限、不連網；查不到就留空。
//! 判斷在 `tm_core::security`。

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use tm_core::security::{
    ChangeKind, Entry, Installed, Listening, Logged, Places, Probe, Protection, SystemState,
    Updates,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::System::TaskScheduler::{
    IComHandlerAction, IExecAction, IRegisteredTask, ITaskFolder, ITaskService,
    TASK_ACTION_COM_HANDLER, TASK_ACTION_EXEC, TASK_ENUM_HIDDEN, TaskScheduler,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
    FOLDERID_CommonStartup, FOLDERID_Downloads, FOLDERID_Public, FOLDERID_Startup, KF_FLAG_DEFAULT,
    SHGetKnownFolderPath,
};
use windows::core::{BSTR, GUID, Interface, PCSTR, PCWSTR, w};

use crate::ports;
use crate::power_log;
use crate::startup::{expand, shortcut};
use crate::sys::{Key, from_wide, local_date};

const RUN_KEYS: [&str; 2] = [
    r"Software\Microsoft\Windows\CurrentVersion\Run",
    r"Software\Microsoft\Windows\CurrentVersion\RunOnce",
];
const RUN_HISTORY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\RunMRU";
const SERVICES: &str = r"SYSTEM\CurrentControlSet\Services";

/// 這台電腦上的查詢。
pub struct WinProbe;

fn lower(path: &Path) -> String {
    let text = path.to_string_lossy().to_lowercase();
    text.trim_end_matches('\\').to_owned()
}

fn known_folder(id: &GUID) -> Option<String> {
    // SAFETY: 成功時回傳的字串由呼叫端用 CoTaskMemFree 釋放。
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.0 as *const _));
        text
    }
}

fn windows_folder() -> String {
    let mut buffer = [0u16; 260];
    // SAFETY: 長度即陣列長度。
    let length = unsafe { GetSystemWindowsDirectoryW(Some(&mut buffer)) } as usize;
    if length == 0 || length >= buffer.len() {
        return r"c:\windows".to_owned();
    }
    String::from_utf16_lossy(&buffer[..length]).to_lowercase()
}

fn places() -> Places {
    let windows = windows_folder();
    // 短檔名換成長的，才比得到程序回報的路徑。
    let temp = std::env::temp_dir();
    let temp = temp
        .canonicalize()
        .map_or(temp, |full| crate::actions::dump::plain_path(&full));
    let mut risky = vec![lower(&temp), format!("{windows}\\temp")];
    risky.extend(
        [FOLDERID_Downloads, FOLDERID_Public]
            .iter()
            .filter_map(known_folder)
            .map(|p| p.to_lowercase()),
    );
    let own = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(lower))
        .unwrap_or_default();
    Places {
        windows,
        risky,
        own,
    }
}

/// 在對外介面接聽（TCP）的程序。
fn listening() -> Option<Listening> {
    let (mut buffer, mut rows) = (Vec::new(), Vec::new());
    let complete = ports::rows(true, &mut buffer, &mut rows);
    // 1601 年起的 100 奈秒：跟程序的建立時間同一種。
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| (d.as_nanos() / 100) as u64 + 116_444_736_000_000_000);
    (complete || !rows.is_empty()).then(|| {
        let mut found = Listening::new();
        for row in rows
            .iter()
            .filter(|r| !r.udp && !r.local.is_loopback() && r.pid > 4)
        {
            // 通訊埠開的時刻；擁有它的程序一定在那之前就在了。
            let until = if row.created > 0 { row.created } else { now };
            let at = found.entry(row.pid).or_insert(until);
            *at = (*at).max(until);
        }
        found
    })
}

fn registry_text(kind: u32, data: &[u8]) -> Option<String> {
    (kind == REG_SZ.0 || kind == REG_EXPAND_SZ.0).then(|| {
        let wide: Vec<u16> = data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b))
            .collect();
        from_wide(&wide)
    })
}

fn number(root: HKEY, path: &str, name: &str) -> Option<u32> {
    let (kind, data) = Key::open(root, path, KEY_WOW64_64KEY)?.value(name)?;
    (kind == REG_DWORD.0)
        .then(|| data.get(..4)?.try_into().ok().map(u32::from_le_bytes))
        .flatten()
}

/// Windows 安全中心對某一類（防火牆 1、防毒 4）的看法：`false`＝關著或需要處理。
/// 伺服器版 Windows 沒有 `wscapi.dll`，所以用到才載入。
fn security_center(provider: u32) -> Option<bool> {
    type Health = unsafe extern "system" fn(u32, *mut i32) -> i32;
    // SAFETY: 只從 System32 載入；函式簽章照 `WscGetSecurityProviderHealth`。模組不卸載。
    unsafe {
        let module = LoadLibraryExW(w!("wscapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let found = GetProcAddress(
            module,
            PCSTR(c"WscGetSecurityProviderHealth".as_ptr().cast()),
        )?;
        let health: Health = std::mem::transmute(found);
        let mut value = -1;
        // 服務沒開時回 S_FALSE：當作不知道。
        if health(provider, &mut value) != 0 {
            return None;
        }
        // 0 良好、1 沒在看、2 不良、3 暫停。
        match value {
            0 => Some(true),
            2 | 3 => Some(false),
            _ => None,
        }
    }
}

fn smartscreen() -> Option<bool> {
    let policy = number(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Policies\Microsoft\Windows\System",
        "EnableSmartScreen",
    );
    if let Some(value) = policy {
        return Some(value != 0);
    }
    let set = Key::open(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer",
        KEY_WOW64_64KEY,
    )?
    .value("SmartScreenEnabled")
    .and_then(|(kind, data)| registry_text(kind, &data));
    // 沒有值是預設：開。
    Some(!set.is_some_and(|v| v.eq_ignore_ascii_case("off")))
}

fn protection() -> Protection {
    let control = r"SYSTEM\CurrentControlSet\Control";
    Protection {
        antivirus: security_center(4),
        firewall: security_center(1),
        smartscreen: smartscreen(),
        // 沒有值是預設，不下結論。
        driver_blocklist: number(
            HKEY_LOCAL_MACHINE,
            &format!(r"{control}\CI\Config"),
            "VulnerableDriverBlocklistEnable",
        )
        .map(|v| v != 0),
        memory_integrity: number(
            HKEY_LOCAL_MACHINE,
            &format!(r"{control}\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity"),
            "Enabled",
        )
        .map(|v| v != 0),
    }
}

const PACKAGES: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\Packages";
const WEBVIEW2: &str = r"Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";

fn installed(filetime: u64) -> Option<Installed> {
    Some(Installed {
        at_ms: unix_ms(filetime),
        date: local_date(filetime)?,
    })
}

/// 最近一次裝好的 Windows 累積更新（含免重開的 hotpatch）。
fn windows_update() -> Option<Installed> {
    let packages = Key::open(HKEY_LOCAL_MACHINE, PACKAGES, KEY_WOW64_64KEY)?;
    let newest = packages
        .subkeys()
        .into_iter()
        .filter(|name| {
            name.starts_with("Package_for_RollupFix")
                || name.to_ascii_lowercase().contains("hotpatch")
        })
        .filter_map(|name| {
            let path = format!(r"{PACKAGES}\{name}");
            let key = Key::open(HKEY_LOCAL_MACHINE, &path, KEY_WOW64_64KEY)?;
            // 112＝已安裝。
            if key.dword("CurrentState")? != 112 {
                return None;
            }
            let high = u64::from(key.dword("InstallTimeHigh")?);
            Some(high << 32 | u64::from(key.dword("InstallTimeLow")?))
        })
        .max()?;
    installed(newest)
}

/// 現在用的 WebView2 那一版的資料夾是什麼時候建的。
fn webview2() -> Option<Installed> {
    let folder = [
        (
            HKEY_LOCAL_MACHINE,
            format!(r"SOFTWARE\WOW6432Node\{WEBVIEW2}"),
        ),
        (HKEY_CURRENT_USER, format!(r"Software\{WEBVIEW2}")),
    ]
    .into_iter()
    .find_map(|(root, path)| {
        let key = Key::open(root, &path, KEY_WOW64_64KEY)?;
        let version = key
            .string("pv")
            .filter(|v| !v.is_empty() && v != "0.0.0.0")?;
        Some(Path::new(&key.string("location")?).join(version))
    })?;
    let created = std::fs::metadata(folder).ok()?.created().ok()?;
    let since = created.duration_since(UNIX_EPOCH).ok()?;
    installed((since.as_nanos() / 100) as u64 + 116_444_736_000_000_000)
}

/// 開機啟動：Run、RunOnce、兩個啟動資料夾。
fn startup_entries(found: &mut Vec<Entry>) {
    let mut add = |name: String, content: Option<String>| {
        found.push(Entry {
            kind: ChangeKind::Startup,
            name,
            content,
        });
    };
    for (root, view) in [
        (HKEY_CURRENT_USER, KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
    ] {
        for path in RUN_KEYS {
            if let Some(key) = Key::open(root, path, view) {
                for (name, kind, data) in key.values().items {
                    add(name, registry_text(kind, &data));
                }
            }
        }
    }
    // 捷徑要用 COM 讀。
    // SAFETY: 成功才對應地 CoUninitialize。
    let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let folders =
        [FOLDERID_Startup, FOLDERID_CommonStartup].map(|id| known_folder(&id).map(PathBuf::from));
    folder_entries(&folders, found);
    if initialized {
        // SAFETY: COM 物件都已釋放，與上面的初始化成對。
        unsafe { CoUninitialize() };
    }
}

/// 啟動資料夾裡的檔案。有一個資料夾讀不到時，裡面可能有同名的：
/// 這次從資料夾看到的內容都算未知。
fn folder_entries(folders: &[Option<PathBuf>], found: &mut Vec<Entry>) {
    let first = found.len();
    let mut complete = true;
    for folder in folders {
        let files = match folder.as_ref().map(std::fs::read_dir) {
            Some(Ok(files)) => files,
            Some(Err(error)) if error.kind() == std::io::ErrorKind::NotFound => continue,
            _ => {
                complete = false;
                continue;
            }
        };
        for file in files {
            let Ok(file) = file else {
                complete = false;
                continue;
            };
            let name = file.file_name().to_string_lossy().into_owned();
            if !name.eq_ignore_ascii_case("desktop.ini") {
                found.push(Entry {
                    kind: ChangeKind::Startup,
                    name,
                    content: startup_file(&file.path()),
                });
            }
        }
    }
    if !complete {
        for entry in &mut found[first..] {
            entry.content = None;
        }
    }
}

/// 啟動資料夾裡的一個檔案會執行什麼：捷徑看指向與參數，其他看檔案內容。
fn startup_file(path: &Path) -> Option<String> {
    if path.is_dir() {
        return Some(String::new());
    }
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
    {
        let (target, arguments) = shortcut(path)?;
        // 指向不是檔案的捷徑沒有路徑，看捷徑檔本身。
        if !target.is_empty() {
            return Some(format!("\"{target}\" {arguments}"));
        }
    }
    let bytes = std::fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Win32 服務（不含驅動程式）。
fn service_entries(found: &mut Vec<Entry>) -> bool {
    let Some(all) = Key::open(HKEY_LOCAL_MACHINE, SERVICES, KEY_WOW64_64KEY) else {
        return false;
    };
    for name in all.subkeys() {
        let kind = number(HKEY_LOCAL_MACHINE, &format!(r"{SERVICES}\{name}"), "Type");
        if kind.is_some_and(|k| k & 0x30 != 0) {
            let content = service_command(&name);
            found.push(Entry {
                kind: ChangeKind::Service,
                name,
                content,
            });
        }
    }
    true
}

/// 服務執行什麼：執行檔命令列，放在 `svchost` 裡的再加它載入的 DLL。讀不到是 `None`。
fn service_command(name: &str) -> Option<String> {
    let path = format!(r"{SERVICES}\{name}");
    let key = Key::open(HKEY_LOCAL_MACHINE, &path, KEY_WOW64_64KEY)?;
    let image = key.string("ImagePath")?;
    let parameters = if key
        .subkeys()
        .iter()
        .any(|k| k.eq_ignore_ascii_case("Parameters"))
    {
        // 有這個機碼卻打不開：不知道裡面是什麼。
        let path = format!(r"{path}\Parameters");
        Key::open(HKEY_LOCAL_MACHINE, &path, KEY_WOW64_64KEY)?.string("ServiceDll")
    } else {
        None
    };
    let dll = parameters.or_else(|| key.string("ServiceDll"));
    Some(format!("{image}\n{}", dll.unwrap_or_default()))
}

/// 排程工作執行什麼。讀不到是 `None`。
fn task_command(task: &IRegisteredTask) -> Option<String> {
    // SAFETY: COM 呼叫；索引照集合的數量（從 1 開始）。
    unsafe {
        let actions = task.Definition().ok()?.Actions().ok()?;
        let mut count = 0;
        actions.Count(&mut count).ok()?;
        let mut out = String::new();
        for index in 1..=count {
            let action = actions.get_Item(index).ok()?;
            let mut kind = Default::default();
            action.Type(&mut kind).ok()?;
            let mut parts = [BSTR::new(), BSTR::new(), BSTR::new()];
            if kind == TASK_ACTION_EXEC {
                let exec: IExecAction = action.cast().ok()?;
                exec.Path(&mut parts[0]).ok()?;
                exec.Arguments(&mut parts[1]).ok()?;
                exec.WorkingDirectory(&mut parts[2]).ok()?;
            } else if kind == TASK_ACTION_COM_HANDLER {
                let handler: IComHandlerAction = action.cast().ok()?;
                handler.ClassId(&mut parts[0]).ok()?;
                handler.Data(&mut parts[1]).ok()?;
            }
            out.push_str(&kind.0.to_string());
            for part in parts {
                out.push('\t');
                out.push_str(&part.to_string());
            }
            out.push('\n');
        }
        Some(out)
    }
}

/// 使用者寫得進去的位置上的程式。
fn user_writable(program: &str, windows: &str) -> bool {
    let program = expand(program.trim().trim_matches('"')).to_lowercase();
    program.contains('\\')
        && !program.starts_with(&format!("{windows}\\"))
        && !program.contains(r":\program files")
}

/// 一個工作資料夾與它底下的。Windows 自己的（`\Microsoft\`）更新很常增加，
/// 只看指到使用者寫得進去位置的。
fn walk_tasks(at: &ITaskFolder, windows: &str, found: &mut Vec<Entry>) {
    // SAFETY: COM 呼叫；索引照集合的數量（從 1 開始）。
    unsafe {
        if let Ok(list) = at.GetTasks(TASK_ENUM_HIDDEN.0) {
            for index in 1..=list.Count().unwrap_or(0) {
                let Ok(task) = list.get_Item(&VARIANT::from(index)) else {
                    continue;
                };
                let Ok(name) = task.Path() else { continue };
                let name = name.to_string();
                let system = name.to_lowercase().starts_with(r"\microsoft\");
                let outside = || -> Option<bool> {
                    let actions = task.Definition().ok()?.Actions().ok()?;
                    let mut count = 0;
                    actions.Count(&mut count).ok()?;
                    Some((1..=count).any(|i| {
                        let Ok(action) = actions.get_Item(i) else {
                            return false;
                        };
                        let mut kind = Default::default();
                        if action.Type(&mut kind).is_err() || kind != TASK_ACTION_EXEC {
                            return false;
                        }
                        let Ok(exec) = action.cast::<IExecAction>() else {
                            return false;
                        };
                        let mut program = BSTR::new();
                        exec.Path(&mut program).is_ok()
                            && user_writable(&program.to_string(), windows)
                    }))
                };
                if !system || outside() == Some(true) {
                    found.push(Entry {
                        kind: ChangeKind::Task,
                        name,
                        content: task_command(&task),
                    });
                }
            }
        }
        if let Ok(list) = at.GetFolders(0) {
            for index in 1..=list.Count().unwrap_or(0) {
                if let Ok(child) = list.get_Item(&VARIANT::from(index)) {
                    walk_tasks(&child, windows, found);
                }
            }
        }
    }
}

fn task_entries(found: &mut Vec<Entry>) -> bool {
    // SAFETY: 成功才對應地 CoUninitialize；COM 物件都在那之前釋放。
    unsafe {
        let initialized = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let done = (|| {
            let service: ITaskService =
                CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER).ok()?;
            let empty = VARIANT::default();
            service.Connect(&empty, &empty, &empty, &empty).ok()?;
            let root = service.GetFolder(&BSTR::from("\\")).ok()?;
            walk_tasks(&root, &windows_folder(), found);
            Some(())
        })()
        .is_some();
        if initialized {
            CoUninitialize();
        }
        done
    }
}

fn entries() -> Option<Vec<Entry>> {
    let mut found = Vec::new();
    startup_entries(&mut found);
    // 有一類查不到就整批不算，免得之後查到時全部當成新增的。
    (service_entries(&mut found) && task_entries(&mut found)).then_some(found)
}

/// 「執行」對話框的紀錄。
fn run_history() -> Vec<String> {
    let Some(key) = Key::open(HKEY_CURRENT_USER, RUN_HISTORY, KEY_WOW64_64KEY) else {
        return Vec::new();
    };
    key.values()
        .items
        .into_iter()
        .filter(|(name, _, _)| !name.eq_ignore_ascii_case("MRUList"))
        .filter_map(|(_, kind, data)| registry_text(kind, &data))
        .collect()
}

fn unix_ms(filetime: u64) -> u64 {
    (filetime / 10_000).saturating_sub(11_644_473_600_000)
}

/// 排除清單的機碼值（`…\Exclusions\Paths\X = 0x0`）裡的那一段。
fn exclusion(value: &str) -> Option<String> {
    let (_, rest) = value.split_once(r"\Exclusions\")?;
    Some(
        rest.rsplit_once(" = ")
            .map_or(rest, |(name, _)| name)
            .to_owned(),
    )
}

/// 30 天內：Defender 抓到的、新增的掃描排除、系統記錄被清除。
fn logged() -> (Vec<Logged>, bool) {
    const DEFENDER: PCWSTR = w!("Microsoft-Windows-Windows Defender/Operational");
    const LIMIT: usize = 500;
    let mut found = Vec::new();
    let mut failed = false;
    type Pick<'a> = &'a dyn Fn(&[String]) -> Option<(ChangeKind, String)>;
    let mut read = |channel, filter, values: &[PCWSTR], each: Pick<'_>| {
        let rows = power_log::fields(channel, filter, values, LIMIT);
        failed |= rows.is_none();
        for (at, data) in rows.unwrap_or_default() {
            if let Some((kind, name)) = each(&data) {
                found.push(Logged {
                    at_ms: unix_ms(at),
                    kind,
                    name,
                });
            }
        }
    };
    read(
        DEFENDER,
        w!("*[System[EventID=1116 and TimeCreated[timediff(@SystemTime) <= 2592000000]]]"),
        &[w!("Event/EventData/Data[@Name='Threat Name']")],
        &|data| Some((ChangeKind::Detection, data.first()?.clone())),
    );
    read(
        DEFENDER,
        w!("*[System[EventID=5007 and TimeCreated[timediff(@SystemTime) <= 2592000000]]]"),
        &[w!("Event/EventData/Data[@Name='New Value']")],
        &|data| Some((ChangeKind::Exclusion, exclusion(data.first()?)?)),
    );
    read(
        w!("System"),
        w!(
            "*[System[Provider[@Name='Microsoft-Windows-Eventlog'] and EventID=104 and \
             TimeCreated[timediff(@SystemTime) <= 2592000000]]]"
        ),
        &[],
        &|_| Some((ChangeKind::LogCleared, String::new())),
    );
    found.sort_by_key(|l| l.at_ms);
    (found, failed)
}

impl Probe for WinProbe {
    fn places(&self) -> Places {
        places()
    }

    fn quick(&self) -> SystemState {
        let (logged, logs_failed) = logged();
        SystemState {
            listening: listening(),
            run_dialog: run_history(),
            logged,
            logs_failed,
            ..SystemState::default()
        }
    }

    fn slow(&self) -> SystemState {
        SystemState {
            protection: Some(protection()),
            updates: Updates {
                windows: windows_update(),
                webview2: webview2(),
            },
            entries: entries(),
            ..self.quick()
        }
    }

    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    /// 這台電腦查得到（只讀）。只印個數。
    #[test]
    fn this_machine_answers() {
        let probe = WinProbe;
        let started = Instant::now();
        let state = probe.slow();
        let protection = state.protection.unwrap();
        println!(
            "{:?}：清單 {:?}、接聽 {:?}、執行紀錄 {} 筆（像貼上的 {}）、事件 {:?}",
            started.elapsed(),
            state.entries.as_ref().map(Vec::len),
            state.listening.as_ref().map(|l| l.len()),
            state.run_dialog.len(),
            state
                .run_dialog
                .iter()
                .filter(|e| tm_core::security::pasted_command(e).is_some())
                .count(),
            [
                ChangeKind::Detection,
                ChangeKind::Exclusion,
                ChangeKind::LogCleared
            ]
            .map(|k| state.logged.iter().filter(|l| l.kind == k).count()),
        );
        println!("{protection:?}");
        assert!(state.entries.is_some_and(|e| e.len() > 20));
        // 伺服器版 Windows 沒有安全中心：兩個都問不到。
        assert_eq!(
            protection.firewall.is_some(),
            protection.antivirus.is_some()
        );
        let places = probe.places();
        assert!(places.windows.ends_with("windows") && places.risky.len() >= 4);
    }

    /// 印出這台讀到的兩個日期。
    #[test]
    #[ignore = "看這台電腦的實際值"]
    fn update_dates() {
        let started = Instant::now();
        let (windows, webview2) = (windows_update(), webview2());
        println!(
            "{:?}：Windows {windows:?}、WebView2 {webview2:?}",
            started.elapsed()
        );
    }

    #[test]
    fn exclusion_names_come_from_the_registry_value() {
        let value = r"HKLM\SOFTWARE\Microsoft\Windows Defender\Exclusions\Paths\C:\x y = 0x0";
        assert_eq!(exclusion(value).as_deref(), Some(r"Paths\C:\x y"));
        assert_eq!(exclusion(r"HKLM\SOFTWARE\Other = 0x1"), None);
    }
}

#[cfg(test)]
mod startup_folder_tests {
    use super::*;

    /// 有一個啟動資料夾讀不到：裡面可能有同名的，這次兩邊的內容都算未知。
    #[test]
    fn an_unreadable_startup_folder_makes_the_folder_items_unknown() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/testdata")
            .join(format!("startup-folders-{}", std::process::id()));
        let good = root.join("good");
        std::fs::create_dir_all(&good).unwrap();
        std::fs::write(good.join("a.cmd"), "echo a").unwrap();
        // 是檔案不是資料夾：列不出來。
        let broken = root.join("broken");
        std::fs::write(&broken, "x").unwrap();
        let read = |other: Option<std::path::PathBuf>| {
            let mut found = Vec::new();
            folder_entries(&[Some(good.clone()), other], &mut found);
            found.into_iter().map(|e| e.content).collect::<Vec<_>>()
        };
        assert_eq!(
            read(Some(root.join("missing"))),
            [Some("echo a".to_owned())]
        );
        assert_eq!(read(Some(broken)), [None]);
        assert_eq!(read(None), [None]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
