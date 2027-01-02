//! 設定檔。只寫自己的設定資料夾；先寫暫存檔再改名。

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::alert::AlertSettings;
use crate::i18n::Language;

const FILE_NAME: &str = "settings.json";
pub const MIN_WIDTH: f32 = 48.0;
pub const MAX_WIDTH: f32 = 900.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateSpeed {
    High,
    #[default]
    Normal,
    Low,
    Paused,
}

impl UpdateSpeed {
    pub const ALL: [Self; 4] = [Self::High, Self::Normal, Self::Low, Self::Paused];

    pub fn label(self) -> &'static str {
        match self {
            Self::High => crate::t!(core::settings::speed_high),
            Self::Normal => crate::t!(core::settings::speed_normal),
            Self::Low => crate::t!(core::settings::speed_low),
            Self::Paused => crate::t!(core::settings::speed_paused),
        }
    }

    /// 兩次取資料之間的毫秒；暫停是 `None`。
    pub fn interval_ms(self) -> Option<u64> {
        match self {
            Self::High => Some(500),
            Self::Normal => Some(1000),
            Self::Low => Some(4000),
            Self::Paused => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColumnSetting {
    pub id: String,
    pub width: f32,
    pub visible: bool,
    /// 使用者手動拉過欄寬。沒有這個欄位是 1.1.2 以前存的檔。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<bool>,
}

/// 一張表的欄位順序、寬度、顯示與排序。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TableSetting {
    pub columns: Vec<ColumnSetting>,
    pub sort: Option<(String, bool)>,
}

/// 視窗上次的位置與大小（邏輯像素）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowPlace {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
}

/// CPU 圖表看什麼（三選一）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CpuGraph {
    #[default]
    Overall,
    /// 每個邏輯處理器。
    Logical,
    /// 每個 NUMA 節點。
    Numa,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub window: Option<WindowPlace>,
    /// 畫面語言；`None` 是還沒選過（照安裝時選的，或跟 Windows 一樣）。
    pub language: Option<Language>,
    /// 效能頁左側清單不畫小圖。
    pub hide_graphs: bool,
    /// 效能頁收起來的裝置（代號，例如「disk:1」「net:Wi-Fi」）。
    pub hidden_devices: Vec<String>,
    /// 裝置卡片的順序（代號）；沒列到的排在後面。
    pub device_order: Vec<String>,
    /// 上次看哪一張。
    pub last_device: Option<String>,
    pub theme: Theme,
    pub speed: UpdateSpeed,
    /// 起始頁（頁面代號）。
    pub start_page: Option<String>,
    pub tables: BTreeMap<String, TableSetting>,
    pub nav_collapsed: bool,
    pub tree_view: bool,
    pub memory_percent: bool,
    pub disk_percent: bool,
    pub network_percent: bool,
    pub gpu_single_engine: bool,
    pub npu_single_engine: bool,
    /// 單一引擎時看哪一個（引擎名稱）；沒有或找不到就看第一個。
    pub gpu_engine: Option<String>,
    pub npu_engine: Option<String>,
    pub always_on_top: bool,
    pub minimize_on_use: bool,
    pub hide_when_minimized: bool,
    pub full_account_name: bool,
    pub all_history: bool,
    pub cpu_graph: CpuGraph,
    /// 詳細資料不依檔名合併（預設是合併）。
    pub details_ungrouped: bool,
    /// 套用效率模式前不再詢問。
    pub efficiency_without_asking: bool,
    /// 結束工作前一律先問（關掉時只有危險的才問）。
    pub confirm_end: bool,
    /// 「AI 連線」：打開後 AI 工具（`tm-ai.exe`）才能用。預設關。
    pub ai_connection: bool,
    /// AI 要改東西時一律先在畫面上問。全新安裝開（[`Settings::fresh`]）；舊設定檔沒寫這項的是關。
    pub ai_ask_first: bool,
    /// 下面四個記「不開放」：沒寫的舊設定檔就是全部開放。
    /// 不讓 AI 結束程式、改優先順序。
    pub ai_block_processes: bool,
    /// 不讓 AI 啟動、停止服務。
    pub ai_block_services: bool,
    /// 不讓 AI 啟用、停用啟動項目。
    pub ai_block_startup: bool,
    /// 不給 AI 看命令列與視窗標題。
    pub ai_hide_commands: bool,
    /// 在背景時一律使用效率模式的程式（執行檔完整路徑）。
    pub background_efficiency: Vec<String>,
    /// 上面那個只在用電池時做。
    pub background_efficiency_battery_only: bool,
    /// 超過門檻提醒。預設關。
    pub alerts: AlertSettings,
    /// 關掉資安提醒（預設開著）。
    pub security_off: bool,
    /// 系統匣圖示只在視窗藏起來時顯示（預設跟內建一樣：開著就顯示）。
    pub tray_only_when_hidden: bool,
    pub tray_icon: TrayIcon,
    /// 釘住的程式（執行檔路徑，小寫）。
    pub pinned: Vec<String>,
    /// 「AI 留下的」裡按過「留著」的（PID＋建立時間）。
    pub ai_kept: Vec<crate::ProcessKey>,
    /// 叫出視窗的全域快捷鍵（「Ctrl+Alt+T」）；沒有就是沒設。
    pub hotkey: Option<String>,
    pub mini: MiniSettings,
}

