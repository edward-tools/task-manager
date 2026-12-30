//! 畫面文字。一個語言一個資料夾（`zh/`、`en/`），檔名與函式名稱兩邊一一對應；
//! 用 `t!(區::名稱(參數…))` 取字，少寫任何一邊就編譯不過。
//! 加語言：多一個資料夾、[`Lang`] 多一項、`t!` 多一行。
//!
//! 預設是繁體中文：沒呼叫過 [`set`] 的行程照中文。

use std::borrow::Cow;
use std::cell::Cell;
use std::fmt;
use std::sync::atomic::{AtomicU8, Ordering};

use serde::{Deserialize, Serialize};

pub mod en;
pub mod zh;

/// 實際顯示的語言。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    Zh,
    En,
}

/// 設定裡選的語言。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    /// 跟 Windows 一樣。
    #[default]
    System,
    Zh,
    En,
}

impl Language {
    pub const ALL: [Self; 3] = [Self::System, Self::Zh, Self::En];

    pub fn resolve(self, windows: Lang) -> Lang {
        match self {
            Self::System => windows,
            Self::Zh => Lang::Zh,
            Self::En => Lang::En,
        }
    }
}

/// 自己選過的優先，再來是安裝時選的，都沒有就跟 Windows。
pub fn resolve(chosen: Option<Language>, installer: Option<Lang>, windows: Lang) -> Lang {
    match chosen {
        Some(choice) => choice.resolve(windows),
        None => installer.unwrap_or(windows),
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

thread_local! {
    static PINNED: Cell<Option<Lang>> = const { Cell::new(None) };
}

/// 整個行程改用這個語言。
pub fn set(lang: Lang) {
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    PINNED.get().unwrap_or_else(screen)
}

/// 畫面用的語言：不受 [`pin`] 影響。在固定中文的執行緒裡組要給使用者看的字時用。
pub fn screen() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::En,
        _ => Lang::Zh,
    }
}

/// 目前執行緒固定的語言；開背景執行緒時帶過去（見 [`pin_opt`]）。
pub fn pinned() -> Option<Lang> {
    PINNED.get()
}

/// 照 [`pinned`] 拿到的值固定語言；`None` 是不固定。
#[must_use]
pub fn pin_opt(lang: Option<Lang>) -> Pin {
    Pin(PINNED.replace(lang))
}

/// 只讓目前這個執行緒用某個語言，放掉就還原。回某一個 AI 要求、測試用。
#[must_use]
pub fn pin(lang: Lang) -> Pin {
    Pin(PINNED.replace(Some(lang)))
}

pub struct Pin(Option<Lang>);

impl Drop for Pin {
    fn drop(&mut self) {
        PINNED.set(self.0);
    }
}

/// 兩種語言各一份的句子：在背景組好、之後照看的人的語言顯示，也能跨程序傳。
/// 由 `String` 轉來的兩邊一樣（Windows 給的字、不用翻的字）。
///
/// 序列化預設只寫中文字串（1.1.2 認得的格式）；對方明講要兩種時用 [`wire_both`]。
/// 讀的時候兩種格式都認。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Localized {
    pub zh: String,
    pub en: String,
}

impl Localized {
    pub fn new(text: impl Fn() -> String) -> Self {
        let zh = {
            let _zh = pin(Lang::Zh);
            text()
        };
        let _en = pin(Lang::En);
        Self { zh, en: text() }
    }

    pub fn pick(&self, lang: Lang) -> &str {
        match lang {
            Lang::Zh => &self.zh,
            Lang::En => &self.en,
        }
    }
}

thread_local! {
    static WIRE_BOTH: Cell<bool> = const { Cell::new(false) };
}

/// [`wire_both`] 的守衛；放掉就還原。
pub struct Wire(bool);

impl Drop for Wire {
    fn drop(&mut self) {
        WIRE_BOTH.set(self.0);
    }
}

