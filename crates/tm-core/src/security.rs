//! 資安提醒：判斷規則與記住的東西（已知、略過、發現過什麼）。
//!
//! 這裡不碰 Windows：只看已經取樣到的資料。要另外查的（防護狀態、事件、清單、
//! 「執行」紀錄）在 `tm_win::security`。讀不到的就當不知道，不猜。
//! 用詞是「值得看一下」，不下結論。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Reading;
use crate::events::{Event, Events, Happened, KEEP_MS};
use crate::model::{Process, Signature};
use crate::t;

/// 記住的東西放在設定資料夾的這個檔。
pub const FILE_NAME: &str = "security.json";
/// 時間軸的變動與略過清單最多留幾筆。
const KEEP_ROWS: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// B1 名稱跟系統程式一樣、位置不對。
    WrongPlace,
    /// B1 系統程式的上層程式不對。
    WrongParent,
    /// B1 名稱差一個字。
    Lookalike,
    /// B2
    UnsignedFromTemp,
    /// B3
    UnsignedAdmin,
    /// B3
    BadSignature,
    /// B4
    AppShell,
    /// B5
    HiddenPowershell,
    /// B5 「執行」對話框的紀錄。
    RunDialog,
    /// B7
    AntivirusOff,
    FirewallOff,
    SmartScreenOff,
    BlocklistOff,
    MemoryIntegrityOff,
    /// 太久沒裝 Windows 累積更新。
    WindowsUpdateOld,
    /// WebView2 太久沒更新。
    Webview2Old,
    /// B8
    Detection,
    /// B9
    RemoteControl,
    /// B10
    NewListener,
}

impl Kind {
    pub const ALL: [Self; 19] = [
        Self::WrongPlace,
        Self::WrongParent,
        Self::Lookalike,
        Self::UnsignedFromTemp,
        Self::UnsignedAdmin,
        Self::BadSignature,
        Self::AppShell,
        Self::HiddenPowershell,
        Self::RunDialog,
        Self::AntivirusOff,
        Self::FirewallOff,
        Self::SmartScreenOff,
        Self::BlocklistOff,
        Self::MemoryIntegrityOff,
        Self::WindowsUpdateOld,
        Self::Webview2Old,
        Self::Detection,
        Self::RemoteControl,
        Self::NewListener,
    ];

    /// 給 AI 與程式判斷用的固定代號。
    pub fn code(self) -> &'static str {
        match self {
            Self::WrongPlace => "system_name_wrong_place",
            Self::WrongParent => "system_process_wrong_parent",
            Self::Lookalike => "name_looks_like_system",
            Self::UnsignedFromTemp => "unsigned_from_temp",
            Self::UnsignedAdmin => "unsigned_administrator",
            Self::BadSignature => "invalid_signature",
            Self::AppShell => "app_started_shell",
            Self::HiddenPowershell => "hidden_powershell",
            Self::RunDialog => "run_dialog_entry",
            Self::AntivirusOff => "antivirus_off",
            Self::FirewallOff => "firewall_off",
            Self::SmartScreenOff => "smartscreen_off",
            Self::BlocklistOff => "driver_blocklist_off",
            Self::MemoryIntegrityOff => "memory_integrity_off",
            Self::WindowsUpdateOld => "windows_update_old",
            Self::Webview2Old => "webview2_old",
            Self::Detection => "defender_detection",
            Self::RemoteControl => "remote_control_software",
            Self::NewListener => "new_unsigned_listener",
        }
    }

    /// 要不要發 Windows 通知。
    pub fn notifies(self) -> bool {
        matches!(
            self,
            Self::WrongPlace
                | Self::WrongParent
                | Self::Lookalike
                | Self::RunDialog
                | Self::AntivirusOff
                | Self::FirewallOff
                | Self::SmartScreenOff
                | Self::BlocklistOff
                | Self::MemoryIntegrityOff
                | Self::Detection
        )
    }

    /// 是電腦的狀態（不是某個程式）：恢復了就拿掉。
    pub fn is_state(self) -> bool {
        matches!(
            self,
            Self::AntivirusOff
                | Self::FirewallOff
                | Self::SmartScreenOff
                | Self::BlocklistOff
                | Self::MemoryIntegrityOff
                | Self::WindowsUpdateOld
                | Self::Webview2Old
        )
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::WrongPlace => t!(security::title::wrong_place),
            Self::WrongParent => t!(security::title::wrong_parent),
            Self::Lookalike => t!(security::title::lookalike),
            Self::UnsignedFromTemp => t!(security::title::unsigned_temp),
            Self::UnsignedAdmin => t!(security::title::unsigned_admin),
            Self::BadSignature => t!(security::title::bad_signature),
            Self::AppShell => t!(security::title::app_shell),
            Self::HiddenPowershell => t!(security::title::hidden_powershell),
            Self::RunDialog => t!(security::title::run_dialog),
            Self::AntivirusOff => t!(security::title::antivirus_off),
            Self::FirewallOff => t!(security::title::firewall_off),
            Self::SmartScreenOff => t!(security::title::smartscreen_off),
            Self::BlocklistOff => t!(security::title::blocklist_off),
            Self::MemoryIntegrityOff => t!(security::title::memory_integrity_off),
            Self::WindowsUpdateOld => t!(security::title::windows_update_old),
            Self::Webview2Old => t!(security::title::webview2_old),
            Self::Detection => t!(security::title::detection),
            Self::RemoteControl => t!(security::title::remote_control),
            Self::NewListener => t!(security::title::new_listener),
        }
    }

    pub fn why(self) -> &'static str {
        match self {
            Self::WrongPlace => t!(security::why::wrong_place),
            Self::WrongParent => t!(security::why::wrong_parent),
            Self::Lookalike => t!(security::why::lookalike),
            Self::UnsignedFromTemp => t!(security::why::unsigned_temp),
            Self::UnsignedAdmin => t!(security::why::unsigned_admin),
            Self::BadSignature => t!(security::why::bad_signature),
            Self::AppShell => t!(security::why::app_shell),
            Self::HiddenPowershell => t!(security::why::hidden_powershell),
            Self::RunDialog => t!(security::why::run_dialog),
            Self::AntivirusOff => t!(security::why::antivirus_off),
            Self::FirewallOff => t!(security::why::firewall_off),
            Self::SmartScreenOff => t!(security::why::smartscreen_off),
            Self::BlocklistOff => t!(security::why::blocklist_off),
            Self::MemoryIntegrityOff => t!(security::why::memory_integrity_off),
            Self::WindowsUpdateOld => t!(security::why::windows_update_old),
            Self::Webview2Old => t!(security::why::webview2_old),
            Self::Detection => t!(security::why::detection),
            Self::RemoteControl => t!(security::why::remote_control),
            Self::NewListener => t!(security::why::new_listener),
        }
    }

    pub fn advice(self) -> &'static str {
        match self {
            Self::WrongPlace | Self::WrongParent | Self::Lookalike => {
                t!(security::advice::impostor)
            }
            Self::UnsignedFromTemp | Self::UnsignedAdmin | Self::BadSignature => {
                t!(security::advice::unsigned)
            }
            Self::AppShell | Self::HiddenPowershell => t!(security::advice::shell),
            Self::RunDialog => t!(security::advice::run_dialog),
            Self::AntivirusOff
            | Self::FirewallOff
            | Self::SmartScreenOff
            | Self::BlocklistOff
            | Self::MemoryIntegrityOff => t!(security::advice::protection),
            Self::WindowsUpdateOld => t!(security::advice::windows_update),
            Self::Webview2Old => t!(security::advice::webview2),
            Self::Detection => t!(security::advice::detection),
            Self::RemoteControl => t!(security::advice::remote_control),
            Self::NewListener => t!(security::advice::listener),
        }
    }
}

