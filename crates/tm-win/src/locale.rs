//! 畫面語言要看的三件事：Windows 的顯示語言、是不是裝好的版本、安裝時選了什麼。

use std::path::PathBuf;

use tm_core::i18n::Lang;
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
use windows::core::w;

/// Windows 顯示語言是任何一種中文就用繁體中文，其他用英文。
pub fn windows_language() -> Lang {
    // SAFETY: 沒有參數。低 10 位元是主要語言，0x04 是中文。
    from_langid(unsafe { GetUserDefaultUILanguage() })
}

fn from_langid(id: u16) -> Lang {
    if id & 0x3ff == 0x04 {
        Lang::Zh
    } else {
        Lang::En
    }
}

/// 安裝檔寫在 `HKCU\Software\TaskManagerTm` 的 `Language`（`zh` 或 `en`）。
pub fn installer_language() -> Option<Lang> {
    let mut buffer = [0u16; 8];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: 緩衝區與它的位元組數一起給。
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\TaskManagerTm"),
            w!("Language"),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if result.is_err() {
        return None;
    }
    let length = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    match String::from_utf16_lossy(&buffer[..length]).as_str() {
        "zh" => Some(Lang::Zh),
        "en" => Some(Lang::En),
        _ => None,
    }
}

/// 這個執行檔是不是裝在安裝檔的固定位置（不是的話就是免安裝版）。
pub fn installed() -> bool {
    let folder = std::env::var_os("LOCALAPPDATA")
        .map(|local| PathBuf::from(local).join("Programs").join("TaskManagerTm"));
    let exe = std::env::current_exe().ok();
    match (folder, exe.as_ref().and_then(|exe| exe.parent())) {
        (Some(folder), Some(parent)) => parent.as_os_str().eq_ignore_ascii_case(folder.as_os_str()),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_chinese_is_traditional_chinese() {
        for id in [0x0404, 0x0804, 0x0c04] {
            assert_eq!(from_langid(id), Lang::Zh);
        }
        for id in [0x0409, 0x0411, 0x0407] {
            assert_eq!(from_langid(id), Lang::En);
        }
    }
}
