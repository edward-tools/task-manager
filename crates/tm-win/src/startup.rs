//! 啟動項目：登錄檔三處、兩個啟動資料夾、市集應用。只讀。
//! 停用的項目標「無」，沒有開機量測的項目標「未測量」。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tm_core::{Reading, Signature, StartupImpact, StartupItem, StartupScope, StartupSource, Text};
use windows::ApplicationModel::Package;
use windows::Management::Deployment::PackageManager;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    IPersistFile, STGM_READ,
};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, Interface, PCWSTR};

use crate::background::Worker;
use crate::classify::command_target;
use crate::files::{signature, stamp, version_info};
use crate::icons;
use crate::sys::{Key, from_wide, local_time, utf16_units, wide};
use crate::track::reading;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const APP_DATA: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";

/// 一個啟動項目和它的圖示要從哪裡拿。
pub type Found = (StartupItem, icons::Source);

/// 正在跑的程式（小寫路徑、套件全名），用來標「執行中」。
#[derive(Default)]
pub struct Running {
    pub paths: HashSet<String>,
    pub packages: HashSet<String>,
}

/// `StartupApproved` 的值：u32 旗標（單數＝停用）＋停用時間。沒有值＝啟用。
pub fn approved(value: Option<&[u8]>) -> (bool, u64) {
    let Some(data) = value else { return (true, 0) };
    let disabled = data.first().is_some_and(|b| b & 1 == 1);
    let time = data
        .get(4..12)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u64::from_le_bytes);
    (!disabled, if disabled { time } else { 0 })
}

fn approved_values(root: HKEY, leaf: &str, complete: &mut bool) -> HashMap<String, Vec<u8>> {
    Key::open(root, &format!(r"{APPROVED}\{leaf}"), KEY_WOW64_64KEY)
        .map(|k| {
            let values = k.values();
            *complete &= values.complete;
            values
                .items
                .into_iter()
                .map(|(name, _, data)| (name.to_lowercase(), data))
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn expand(text: &str) -> String {
    let source = wide(text);
    let mut out = vec![0u16; 4096];
    // SAFETY: 長度由 slice 給。
    let length = unsafe { ExpandEnvironmentStringsW(PCWSTR(source.as_ptr()), Some(&mut out)) };
    if length == 0 || length as usize > out.len() {
        text.to_owned()
    } else {
        from_wide(&out)
    }
}

/// 沒有目錄的執行檔照系統的找法補上。
fn resolve(program: &str) -> String {
    if program.contains(['\\', '/']) {
        return program.to_owned();
    }
    let name = if Path::new(program).extension().is_none() {
        format!("{program}.exe")
    } else {
        program.to_owned()
    };
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
    [
        format!(r"{root}\System32\{name}"),
        format!(r"{root}\{name}"),
    ]
    .into_iter()
    .find(|p| Path::new(p).is_file())
    .unwrap_or(name)
}

fn disabled_text(enabled: bool, time: u64) -> Reading<Text> {
    if enabled {
        // 沒有停用過：空白，不是查不到。
        Reading::Value("".into())
    } else {
        reading(local_time(time).map(Text::from))
    }
}

/// 停用時間的 Unix 毫秒（排序用）。
fn disabled_ms(enabled: bool, filetime: u64) -> Reading<u64> {
    const UNIX_EPOCH_FILETIME: u64 = 116_444_736_000_000_000;
    reading(
        filetime
            .checked_sub(UNIX_EPOCH_FILETIME)
            .filter(|_| !enabled)
            .map(|t| t / 10_000),
    )
}

fn item(
    name: &str,
    target: Option<&str>,
    command_line: String,
    kind: &str,
    origin: StartupSource,
    state: (bool, u64),
    running: &Running,
) -> Found {
    let info = target.map(version_info);
    let friendly = info.as_ref().and_then(|i| i.description.clone());
    let item = StartupItem {
        name: friendly.unwrap_or_else(|| name.to_owned()).into(),
        publisher: reading(info.and_then(|i| i.company).map(Text::from)),
        signature: Reading::Loading,
        enabled: state.0,
        impact: impact(state.0),
        source: origin,
        kind: kind.into(),
        disk_bytes: Reading::NeedsAdmin,
        cpu_ms: Reading::NeedsAdmin,
        running: target.is_some_and(|t| running.paths.contains(&t.to_lowercase())),
        command_line: Reading::Value(command_line.into()),
        disabled_at: disabled_text(state.0, state.1),
        disabled_at_ms: disabled_ms(state.0, state.1),
        icon: Reading::Unsupported,
    };
    let source = icons::Source {
        path: target.map(str::to_owned),
        package: None,
    };
    (item, source)
}

fn impact(enabled: bool) -> Reading<StartupImpact> {
    Reading::Value(if enabled {
        StartupImpact::NotMeasured
    } else {
        StartupImpact::None
    })
}

fn registry(running: &Running, out: &mut Vec<Found>, complete: &mut bool) {
    for (root, view, leaf) in [
        (HKEY_CURRENT_USER, REG_SAM_FLAGS(0), "Run"),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, "Run"),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY, "Run32"),
    ] {
        let Some(key) = Key::open(root, RUN, view) else {
            continue;
        };
        let states = approved_values(root, leaf, complete);
        let values = key.values();
        *complete &= values.complete;
        for (name, kind, data) in values.items {
            // 只有字串型別（REG_SZ、REG_EXPAND_SZ）是啟動項目。
            if name.is_empty() || (kind != REG_SZ.0 && kind != REG_EXPAND_SZ.0) {
                continue;
            }
            if !data.len().is_multiple_of(2) {
                *complete = false;
                continue;
            }
            let units = utf16_units(&data);
            let end = units
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(units.len());
            let Ok(line) = String::from_utf16(&units[..end]) else {
                *complete = false;
                continue;
            };
            let line = expand(&line);
            let target = command_target(&line).map(|(program, _)| resolve(&program));
            let state = approved(states.get(&name.to_lowercase()).map(Vec::as_slice));
            let source = StartupSource::Registry {
                scope: if root == HKEY_CURRENT_USER {
                    StartupScope::CurrentUser
                } else {
                    StartupScope::AllUsers
                },
                view_32_bit: view == KEY_WOW64_32KEY,
                key: RUN.into(),
                value_name: name.as_str().into(),
            };
            out.push(item(
                &name,
                target.as_deref(),
                line,
                tm_core::t!(win::startup::registry),
                source,
                state,
                running,
            ));
        }
    }
}

/// 捷徑指向的程式與參數。
fn shortcut(path: &Path) -> Option<(String, String)> {
    // SAFETY: COM 已在這個執行緒初始化；介面離開時釋放。
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        let wide_path = wide(&path.to_string_lossy());
        file.Load(PCWSTR(wide_path.as_ptr()), STGM_READ).ok()?;
        let mut target = [0u16; 1024];
        let mut arguments = [0u16; 2048];
        link.GetPath(&mut target, std::ptr::null_mut(), 0).ok()?;
        let _ = link.GetArguments(&mut arguments);
        Some((from_wide(&target), from_wide(&arguments)))
    }
}

