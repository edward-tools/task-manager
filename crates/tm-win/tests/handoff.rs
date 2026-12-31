//! `--select-process` 的轉送：只對這支測試自己開的隱藏視窗，識別名稱是自己的。
#![cfg(all(windows, target_arch = "x86_64"))]

use std::path::Path;
use std::thread;

use tm_core::ProcessKey;
use tm_win::handoff::{forward, identity, listen};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, SendMessageW,
    WINDOW_EX_STYLE, WM_COPYDATA, WS_POPUP,
};
use windows::core::w;

/// 一個看不見、不在工作列的視窗。
fn window() -> HWND {
    // SAFETY: 系統內建的 STATIC 類別。
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
    }
    .unwrap()
}

/// 別的程式送一個空的或亂填的 `WM_COPYDATA`：不收、也不會當掉。
#[test]
fn an_empty_or_wrong_message_is_refused() {
    let id = identity(Path::new(&format!(
        r"C:\tm-handoff-empty-{}",
        std::process::id()
    )));
    let target = window();
    let listener = listen(target.0 as isize, &id).unwrap();
    let send = |lparam: isize| {
        // SAFETY: 自己開的視窗、同一條執行緒；指標是空的或指向下面活著的結構。
        unsafe { SendMessageW(target, WM_COPYDATA, Some(WPARAM(0)), Some(LPARAM(lparam))) }.0
    };
    assert_eq!(send(0), 0);
    let empty = COPYDATASTRUCT::default();
    assert_eq!(send((&raw const empty) as isize), 0);
    let no_data = COPYDATASTRUCT {
        dwData: 0x544D_0001,
        cbData: 12,
        lpData: std::ptr::null_mut(),
    };
    assert_eq!(send((&raw const no_data) as isize), 0);
    assert!(listener.requests.try_recv().is_err());
    // SAFETY: 自己開的視窗。
    unsafe { DestroyWindow(target).unwrap() };
}

/// 另一條執行緒送出，這一條收訊息直到它送完。
fn deliver(id: String, key: ProcessKey) -> bool {
    let sender = thread::spawn(move || forward(&id, key));
    let mut message = MSG::default();
    while !sender.is_finished() {
        // SAFETY: message 是輸出。
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            // SAFETY: 同上。
            unsafe { DispatchMessageW(&message) };
        }
        thread::yield_now();
    }
    sender.join().unwrap()
}

#[test]
fn the_open_window_gets_the_key_and_only_its_own_identity() {
    let dir = format!(r"C:\tm-handoff-test-{}", std::process::id());
    let id = identity(Path::new(&dir));
    let key = ProcessKey {
        pid: 4321,
        created: 133_800_000_000_000_123,
    };
    assert!(!deliver(id.clone(), key), "沒有視窗可以交");
    let first = window();
    let second = window();
    let old = listen(first.0 as isize, &id).unwrap();
    thread::sleep(std::time::Duration::from_millis(40));
    let recent = listen(second.0 as isize, &id).unwrap();
    assert!(deliver(id.clone(), key));
    assert_eq!(recent.requests.try_recv(), Ok(key));
    assert!(old.requests.try_recv().is_err());
    // 最近使用的那一個收。
    thread::sleep(std::time::Duration::from_millis(40));
    old.used();
    assert!(deliver(id.clone(), key));
    assert_eq!(old.requests.try_recv(), Ok(key));
    assert!(recent.requests.try_recv().is_err());
    assert!(!deliver(identity(Path::new(r"C:\another")), key));
    // SAFETY: 自己開的視窗。
    unsafe {
        DestroyWindow(first).unwrap();
        DestroyWindow(second).unwrap();
    }
    assert!(!deliver(id, key), "視窗關掉就收不到了");
}
