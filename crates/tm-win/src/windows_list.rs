//! 列舉最上層視窗：哪些程式是「應用程式」、哪些沒有回應。
//! 只用不送訊息的呼叫，不會被卡住的視窗拖住。

use std::collections::{HashMap, HashSet};

use tm_core::Text;

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR};

use crate::sys::{from_wide, wide};

#[derive(Default)]
pub struct Windows {
    pub apps: HashSet<u32>,
    pub hung: HashSet<u32>,
    /// 看得到的最上層視窗標題。
    pub titles: HashMap<u32, Vec<Text>>,
}

fn pid_of(window: HWND) -> u32 {
    let mut pid = 0u32;
    // SAFETY: 無效的視窗只會讓 pid 留在 0。
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    pid
}

/// 看得到、沒有被遮蔽、不是桌面本身。
fn is_shown(window: HWND) -> bool {
    // SAFETY: 全部是唯讀查詢。
    unsafe {
        if !IsWindowVisible(window).as_bool() || window == GetShellWindow() {
            return false;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            size_of::<u32>() as u32,
        );
        cloaked == 0
    }
}

/// 跟工作列同一套（看得到、有標題之外）：不是工具視窗、沒有擁有者。
fn is_app_window(window: HWND) -> bool {
    // SAFETY: 全部是唯讀查詢。
    unsafe {
        let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        style & WS_EX_APPWINDOW.0 != 0
            || (style & WS_EX_TOOLWINDOW.0 == 0
                && !GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid()))
    }
}

unsafe extern "system" fn each(window: HWND, state: LPARAM) -> BOOL {
    // SAFETY: state 是 enumerate 傳進來的 &mut Windows，呼叫期間有效。
    let found = unsafe { &mut *(state.0 as *mut Windows) };
    if !is_shown(window) {
        return true.into();
    }
    // 不送訊息，卡住的視窗也拿得到。
    let mut title = [0u16; 512];
    // SAFETY: 緩衝長度由 slice 給。
    if unsafe { InternalGetWindowText(window, &mut title) } == 0 {
        return true.into();
    }
    let mut pid = pid_of(window);
    let mut class = [0u16; 64];
    // SAFETY: 緩衝長度由 slice 給。
    unsafe { GetClassNameW(window, &mut class) };
    if from_wide(&class) == "ApplicationFrameWindow" {
        // 市集應用的外框屬於 ApplicationFrameHost，真正的程式在裡面的 CoreWindow。
        let name = wide("Windows.UI.Core.CoreWindow");
        // SAFETY: 名稱以 0 結尾。
        match unsafe { FindWindowExW(Some(window), None, PCWSTR(name.as_ptr()), None) } {
            Ok(inner) => pid = pid_of(inner),
            Err(_) => return true.into(),
        }
    }
    if pid != 0 {
        found
            .titles
            .entry(pid)
            .or_default()
            .push(from_wide(&title).into());
        if !is_app_window(window) {
            return true.into();
        }
        found.apps.insert(pid);
        // SAFETY: 唯讀查詢。
        if unsafe { IsHungAppWindow(window) }.as_bool() {
            found.hung.insert(pid);
        }
    }
    true.into()
}

pub fn enumerate() -> Windows {
    let mut found = Windows::default();
    // SAFETY: 回呼只在這次呼叫裡使用 found。
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut Windows as isize));
    }
    found
}
