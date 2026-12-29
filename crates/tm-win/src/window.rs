//! 自己那個視窗的 Win32 小事（最上層、隱藏與叫回），以及啟動前要問系統的事。

use std::hash::{DefaultHasher, Hash, Hasher};

use tm_core::screen::{Rect, keep_visible};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_SAM_FLAGS};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx, GetPropW, GetWindowRect,
    HWND_NOTOPMOST, HWND_TOPMOST, IsIconic, IsWindowVisible, IsZoomed, MB_OK, MONITORINFOF_PRIMARY,
    MessageBoxW, SW_HIDE, SW_RESTORE, SW_SHOW, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetPropW,
    SetWindowPos, ShowWindow,
};
use windows::core::{BOOL, HSTRING, w};

use crate::sys::Key;

fn handle(window: isize) -> HWND {
    HWND(window as *mut _)
}

pub fn set_topmost(window: isize, on: bool) {
    let order = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
    // SAFETY: 只調整自己視窗的層次；控制代碼失效時呼叫只會失敗。
    let _ = unsafe {
        SetWindowPos(
            handle(window),
            Some(order),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    };
}

/// 已經最小化的話就藏起來（工作列上看不到）。回傳有沒有藏。
pub fn hide_if_minimized(window: isize) -> bool {
    // SAFETY: 只查詢與隱藏自己的視窗。
    unsafe {
        if !IsIconic(handle(window)).as_bool() {
            return false;
        }
        let _ = ShowWindow(handle(window), SW_HIDE);
    }
    true
}

/// 藏起來（工作列上看不到）。
pub fn hide(window: isize) {
    // SAFETY: 只隱藏自己的視窗。
    let _ = unsafe { ShowWindow(handle(window), SW_HIDE) };
}

/// 叫回藏起來或最小化的視窗；`activate` 為假時不搶焦點。
pub fn show(window: isize, activate: bool) {
    let window = handle(window);
    // SAFETY: 只顯示自己的視窗。
    unsafe {
        let how = if !activate {
            SW_SHOWNOACTIVATE
        } else if IsIconic(window).as_bool() {
            SW_RESTORE
        } else {
            SW_SHOW
        };
        let _ = ShowWindow(window, how);
        if activate {
            let _ = SetForegroundWindow(window);
        }
    }
}

unsafe extern "system" fn work_area(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    // SAFETY: data 是 screens 傳進來、呼叫期間有效的 Vec。
    let found = unsafe { &mut *(data.0 as *mut Vec<Rect>) };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: cbSize 已填。
    if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        let area = rect_of(info.rcWork);
        if info.dwFlags & MONITORINFOF_PRIMARY != 0 {
            found.insert(0, area);
        } else {
            found.push(area);
        }
    }
    true.into()
}

fn rect_of(r: RECT) -> Rect {
    Rect {
        x: r.left,
        y: r.top,
        width: r.right - r.left,
        height: r.bottom - r.top,
    }
}

/// 各螢幕的工作區，主螢幕排第一。
fn screens() -> Vec<Rect> {
    let mut found: Vec<Rect> = Vec::new();
    // SAFETY: 回呼只在這次呼叫裡使用 found。
    let _ = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(work_area),
            LPARAM(std::ptr::from_mut(&mut found) as isize),
        )
    };
    found
}

/// 視窗有部分落在所有螢幕外面就搬回來（不搶焦點、不改層次）。最小化、最大化的不動。
pub fn keep_on_screen(window: isize) {
    let window = handle(window);
    let mut now = RECT::default();
    // SAFETY: 只查詢與移動自己的視窗。
    unsafe {
        if IsIconic(window).as_bool()
            || IsZoomed(window).as_bool()
            || GetWindowRect(window, &mut now).is_err()
        {
            return;
        }
        // 看得到的邊框比視窗矩形小幾個像素，拿看得到的那塊判斷，貼邊擺的不會被推開。
        let mut visible = now;
        let _ = DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut visible).cast(),
            size_of::<RECT>() as u32,
        );
        let seen = rect_of(visible);
        let moved = keep_visible(seen, &screens());
        if moved == seen {
            return;
        }
        let _ = SetWindowPos(
            window,
            None,
            moved.x - (visible.left - now.left),
            moved.y - (visible.top - now.top),
            moved.width + (now.right - now.left) - seen.width,
            moved.height + (now.bottom - now.top) - seen.height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
}