/// 值得看一下的一件事。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub kind: Kind,
    /// 對象的名稱（程式檔名、Defender 說的名稱）。
    pub subject: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub signer: String,
    /// 事實裡要帶的另一個名稱（上層程式、像哪個系統程式、下載或編碼）。
    #[serde(default)]
    pub other: String,
    /// 上層程式的完整路徑（讀不到是名稱）；只有上層不對、文件開出命令列才記。
    #[serde(default)]
    pub via: String,
    /// 指令的指紋（隱藏的 PowerShell、「執行」紀錄）。指令本身不存。
    #[serde(default)]
    pub mark: String,
    #[serde(default)]
    pub first_seen_ms: u64,
}

/// 清單上用來分辨兩筆的短代號。
fn short(mark: &str) -> &str {
    mark.get(..6).unwrap_or(mark)
}

impl Finding {
    fn new(kind: Kind, subject: &str) -> Self {
        Self {
            kind,
            subject: subject.to_owned(),
            path: String::new(),
            signer: String::new(),
            other: String::new(),
            via: String::new(),
            mark: String::new(),
            first_seen_ms: 0,
        }
    }

    /// 「這個我知道」記的是這個：換了路徑或簽署者就重新提。
    pub fn key(&self) -> String {
        let what = if self.path.is_empty() {
            &self.subject
        } else {
            &self.path
        };
        // 這幾種的對象是 cmd、powershell 這些人人都在用的程式：連「誰開的」「什麼指令」一起認。
        let extra = match self.kind {
            Kind::WrongParent | Kind::AppShell => self.via.to_lowercase(),
            Kind::HiddenPowershell => self.mark.clone(),
            _ => String::new(),
        };
        format!(
            "{}|{}|{}|{extra}",
            self.kind.code(),
            what.to_lowercase(),
            self.signer
        )
    }

    /// 看到什麼（事實）。
    pub fn fact(&self) -> String {
        let (name, path, other) = (&self.subject, &self.path, &self.other);
        match self.kind {
            Kind::WrongPlace => t!(security::fact::wrong_place(name, path)),
            Kind::WrongParent => t!(security::fact::wrong_parent(name, other)),
            Kind::Lookalike => t!(security::fact::lookalike(name, other, path)),
            Kind::UnsignedFromTemp => t!(security::fact::unsigned_temp(name, path)),
            Kind::UnsignedAdmin => t!(security::fact::unsigned_admin(name, path)),
            Kind::BadSignature => t!(security::fact::bad_signature(name, path)),
            Kind::AppShell => t!(security::fact::app_shell(other, name)),
            Kind::HiddenPowershell => t!(security::fact::hidden_powershell(
                name,
                other,
                short(&self.mark)
            )),
            Kind::RunDialog => t!(security::fact::run_dialog(name, short(&self.mark))),
            Kind::AntivirusOff => t!(security::fact::antivirus_off).into(),
            Kind::FirewallOff => t!(security::fact::firewall_off).into(),
            Kind::SmartScreenOff => t!(security::fact::smartscreen_off).into(),
            Kind::BlocklistOff => t!(security::fact::blocklist_off).into(),
            Kind::MemoryIntegrityOff => t!(security::fact::memory_integrity_off).into(),
            Kind::WindowsUpdateOld => t!(security::fact::windows_update_old(other, &self.mark)),
            Kind::Webview2Old => t!(security::fact::webview2_old(other, &self.mark)),
            Kind::Detection => t!(security::fact::detection(name)),
            Kind::RemoteControl => t!(security::fact::remote_control(name)),
            Kind::NewListener => t!(security::fact::new_listener(name, path)),
        }
    }
}

/// 時間軸上的一筆變動（不列在「要看」清單）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Startup,
    Service,
    Task,
    Exclusion,
    LogCleared,
    Detection,
}

impl ChangeKind {
    pub fn why(self) -> &'static str {
        match self {
            Self::Startup => t!(security::change_why::startup),
            Self::Service => t!(security::change_why::service),
            Self::Task => t!(security::change_why::task),
            Self::Exclusion => t!(security::change_why::exclusion),
            Self::LogCleared => t!(security::change_why::log_cleared),
            Self::Detection => t!(security::change_why::detection),
        }
    }

    pub fn advice(self) -> &'static str {
        match self {
            Self::Startup => t!(security::change_advice::startup),
            Self::Service => t!(security::change_advice::service),
            Self::Task => t!(security::change_advice::task),
            Self::Exclusion => t!(security::change_advice::exclusion),
            Self::LogCleared => t!(security::change_advice::log_cleared),
            Self::Detection => t!(security::advice::detection),
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Startup => "new_startup",
            Self::Service => "new_service",
            Self::Task => "new_task",
            Self::Exclusion => "scan_exclusion",
            Self::LogCleared => "log_cleared",
            Self::Detection => "defender_detection",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Change {
    pub at_ms: u64,
    pub kind: ChangeKind,
    #[serde(default)]
    pub name: String,
    /// 名稱沒變、執行內容換了（只有啟動項目、服務、排程工作）。
    #[serde(default)]
    pub replaced: bool,
}

impl Change {
    pub fn text(&self) -> String {
        let name = &self.name;
        match self.kind {
            ChangeKind::Startup if self.replaced => t!(security::change::startup_replaced(name)),
            ChangeKind::Service if self.replaced => t!(security::change::service_replaced(name)),
            ChangeKind::Task if self.replaced => t!(security::change::task_replaced(name)),
            ChangeKind::Startup => t!(security::change::startup(name)),
            ChangeKind::Service => t!(security::change::service(name)),
            ChangeKind::Task => t!(security::change::task(name)),
            ChangeKind::Exclusion => t!(security::change::exclusion(name)),
            ChangeKind::LogCleared => t!(security::change::log_cleared).into(),
            ChangeKind::Detection => t!(security::change::detection(name)),
        }
    }
}

/// 常見的資料夾（小寫、結尾沒有反斜線）。
#[derive(Clone, Debug, Default)]
pub struct Places {
    pub windows: String,
    /// 暫存、下載、公用。
    pub risky: Vec<String>,
    /// TM 自己的安裝位置。
    pub own: String,
}

fn under(path: &str, folder: &str) -> bool {
    !folder.is_empty()
        && path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('\\'))
}