/// AI 可以做哪些事。看電腦狀況隨「AI 連線」一直開著。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AiAllow {
    /// 結束程式、改優先順序。
    pub processes: bool,
    pub services: bool,
    pub startup: bool,
    /// 看命令列與視窗標題。
    pub commands: bool,
}

impl AiAllow {
    pub const ALL: Self = Self {
        processes: true,
        services: true,
        startup: true,
        commands: true,
    };

    /// 兩邊都開放才算。
    pub fn and(self, other: Self) -> Self {
        Self {
            processes: self.processes && other.processes,
            services: self.services && other.services,
            startup: self.startup && other.startup,
            commands: self.commands && other.commands,
        }
    }
}

impl Settings {
    /// 沒有舊設定可沿用時（全新安裝、重設、設定檔壞掉）用的值。
    pub fn fresh() -> Self {
        Self {
            ai_ask_first: true,
            ..Self::default()
        }
    }

    pub fn ai_allow(&self) -> AiAllow {
        AiAllow {
            processes: !self.ai_block_processes,
            services: !self.ai_block_services,
            startup: !self.ai_block_startup,
            commands: !self.ai_hide_commands,
        }
    }
}

/// 小視窗可以選看的項目：(代號, 名稱)。
pub fn mini_items() -> [(&'static str, &'static str); 5] {
    [
        ("cpu", crate::t!(core::settings::cpu)),
        ("memory", crate::t!(core::settings::memory)),
        ("disk", crate::t!(core::settings::disk)),
        ("network", crate::t!(core::settings::network)),
        ("gpu", crate::t!(core::settings::gpu)),
    ]
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MiniSettings {
    /// 小視窗的位置與大小。
    pub place: Option<WindowPlace>,
    /// 圖形摘要檢視的位置與大小。
    pub graph_place: Option<WindowPlace>,
    /// 沒有固定在最上層（預設固定）。
    pub unpinned: bool,
    /// 不顯示的項目（代號）。
    pub hidden: Vec<String>,
    /// 多顯示最忙的 3 個程式。
    pub top: bool,
    /// 多顯示釘住的程式。
    pub pinned: bool,
}

/// 系統匣圖示裡的長條畫哪一個數字。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrayIcon {
    #[default]
    Cpu,
    Memory,
    Gpu,
}

impl TrayIcon {
    pub const ALL: [Self; 3] = [Self::Cpu, Self::Memory, Self::Gpu];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Memory => crate::t!(core::settings::memory),
            Self::Gpu => "GPU",
        }
    }
}

/// 讀設定檔的內容。舊版用兩個開關記 CPU 圖（兩個都開時畫的是 NUMA 節點），換成單一欄位。
fn parse(bytes: &[u8]) -> serde_json::Result<Settings> {
    let mut value: Value = serde_json::from_slice(bytes)?;
    if let Some(map) = value.as_object_mut()
        && !map.contains_key("cpu_graph")
    {
        let on = |key: &str| map.get(key) == Some(&Value::Bool(true));
        let old = if on("numa_nodes") {
            Some("Numa")
        } else {
            on("logical_processors").then_some("Logical")
        };
        if let Some(old) = old {
            map.insert("cpu_graph".to_owned(), old.into());
        }
    }
    serde_json::from_value(value)
}

pub struct Store {
    folder: PathBuf,
}