/// 在守衛活著的期間，這條執行緒寫出去的 [`Localized`] 帶不帶兩種語言。
#[must_use]
pub fn wire_both(both: bool) -> Wire {
    Wire(WIRE_BOTH.replace(both))
}

impl Serialize for Localized {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if !WIRE_BOTH.get() {
            return to.serialize_str(&self.zh);
        }
        use serde::ser::SerializeStruct;
        let mut both = to.serialize_struct("Localized", 2)?;
        both.serialize_field("zh", &self.zh)?;
        both.serialize_field("en", &self.en)?;
        both.end()
    }
}

impl<'de> Deserialize<'de> for Localized {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wired {
            One(String),
            Both { zh: String, en: String },
        }
        Ok(match Wired::deserialize(from)? {
            Wired::One(text) => text.into(),
            Wired::Both { zh, en } => Self { zh, en },
        })
    }
}

impl From<String> for Localized {
    fn from(text: String) -> Self {
        Self {
            zh: text.clone(),
            en: text,
        }
    }
}

impl From<&str> for Localized {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

/// 照目前語言。
impl fmt::Display for Localized {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.pick(lang()))
    }
}

impl std::ops::Deref for Localized {
    type Target = str;

    fn deref(&self) -> &str {
        self.pick(lang())
    }
}

// 以下：TM 自己產生、存在資料裡的固定字換成目前語言。一類一個函式（程式名稱裡的
// 「Registry」不能當成啟動項目的類型翻掉）。認不得的（Windows 給的）原樣回傳。

macro_rules! both {
    ($($path:ident)::+) => {
        [zh::$($path)::+(), en::$($path)::+()]
    };
}

fn swap<'a>(text: &'a str, table: &[[&'static str; 2]]) -> Cow<'a, str> {
    let here = lang() as usize;
    match table.iter().find(|pair| pair.contains(&text)) {
        Some(pair) => pair[here].into(),
        None => text.into(),
    }
}

/// 程式名稱：服務主機與系統那幾列。
pub fn relabel_program(name: &str) -> Cow<'_, str> {
    let host = both!(win::names::service_host);
    let here = lang() as usize;
    for from in host {
        if let Some(rest) = name.strip_prefix(from)
            && rest.starts_with(": ")
        {
            return format!("{}{rest}", host[here]).into();
        }
    }
    swap(
        name,
        &[
            host,
            both!(win::names::idle),
            both!(win::names::interrupts),
            both!(win::names::short_lived),
        ],
    )
}

/// 寫進檔案與拿來彙總的程式名稱：固定用 1.1.2 本來就寫的那一份（繁中），顯示時再換。
/// 這樣兩種語言記的是同一筆，舊紀錄不用改就併得起來。
pub fn canonical_program(name: &str) -> Cow<'_, str> {
    let _zh = pin(Lang::Zh);
    relabel_program(name)
}

/// 快照裡存的代號。一律 `@` 開頭；顯示時用 [`code_text`] 取字。
pub mod code {
    pub const ENABLED: &str = "@enabled";
    pub const DISABLED: &str = "@disabled";
    pub const NOT_ALLOWED: &str = "@not-allowed";
    pub const BITS64: &str = "@64";
    pub const BITS32: &str = "@32";
    pub const PER_MONITOR_V2: &str = "@per-monitor-v2";
    pub const PER_MONITOR: &str = "@per-monitor";
    pub const DPI_SYSTEM: &str = "@dpi-system";
    pub const UNAWARE_SCALED: &str = "@unaware-scaled";
    pub const UNAWARE: &str = "@unaware";
    pub const ALL_MODULES: &str = "@all-modules";
    pub const COMPATIBLE_MODULES: &str = "@compatible-modules";
    pub const AUDIT: &str = "@audit";
    pub const EXTENSION: &str = "@extension";
    pub const RENDERER: &str = "@renderer";
    pub const GPU_PROCESS: &str = "@gpu-process";
    pub const CRASHPAD: &str = "@crashpad";
    pub const PLUGIN: &str = "@plugin";
    pub const NETWORK_SERVICE: &str = "@network-service";
    pub const STORAGE_SERVICE: &str = "@storage-service";
    pub const AUDIO_SERVICE: &str = "@audio-service";
    pub const VIDEO_CAPTURE: &str = "@video-capture";
    pub const UTILITY: &str = "@utility";
    pub const SERVICE_WORKER: &str = "@service-worker";
    pub const CHILD: &str = "@child";
    pub const CHIP: &str = "@chip";
    pub const PROPRIETARY: &str = "@proprietary";
    pub const ROW_OF_CHIPS: &str = "@row-of-chips";
    pub const CELLULAR: &str = "@cellular";
    pub const BLUETOOTH: &str = "@bluetooth";
    pub const ETHERNET: &str = "@ethernet";
}