/// 系統程式，以及它們的上層應該是誰（空的＝不看上層）。
const SYSTEM: [(&str, &[&str]); 22] = [
    ("svchost", &["services.exe", "msmpeng.exe"]),
    ("lsass", &["wininit.exe"]),
    ("services", &["wininit.exe"]),
    ("csrss", &[]),
    ("smss", &[]),
    ("wininit", &[]),
    ("winlogon", &[]),
    ("lsaiso", &[]),
    ("explorer", &[]),
    ("taskhostw", &["svchost.exe"]),
    ("runtimebroker", &["svchost.exe"]),
    ("wmiprvse", &["svchost.exe"]),
    ("spoolsv", &["services.exe"]),
    ("dwm", &[]),
    ("sihost", &[]),
    ("ctfmon", &[]),
    ("fontdrvhost", &[]),
    ("conhost", &[]),
    ("dllhost", &[]),
    ("rundll32", &[]),
    ("taskmgr", &[]),
    ("audiodg", &[]),
];

/// 正常版本會放在別處的（終端機、開發工具自己帶）。
const SHIPPED_ELSEWHERE: [&str; 1] = ["conhost"];

fn in_system_place(path: &str, stem: &str, places: &Places) -> bool {
    let root = &places.windows;
    if stem == "explorer" {
        return path == format!("{root}\\explorer.exe")
            || path == format!("{root}\\syswow64\\explorer.exe");
    }
    ["system32", "syswow64", "winsxs", "systemapps", "uus"]
        .iter()
        .any(|folder| under(path, &format!("{root}\\{folder}")))
}

/// 長得像的字換成同一個。
fn fold(name: &str) -> String {
    name.replace('0', "o")
        .replace(['1', 'i'], "l")
        .replace("rn", "m")
        .replace("vv", "w")
}

/// 差一個字：多、少、換一個，或相鄰兩個對調。
fn one_off(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a == b || a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (x, y) = (&a[same..], &b[same..]);
    if x.len() == y.len() {
        x[1..] == y[1..] || (x.len() > 1 && x[0] == y[1] && x[1] == y[0] && x[2..] == y[2..])
    } else if x.len() > y.len() {
        x[1..] == *y
    } else {
        *x == y[1..]
    }
}

/// 名稱像哪個系統程式。短的名字（少於 5 個字）太容易撞到正常程式，不比。
fn looks_like(stem: &str) -> Option<&'static str> {
    if SYSTEM.iter().any(|(s, _)| *s == stem) {
        return None;
    }
    SYSTEM
        .iter()
        .map(|(s, _)| *s)
        .find(|system| system.len() >= 5 && (one_off(stem, system) || fold(stem) == fold(system)))
}

const SHELLS: [&str; 8] = [
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "mshta.exe",
    "wscript.exe",
    "cscript.exe",
    "certutil.exe",
    "bitsadmin.exe",
];

const DOCUMENT_APPS: [&str; 16] = [
    "winword.exe",
    "excel.exe",
    "powerpnt.exe",
    "outlook.exe",
    "onenote.exe",
    "msaccess.exe",
    "mspub.exe",
    "visio.exe",
    "msedge.exe",
    "chrome.exe",
    "firefox.exe",
    "brave.exe",
    "opera.exe",
    "acrord32.exe",
    "acrobat.exe",
    "sumatrapdf.exe",
];

/// 編輯器、建置工具、AI 寫程式工具：它們開出的命令列不提。
const DEV_TOOLS: [&str; 12] = [
    "code.exe",
    "cursor.exe",
    "devenv.exe",
    "cargo.exe",
    "rustc.exe",
    "node.exe",
    "python.exe",
    "claude.exe",
    "codex.exe",
    "idea64.exe",
    "pycharm64.exe",
    "rustrover64.exe",
];

pub const REMOTE_CONTROL: [&str; 16] = [
    "anydesk.exe",
    "teamviewer.exe",
    "teamviewer_service.exe",
    "rustdesk.exe",
    "quickassist.exe",
    "ultravnc.exe",
    "winvnc.exe",
    "tvnserver.exe",
    "vncserver.exe",
    "supremo.exe",
    "srserver.exe",
    "screenconnect.clientservice.exe",
    "ateraagent.exe",
    "logmein.exe",
    "parsecd.exe",
    "remoting_host.exe",
];

fn words(command: &str) -> impl Iterator<Item = String> + '_ {
    command
        .split_whitespace()
        .map(|w| w.trim_matches('"').to_ascii_lowercase())
}

/// `-w hidden`、`-WindowStyle Hidden` 這類。
fn hidden_window(command: &str) -> bool {
    let words: Vec<String> = words(command).collect();
    words.windows(2).any(|pair| {
        let flag = pair[0].trim_start_matches(['-', '/']);
        pair[0].starts_with(['-', '/'])
            && !flag.is_empty()
            && "windowstyle".starts_with(flag)
            && (pair[1] == "1" || (!pair[1].is_empty() && "hidden".starts_with(&pair[1])))
    })
}

/// `-EncodedCommand` 與它的各種縮寫，後面接一長串 base64。
fn encoded(command: &str) -> bool {
    let words: Vec<String> = words(command).collect();
    words.windows(2).any(|pair| {
        let flag = pair[0].trim_start_matches(['-', '/']);
        pair[0].starts_with(['-', '/'])
            && (flag == "ec" || (!flag.is_empty() && "encodedcommand".starts_with(flag)))
            && pair[1].len() >= 16
            && pair[1]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))
    })
}

/// 編碼指令解開後的字（UTF-16LE 的 base64）。
fn decoded(payload: &str) -> String {
    let (mut bits, mut count, mut bytes) = (0u32, 0, Vec::new());
    for c in payload.bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        bits = (bits << 6) | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
        }
    }
    let wide: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b))
        .collect();
    String::from_utf16_lossy(&wide)
}

/// 拿來認「是不是同一個指令」的樣子：編碼的解開、時間與流水號這類數字抹平。
fn settled(command: &str) -> String {
    let mut text = String::new();
    let mut payload_next = false;
    for word in command.split_whitespace() {
        let plain = word.trim_matches('"');
        if payload_next && plain.len() >= 16 {
            text.push_str(&decoded(plain));
        } else {
            // 旗標不分大小寫，其他照原樣（網址、路徑的大小寫不同就是不同的指令）。
            if plain.starts_with('-') {
                text.push_str(&plain.to_ascii_lowercase());
            } else {
                text.push_str(plain);
            }
        }
        text.push(' ');
        let flag = plain.trim_start_matches(['-', '/']).to_ascii_lowercase();
        payload_next = plain.starts_with(['-', '/'])
            && (flag == "ec" || (!flag.is_empty() && "encodedcommand".starts_with(&flag)));
    }
    let mut out = String::new();
    for c in text.chars() {
        if !c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('#') {
            out.push('#');
        }
    }
    out
}

