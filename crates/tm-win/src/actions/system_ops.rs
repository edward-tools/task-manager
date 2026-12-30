//! 服務、啟動項目、工作階段、外殼：邏輯在這裡，碰電腦的部分在 [`Platform`]。

use std::time::{Duration, Instant};

use tm_core::action::*;
use tm_core::{ProcessKey, ServiceState, StartupScope, StartupSource};

use super::platform::{Hive, Open, Platform};
use super::proc::Result;

const SERVICE_WAIT: Duration = Duration::from_secs(30);
pub(super) const APPROVED: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
pub(super) const APP_DATA: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";
const REG_BINARY: u32 = 3;
const REG_DWORD: u32 = 4;
const REG_QWORD: u32 = 11;

fn valid_service(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > 256 || name.contains(['\\', '/', '\0']) {
        Err(ActionError::failed(|| {
            tm_core::t!(win::service::bad_name).to_owned()
        }))
    } else {
        Ok(())
    }
}

fn wait_for(platform: &dyn Platform, name: &str, wanted: ServiceState) -> Result<()> {
    let started = Instant::now();
    loop {
        let state = platform.service_state(name)?;
        if state == wanted {
            return Ok(());
        }
        // 啟動到一半掉回停止＝啟動失敗。
        let failed = wanted == ServiceState::Running
            && state == ServiceState::Stopped
            && started.elapsed() > Duration::from_secs(2);
        if failed || started.elapsed() > SERVICE_WAIT {
            return Err(ActionError::failed(|| {
                tm_core::t!(win::service::wrong_state(wanted.label(), state.label()))
            }));
        }
        platform.pause();
    }
}

pub fn service(platform: &dyn Platform, name: &str, op: ServiceOp) -> Result<Done> {
    valid_service(name)?;
    let stop = || -> Result<()> {
        platform.service_stop(name)?;
        wait_for(platform, name, ServiceState::Stopped)
    };
    let start = || -> Result<()> {
        platform.service_start(name)?;
        wait_for(platform, name, ServiceState::Running)
    };
    match op {
        ServiceOp::Start => start()?,
        ServiceOp::Stop => stop()?,
        ServiceOp::Restart => {
            stop()?;
            start().map_err(|e| match e {
                ActionError::Failed(why) => ActionError::failed(|| {
                    tm_core::t!(win::service::stopped_not_started(&why.to_string()))
                }),
                other => other,
            })?;
        }
    }
    Ok(Done::Ok)
}

/// `StartupApproved` 的 12 位元組：u32 旗標（單數＝停用）＋停用時間。
pub fn approved_value(before: Option<&[u8]>, enable: bool, now: u64) -> [u8; 12] {
    let flag = before
        .and_then(|b| b.get(..4))
        .and_then(|b| b.try_into().ok())
        .map_or(2, u32::from_le_bytes);
    let flag = if enable { flag & !1 } else { flag | 1 };
    let mut out = [0u8; 12];
    out[..4].copy_from_slice(&flag.to_le_bytes());
    if !enable {
        out[4..].copy_from_slice(&now.to_le_bytes());
    }
    out
}

/// （根, 機碼, 值名稱）。機碼路徑是固定的幾個，呼叫端給的路徑不會被拿來寫。
fn approved_location(source: &StartupSource) -> Result<Option<(Hive, String, String)>> {
    let hive = |scope| match scope {
        StartupScope::CurrentUser => Hive::User,
        StartupScope::AllUsers => Hive::Machine,
    };
    Ok(match source {
        StartupSource::Registry {
            scope,
            view_32_bit,
            value_name,
            ..
        } => {
            let leaf = if *view_32_bit && *scope == StartupScope::AllUsers {
                "Run32"
            } else {
                "Run"
            };
            Some((
                hive(*scope),
                format!(r"{APPROVED}\{leaf}"),
                value_name.to_string(),
            ))
        }
        StartupSource::Folder { scope, path } => {
            let file = path
                .rsplit(['\\', '/'])
                .next()
                .filter(|f| !f.is_empty())
                .ok_or_else(|| {
                    ActionError::failed(|| tm_core::t!(win::system::bad_startup_file).to_owned())
                })?;
            Some((
                hive(*scope),
                format!(r"{APPROVED}\StartupFolder"),
                file.to_owned(),
            ))
        }
        StartupSource::Packaged { .. } => None,
    })
}

