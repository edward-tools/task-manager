//! 設定檔。只寫自己的設定資料夾；先寫暫存檔再改名。

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::alert::AlertSettings;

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
            Self::High => "高",
            Self::Normal => "標準",
            Self::Low => "低",
            Self::Paused => "暫停中",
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
    /// 超過門檻提醒。預設關。
    pub alerts: AlertSettings,
    /// 系統匣圖示只在視窗藏起來時顯示（預設跟內建一樣：開著就顯示）。
    pub tray_only_when_hidden: bool,
    /// 叫出視窗的全域快捷鍵（「Ctrl+Alt+T」）；沒有就是沒設。
    pub hotkey: Option<String>,
    pub mini: MiniSettings,
}

/// 小視窗可以選看的項目：(代號, 名稱)。
pub const MINI_ITEMS: [(&str, &str); 5] = [
    ("cpu", "CPU"),
    ("memory", "記憶體"),
    ("disk", "磁碟"),
    ("network", "網路"),
    ("gpu", "GPU"),
];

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
        parse(&fs::read(self.file()).ok()?).ok()
    }

    /// 只把從 `base` 到 `current` 改過的項目寫進檔案，別的視窗存的其他項目保留。
    /// 回傳值同 [`Store::load`] 的第二個值；檔案讀不出來時回錯誤、不寫。
    pub fn save_changes(&self, base: &Settings, current: &Settings) -> io::Result<Option<String>> {
        let _lock = self.lock()?;
        let (disk, warning) = self.read()?;
        let value = |s: &Settings| serde_json::to_value(s).map_err(io::Error::other);
        let mut merged = value(&disk)?;
        apply_changes(&mut merged, &value(base)?, &value(current)?);
        let merged: Settings = serde_json::from_value(merged).map_err(io::Error::other)?;
        self.write(&merged)?;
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
                return Ok((Settings::default(), None));
            }
            Err(error) => return Err(error),
        };
        match parse(&bytes) {
            Ok(settings) => Ok((settings, None)),
            Err(_) => {
                let stamp = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis());
                let kept = self.folder.join(format!("settings.broken-{stamp}.json"));
                fs::rename(self.file(), &kept)?;
                let message = format!("設定檔讀不懂，已改用預設值；原檔保留在 {}", kept.display());
                Ok((Settings::default(), Some(message)))
            }
        }
    }

    /// 整份覆寫（重設用）。
    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        let _lock = self.lock()?;
        self.write(settings)
    }

    fn write(&self, settings: &Settings) -> io::Result<()> {
        let temp = self
            .folder
            .join(format!("{FILE_NAME}.{}.tmp", std::process::id()));
        let json = serde_json::to_vec_pretty(settings).map_err(io::Error::other)?;
        fs::write(&temp, json)?;
        fs::rename(&temp, self.file())
    }
}

/// 三方合併：改過的套到 `disk` 上；`tables` 再分頁面、`alerts`、`mini` 再分項目逐一比。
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
        assert_eq!(store.load().unwrap(), (Settings::default(), None));
        let settings = Settings {
            theme: Theme::Dark,
            tree_view: true,
            ..Settings::default()
        };
        store.save(&settings).unwrap();
        assert_eq!(store.load().unwrap().0, settings);
        fs::write(store.file(), "{壞").unwrap();
        let (loaded, warning) = store.load().unwrap();
        assert_eq!(loaded, Settings::default());
        assert!(warning.is_some());
        fs::remove_dir_all(&folder).unwrap();
    }
}