/// 代號換成目前語言的字；不是代號的（Windows 給的字）原樣回傳。
/// 畫面、排序、匯出 CSV、AI 回覆都走這一個。
pub fn code_text(value: &str) -> &str {
    match value {
        code::ENABLED => crate::t!(win::query::enabled),
        code::DISABLED => crate::t!(win::query::disabled),
        code::NOT_ALLOWED => crate::t!(win::query::not_allowed),
        code::BITS64 => crate::t!(win::query::bits64),
        code::BITS32 => crate::t!(win::query::bits32),
        code::PER_MONITOR_V2 => crate::t!(win::query::per_monitor_v2),
        code::PER_MONITOR => crate::t!(win::query::per_monitor),
        code::DPI_SYSTEM => crate::t!(win::query::system),
        code::UNAWARE_SCALED => crate::t!(win::query::unaware_scaled),
        code::UNAWARE => crate::t!(win::query::unaware),
        code::ALL_MODULES => crate::t!(win::query::all_modules),
        code::COMPATIBLE_MODULES => crate::t!(win::query::compatible_modules),
        code::AUDIT => crate::t!(win::query::audit),
        code::EXTENSION => crate::t!(win::roles::extension),
        code::RENDERER => crate::t!(win::roles::renderer),
        code::GPU_PROCESS => crate::t!(win::roles::gpu),
        code::CRASHPAD => "Crashpad",
        code::PLUGIN => crate::t!(win::roles::plugin),
        code::NETWORK_SERVICE => crate::t!(win::roles::network),
        code::STORAGE_SERVICE => crate::t!(win::roles::storage),
        code::AUDIO_SERVICE => crate::t!(win::roles::audio),
        code::VIDEO_CAPTURE => crate::t!(win::roles::video),
        code::UTILITY => crate::t!(win::roles::utility),
        code::SERVICE_WORKER => crate::t!(win::roles::service_worker),
        code::CHILD => crate::t!(win::roles::child),
        code::CHIP => crate::t!(win::form::chip),
        code::PROPRIETARY => crate::t!(win::form::proprietary),
        code::ROW_OF_CHIPS => crate::t!(win::form::row_of_chips),
        code::CELLULAR => crate::t!(win::net::cellular),
        code::BLUETOOTH => crate::t!(win::net::bluetooth),
        code::ETHERNET => crate::t!(win::net::ethernet),
        other => other,
    }
}

/// 同一個 svchost 裡好幾個服務名稱之間的分隔；顯示時換成目前語言的頓號或逗號。
pub const SERVICE_SEPARATOR: char = '\u{1f}';

pub fn service_list(joined: &str) -> Cow<'_, str> {
    if joined.contains(SERVICE_SEPARATOR) {
        joined
            .replace(SERVICE_SEPARATOR, crate::t!(win::names::list_join))
            .into()
    } else {
        joined.into()
    }
}

/// 把一句話接在前一句後面：中文直接接，英文中間要一個空格。
pub fn append(text: &mut String, more: &str) {
    if lang() == Lang::En
        && !text.is_empty()
        && !more.is_empty()
        && !text.ends_with(char::is_whitespace)
    {
        text.push(' ');
    }
    text.push_str(more);
}