impl Store {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: folder.into(),
        }
    }

    pub fn file(&self) -> PathBuf {
        self.folder.join(FILE_NAME)
    }

    /// 只看內容、不改任何檔案；讀不到或讀不懂是 `None`。
    pub fn peek(&self) -> Option<Settings> {
        self.parse_file(&fs::read(self.file()).ok()?).ok()
    }

    /// 別的視窗有沒有打開「AI 要改東西時先問我」。沒有設定檔就沒有；
    /// 有檔案卻讀不出來時當作有。
    pub fn asks_first(&self) -> bool {
        match self.peek() {
            Some(settings) => settings.ai_ask_first,
            None => self.file().try_exists().unwrap_or(true),
        }
    }

    /// 設定檔現在開放 AI 做哪些事。沒有檔案或讀不出來時不另外限制
    /// （各視窗自己的值照樣算，讀不出來時 [`Store::asks_first`] 會要求先問）。
    pub fn ai_allow(&self) -> AiAllow {
        self.peek().map_or(AiAllow::ALL, |s| s.ai_allow())
    }

    /// 舊版會把整份設定檔改寫成它認得的欄位，所以新欄位另外存一份在它不碰的檔案；
    /// 主檔缺的從那裡補回來。
    fn parse_file(&self, bytes: &[u8]) -> serde_json::Result<Settings> {
        let settings = parse(bytes)?;
        let Some(extra) = fs::read(self.folder.join(EXTRA_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        else {
            return Ok(settings);
        };
        let mut value = serde_json::to_value(&settings)?;
        keep_missing(&mut value, &serde_json::from_slice(bytes)?, &extra);
        // 那份檔案的內容怪怪的就當沒有。
        Ok(serde_json::from_value(value).unwrap_or(settings))
    }

    /// 只把從 `base` 到 `current` 改過的項目寫進檔案，別的視窗存的其他項目保留。
    /// 回傳值同 [`Store::load`] 的第二個值；檔案讀不出來時回錯誤、不寫。
    pub fn save_changes(&self, base: &Settings, current: &Settings) -> io::Result<Option<String>> {
        let _lock = self.lock()?;
        let (disk, warning) = self.read()?;
        let value = |s: &Settings| serde_json::to_value(s).map_err(io::Error::other);
        let raw: Value = fs::read(self.file())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(Value::Null);
        let mut merged = value(&disk)?;
        apply_changes(&mut merged, &value(base)?, &value(current)?);
        let checked: Settings = serde_json::from_value(merged).map_err(io::Error::other)?;
        let mut out = value(&checked)?;
        // 比我們新的版本寫的欄位原樣留著。
        keep_unknown(&mut out, &raw);
        self.write(&out)?;
        Ok(warning)
    }

    fn lock(&self) -> io::Result<fs::File> {
        fs::create_dir_all(&self.folder)?;
        let file = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(self.folder.join("settings.lock"))?;
        file.lock()?;
        Ok(file)
    }

    /// 沒有檔案用預設值；內容壞掉就改名保留、用預設值，第二個值是要告訴使用者的話。
    /// 讀不出來（沒權限）回錯誤，呼叫端不可以覆寫。跟寫檔用同一把鎖。
    pub fn load(&self) -> io::Result<(Settings, Option<String>)> {
        // 資料夾還沒建：一定沒有設定檔，不必為了讀去建它。
        let _lock = self.folder.is_dir().then(|| self.lock()).transpose()?;
        self.read()
    }

    fn read(&self) -> io::Result<(Settings, Option<String>)> {
        let bytes = match fs::read(self.file()) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok((Settings::fresh(), None));
            }
            Err(error) => return Err(error),
        };
        match self.parse_file(&bytes) {
            Ok(settings) => Ok((settings, None)),
            Err(_) => {
                let stamp = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis());
                let kept = self.folder.join(format!("settings.broken-{stamp}.json"));
                fs::rename(self.file(), &kept)?;
                let message = crate::t!(core::settings::broken(&kept.display().to_string()));
                Ok((Settings::fresh(), Some(message)))
            }
        }
    }

    /// 整份覆寫（重設用）。
    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        let _lock = self.lock()?;
        self.write(settings)
    }

    fn write(&self, settings: &impl Serialize) -> io::Result<()> {
        let temp = self
            .folder
            .join(format!("{FILE_NAME}.{}.tmp", std::process::id()));
        let value = serde_json::to_value(settings).map_err(io::Error::other)?;
        let json = serde_json::to_vec_pretty(settings).map_err(io::Error::other)?;
        fs::write(&temp, json)?;
        fs::rename(&temp, self.file())?;
        let mut extra = serde_json::json!({ "alerts": {}, "mini": {} });
        for (parent, key) in ADDED {
            let from = if parent.is_empty() {
                Some(&value)
            } else {
                value.get(parent)
            };
            let Some(found) = from.and_then(|v| v.get(key)) else {
                continue;
            };
            if parent.is_empty() {
                extra[key] = found.clone();
            } else {
                extra[parent][key] = found.clone();
            }
        }
        fs::write(&temp, extra.to_string())?;
        fs::rename(&temp, self.folder.join(EXTRA_FILE))
    }
}