fn folders(running: &Running, out: &mut Vec<Found>, complete: &mut bool) {
    for (folder, root) in [
        (FOLDERID_Startup, HKEY_CURRENT_USER),
        (FOLDERID_CommonStartup, HKEY_LOCAL_MACHINE),
    ] {
        // SAFETY: 回傳的字串用 CoTaskMemFree 釋放。
        let directory = unsafe {
            let Ok(path) = SHGetKnownFolderPath(&folder, KF_FLAG_DEFAULT, None) else {
                continue;
            };
            let text = path.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(path.0 as *const _));
            PathBuf::from(text)
        };
        let states = approved_values(root, "StartupFolder", complete);
        let Ok(entries) = std::fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if file.eq_ignore_ascii_case("desktop.ini") || entry.path().is_dir() {
                continue;
            }
            let path = entry.path();
            let link = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
                .then(|| shortcut(&path))
                .flatten()
                .filter(|(target, _)| !target.is_empty());
            let (target, line) = match link {
                Some((target, arguments)) => {
                    let line = format!("\"{target}\" {arguments}").trim().to_owned();
                    (target, line)
                }
                None => {
                    let text = path.to_string_lossy().into_owned();
                    (text.clone(), text)
                }
            };
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| file.clone());
            let state = approved(states.get(&file.to_lowercase()).map(Vec::as_slice));
            let source = StartupSource::Folder {
                scope: if root == HKEY_CURRENT_USER {
                    StartupScope::CurrentUser
                } else {
                    StartupScope::AllUsers
                },
                path: path.to_string_lossy().into_owned().into(),
            };
            out.push(item(
                &stem,
                Some(&target),
                line,
                tm_core::t!(win::startup::folder),
                source,
                state,
                running,
            ));
        }
    }
}

