//! `tm-ai` 用哪個語言：`--lang` ＞ 設定裡選的 ＞ 安裝時選的 ＞ Windows。
//! 自己讀，不必等工作管理員開著；每次都重讀，切換語言後下一次呼叫就換。

use std::path::PathBuf;

use tm_core::i18n::{self, Lang};
use tm_core::settings::Store;

use crate::locale;

pub fn resolve(forced: Option<Lang>) -> Lang {
    forced.unwrap_or_else(|| {
        // 跟 `tm.exe` 預設的設定資料夾同一個；只看不改。
        let chosen = std::env::var_os("LOCALAPPDATA")
            .map(|local| PathBuf::from(local).join("TaskManagerTm"))
            .and_then(|folder| Store::new(folder).peek())
            .and_then(|settings| settings.language);
        let installer = locale::installed()
            .then(locale::installer_language)
            .flatten();
        i18n::resolve(chosen, installer, locale::windows_language())
    })
}
