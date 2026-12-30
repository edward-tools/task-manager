//! 切換、最小化、最大化：找出這個程序的視窗，用不等回應的呼叫。

use tm_core::ProcessKey;
use tm_core::action::*;
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HWND, LPARAM};
use windows::Win32::System::Threading::PROCESS_ACCESS_RIGHTS;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR};

use super::proc::{Result, open_checked, self_elevated, target_elevated};
use crate::sys::{from_wide, wide};

struct Search {
    pid: u32,
    /// （是不是工作列上的那種, 視窗），依 Z 順序。
    found: Vec<(bool, HWND)>,
}

fn pid_of(window: HWND) -> u32 {
    let mut pid = 0u32;
    // SAFETY: 無效的視窗只會讓 pid 留在 0。
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    pid
}

unsafe extern "system" fn each(window: HWND, state: LPARAM) -> BOOL {
    // SAFETY: state 是呼叫期間有效的 &mut Search。
    let search = unsafe { &mut *(state.0 as *mut Search) };
    // SAFETY: 全部是唯讀查詢。
    unsafe {
        if !IsWindowVisible(window).as_bool() || window == GetShellWindow() {
            return true.into();
        }
        let mut title = [0u16; 8];
        if InternalGetWindowText(window, &mut title) == 0 {
            return true.into();
        }
        let mut pid = pid_of(window);
        let mut class = [0u16; 64];
        GetClassNameW(window, &mut class);
        if from_wide(&class) == "ApplicationFrameWindow" {
            let name = wide("Windows.UI.Core.CoreWindow");
            if let Ok(inner) = FindWindowExW(Some(window), None, PCWSTR(name.as_ptr()), None) {
                pid = pid_of(inner);
            }
        }
        if pid == search.pid {
            let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
            let owned = GetWindow(window, GW_OWNER).is_ok_and(|o| !o.is_invalid());
            let main =
                style & WS_EX_APPWINDOW.0 != 0 || (style & WS_EX_TOOLWINDOW.0 == 0 && !owned);
            search.found.push((main, window));
        }
    }
    true.into()
}

/// 工作列上的視窗優先；都沒有就用其他看得到、有標題的。
fn windows_of(pid: u32) -> Vec<HWND> {
    let mut search = Search {
        pid,
        found: Vec::new(),
    };
    // SAFETY: 回呼只在這次呼叫裡使用 search。
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut search as *mut Search as isize));
    }
    let any_main = search.found.iter().any(|(main, _)| *main);
    search
        .found
        .into_iter()
        .filter(|(main, _)| *main || !any_main)
        .map(|(_, window)| window)
        .collect()
}

fn show(window: HWND, command: SHOW_WINDOW_CMD) -> Result<()> {
    // SAFETY: 不等對方回應。
    if unsafe { ShowWindowAsync(window, command) }.as_bool() {
        return Ok(());
    }
    let error = windows::core::Error::from_thread();
    Err(if error.code() == ERROR_ACCESS_DENIED.to_hresult() {
        ActionError::Denied
    } else {
        ActionError::failed(|| tm_core::t!(win::window::rejected).to_owned())
    })
}

pub fn apply(key: ProcessKey, op: WindowOp) -> Result<Done> {
    // 控制代碼開著，PID 不會換人。
    let _held = open_checked(key, PROCESS_ACCESS_RIGHTS(0))?;
    // 提權程式的視窗，一般權限的訊息會被 Windows 擋掉。
    if !self_elevated() && target_elevated(key)? {
        return Err(ActionError::NeedsAdmin);
    }
    let windows = windows_of(key.pid);
    let Some(&top) = windows.first() else {
        return Err(ActionError::failed(|| {
            tm_core::t!(win::window::no_window).to_owned()
        }));
    };
    match op {
        WindowOp::Minimize => {
            for window in windows {
                show(window, SW_MINIMIZE)?;
            }
        }
        WindowOp::Maximize => show(top, SW_MAXIMIZE)?,
        WindowOp::SwitchTo | WindowOp::BringToFront => {
            // SAFETY: 唯讀查詢。
            if unsafe { IsIconic(top) }.as_bool() {
                show(top, SW_RESTORE)?;
            }
            // SAFETY: 使用者剛在我們的視窗按的，有前景權。
            if !unsafe { SetForegroundWindow(top) }.as_bool() {
                return Err(ActionError::failed(|| {
                    tm_core::t!(win::window::no_switch).to_owned()
                }));
            }
        }
    }
    Ok(Done::Ok)
}