fn downloads(command: &str) -> bool {
    let lower = command.to_ascii_lowercase();
    [
        "downloadstring",
        "downloadfile",
        "downloaddata",
        "invoke-webrequest",
        "invoke-restmethod",
        "iwr ",
        "irm ",
        "start-bitstransfer",
    ]
    .iter()
    .any(|sign| lower.contains(sign))
}

/// 「執行」對話框的一筆像不像被網頁騙著貼的指令：指令程式加上網址或編碼。
pub fn pasted_command(entry: &str) -> Option<&'static str> {
    // 「執行」紀錄每一筆後面帶 `\1`。
    let entry = entry.strip_suffix("\\1").unwrap_or(entry);
    let lower = entry.to_ascii_lowercase();
    let program = [
        "powershell",
        "pwsh",
        "mshta",
        "cmd",
        "curl",
        "bitsadmin",
        "certutil",
        "wscript",
        "conhost",
        "msiexec",
    ]
    .into_iter()
    .find(|program| {
        words(&lower).any(|w| {
            let name = w.rsplit('\\').next().unwrap_or_default();
            name.strip_suffix(".exe").unwrap_or(name) == *program
        })
    })?;
    let remote = lower.contains("http://") || lower.contains("https://");
    (remote || encoded(entry) || downloads(entry)).then_some(program)
}

/// 瀏覽器擴充功能叫本機程式的正常用法。
fn native_messaging(command: &str) -> bool {
    let lower = command.to_ascii_lowercase();
    lower.contains("chrome-extension://")
        || lower.contains("--parent-window=")
        || (lower.contains("native") && lower.contains(".json"))
}

/// 在對外介面接聽的 PID → 那個程序最晚要在什麼時候（FILETIME）之前建立才算是它。
/// PID 會重用：清單讀到之後才開的不算。
pub type Listening = BTreeMap<u32, u64>;

fn listens(listening: &Listening, process: &Process) -> bool {
    listening
        .get(&process.key.pid)
        .is_some_and(|&until| process.key.created <= until)
}

/// 看一次現在的程序。讀不到位置的不判斷。
///
/// `listening`＝在對外介面接受連線的 PID；`known_listener`、`known_remote` 是已經記住的。
pub fn scan(
    processes: &[Process],
    places: &Places,
    listening: &Listening,
    known_listener: impl Fn(&str) -> bool,
    known_remote: impl Fn(&str) -> bool,
) -> Vec<Finding> {
    let by_pid: BTreeMap<u32, &Process> = processes.iter().map(|p| (p.key.pid, p)).collect();
    let parent_of = |p: &Process| {
        p.info
            .parent_pid
            .and_then(|pid| by_pid.get(&pid))
            .copied()
            // PID 會重用：上層一定比較早開。
            .filter(|parent| parent.key.created <= p.key.created)
    };
    let from_dev_tool = |p: &Process| {
        let mut at = parent_of(p);
        for _ in 0..16 {
            let Some(parent) = at else { return false };
            if DEV_TOOLS.contains(&parent.info.image.to_ascii_lowercase().as_str()) {
                return true;
            }
            at = parent_of(parent).filter(|next| next.key != parent.key);
        }
        false
    };
    let mut found: BTreeMap<String, Finding> = BTreeMap::new();
    for process in processes {
        let info = &process.info;
        // 簽章還沒查完：先不判這支（放在別處的合法系統程式會被看成冒名）。
        if info.signature == Reading::Loading {
            continue;
        }
        let name = info.image.to_ascii_lowercase();
        let stem = name.strip_suffix(".exe").unwrap_or(&name);
        let full = info.path.get().map(|p| p.to_string()).unwrap_or_default();
        let path = full.to_lowercase();
        let signature = info.signature.get().copied();
        let signer = match signature {
            Some(Signature::Verified) => info
                .publisher
                .get()
                .map(|p| p.to_string())
                .unwrap_or_default(),
            _ => String::new(),
        };
        // TM 自己（沒簽章）在自己的安裝位置：不列。
        if ["tm.exe", "tm-admin.exe", "tm-ai.exe", "tm-dump.exe"].contains(&name.as_str())
            && under(&path, &places.own)
        {
            continue;
        }
        let parent = parent_of(process);
        let parent_name = parent
            .map(|p| p.info.image.to_ascii_lowercase())
            .unwrap_or_default();
        let parent_path = parent
            .and_then(|p| p.info.path.get())
            .map_or_else(|| parent_name.clone(), |path| path.to_lowercase());
        let mut add = |kind: Kind, other: &str| {
            let via = match kind {
                Kind::WrongParent | Kind::AppShell => parent_path.clone(),
                _ => String::new(),
            };
            let finding = Finding {
                path: full.clone(),
                signer: signer.clone(),
                other: other.to_owned(),
                via,
                ..Finding::new(kind, &info.image)
            };
            found.entry(finding.key()).or_insert(finding);
        };
        // 名稱要帶 `.exe` 才算冒名（系統自己的虛擬程序沒有路徑，本來就不看）。
        // 查不到 Windows 資料夾就不判位置（不猜）。
        if !path.is_empty() && !places.windows.is_empty() && name.ends_with(".exe") {
            if let Some((_, parents)) = SYSTEM.iter().find(|(s, _)| *s == stem) {
                // 讀不到簽章：靠簽章才能放行的那幾個就不下結論。
                let shipped = !matches!(signature, Some(Signature::Unsigned | Signature::Invalid))
                    && SHIPPED_ELSEWHERE.contains(&stem);
                if !in_system_place(&path, stem, places) {
                    if !shipped {
                        add(Kind::WrongPlace, "");
                    }
                } else if !parents.is_empty()
                    && !parent_name.is_empty()
                    && !parents.contains(&parent_name.as_str())
                {
                    add(Kind::WrongParent, &parent_name);
                }
            } else if matches!(signature, Some(Signature::Unsigned | Signature::Invalid))
                && let Some(system) = looks_like(stem)
            {
                add(Kind::Lookalike, &format!("{system}.exe"));
            }
        }
        let build_folder =
            path.contains("\\target\\debug\\") || path.contains("\\target\\release\\");
        match signature {
            Some(Signature::Unsigned) => {
                if !build_folder && places.risky.iter().any(|folder| under(&path, folder)) {
                    add(Kind::UnsignedFromTemp, "");
                }
                if info.traits.elevated.get() == Some(&true) {
                    add(Kind::UnsignedAdmin, "");
                }
            }
            Some(Signature::Invalid) => add(Kind::BadSignature, ""),
            _ => {}
        }
        let command = info.command_line.get();
        if SHELLS.contains(&name.as_str())
            && DOCUMENT_APPS.contains(&parent_name.as_str())
            && let Some(command) = command
            && !native_messaging(command)
        {
            add(Kind::AppShell, &parent_name);
        }
        if REMOTE_CONTROL.contains(&name.as_str()) && !known_remote(&name) {
            add(Kind::RemoteControl, "");
        }
        if listens(listening, process)
            && signature == Some(Signature::Unsigned)
            && !path.is_empty()
            && !known_listener(&path)
        {
            add(Kind::NewListener, "");
        }
        if ["powershell.exe", "pwsh.exe"].contains(&name.as_str())
            && let Some(command) = command
            && hidden_window(command)
            && !from_dev_tool(process)
        {
            let how = if downloads(command) {
                Some("download")
            } else {
                encoded(command).then_some("encoded")
            };
            if let Some(how) = how {
                let finding = Finding {
                    path: full.clone(),
                    signer: signer.clone(),
                    other: how.to_owned(),
                    mark: fingerprint(&settled(command)),
                    ..Finding::new(Kind::HiddenPowershell, &info.image)
                };
                found.entry(finding.key()).or_insert(finding);
            }
        }
    }
    found.into_values().collect()
}