/// 新欄位的另一份（見 [`Store::parse_file`]）。
const EXTRA_FILE: &str = "settings-new.json";

/// 1.1 之後加的欄位：(上一層, 欄位)。
const ADDED: [(&str, &str); 17] = [
    ("", "language"),
    ("", "ai_ask_first"),
    ("", "ai_block_processes"),
    ("", "ai_block_services"),
    ("", "ai_block_startup"),
    ("", "ai_hide_commands"),
    ("", "background_efficiency"),
    ("", "background_efficiency_battery_only"),
    ("", "tray_icon"),
    ("", "pinned"),
    ("", "ai_kept"),
    ("", "security_off"),
    ("alerts", "ignored"),
    ("alerts", "serious_events"),
    ("alerts", "serious_ignored"),
    ("mini", "top"),
    ("mini", "pinned"),
];

/// 主檔原文（`raw`）沒有的新欄位，用 `known` 的值。
fn keep_missing(value: &mut Value, raw: &Value, known: &Value) {
    if !raw.is_object() {
        return;
    }
    for (parent, key) in ADDED {
        let path = if parent.is_empty() {
            format!("/{key}")
        } else {
            format!("/{parent}/{key}")
        };
        if raw.pointer(&path).is_none()
            && let (Some(slot), Some(kept)) = (value.pointer_mut(&path), known.pointer(&path))
        {
            *slot = kept.clone();
        }
    }
}

/// 把 `raw` 有、`out` 沒有的欄位（這個版本不認得的）補進 `out`。
/// `tables` 只補還在的那幾頁，拿掉的頁面不能又冒出來。
fn keep_unknown(out: &mut Value, raw: &Value) {
    let (Value::Object(out), Value::Object(raw)) = (out, raw) else {
        return;
    };
    for (key, old) in raw {
        match out.get_mut(key) {
            None => {
                out.insert(key.clone(), old.clone());
            }
            Some(found) if key == "alerts" || key == "mini" => keep_unknown(found, old),
            Some(Value::Object(tables)) if key == "tables" => {
                for (page, table) in tables {
                    if let Some(before) = old.get(page) {
                        keep_unknown(table, before);
                    }
                }
            }
            Some(_) => {}
        }
    }
}