fn not_changed() -> ActionError {
    ActionError::failed(|| tm_core::t!(win::system::startup_unchanged).to_owned())
}

/// 市集應用：改得了就改，改不了（原則鎖住、寫不進去、讀回不對）就打開 Windows 的啟動設定。
fn packaged(
    platform: &dyn Platform,
    family: &str,
    task: &str,
    enable: bool,
    now: u64,
) -> Result<Done> {
    let part = |s: &str| !s.is_empty() && !s.contains(['\\', '/', '\0']);
    if !part(family) || !part(task) {
        return Err(ActionError::failed(|| {
            tm_core::t!(win::system::bad_startup_name).to_owned()
        }));
    }
    let path = format!(r"{APP_DATA}\{family}\{task}");
    let read = || {
        platform
            .registry_read(Hive::User, &path, "State")
            .and_then(|d| Some(u32::from_le_bytes(d.get(..4)?.try_into().ok()?)))
    };
    // 3、4 是原則鎖住的。
    let locked = matches!(read(), Some(3 | 4));
    let wanted: u32 = if enable { 2 } else { 1 };
    let written = !locked
        && platform
            .registry_write(Hive::User, &path, "State", REG_DWORD, &wanted.to_le_bytes())
            .is_ok()
        && read() == Some(wanted);
    if written {
        if !enable {
            // 停用時間只影響畫面顯示，寫不進去不算失敗。
            let _ = platform.registry_write(
                Hive::User,
                &path,
                "LastDisabledTime",
                REG_QWORD,
                &now.to_le_bytes(),
            );
        }
        return Ok(Done::Ok);
    }
    platform.open(&Open {
        file: "ms-settings:startupapps".to_owned(),
        ..Open::default()
    })?;
    Ok(Done::OpenedSettings)
}

pub fn startup(
    platform: &dyn Platform,
    source: &StartupSource,
    enable: bool,
    now: u64,
) -> Result<Done> {
    let Some((hive, path, value)) = approved_location(source)? else {
        let StartupSource::Packaged { family, task_id } = source else {
            return Err(ActionError::Unsupported);
        };
        return packaged(platform, family, task_id, enable, now);
    };
    let before = platform.registry_read(hive, &path, &value);
    let data = approved_value(before.as_deref(), enable, now);
    platform.registry_write(hive, &path, &value, REG_BINARY, &data)?;
    match platform.registry_read(hive, &path, &value) {
        Some(after) if crate::startup::approved(Some(&after)).0 == enable => Ok(Done::Ok),
        _ => Err(not_changed()),
    }
}

/// 工作階段用「編號＋登入者」認，換人了就不動。
pub fn session(platform: &dyn Platform, id: u32, user: &str, op: &SessionOp) -> Result<Done> {
    match platform.session_user(id) {
        None => return Err(ActionError::Gone),
        Some(now) if now.is_empty() => return Err(ActionError::Gone),
        Some(now) if !now.eq_ignore_ascii_case(user) => return Err(ActionError::Replaced),
        Some(_) => {}
    }
    platform.session(id, op)?;
    Ok(Done::Ok)
}

/// 「執行新工作」那一行分成檔案與參數（跟「執行」對話框一樣，沒加引號的路徑也認）。
pub fn split_command(line: &str, exists: impl Fn(&str) -> bool) -> (String, String) {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('"') {
        return match rest.split_once('"') {
            Some((file, args)) => (file.to_owned(), args.trim_start().to_owned()),
            None => (rest.to_owned(), String::new()),
        };
    }
    // 只看開頭那一段是不是網址；「curl https://…」是程式加參數。
    let url = line
        .split(' ')
        .next()
        .is_some_and(|head| head.contains("://"));
    if exists(line) || url {
        return (line.to_owned(), String::new());
    }
    for (at, _) in line.match_indices(' ') {
        let head = &line[..at];
        if head.contains('\\') && (exists(head) || exists(&format!("{head}.exe"))) {
            return (head.to_owned(), line[at..].trim_start().to_owned());
        }
    }
    match line.split_once(' ') {
        Some((file, args)) => (file.to_owned(), args.trim_start().to_owned()),
        None => (line.to_owned(), String::new()),
    }
}

