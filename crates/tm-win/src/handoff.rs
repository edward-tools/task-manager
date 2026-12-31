//! `tm.exe --select-process <pid> <建立時間>`：已經開著就交給最近使用的那個視窗。
//!
//! 每個視窗在自己身上掛一個屬性（名稱帶識別字，值是最後一次使用的時間），
//! 新啟動的那個找值最大的，用 `WM_COPYDATA` 把要求送過去。
//! 收到的只會拿來「選取」：格式不對就丟掉，不結束、不執行任何東西。

use std::path::Path;

use async_channel::{Receiver, Sender};
use tm_core::ProcessKey;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ChangeWindowMessageFilterEx, EnumWindows, GetPropW,
    GetWindowThreadProcessId, MSGFLT_ALLOW, RemovePropW, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
    SetPropW, WM_COPYDATA, WM_NCDESTROY,
};
use windows::core::{BOOL, PCWSTR};

use crate::sys::wide;

/// `COPYDATASTRUCT::dwData`：內容是 pid（4 位元組）加建立時間（8 位元組），小端序。
const SELECT: usize = 0x544D_0001;
const LENGTH: usize = 12;
/// 這個子類別的編號。
const SUBCLASS: usize = 0x544D;
/// 對方多久沒回就當作沒有，自己開一個。
const WAIT_MS: u32 = 5_000;

/// 識別字：同一份設定資料夾的視窗才互相轉送，測試用的另一份不會轉到使用者開著的。
pub fn identity(config_dir: &Path) -> String {
    // 偵錯版可以另外指定，正式版不看。
    let other = std::env::var("TM_SELECT_ID")
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .unwrap_or_default();
    let folder = config_dir.to_string_lossy().to_lowercase();
    // FNV-1a。
    let hash = folder.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    format!("TaskManagerTm.Select.{hash:016x}{other}")
}

/// 掛在一個視窗上的接收端；丟掉就不再收。
pub struct Listener {
    window: isize,
    name: Vec<u16>,
    pub requests: Receiver<ProcessKey>,
}

/// 子類別程序拿的資料。
struct Inbox {
    name: Vec<u16>,
    requests: Sender<ProcessKey>,
}

/// 只能在建立 `window` 的執行緒呼叫。掛不上回 `None`。
pub fn listen(window: isize, identity: &str) -> Option<Listener> {
    let name = wide(identity);
    let (sender, requests) = async_channel::bounded(8);
    let inbox = Box::into_raw(Box::new(Inbox {
        name: name.clone(),
        requests: sender,
    }));
    let handle = HWND(window as *mut _);
    // SAFETY: inbox 在視窗銷毀（WM_NCDESTROY）時收回。
    let hooked =
        unsafe { SetWindowSubclass(handle, Some(receive), SUBCLASS, inbox as usize) }.as_bool();
    if !hooked {
        // SAFETY: 沒掛上，沒有別人拿著。
        drop(unsafe { Box::from_raw(inbox) });
        return None;
    }
    // TM 是系統管理員身分時，一般身分送來的這一種也要收得到（只會選取）。
    // SAFETY: 只改自己視窗的訊息過濾。
    let _ = unsafe { ChangeWindowMessageFilterEx(handle, WM_COPYDATA, MSGFLT_ALLOW, None) };
    let listener = Listener {
        window,
        name,
        requests,
    };
    listener.used();
    Some(listener)
}

impl Listener {
    /// 這個視窗剛被使用。
    pub fn used(&self) {
        // SAFETY: name 以 0 結尾；屬性值只是一個數字，不是真的 handle。
        let _ = unsafe {
            SetPropW(
                HWND(self.window as *mut _),
                PCWSTR(self.name.as_ptr()),
                Some(HANDLE(GetTickCount64().max(1) as usize as *mut _)),
            )
        };
    }
}