/// Windows 防護現在的狀態。`None`＝查不到。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Protection {
    /// Windows 安全中心說防毒沒問題（裝別家防毒時看的是那一家）。
    pub antivirus: Option<bool>,
    pub firewall: Option<bool>,
    pub smartscreen: Option<bool>,
    pub driver_blocklist: Option<bool>,
    pub memory_integrity: Option<bool>,
}

/// 清單裡的一項：啟動項目、服務、排程工作。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub kind: ChangeKind,
    pub name: String,
    /// 它執行什麼（指令原文，只用來算指紋，不存）；`None`＝讀不到。
    pub content: Option<String>,
}

/// Windows 事件記錄裡的一筆。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Logged {
    pub at_ms: u64,
    pub kind: ChangeKind,
    pub name: String,
}

/// 某個東西最近一次裝好的時間。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub at_ms: u64,
    /// 本地時區的日期（`YYYY-MM-DD`）。
    pub date: String,
}

/// 更新裝到哪了。`None`＝讀不到或沒裝。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Updates {
    pub windows: Option<Installed>,
    pub webview2: Option<Installed>,
}

const WINDOWS_OLD_DAYS: u64 = 45;
const WEBVIEW2_OLD_DAYS: u64 = 60;

/// 超過 `limit` 天才回傳天數；裝好的時間在未來（時鐘不對）不算。
fn old_days(installed_ms: u64, now_ms: u64, limit: u64) -> Option<u64> {
    let days = now_ms.checked_sub(installed_ms)? / (24 * 60 * 60 * 1000);
    (days > limit).then_some(days)
}

/// 另外查回來的系統狀態。`None`／空的＝這次沒查或查不到。
#[derive(Clone, Debug, Default)]
pub struct SystemState {
    pub protection: Option<Protection>,
    pub updates: Updates,
    pub entries: Option<Vec<Entry>>,
    pub listening: Option<Listening>,
    pub run_dialog: Vec<String>,
    pub logged: Vec<Logged>,
    /// 事件記錄有一部分沒讀到。
    pub logs_failed: bool,
}

/// 同一個名稱的更新只記一次：拿掉每個使用者一份的尾碼、版本號、GUID。
pub fn steady_name(name: &str) -> String {
    let mut out = String::new();
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut String| {
        // 版本號與識別碼：有數字的長串十六進位（含點、大括號裡的）。
        let digits = run.chars().filter(char::is_ascii_digit).count();
        let like_id =
            digits > 0 && run.len() >= 4 && run.chars().all(|c| c.is_ascii_hexdigit() || c == '.');
        let like_version = digits > 0 && run.chars().all(|c| c.is_ascii_digit() || c == '.');
        if like_id || like_version {
            out.push('*');
        } else {
            out.push_str(run);
        }
        run.clear();
    };
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() || c == '.' {
            run.push(c);
        } else {
            flush(&mut run, &mut out);
            out.push(c);
        }
    }
    flush(&mut run, &mut out);
    out
}

const PROGRAM_TYPES: [&str; 13] = [
    ".exe", ".dll", ".sys", ".com", ".cmd", ".bat", ".ps1", ".vbs", ".js", ".jar", ".py", ".msc",
    ".scr",
];

