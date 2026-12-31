//! `tm.exe --select-process`：已經有視窗在接時交過去、自己結束。接的是這支測試的隱藏視窗，
//! 用自己的設定資料夾，不會轉到使用者開著的工作管理員。
#![cfg(windows)]

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use tm_core::ProcessKey;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
    WINDOW_EX_STYLE, WS_POPUP,
};
use windows::core::w;

#[test]
fn a_second_start_hands_the_program_over_and_ends() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/testdata")
        .join(format!("select 中 & %TEMP%-{}", std::process::id()));
    // SAFETY: 系統內建的 STATIC 類別；看不見、不在工作列。
    let window = unsafe {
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
    .unwrap();
    let id = tm_win::handoff::identity(&dir);
    let listener = tm_win::handoff::listen(window.0 as isize, &id).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_tm"))
        .args(["--demo", "--no-activate", "--config-dir"])
        .arg(&dir)
        .args(["--select-process", "4321", "133800000000000123"])
        .env_remove("TM_SELECT_ID")
        .spawn()
        .unwrap();
    let start = Instant::now();
    let mut message = MSG::default();
    let status = loop {
        // SAFETY: message 是輸出。
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            // SAFETY: 同上。
            unsafe { DispatchMessageW(&message) };
        }
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > Duration::from_secs(20) {
            // 只收自己開的那一個。
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("沒有交過來，也沒有結束");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(status.success());
    assert_eq!(
        listener.requests.try_recv(),
        Ok(ProcessKey {
            pid: 4321,
            created: 133_800_000_000_000_123,
        })
    );
    // SAFETY: 自己開的視窗。
    unsafe { DestroyWindow(window) }.unwrap();
}