/// 清單裡宣告的啟動工作：（TaskId, 清單預設啟用）。
pub fn startup_tasks(manifest: &str) -> Vec<(String, bool)> {
    let attribute = |tag: &str, name: &str| {
        let value = tag.split_once(&format!("{name}=\""))?.1;
        Some(value.split('"').next()?.to_owned())
    };
    manifest
        .split("StartupTask ")
        .skip(1)
        .filter_map(|part| {
            let tag = &part[..part.find('>').unwrap_or(part.len())];
            let id = attribute(tag, "TaskId")?;
            let enabled = attribute(tag, "Enabled").is_some_and(|v| v.eq_ignore_ascii_case("true"));
            Some((id, enabled))
        })
        .collect()
}

/// 一個市集應用的啟動工作（清單要讀檔，偶爾才重掃）。
#[derive(Clone, Debug)]
pub struct Packaged {
    name: Text,
    publisher: Reading<Text>,
    family: String,
    full_name: String,
    task: String,
    default_enabled: bool,
}

fn describe(package: &Package) -> Vec<Packaged> {
    let Ok(directory) = package.InstalledPath() else {
        return Vec::new();
    };
    let manifest = Path::new(&directory.to_string_lossy()).join("AppxManifest.xml");
    let Ok(xml) = std::fs::read_to_string(manifest) else {
        return Vec::new();
    };
    if !xml.contains("windows.startupTask") {
        return Vec::new();
    }
    let Ok(id) = package.Id() else {
        return Vec::new();
    };
    let text = |value: windows::core::Result<HSTRING>| {
        value
            .ok()
            .map(|v| v.to_string_lossy())
            .filter(|v| !v.is_empty())
    };
    let family = text(id.FamilyName()).unwrap_or_default();
    let name: Text = text(package.DisplayName())
        .or_else(|| text(id.Name()))
        .unwrap_or_else(|| family.clone())
        .into();
    let publisher = reading(text(package.PublisherDisplayName()).map(Text::from));
    let full_name = text(id.FullName()).unwrap_or_default();
    startup_tasks(&xml)
        .into_iter()
        .map(|(task, default_enabled)| Packaged {
            name: name.clone(),
            publisher: publisher.clone(),
            family: family.clone(),
            full_name: full_name.clone(),
            task,
            default_enabled,
        })
        .collect()
}

pub fn packaged() -> Vec<Packaged> {
    let Ok(manager) = PackageManager::new() else {
        return Vec::new();
    };
    // 空的 SID＝目前的使用者。
    let Ok(packages) = manager.FindPackagesByUserSecurityId(&HSTRING::new()) else {
        return Vec::new();
    };
    packages.into_iter().flat_map(|p| describe(&p)).collect()
}

fn packaged_items(list: &[Packaged], running: &Running, out: &mut Vec<Found>) {
    for app in list {
        let key = Key::open(
            HKEY_CURRENT_USER,
            &format!(r"{APP_DATA}\{}\{}", app.family, app.task),
            REG_SAM_FLAGS(0),
        );
        // State：0 停用、1 使用者停用、2 啟用、3 原則停用、4 原則啟用
        let state = key.as_ref().and_then(|k| k.dword("State"));
        let enabled = state.map_or(app.default_enabled, |s| s == 2 || s == 4);
        let time = key
            .as_ref()
            .and_then(|k| k.qword("LastDisabledTime"))
            .unwrap_or(0);
        let item = StartupItem {
            name: app.name.clone(),
            publisher: app.publisher.clone(),
            // 市集應用由 Windows 安裝時驗過整個封裝，沒有單一執行檔可查。
            signature: Reading::Unsupported,
            enabled,
            impact: impact(enabled),
            source: StartupSource::Packaged {
                family: app.family.as_str().into(),
                task_id: app.task.as_str().into(),
            },
            kind: tm_core::t!(win::startup::packaged).into(),
            disk_bytes: Reading::NeedsAdmin,
            cpu_ms: Reading::NeedsAdmin,
            running: running.packages.contains(&app.full_name),
            command_line: Reading::Unsupported,
            disabled_at: disabled_text(enabled, time),
            disabled_at_ms: disabled_ms(enabled, time),
            icon: Reading::Unsupported,
        };
        let source = icons::Source {
            path: None,
            package: Some(icons::Package::FullName(app.full_name.clone())),
        };
        out.push((item, source));
    }
}

pub struct Sample {
    pub found: Vec<Found>,
    pub complete: bool,
}

const PACKAGE_TTL: Duration = Duration::from_secs(60);