/// 三方合併：改過的套到 `disk` 上；`tables` 再分頁面、`alerts`、`mini` 再分項目逐一比。
/// 釘住與忽略清單照「加了哪些、拿掉哪些」套，兩個視窗各加各的都留著。
fn apply_changes(disk: &mut Value, base: &Value, current: &Value) {
    let (Value::Object(disk), Some(base), Some(current)) =
        (disk, base.as_object(), current.as_object())
    else {
        return;
    };
    for (key, new) in current {
        let old = base.get(key);
        if old == Some(new) {
            continue;
        }
        match disk.get_mut(key) {
            Some(found) if ["tables", "alerts", "mini"].contains(&key.as_str()) => {
                apply_changes(found, old.unwrap_or(&Value::Null), new);
            }
            // `mini.pinned` 是開關（不是清單），走下面整個換掉。
            Some(Value::Array(found))
                if ["pinned", "ai_kept", "ignored", "serious_ignored"].contains(&key.as_str())
                    && new.is_array() =>
            {
                let old = old.and_then(Value::as_array).cloned().unwrap_or_default();
                let new = new.as_array().cloned().unwrap_or_default();
                found.retain(|v| !old.contains(v) || new.contains(v));
                for added in new {
                    if !old.contains(&added) && !found.contains(&added) {
                        found.push(added);
                    }
                }
            }
            _ => {
                disk.insert(key.clone(), new.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/testdata")
            .join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    /// 1.1.0 寫出來的檔案：沒有 1.1.1 加的任何欄位。
    fn written_by_1_1_0(store: &Store) {
        let old = br#"{"theme":"Dark","alerts":{"enabled":true,"cpu_percent":90.0,
            "memory_percent":90.0,"process_cpu_percent":80.0,"process_memory_bytes":null,
            "disk_free_bytes":null,"for_seconds":60},"tray_only_when_hidden":false,
            "hotkey":null,"mini":{"place":null,"graph_place":null,"unpinned":true,"hidden":[]}}"#;
        fs::write(store.file(), old).unwrap();
    }

    #[test]
    fn an_unreadable_settings_file_counts_as_ask_first() {
        let folder = folder("settings-ask-first");
        let store = Store::new(&folder);
        // 沒有檔案：照視窗自己的設定。
        assert!(!store.asks_first());
        // 有東西在那裡但讀不出來（這裡用同名資料夾代替）。
        fs::create_dir_all(store.file()).unwrap();
        assert!(store.asks_first());
        fs::remove_dir(store.file()).unwrap();
        fs::write(store.file(), b"{").unwrap();
        assert!(store.asks_first());
        fs::write(store.file(), br#"{"ai_ask_first":false}"#).unwrap();
        assert!(!store.asks_first());
        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn a_file_rewritten_by_the_previous_version_does_not_reset_the_new_settings() {
        let folder = folder("settings-old-writer");
        let store = Store::new(&folder);
        let mut ours = Settings {
            tray_icon: TrayIcon::Gpu,
            pinned: vec![r"c:\apps\a.exe".into()],
            ..Settings::default()
        };
        ours.alerts.ignored = vec![r"C:\Apps\b.exe".into()];
        (ours.mini.top, ours.mini.pinned) = (true, true);
        store.save_changes(&Settings::default(), &ours).unwrap();
        written_by_1_1_0(&store);
        // 我們的視窗關掉了才重開也一樣：舊版改的照它的，它不認得的還在。
        let store = Store::new(&folder);
        let found = store.peek().unwrap();
        assert_eq!(found.theme, Theme::Dark);
        assert!(found.alerts.enabled && found.mini.unpinned);
        assert_eq!(found.tray_icon, TrayIcon::Gpu);
        assert_eq!(found.pinned, ours.pinned);
        assert_eq!(found.alerts.ignored, ours.alerts.ignored);
        assert!(found.mini.top && found.mini.pinned);
        // 下次存檔補回檔案。
        let mut next = ours.clone();
        next.tree_view = true;
        store.save_changes(&ours, &next).unwrap();
        let saved = store.load().unwrap().0;
        assert_eq!(saved.theme, Theme::Dark);
        assert!(saved.tree_view && saved.mini.top && saved.mini.pinned);
        assert_eq!(saved.tray_icon, TrayIcon::Gpu);
        assert_eq!(saved.pinned, ours.pinned);
        assert_eq!(saved.alerts.ignored, ours.alerts.ignored);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn saving_keeps_fields_this_version_does_not_know() {
        let folder = folder("settings-newer");
        let store = Store::new(&folder);
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            store.file(),
            br#"{"later":{"a":1},"mini":{"later":2},"alerts":{"later":3},"pinned":[]}"#,
        )
        .unwrap();
        let next = Settings {
            tree_view: true,
            ..Default::default()
        };
        store.save_changes(&Settings::default(), &next).unwrap();
        let raw: Value = serde_json::from_slice(&fs::read(store.file()).unwrap()).unwrap();
        assert_eq!(raw["later"]["a"], 1);
        assert_eq!(raw["mini"]["later"], 2);
        assert_eq!(raw["alerts"]["later"], 3);
        assert_eq!(raw["tree_view"], true);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn pins_from_two_windows_are_both_kept() {
        let folder = folder("settings-pins");
        let store = Store::new(&folder);
        let base = Settings::default();
        let pins = |list: &[&str]| Settings {
            pinned: list.iter().map(|p| (*p).to_owned()).collect(),
            ..Settings::default()
        };
        store.save_changes(&base, &pins(&["a"])).unwrap();
        store.save_changes(&base, &pins(&["b"])).unwrap();
        assert_eq!(store.load().unwrap().0.pinned, ["a", "b"]);
        // 第一個視窗取消自己的：另一個的留著。
        store.save_changes(&pins(&["a"]), &base).unwrap();
        assert_eq!(store.load().unwrap().0.pinned, ["b"]);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn saving_changes_keeps_what_another_window_saved() {
        let folder = folder("settings-merge");
        let store = Store::new(&folder);
        let base = Settings::default();
        let table = |id: &str| (id.to_owned(), TableSetting::default());
        let mut first = base.clone();
        first.theme = Theme::Dark;
        first.tables.extend([table("processes")]);
        store.save_changes(&base, &first).unwrap();
        let mut second = base.clone();
        second.tree_view = true;
        second.tables.extend([table("details")]);
        store.save_changes(&base, &second).unwrap();
        let saved = store.load().unwrap().0;
        assert_eq!(saved.theme, Theme::Dark);
        assert!(saved.tree_view);
        assert_eq!(saved.tables.len(), 2);
        // 只看不改：壞檔不會被改名。
        fs::write(store.file(), "{壞").unwrap();
        assert_eq!(store.peek(), None);
        assert!(store.file().exists());
        // 存檔時才發現壞了：保留原檔並回報。
        assert!(store.save_changes(&base, &second).unwrap().is_some());
        assert!(store.load().unwrap().0.tree_view);
        fs::remove_dir_all(&folder).unwrap();
    }

    /// 讀檔跟寫檔用同一把鎖。
    #[test]
    fn loading_waits_for_the_writer() {
        let folder = folder("settings-lock");
        fs::create_dir_all(&folder).unwrap();
        let lock = fs::File::create(folder.join("settings.lock")).unwrap();
        lock.lock().unwrap();
        let store = Store::new(&folder);
        let reading = std::thread::spawn(move || store.load().map(|_| ()));
        std::thread::sleep(std::time::Duration::from_millis(200));
        let waited = !reading.is_finished();
        drop(lock);
        reading.join().unwrap().unwrap();
        fs::remove_dir_all(&folder).unwrap();
        assert!(waited);
    }

    #[test]
    fn settings_from_before_the_tray_still_load() {
        let old = br#"{"theme":"Dark","hide_when_minimized":true,"ai_connection":false}"#;
        let loaded = parse(old).unwrap();
        assert!(loaded.hide_when_minimized);
        assert!(!loaded.tray_only_when_hidden);
        assert_eq!(loaded.hotkey, None);
        assert_eq!(loaded.mini, MiniSettings::default());
        let new = br#"{"hotkey":"Ctrl+Alt+T","mini":{"unpinned":true,"hidden":["gpu"],
            "place":{"x":1,"y":2,"width":260,"height":200}}}"#;
        let loaded = parse(new).unwrap();
        assert_eq!(loaded.hotkey.as_deref(), Some("Ctrl+Alt+T"));
        assert_eq!(loaded.mini.hidden, ["gpu"]);
        assert_eq!(loaded.mini.place.unwrap().width, 260);
    }

    /// 一個視窗改小視窗看哪些項目、另一個拖了小視窗：兩樣都要留。
    #[test]
    fn small_window_settings_from_two_windows_are_merged_item_by_item() {
        let folder = folder("settings-mini");
        let store = Store::new(&folder);
        let base = Settings::default();
        let mut first = base.clone();
        first.mini.hidden = vec!["gpu".into()];
        store.save_changes(&base, &first).unwrap();
        let mut second = base.clone();
        second.mini.unpinned = true;
        store.save_changes(&base, &second).unwrap();
        let saved = store.load().unwrap().0.mini;
        assert_eq!(saved.hidden, ["gpu"]);
        assert!(saved.unpinned);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn alerts_are_off_by_default_remembered_and_merged_item_by_item() {
        let folder = folder("settings-alerts");
        let store = Store::new(&folder);
        fs::create_dir_all(&folder).unwrap();
        // 舊版的設定檔沒有提醒與 AI 這兩項。
        fs::write(store.file(), r#"{"theme":"Dark"}"#).unwrap();
        let (old, warning) = store.load().unwrap();
        assert_eq!((old.theme, warning), (Theme::Dark, None));
        assert!(!old.alerts.enabled && !old.ai_connection);
        // 兩個視窗各改一項提醒，都要留著。
        let mut first = old.clone();
        first.alerts.enabled = true;
        store.save_changes(&old, &first).unwrap();
        let mut second = old.clone();
        second.alerts.cpu_percent = None;
        second.alerts.process_memory_bytes = Some(2 << 30);
        store.save_changes(&old, &second).unwrap();
        let saved = store.load().unwrap().0.alerts;
        assert!(saved.enabled);
        assert_eq!(saved.cpu_percent, None);
        assert_eq!(saved.process_memory_bytes, Some(2 << 30));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn round_trip_and_broken_file() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/testdata")
            .join(format!("settings-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let store = Store::new(&folder);
        assert_eq!(store.load().unwrap(), (Settings::fresh(), None));
        let settings = Settings {
            theme: Theme::Dark,
            tree_view: true,
            ..Settings::default()
        };
        store.save(&settings).unwrap();
        assert_eq!(store.load().unwrap().0, settings);
        fs::write(store.file(), "{壞").unwrap();
        let (loaded, warning) = store.load().unwrap();
        assert_eq!(loaded, Settings::fresh());
        assert!(warning.is_some());
        fs::remove_dir_all(&folder).unwrap();
    }

    /// 1.0.3、1.1.0、1.1.2 寫出來的設定檔：升級後 AI 能做的事、要不要先問都跟原本一樣。
    #[test]
    fn upgrading_keeps_what_ai_could_do_and_whether_it_asks() {
        let old = [
            (
                "1.0.3",
                include_str!("../tests/fixtures/settings-1.0.3.json"),
            ),
            (
                "1.1.0",
                include_str!("../tests/fixtures/settings-1.1.0.json"),
            ),
            (
                "1.1.2",
                include_str!("../tests/fixtures/settings-1.1.2.json"),
            ),
        ];
        for (version, text) in old {
            let asked: &[bool] = if version == "1.1.2" {
                &[false, true]
            } else {
                &[false]
            };
            for &ask in asked {
                for connected in [false, true] {
                    let mut value: Value = serde_json::from_str(text).unwrap();
                    value["ai_connection"] = connected.into();
                    if version == "1.1.2" {
                        value["ai_ask_first"] = ask.into();
                    }
                    let folder = folder(&format!("upgrade-{version}-{ask}-{connected}"));
                    let _ = fs::remove_dir_all(&folder);
                    fs::create_dir_all(&folder).unwrap();
                    let store = Store::new(&folder);
                    fs::write(store.file(), value.to_string()).unwrap();
                    let check = |when: &str| {
                        let (loaded, warning) = store.load().unwrap();
                        assert_eq!(warning, None);
                        let got = (loaded.ai_connection, loaded.ai_ask_first, loaded.ai_allow());
                        assert_eq!(got, (connected, ask, AiAllow::ALL), "{version} {when}");
                        assert_eq!(store.asks_first(), ask, "{version} {when}");
                        assert_eq!(store.ai_allow(), AiAllow::ALL, "{version} {when}");
                        loaded
                    };
                    let loaded = check("第一次開");
                    let mut changed = loaded.clone();
                    changed.tree_view = true;
                    store.save_changes(&loaded, &changed).unwrap();
                    check("存過之後");
                    fs::remove_dir_all(&folder).unwrap();
                }
            }
        }
    }

    #[test]
    fn only_settings_with_nothing_to_carry_over_start_asking_first() {
        let folder = folder("fresh");
        let _ = fs::remove_dir_all(&folder);
        let store = Store::new(&folder);
        // 沒有設定檔。
        assert!(store.load().unwrap().0.ai_ask_first);
        assert_eq!(store.load().unwrap().0.ai_allow(), AiAllow::ALL);
        // 壞掉的設定檔。
        fs::create_dir_all(&folder).unwrap();
        fs::write(store.file(), "{壞").unwrap();
        assert!(store.asks_first());
        assert!(store.load().unwrap().0.ai_ask_first);
        fs::remove_dir_all(&folder).unwrap();
    }

    /// 關掉的開關不能被舊版改寫設定檔弄回全開。
    #[test]
    fn an_older_version_rewriting_the_file_keeps_what_was_switched_off() {
        let folder = folder("blocked");
        let _ = fs::remove_dir_all(&folder);
        let store = Store::new(&folder);
        let off = Settings {
            ai_block_processes: true,
            ai_block_services: true,
            ai_block_startup: true,
            ai_hide_commands: true,
            ..Settings::fresh()
        };
        store.save(&off).unwrap();
        fs::write(store.file(), br#"{"tree_view":true}"#).unwrap();
        let loaded = store.load().unwrap().0;
        assert_eq!(loaded.ai_allow(), off.ai_allow());
        assert!(loaded.ai_ask_first);
        fs::remove_dir_all(&folder).unwrap();
    }
}