unsafe extern "system" fn receive(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    if message == WM_COPYDATA {
        // 空的訊息結構：不讀。
        if lparam.0 == 0 {
            return LRESULT(0);
        }
        // SAFETY: WM_COPYDATA 的 lparam 是系統給的 COPYDATASTRUCT；data 是 `listen` 掛的。
        let (sent, inbox) = unsafe {
            (
                &*(lparam.0 as *const COPYDATASTRUCT),
                &*(data as *const Inbox),
            )
        };
        let taken = requested(sent).is_some_and(|key| inbox.requests.try_send(key).is_ok());
        return LRESULT(isize::from(taken));
    }
    if message == WM_NCDESTROY {
        // SAFETY: 視窗要沒了：拿掉子類別與屬性，收回資料，只做一次。
        unsafe {
            let inbox = Box::from_raw(data as *mut Inbox);
            let _ = RemovePropW(window, PCWSTR(inbox.name.as_ptr()));
            let _ = RemoveWindowSubclass(window, Some(receive), SUBCLASS);
        }
    }
    // SAFETY: 原樣交給原本的視窗程序。
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

/// 格式完全對才收。
fn requested(sent: &COPYDATASTRUCT) -> Option<ProcessKey> {
    if sent.dwData != SELECT || sent.lpData.is_null() || sent.cbData as usize != LENGTH {
        return None;
    }
    // SAFETY: 系統把寄件端的 cbData 個位元組複製過來了。
    let raw = unsafe { std::slice::from_raw_parts(sent.lpData.cast::<u8>(), LENGTH) };
    decode(raw)
}

fn decode(raw: &[u8]) -> Option<ProcessKey> {
    let pid = u32::from_le_bytes(raw.get(..4)?.try_into().ok()?);
    let created = u64::from_le_bytes(raw.get(4..LENGTH)?.try_into().ok()?);
    (pid != 0).then_some(ProcessKey { pid, created })
}

fn encode(key: ProcessKey) -> [u8; LENGTH] {
    let mut raw = [0; LENGTH];
    raw[..4].copy_from_slice(&key.pid.to_le_bytes());
    raw[4..].copy_from_slice(&key.created.to_le_bytes());
    raw
}

struct Search {
    name: Vec<u16>,
    /// （最後使用時間、視窗）。
    best: Option<(usize, HWND)>,
}

unsafe extern "system" fn look(window: HWND, state: LPARAM) -> BOOL {
    // SAFETY: state 是 `forward` 傳的 Search，列舉期間有效。
    let search = unsafe { &mut *(state.0 as *mut Search) };
    // SAFETY: name 以 0 結尾。
    let used = unsafe { GetPropW(window, PCWSTR(search.name.as_ptr())) }.0 as usize;
    if used != 0 && search.best.is_none_or(|(best, _)| used > best) {
        search.best = Some((used, window));
    }
    true.into()
}

/// 把要選的程式交給已經開著的視窗（藏在系統匣的也找得到）。`false`：沒有可以交的，
/// 呼叫端自己開。
pub fn forward(identity: &str, key: ProcessKey) -> bool {
    let mut search = Search {
        name: wide(identity),
        best: None,
    };
    // SAFETY: search 活到列舉結束。
    let _ = unsafe { EnumWindows(Some(look), LPARAM((&raw mut search) as isize)) };
    let Some((_, window)) = search.best else {
        return false;
    };
    let mut process = 0;
    // SAFETY: process 可寫。
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    // 只交給同一個使用者的視窗。系統管理員身分的視窗讀不到使用者：同一個桌面上的照交。
    // SAFETY: 沒有指標參數。
    let me = unsafe { windows::Win32::System::Threading::GetCurrentProcessId() };
    if let (Some(mine), Some(theirs)) = (crate::peer::user_of(me), crate::peer::user_of(process))
        && mine != theirs
    {
        return false;
    }
    let raw = encode(key);
    let data = COPYDATASTRUCT {
        dwData: SELECT,
        cbData: LENGTH as u32,
        lpData: raw.as_ptr().cast_mut().cast(),
    };
    // 要在對方收到之前先允許，它才能到最前面。
    // SAFETY: 只傳行程編號。
    let _ = unsafe { AllowSetForegroundWindow(process) };
    let mut taken = 0usize;
    // SAFETY: data 與 raw 在呼叫期間有效。
    let sent = unsafe {
        SendMessageTimeoutW(
            window,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM((&raw const data) as isize),
            SMTO_ABORTIFHUNG,
            WAIT_MS,
            Some(&mut taken),
        )
    };
    sent.0 != 0 && taken == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exactly_shaped_messages_are_taken() {
        let key = ProcessKey {
            pid: 1234,
            created: 133_800_000_000_000_000,
        };
        let raw = encode(key);
        assert_eq!(decode(&raw), Some(key));
        assert_eq!(decode(&raw[..11]), None);
        assert_eq!(decode(&[0; LENGTH]), None);
        let mut sent = COPYDATASTRUCT {
            dwData: SELECT,
            cbData: LENGTH as u32,
            lpData: raw.as_ptr().cast_mut().cast(),
        };
        assert_eq!(requested(&sent), Some(key));
        sent.dwData = SELECT + 1;
        assert_eq!(requested(&sent), None);
        sent.dwData = SELECT;
        sent.cbData = 8;
        assert_eq!(requested(&sent), None);
        sent.cbData = LENGTH as u32;
        sent.lpData = std::ptr::null_mut();
        assert_eq!(requested(&sent), None);
    }

    #[test]
    fn a_different_folder_is_a_different_identity() {
        let a = identity(Path::new(r"C:\a"));
        assert_eq!(a, identity(Path::new(r"c:\A")));
        assert_ne!(a, identity(Path::new(r"C:\b")));
    }
}
