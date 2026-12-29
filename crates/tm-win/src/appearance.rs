//! 視窗外觀要看的系統設定（只讀、公開 API）：「透明效果」、高對比、Windows 版本。

use windows::Foundation::TypedEventHandler;
use windows::UI::ViewManagement::UISettings;
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{IInspectable, PCWSTR, w};

#[derive(Clone, Copy, Debug)]
pub struct SystemLook {
    pub transparency: bool,
    pub high_contrast: bool,
    pub build: u32,
}

fn build_number() -> u32 {
    let mut text = [0u16; 16];
    let mut bytes = size_of_val(&text) as u32;
    let key: PCWSTR = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    // SAFETY: 只讀；緩衝區大小照實給。
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key,
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if status.is_err() {
        return 0;
    }
    String::from_utf16_lossy(&text)
        .trim_end_matches('\0')
        .parse()
        .unwrap_or(0)
}

fn high_contrast() -> bool {
    let mut info = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: cbSize 已填，info 可寫。
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            info.cbSize,
            Some((&raw mut info).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS::default(),
        )
    };
    read.is_ok() && info.dwFlags.contains(HCF_HIGHCONTRASTON)
}

/// 現在的狀態。讀不到透明效果時當作關著（不透明底一定看得清楚）。
pub fn system_look() -> SystemLook {
    SystemLook {
        transparency: UISettings::new()
            .and_then(|s| s.AdvancedEffectsEnabled())
            .unwrap_or(false),
        high_contrast: high_contrast(),
        build: build_number(),
    }
}

/// 活著的時候，透明效果或系統色彩（含高對比）一改就送一次通知。
pub struct LookWatcher {
    settings: UISettings,
    /// 兩個事件的註冊代號：（透明效果, 系統色彩）。
    transparency: Option<i64>,
    colors: Option<i64>,
    pub changes: async_channel::Receiver<()>,
}

impl Drop for LookWatcher {
    fn drop(&mut self) {
        if let Some(token) = self.transparency {
            let _ = self.settings.RemoveAdvancedEffectsEnabledChanged(token);
        }
        if let Some(token) = self.colors {
            let _ = self.settings.RemoveColorValuesChanged(token);
        }
    }
}

pub fn watch_look() -> Option<LookWatcher> {
    let settings = UISettings::new().ok()?;
    let (sender, changes) = async_channel::bounded(1);
    let handler = || {
        let sender = sender.clone();
        TypedEventHandler::<UISettings, IInspectable>::new(move |_, _| {
            // 已經有一則還沒收的就夠了。
            let _ = sender.try_send(());
            Ok(())
        })
    };
    // 舊版 Windows 沒有第一個事件時，色彩事件仍然有用。
    let transparency = settings.AdvancedEffectsEnabledChanged(&handler()).ok();
    let color_token = settings.ColorValuesChanged(&handler());
    let mut watcher = LookWatcher {
        settings,
        transparency,
        colors: None,
        changes,
    };
    // 這個失敗的話，前面註冊的那個跟著 Drop 解除。
    watcher.colors = Some(color_token.ok()?);
    Some(watcher)
}

#[cfg(test)]
mod tests {
    use super::watch_look;

    /// 丟掉監看就解除註冊：系統手上不再留著回呼（回呼裡的傳送端也跟著放掉）。
    #[test]
    fn dropping_the_watcher_releases_the_callbacks() {
        let watcher = watch_look().expect("watch_look");
        let changes = watcher.changes.clone();
        assert!(!changes.is_closed());
        drop(watcher);
        assert!(changes.is_closed());
    }
}