/// 讓使用者注意到：藏起來的先放回工作列（不搶焦點），再閃工作列按鈕，直到切到前景。
pub fn attract(window: isize) {
    let window = handle(window);
    // SAFETY: 只動自己的視窗；控制代碼失效時呼叫只會失敗。
    unsafe {
        if !IsWindowVisible(window).as_bool() {
            let _ = ShowWindow(window, SW_SHOWMINNOACTIVE);
        }
        let flash = FLASHWINFO {
            cbSize: size_of::<FLASHWINFO>() as u32,
            hwnd: window,
            dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG,
            uCount: 0,
            dwTimeout: 0,
        };
        let _ = FlashWindowEx(&flash);
    }
}

/// 同一個設定資料夾的記號；不會是 0。
fn mark_of(config: &str) -> isize {
    let mut hasher = DefaultHasher::new();
    config.to_lowercase().hash(&mut hasher);
    (hasher.finish() as isize) | 1
}

/// 在自己的視窗上做記號，下次啟動的人靠它找到藏起來的視窗。
pub fn mark(window: isize, config: &str) {
    // SAFETY: 屬性值只是一個數字，不指向任何記憶體。
    let _ = unsafe {
        SetPropW(
            handle(window),
            w!("TaskManagerTm.Config"),
            Some(HANDLE(mark_of(config) as *mut _)),
        )
    };
}

struct Search {
    mark: isize,
    found: Option<HWND>,
}

unsafe extern "system" fn matching(window: HWND, data: LPARAM) -> BOOL {
    // SAFETY: data 是 restore_hidden 傳進來、呼叫期間有效的 Search。
    let search = unsafe { &mut *(data.0 as *mut Search) };
    // SAFETY: 只讀視窗屬性與可見狀態。
    let ours = unsafe { GetPropW(window, w!("TaskManagerTm.Config")) }.0 as isize == search.mark;
    // SAFETY: 同上。
    if ours && !unsafe { IsWindowVisible(window) }.as_bool() {
        search.found = Some(window);
        return false.into();
    }
    true.into()
}

/// 有藏起來的同一份工作管理員就叫回來。回傳有沒有找到。
pub fn restore_hidden(config: &str, activate: bool) -> bool {
    let mut search = Search {
        mark: mark_of(config),
        found: None,
    };
    // SAFETY: 回呼只在這次呼叫裡使用 search。提早停止時回傳錯誤，不用理。
    let _ = unsafe {
        EnumWindows(
            Some(matching),
            LPARAM(std::ptr::from_mut(&mut search) as isize),
        )
    };
    let Some(window) = search.found else {
        return false;
    };
    // SAFETY: 顯示另一個自己的視窗。
    unsafe {
        let _ = ShowWindow(
            window,
            if activate {
                SW_RESTORE
            } else {
                SW_SHOWNOACTIVATE
            },
        );
        if activate {
            let _ = SetForegroundWindow(window);
        }
    }
    true
}

/// 組織用原則停用了工作管理員（只讀登錄）。
pub fn disabled_by_policy() -> bool {
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .any(|root| {
            Key::open(
                root,
                r"Software\Microsoft\Windows\CurrentVersion\Policies\System",
                REG_SAM_FLAGS(0),
            )
            .and_then(|key| key.dword("DisableTaskMgr"))
            .is_some_and(|v| v != 0)
        })
}

/// 從命令列執行時接上那個主控台，印出的字才看得到（主程式本身沒有主控台）。
pub fn attach_parent_console() {
    // SAFETY: 沒有指標參數；沒有主控台就失敗，沒關係。
    let _ = unsafe {
        windows::Win32::System::Console::AttachConsole(
            windows::Win32::System::Console::ATTACH_PARENT_PROCESS,
        )
    };
}

/// 只有一個「確定」的訊息框。
pub fn message_box(title: &str, text: &str) {
    // SAFETY: 字串在呼叫期間有效。
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(title), MB_OK);
    }
}

/// 這個程式是不是已經以系統管理員身分執行。
pub fn elevated() -> bool {
    crate::actions::proc::self_elevated()
}

/// Unix 毫秒換成本地日期時間文字。
pub fn local_time(unix_ms: u64) -> Option<String> {
    crate::sys::local_time(unix_ms.saturating_mul(10_000) + 116_444_736_000_000_000)
}

/// 同上，寫到秒。
pub fn local_time_seconds(unix_ms: u64) -> Option<String> {
    crate::sys::local_time_seconds(unix_ms.saturating_mul(10_000) + 116_444_736_000_000_000)
}