/// 命令列去掉開頭的程式名，只留參數（重新啟動工作用）。
pub fn arguments_of(command_line: &str, path: &str) -> String {
    let line = command_line.trim_start();
    let rest = if let Some(rest) = line.strip_prefix('"') {
        rest.split_once('"').map_or("", |(_, args)| args)
    } else if line
        .get(..path.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(path))
    {
        &line[path.len()..]
    } else {
        line.split_once([' ', '\t']).map_or("", |(_, args)| args)
    };
    rest.trim_start().to_owned()
}

pub fn run(platform: &dyn Platform, command: &str, elevated: bool, hidden: bool) -> Result<Done> {
    let expanded = expand(command);
    let (file, arguments) = split_command(&expanded, |p| std::path::Path::new(p).is_file());
    if file.is_empty() {
        return Err(ActionError::failed(|| {
            tm_core::t!(win::system::enter_name).to_owned()
        }));
    }
    platform.open(&Open {
        file,
        arguments,
        directory: std::env::var("USERPROFILE").ok(),
        elevated,
        keep_rights: false,
        hidden,
    })?;
    Ok(Done::Ok)
}

/// `%windir%` 之類。
fn expand(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((head, tail)) = rest.split_once('%') {
        out.push_str(head);
        match tail.split_once('%') {
            Some((name, after)) => match std::env::var(name) {
                Ok(value) if !name.is_empty() => {
                    out.push_str(&value);
                    rest = after;
                }
                _ => {
                    out.push('%');
                    rest = tail;
                }
            },
            None => {
                out.push('%');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn search_url(query: &str) -> String {
    let mut url = "https://www.bing.com/search?q=".to_owned();
    for byte in query.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._".contains(&byte) {
            url.push(char::from(byte));
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    url
}

pub fn system_file(name: &str) -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
    format!(r"{root}\System32\{name}")
}

pub fn tool(platform: &dyn Platform, tool: Tool) -> Result<Done> {
    let file = match tool {
        Tool::ResourceMonitor => system_file("resmon.exe"),
        Tool::ServicesConsole => system_file("services.msc"),
        Tool::UserAccounts => "ms-settings:otherusers".to_owned(),
        Tool::StartupSettings => "ms-settings:startupapps".to_owned(),
        Tool::FeedbackHub => "feedback-hub:".to_owned(),
        Tool::BuiltInTaskManager => system_file("Taskmgr.exe"),
    };
    // 系統管理工具本來就要最高權限；設定頁與意見中樞用一般權限。
    let keep_rights = matches!(
        tool,
        Tool::ResourceMonitor | Tool::ServicesConsole | Tool::BuiltInTaskManager
    );
    platform.open(&Open {
        file,
        keep_rights,
        ..Open::default()
    })?;
    Ok(Done::Ok)
}

/// 「重新啟動」檔案總管：結束外殼，等 Windows 自己開回來，沒回來才由我們開。
pub fn restart_shell(platform: &dyn Platform, key: ProcessKey) -> Result<Done> {
    platform.end_shell(key)?;
    if platform.wait_shell(Duration::from_secs(5)) {
        return Ok(Done::Ok);
    }
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
    // 檔案總管沒回來，沒有人能代開。
    platform.open(&Open {
        file: format!(r"{root}\explorer.exe"),
        keep_rights: true,
        ..Open::default()
    })?;
    if platform.wait_shell(Duration::from_secs(10)) {
        Ok(Done::Ok)
    } else {
        Err(ActionError::failed(|| {
            tm_core::t!(win::system::explorer_not_back).to_owned()
        }))
    }
}

/// `AeDebug` 的 `Debugger` 值換成這次的 PID。
pub fn debugger_command(template: &str, pid: u32) -> Option<(String, String)> {
    let line = template
        .replacen("%ld", &pid.to_string(), 1)
        .replacen("%ld", "0", 1)
        .replace("0x%p", "0")
        .replace("%p", "0");
    let line = line.trim();
    let (file, args) = split_command(line, |p| std::path::Path::new(p).is_file());
    // Windows 內建的事後傾印工具不是偵錯工具。
    let name = file
        .rsplit('\\')
        .next()
        .unwrap_or(&file)
        .to_ascii_lowercase();
    (!file.is_empty() && !name.starts_with("drwtsn")).then_some((file, args))
}