/// `C:\`、`\…`、`%名稱%\`、`.\`，或帶 `\` 的相對程式路徑。`主機\執行個體` 不算。
fn starts_path(text: &str) -> bool {
    let word = text
        .split(|c: char| c.is_whitespace() || c == '"')
        .next()
        .unwrap_or_default();
    let drive = word.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && word.get(1..3) == Some(r":\");
    drive
        || word.starts_with('\\')
        || word.starts_with(r".\")
        || word.starts_with(r"..\")
        || word.starts_with('%') && word.contains(r"%\")
        || word.contains('\\') && PROGRAM_TYPES.iter().any(|t| word.ends_with(t))
}

/// 比對執行內容用：不分大小寫；檔案路徑裡的版本號與驅動資料夾的雜湊換掉，其他照原樣。
fn steady_content(content: &str) -> String {
    content
        .to_lowercase()
        .split_inclusive(['\r', '\n'])
        .map(|line| {
            let fields: Vec<&str> = line.split_inclusive('\t').collect();
            match fields[..] {
                // 排程工作：種類、程式、參數、工作資料夾。
                [kind, path, arguments, folder] => [
                    kind.to_owned(),
                    steady_whole(path),
                    steady_command(arguments, false),
                    steady_whole(folder),
                ]
                .concat(),
                _ => steady_command(line, true),
            }
        })
        .collect()
}

/// 整欄就是一個路徑。
fn steady_whole(field: &str) -> String {
    if starts_path(field.trim_start_matches('"')) {
        steady_path(field)
    } else {
        field.to_owned()
    }
}

/// 一行指令，一個一個參數看。`program_first`：開頭是程式，沒加引號也可以含空白。
fn steady_command(line: &str, program_first: bool) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    let mut first = program_first;
    while let Some(c) = rest.chars().next() {
        let used = if c.is_whitespace() {
            out.push(c);
            c.len_utf8()
        } else if c == '"' {
            let inner = &rest[1..];
            let close = inner.find('"').unwrap_or(inner.len());
            out.push('"');
            out.push_str(&steady_quoted(&inner[..close]));
            if close < inner.len() {
                out.push('"');
            }
            (close + 2).min(rest.len())
        } else if let Some(end) = first.then(|| spaced_program(rest)).flatten() {
            out.push_str(&steady_path(&rest[..end]));
            end
        } else {
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '"')
                .unwrap_or(rest.len());
            out.push_str(&steady_argument(&rest[..end], end));
            end
        };
        first &= c.is_whitespace();
        rest = &rest[used..];
    }
    out
}

/// 引號裡的：是路徑就以引號為界（後面接了參數的，到程式副檔名為止）。
fn steady_quoted(inner: &str) -> String {
    steady_argument(inner, program_end(inner).unwrap_or(inner.len()))
}

/// `路徑`、`/名稱:路徑`、`--名稱=路徑`：路徑到 `end` 為止換版號，其他照原樣。
fn steady_argument(text: &str, end: usize) -> String {
    let path = text
        .char_indices()
        .map(|(at, _)| at)
        .find(|&at| (at == 0 || text[..at].ends_with(['=', ':'])) && starts_path(&text[at..]));
    match path {
        Some(at) if at < end => [
            &text[..at],
            &steady_path(&text[at..end]),
            &steady_command(&text[end..], false),
        ]
        .concat(),
        _ if text.contains(char::is_whitespace) => steady_command(text, false),
        _ => text.to_owned(),
    }
}

/// 沒加引號、路徑含空白的程式（服務的 `ImagePath` 常這樣寫）到哪裡為止。
fn spaced_program(text: &str) -> Option<usize> {
    let end = starts_path(text).then(|| program_end(text)).flatten()?;
    let head = &text[..end];
    let another = head.get(3..).is_some_and(|tail| tail.contains(r":\"));
    (!another && !head.contains('"') && !head.contains(" -") && !head.contains(" /")).then_some(end)
}

fn program_end(text: &str) -> Option<usize> {
    PROGRAM_TYPES
        .iter()
        .flat_map(|t| text.match_indices(t).map(|(at, t)| at + t.len()))
        .filter(|&end| {
            text[end..]
                .chars()
                .next()
                .is_none_or(|c| c.is_whitespace() || c == ',' || c == '"')
        })
        .min()
}

fn steady_path(path: &str) -> String {
    // `DriverStore\FileRepository\名稱.inf_amd64_<雜湊>\`：更新驅動就換一個雜湊。
    const DRIVERS: &str = r"\driverstore\filerepository\";
    let mut path = path.to_owned();
    if let Some(at) = path.find(DRIVERS) {
        let from = at + DRIVERS.len();
        let to = path[from..].find('\\').map_or(path.len(), |i| from + i);
        if let Some(under) = path[from..to].rfind('_') {
            let hash = from + under + 1..to;
            if hash.len() >= 8 && path[hash.clone()].bytes().all(|b| b.is_ascii_hexdigit()) {
                path.replace_range(hash, "#");
            }
        }
    }
    let mut out = String::with_capacity(path.len());
    let mut rest = path.as_str();
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(rest.len());
        // 結尾的點是副檔名之類的，不算版本號的一部分。
        let number = rest[..end].trim_end_matches('.');
        // `\\` 後面那個是網路上的主機位址，不是版本號。
        if number.contains('.') && !out.ends_with(r"\\") {
            out.push('#');
        } else {
            out.push_str(number);
        }
        rest = &rest[number.len()..];
    }
    out.push_str(rest);
    out
}

const DETECTION_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ignored {
    pub key: String,
    pub kind: Kind,
    pub subject: String,
    #[serde(default)]
    pub path: String,
    /// 分辨同名的：上層程式或指令代號。
    #[serde(default)]
    pub extra: String,
}

impl Ignored {
    /// 略過清單上的一列。電腦的狀態沒有對象名稱，只寫種類（與日期）。
    pub fn line(&self) -> String {
        let title = self.kind.title();
        if !self.kind.is_state() {
            t!(security::line(title, &self.label()))
        } else if self.extra.is_empty() {
            title.into()
        } else {
            t!(security::line(title, &self.extra))
        }
    }

    pub fn label(&self) -> String {
        if self.extra.is_empty() {
            self.subject.clone()
        } else {
            format!("{} ({})", self.subject, self.extra)
        }
    }
}

/// 記住的東西。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    /// 見過的啟動項目、服務、排程（[`steady_name`]）。
    pub entries: BTreeSet<String>,
    pub entries_seeded: bool,
    /// 每個名稱上次看到的執行內容指紋（同名在好幾個位置就好幾個）。
    pub contents: BTreeMap<String, BTreeSet<String>>,
    /// 第一次開時就在接聽的程式（小寫路徑）、就在跑的遠端控制軟體。
    pub listeners: BTreeSet<String>,
    pub listeners_seeded: bool,
    pub remote: BTreeSet<String>,
    pub remote_seeded: bool,
    pub ignored: Vec<Ignored>,
    /// 每件發現第一次看到的時間。
    pub first_seen: BTreeMap<String, u64>,
    /// 通知過的。
    pub notified: BTreeSet<String>,
    pub changes: Vec<Change>,
    /// 記憶體完整性開過（從來沒開過的電腦不算「被關掉」）。
    pub memory_integrity_was_on: bool,
    /// 事件記錄讀到哪一刻。
    pub logged_until_ms: u64,
    /// 現在要看的（給 AI 查同一份）。
    pub current: Vec<Finding>,
    /// 使用者把資安提醒關掉了。
    pub off: bool,
    /// 第一次開是什麼時候：更早的 Defender 偵測只進時間軸。
    pub since_ms: u64,
    /// 最近一次有查到的類別（[`CATEGORIES`]）。
    pub answered: BTreeSet<String>,
}

/// 查系統的四類；沒查到時 AI 要知道。
pub const CATEGORIES: [&str; 4] = ["protection", "entries", "events", "listening"];

/// 把記下的變動放進時間軸。`ai_log` 是同一個設定資料夾裡的 AI 紀錄檔；沒開、讀不到就不放。
pub fn add_to(events: &mut Events, ai_log: Option<&Path>) {
    let Some(file) = ai_log.map(|log| log.with_file_name(FILE_NAME)) else {
        return;
    };
    let book = Book::load(&file);
    if book.off || book.changes.is_empty() {
        return;
    }
    events
        .events
        .extend(book.changes.into_iter().map(|change| Event {
            at_ms: change.at_ms,
            what: Happened::Security(change),
            sources: Vec::new(),
            path: None,
        }));
    events.events.sort_by_key(|e| e.at_ms);
}

impl Book {
    pub fn is_ignored(&self, key: &str) -> bool {
        self.ignored.iter().any(|i| i.key == key)
    }

    pub fn ignore(&mut self, finding: &Finding) {
        let key = finding.key();
        if !self.is_ignored(&key) {
            self.ignored.push(Ignored {
                key: key.clone(),
                kind: finding.kind,
                subject: finding.subject.clone(),
                path: finding.path.clone(),
                extra: match finding.kind {
                    Kind::WrongParent | Kind::AppShell => finding.other.clone(),
                    Kind::HiddenPowershell | Kind::RunDialog => {
                        format!("#{}", short(&finding.mark))
                    }
                    // 裝好的日期：同一種略過好幾次時才分得出來。
                    Kind::WindowsUpdateOld | Kind::Webview2Old => finding.other.clone(),
                    _ => String::new(),
                },
            });
            if self.ignored.len() > KEEP_ROWS {
                self.ignored.remove(0);
            }
        }
        self.current.retain(|f| f.key() != key);
    }

    pub fn restore(&mut self, key: &str) {
        // 遠端控制與接聽另外記在「認得的」裡，也要拿掉才會再提。
        if let Some(item) = self.ignored.iter().find(|i| i.key == key) {
            match item.kind {
                Kind::RemoteControl => {
                    self.remote.remove(&item.subject.to_ascii_lowercase());
                }
                Kind::NewListener => {
                    self.listeners.remove(&item.path.to_lowercase());
                }
                _ => {}
            }
        }
        self.ignored.retain(|i| i.key != key);
        self.notified.remove(key);
    }

    fn change(&mut self, at_ms: u64, kind: ChangeKind, name: &str) {
        self.changes.push(Change {
            at_ms,
            kind,
            name: name.to_owned(),
            replaced: false,
        });
    }

    /// 清單裡的新名稱，與名稱沒變、執行內容換了的，放進時間軸。
    fn take_entries(&mut self, entries: &[Entry], now_ms: u64) {
        // 同名的合起來看；有一處讀不到就整個名稱這次不比。
        let mut seen: BTreeMap<String, (&Entry, Option<BTreeSet<String>>)> = BTreeMap::new();
        for entry in entries {
            let key = format!("{}|{}", entry.kind.code(), steady_name(&entry.name));
            if self.entries.insert(key.clone()) && self.entries_seeded {
                self.change(now_ms, entry.kind, &entry.name);
            }
            let (_, marks) = seen
                .entry(key)
                .or_insert_with(|| (entry, Some(BTreeSet::new())));
            match (&entry.content, marks.as_mut()) {
                (Some(content), Some(marks)) => {
                    marks.insert(fingerprint(&steady_content(content)));
                }
                _ => *marks = None,
            }
        }
        for (key, (entry, marks)) in seen {
            let Some(marks) = marks else { continue };
            // 沒記過的（剛升級、剛看到）只記下來。
            let replaced = self.entries_seeded
                && self
                    .contents
                    .get(&key)
                    .is_some_and(|known| !marks.is_subset(known));
            if replaced {
                self.changes.push(Change {
                    at_ms: now_ms,
                    kind: entry.kind,
                    name: entry.name.clone(),
                    replaced: true,
                });
            }
            // 少了一處（或這次沒看到）不算，記著的不拿掉；換掉了才整組換新。
            if replaced {
                self.contents.insert(key, marks);
            } else {
                self.contents.entry(key).or_default().extend(marks);
            }
        }
        self.entries_seeded = true;
    }

    fn trim(&mut self, now_ms: u64) {
        self.changes
            .retain(|c| now_ms.saturating_sub(c.at_ms) <= KEEP_MS);
        self.changes.sort_by_key(|c| c.at_ms);
        let extra = self.changes.len().saturating_sub(KEEP_ROWS);
        self.changes.drain(..extra);
    }

    /// 第一次把本來就在接聽的記成認得的。路徑是背景慢慢讀的，還沒讀齊就等下一次。
    pub fn seed_listeners(&mut self, listening: &Listening, processes: &[Process]) {
        let mine = || processes.iter().filter(|p| listens(listening, p));
        if self.listeners_seeded
            || processes.is_empty()
            || mine().any(|p| matches!(p.info.path, Reading::Loading))
        {
            return;
        }
        self.listeners = mine()
            .filter_map(|p| p.info.path.get().map(|p| p.to_lowercase()))
            .collect();
        self.listeners_seeded = true;
    }

    /// 查回來的系統狀態記下來：清單差異、事件、第一次的接聽者。回傳要列的發現。
    pub fn take_state(
        &mut self,
        state: &SystemState,
        processes: &[Process],
        now_ms: u64,
    ) -> Vec<Finding> {
        let mut found = Vec::new();
        if self.since_ms == 0 {
            self.since_ms = now_ms;
        }
        if let Some(protection) = state.protection {
            let known = [
                protection.antivirus,
                protection.firewall,
                protection.smartscreen,
            ];
            self.answer("protection", known.iter().all(Option::is_some));
            self.answer("entries", state.entries.is_some());
        }
        self.answer("events", !state.logs_failed);
        self.answer("listening", state.listening.is_some());
        if let Some(entries) = &state.entries {
            self.take_entries(entries, now_ms);
        }
        if let Some(listening) = &state.listening {
            self.seed_listeners(listening, processes);
        }
        if !self.remote_seeded && !processes.is_empty() {
            self.remote = processes
                .iter()
                .map(|p| p.info.image.to_ascii_lowercase())
                .filter(|n| REMOTE_CONTROL.contains(&n.as_str()))
                .collect();
            self.remote_seeded = true;
        }
        // 第一次只記讀到哪裡，舊的偵測照樣進時間軸但不提。
        let first = self.logged_until_ms == 0;
        for logged in &state.logged {
            if logged.at_ms <= self.logged_until_ms {
                continue;
            }
            self.change(logged.at_ms, logged.kind, &logged.name);
        }
        let until = state.logged.iter().map(|l| l.at_ms).max().unwrap_or(0);
        self.logged_until_ms = self.logged_until_ms.max(until).max(u64::from(first));
        // 最近一天的偵測列出來。
        for logged in &state.logged {
            if logged.kind == ChangeKind::Detection
                && logged.at_ms >= self.since_ms
                && now_ms.saturating_sub(logged.at_ms) <= DETECTION_MS
            {
                found.push(Finding {
                    // 同一個名稱隔天再抓到要再提。
                    signer: (logged.at_ms / 86_400_000).to_string(),
                    first_seen_ms: logged.at_ms,
                    ..Finding::new(Kind::Detection, &logged.name)
                });
            }
        }
        if let Some(protection) = state.protection {
            self.memory_integrity_was_on |= protection.memory_integrity == Some(true);
            let off = [
                (Kind::AntivirusOff, protection.antivirus == Some(false)),
                (Kind::FirewallOff, protection.firewall == Some(false)),
                (Kind::SmartScreenOff, protection.smartscreen == Some(false)),
                (
                    Kind::BlocklistOff,
                    protection.driver_blocklist == Some(false),
                ),
                (
                    Kind::MemoryIntegrityOff,
                    self.memory_integrity_was_on && protection.memory_integrity == Some(false),
                ),
            ];
            found.extend(
                off.into_iter()
                    .filter(|(_, off)| *off)
                    .map(|(kind, _)| Finding::new(kind, kind.code())),
            );
        }
        let updates = &state.updates;
        for (kind, installed, limit) in [
            (Kind::WindowsUpdateOld, &updates.windows, WINDOWS_OLD_DAYS),
            (Kind::Webview2Old, &updates.webview2, WEBVIEW2_OLD_DAYS),
        ] {
            let Some(installed) = installed else { continue };
            if let Some(days) = old_days(installed.at_ms, now_ms, limit) {
                found.push(Finding {
                    // 「這個我知道」只認這一次裝的；天數不進代號。
                    signer: installed.at_ms.to_string(),
                    other: installed.date.clone(),
                    mark: days.to_string(),
                    ..Finding::new(kind, kind.code())
                });
            }
        }
        found.extend(state.run_dialog.iter().filter_map(|entry| {
            let program = pasted_command(entry)?;
            let mark = fingerprint(entry.strip_suffix("\\1").unwrap_or(entry));
            Some(Finding {
                // 只記指紋，不把指令內容寫進檔案。
                signer: mark.clone(),
                mark,
                ..Finding::new(Kind::RunDialog, program)
            })
        }));
        self.trim(now_ms);
        found
    }

    /// 把這次看到的併進現在的清單。回傳要發通知的。
    ///
    /// `system`＝這次查系統看到的；`protection`＝這次有查防護狀態（恢復了的會拿掉）。
    pub fn merge(
        &mut self,
        processes: Vec<Finding>,
        system: Vec<Finding>,
        protection: bool,
        now_ms: u64,
    ) -> Vec<Finding> {
        if protection {
            self.current.retain(|f| !f.kind.is_state());
        }
        // Defender 的偵測列一天。
        self.current.retain(|f| {
            f.kind != Kind::Detection || now_ms.saturating_sub(f.first_seen_ms) <= DETECTION_MS
        });
        let mut news = Vec::new();
        for mut finding in processes.into_iter().chain(system) {
            let key = finding.key();
            if self.is_ignored(&key) || self.current.iter().any(|f| f.key() == key) {
                continue;
            }
            let first = *self.first_seen.entry(key.clone()).or_insert_with(|| {
                if finding.first_seen_ms > 0 {
                    finding.first_seen_ms
                } else {
                    now_ms
                }
            });
            finding.first_seen_ms = first;
            // 「只提一次」的記起來，下次開就不提了。
            match finding.kind {
                Kind::RemoteControl => {
                    self.remote.insert(finding.subject.to_ascii_lowercase());
                }
                Kind::NewListener => {
                    self.listeners.insert(finding.path.to_lowercase());
                }
                _ => {}
            }
            if finding.kind.notifies() && self.notified.insert(key) {
                news.push(finding.clone());
            }
            self.current.push(finding);
        }
        self.first_seen
            .retain(|_, at| now_ms.saturating_sub(*at) <= KEEP_MS);
        news
    }

    /// 讀檔。沒有檔案是空的；`None`＝有檔案但讀不到或讀不懂。
    pub fn read(file: &Path) -> Option<Self> {
        match std::fs::read(file) {
            Ok(bytes) => serde_json::from_slice(&bytes).ok(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(Self::default()),
            Err(_) => None,
        }
    }

    /// 改之前拿最新的。回傳可不可以寫回去：
    /// - 讀得懂：換成檔案裡的。
    /// - 讀不懂：沿用手上的；壞檔改名留著（跟設定檔一樣）。
    /// - 讀不出來（沒權限、被別人鎖著）：沿用手上的，不寫。
    pub fn refresh(&mut self, file: &Path) -> bool {
        match std::fs::read(file) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(found) => {
                    *self = found;
                    true
                }
                Err(_) => {
                    let stamp = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| d.as_millis());
                    let kept = file.with_file_name(format!("security.broken-{stamp}.json"));
                    std::fs::rename(file, kept).is_ok()
                }
            },
            Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        }
    }

    /// 只看的人用：讀不到就當空的（不要拿這份寫回去）。
    pub fn load(file: &Path) -> Self {
        Self::read(file).unwrap_or_default()
    }

    /// 讀了改、改了寫之間鎖著，兩個視窗才不會互相蓋掉（跟設定檔一樣的做法）。
    pub fn lock(file: &Path) -> std::io::Result<std::fs::File> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(file.with_extension("lock"))?;
        lock.lock()?;
        Ok(lock)
    }

    /// 這幾類還沒查到。
    pub fn unanswered(&self) -> impl Iterator<Item = &'static str> + '_ {
        CATEGORIES
            .into_iter()
            .filter(|c| !self.answered.contains(*c))
    }

    /// 使用者關掉了：清單清掉；重開時啟動項目、服務、排程重新記一次基準，
    /// 關著的期間加的不算「新增」。
    pub fn switch_off(&mut self) {
        self.off = true;
        self.current.clear();
        self.entries_seeded = false;
    }

    /// AI 要知道的：這份清單缺什麼。空的＝四類都查到了。
    pub fn notes(&self) -> Vec<String> {
        self.notes_about(&CATEGORIES)
    }

    /// 時間軸上的安全事件只靠啟動項目等清單與事件記錄。
    pub fn timeline_notes(&self) -> Vec<String> {
        self.notes_about(&["entries", "events"])
    }

    fn notes_about(&self, categories: &[&str]) -> Vec<String> {
        if self.off {
            return vec![t!(security::switched_off).to_owned()];
        }
        self.unanswered()
            .filter(|category| categories.contains(category))
            .map(|category| t!(security::unanswered(category)).to_owned())
            .collect()
    }

    fn answer(&mut self, category: &str, answered: bool) {
        if answered {
            self.answered.insert(category.to_owned());
        } else {
            self.answered.remove(category);
        }
    }

    /// 先寫旁邊再換上去。
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let mut temporary = PathBuf::from(file);
        temporary.set_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&temporary, serde_json::to_vec(self)?)?;
        std::fs::rename(&temporary, file)
    }
}

fn fingerprint(text: &str) -> String {
    // FNV-1a：只用來認「是不是同一筆」。
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

#[cfg(test)]
#[path = "security_tests.rs"]
mod tests;

/// 系統那邊的查詢（真的在 `tm_win::security`，示範與測試用假的）。在背景叫。
pub trait Probe: Send + Sync {
    fn places(&self) -> Places;
    /// 便宜的：接聽者、「執行」紀錄、事件記錄。
    fn quick(&self) -> SystemState;
    /// 全部（加上防護狀態與清單）。
    fn slow(&self) -> SystemState;
    fn now_ms(&self) -> u64;

    /// 第一次開資安提醒時，早於這個時間的 Defender 偵測算舊的。
    fn first_run_ms(&self) -> u64 {
        self.now_ms()
    }
}