/// 只在啟動項目的工作執行緒讀資料夾、登錄檔和套件。
/// 簽章查過的記著（路徑小寫）：驗一次要讀整個檔。
/// 鍵帶大小與修改時間，檔案換掉就重驗。
type Signatures = HashMap<(String, (u64, u64)), (Signature, Option<String>)>;

/// 啟動項目的簽章；驗證過的話發行者換成簽署者。
fn sign(found: &mut [Found], known: &mut Signatures) {
    let devices = crate::query::Devices::load();
    for (item, source) in found {
        let Some(path) = &source.path else {
            if item.signature == Reading::Loading {
                item.signature = Reading::Unsupported;
            }
            continue;
        };
        // 網路位置不檢查，連檔案都不碰（跟處理程序同一個判斷）。
        if devices.remote(path) {
            item.signature = Reading::Value(Signature::NotCheckedNetwork);
            continue;
        }
        let (state, signer) = known
            .entry((path.to_lowercase(), stamp(path)))
            .or_insert_with(|| signature(path));
        item.signature = Reading::Value(*state);
        if let Some(signer) = signer {
            item.publisher = Reading::Value(signer.as_str().into());
        }
    }
}

/// 有執行檔路徑的啟動項目（不查簽章、不看正在跑什麼）。
/// 市集套件沒有路徑可比對，不列也不花時間查。
/// 第二個值：是不是每一處都讀到了。
pub(crate) fn items() -> (Vec<Found>, bool) {
    // SAFETY: 成功才對應地 CoUninitialize。
    let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let running = Running::default();
    let (mut found, mut complete) = (Vec::new(), true);
    registry(&running, &mut found, &mut complete);
    folders(&running, &mut found, &mut complete);
    if initialized {
        // SAFETY: COM 物件都已釋放，與上面的初始化成對。
        unsafe { CoUninitialize() };
    }
    (found, complete)
}

pub fn worker() -> Worker<Running, Sample> {
    Worker::new(1, 1, || {
        let mut packages: Option<(Instant, Vec<Packaged>)> = None;
        let mut signatures = Signatures::new();
        move |running: Running| {
            // SAFETY: 成功才對應地 CoUninitialize。
            let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
            let mut found = Vec::new();
            let mut complete = true;
            registry(&running, &mut found, &mut complete);
            folders(&running, &mut found, &mut complete);
            if packages
                .as_ref()
                .is_none_or(|(at, _)| at.elapsed() >= PACKAGE_TTL)
            {
                packages = Some((Instant::now(), packaged()));
            }
            if let Some((_, packages)) = &packages {
                packaged_items(packages, &running, &mut found);
            }
            sign(&mut found, &mut signatures);
            if initialized {
                // SAFETY: COM 物件都已釋放，與上面的初始化成對。
                unsafe { CoUninitialize() };
            }
            Sample { found, complete }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_locations_are_not_checked() {
        let apps: Vec<Packaged> = [r"\\server\share\a.exe", r"\\?\UNC\server\share\b.exe"]
            .iter()
            .map(|path| Packaged {
                name: (*path).into(),
                publisher: Reading::Unsupported,
                family: String::new(),
                full_name: String::new(),
                task: String::new(),
                default_enabled: true,
            })
            .collect();
        let mut found = Vec::new();
        packaged_items(&apps, &Running::default(), &mut found);
        for (item, source) in &mut found {
            source.path = Some(item.name.to_string());
        }
        let mut known = Signatures::new();
        sign(&mut found, &mut known);
        assert!(known.is_empty());
        for (item, _) in &found {
            assert_eq!(item.signature, Reading::Value(Signature::NotCheckedNetwork));
        }
    }

    #[test]
    fn approved_flags() {
        assert_eq!(approved(None), (true, 0));
        for flag in [2u8, 6] {
            assert_eq!(
                approved(Some(&[flag, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0])),
                (true, 0)
            );
        }
        for flag in [3u8, 7] {
            assert_eq!(
                approved(Some(&[flag, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0])),
                (false, 5)
            );
        }
        assert_eq!(approved(Some(&[3])), (false, 0));
    }

    #[test]
    fn manifest_tasks() {
        let xml = r#"<uap5:Extension Category="windows.startupTask">
            <uap5:StartupTask TaskId="a" Enabled="false" DisplayName="x"/></uap5:Extension>
            <desktop:StartupTask TaskId="b" Enabled="true" />"#;
        assert_eq!(
            startup_tasks(xml),
            [("a".to_owned(), false), ("b".to_owned(), true)]
        );
    }
}
