//! 螢幕是開是關（關著就不取資料）。用回呼式通知，不需要視窗。

use std::ffi::c_void;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Power::{
    DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, POWERBROADCAST_SETTING, PowerSettingRegisterNotification,
};
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK;

static OFF: AtomicBool = AtomicBool::new(false);

pub fn display_off() -> bool {
    OFF.load(Ordering::Relaxed)
}

unsafe extern "system" fn changed(
    _context: *const c_void,
    _kind: u32,
    setting: *const c_void,
) -> u32 {
    // SAFETY: 這個通知給的是 POWERBROADCAST_SETTING，資料是一個 DWORD（0 關、1 開、2 調暗）。
    unsafe {
        if let Some(setting) = setting.cast::<POWERBROADCAST_SETTING>().as_ref()
            && setting.PowerSetting == GUID_CONSOLE_DISPLAY_STATE
            && setting.DataLength >= 1
        {
            OFF.store(setting.Data[0] == 0, Ordering::Relaxed);
        }
    }
    0
}

/// 整個行程登記一次，到結束都有效。
pub fn watch_display() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let parameters = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(changed),
            Context: std::ptr::null_mut(),
        }));
        let mut registration = std::ptr::null_mut();
        // SAFETY: 參數與回呼在整個行程期間有效；不取消登記。
        let _ = unsafe {
            PowerSettingRegisterNotification(
                &GUID_CONSOLE_DISPLAY_STATE,
                DEVICE_NOTIFY_CALLBACK,
                HANDLE(std::ptr::from_mut(parameters).cast()),
                &mut registration,
            )
        };
    });
}