/// 連接埠的狀態。
pub fn relabel_port_state(state: &str) -> Cow<'_, str> {
    swap(
        state,
        &[
            both!(win::ports::closed),
            both!(win::ports::listen),
            both!(win::ports::syn_sent),
            both!(win::ports::syn_received),
            both!(win::ports::established),
            both!(win::ports::fin_wait_1),
            both!(win::ports::fin_wait_2),
            both!(win::ports::close_wait),
            both!(win::ports::closing),
            both!(win::ports::last_ack),
            both!(win::ports::time_wait),
            both!(win::ports::delete),
        ],
    )
}

/// 啟動項目的類型。
pub fn relabel_startup_kind(kind: &str) -> Cow<'_, str> {
    swap(
        kind,
        &[
            both!(win::startup::registry),
            both!(win::startup::folder),
            both!(win::startup::packaged),
        ],
    )
}

/// 磁碟名稱（「磁碟 0 (C:)」）與磁碟、網路的類型。
pub fn relabel_hardware(text: &str) -> Cow<'_, str> {
    let prefix = both!(win::disk::prefix);
    let here = lang() as usize;
    for from in prefix {
        if let Some(rest) = text.strip_prefix(from)
            && rest.starts_with(|c: char| c.is_ascii_digit())
        {
            return format!("{}{rest}", prefix[here]).into();
        }
    }
    // 「卸除式 (USB)」這種：只換括號前面那一段。
    if let Some((head, tail)) = text.split_once(" (") {
        return format!("{} ({tail}", relabel_hardware(head)).into();
    }
    swap(
        text,
        &[
            both!(win::disk::virtual_disk),
            both!(win::disk::file_backed_virtual),
            both!(win::disk::storage_spaces),
            both!(win::disk::removable),
        ],
    )
}

/// 等候鏈結的類型與狀態：提權小程式組的字不知道畫面語言，收到後換。
pub fn relabel_wait(text: &str) -> Cow<'_, str> {
    swap(
        text,
        &[
            both!(win::chain::critical_section),
            both!(win::chain::send_message),
            both!(win::chain::thread_wait),
            both!(win::chain::process_wait),
            both!(win::chain::thread),
            both!(win::chain::com),
            both!(win::chain::network_io),
            both!(win::chain::unknown),
            both!(win::chain::no_access),
            both!(win::chain::running),
            both!(win::chain::blocked),
            both!(win::chain::pid_only),
            both!(win::chain::pid_only_rpc),
            both!(win::chain::owned),
            both!(win::chain::not_owned),
            both!(win::chain::abandoned),
            both!(win::chain::error),
            both!(win::chain::deadlock),
        ],
    )
}

/// 使用者工作階段的名稱（只有「主控台」是 TM 取的）。
pub fn relabel_station(station: &str) -> Cow<'_, str> {
    swap(station, &[both!(win::users::console)])
}

#[macro_export]
macro_rules! t {
    ($($path:ident)::+ $(($($arg:expr),* $(,)?))?) => {
        match $crate::i18n::lang() {
            $crate::i18n::Lang::Zh => $crate::i18n::zh::$($path)::+($($($arg),*)?),
            $crate::i18n::Lang::En => $crate::i18n::en::$($path)::+($($($arg),*)?),
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choice_order() {
        assert_eq!(resolve(None, None, Lang::En), Lang::En);
        assert_eq!(resolve(None, Some(Lang::Zh), Lang::En), Lang::Zh);
        assert_eq!(
            resolve(Some(Language::En), Some(Lang::Zh), Lang::Zh),
            Lang::En
        );
        assert_eq!(
            resolve(Some(Language::System), Some(Lang::Zh), Lang::En),
            Lang::En
        );
    }

    #[test]
    fn pin_is_per_thread_and_restores() {
        let _outer = pin(Lang::En);
        {
            let _inner = pin(Lang::Zh);
            assert_eq!(lang(), Lang::Zh);
        }
        assert_eq!(lang(), Lang::En);
    }
}
