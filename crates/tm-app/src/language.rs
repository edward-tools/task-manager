//! 畫面語言：開程式時決定，設定頁可以隨時換。

use gpui_kit::Global;
use tm_core::i18n::{self, Lang, Language};

/// 決定語言要看的東西（開程式時量好一次）。
#[derive(Clone, Copy, Debug, Default)]
pub struct LanguageContext {
    /// 安裝版安裝時選的。
    pub installer: Option<Lang>,
    /// Windows 的顯示語言。
    pub windows: Lang,
    /// `--lang`：只管這次，不存檔。
    pub forced: Option<Lang>,
    /// 第一次開啟要問一次（免安裝版）。
    pub ask: bool,
}

impl Global for LanguageContext {}

impl LanguageContext {
    /// 設定裡是 `chosen` 時實際用哪一個。
    pub fn effective(&self, chosen: Option<Language>) -> Lang {
        self.forced
            .unwrap_or_else(|| i18n::resolve(chosen, self.installer, self.windows))
    }

    /// 設定頁該亮哪一格：沒選過就是目前實際生效的那一項。
    pub fn shown(&self, chosen: Option<Language>) -> Language {
        let fixed = |lang| match lang {
            Lang::Zh => Language::Zh,
            Lang::En => Language::En,
        };
        match self.forced {
            Some(lang) => fixed(lang),
            None => chosen.unwrap_or_else(|| self.installer.map_or(Language::System, fixed)),
        }
    }
}

/// 整個程式改用這個語言，元件自帶的字（輸入框右鍵選單等）也跟著換。
pub fn apply(lang: Lang) {
    i18n::set(lang);
    gpui_kit::component::set_locale(match lang {
        Lang::Zh => "zh-TW",
        Lang::En => "en",
    });
}
