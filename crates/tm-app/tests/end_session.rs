//! 登出、關機時紀錄有沒有存下來：開一個自己的 TM（真的視窗、`target` 底下的設定資料夾），
//! 只對它送 `WM_QUERYENDSESSION`／`WM_ENDSESSION`。不會真的登出或關機。
//!
//! 會開真的視窗、要等兩個整分鐘，所以平常不跑：
//! `cargo test -p tm-app --test end_session -- --ignored --nocapture`
#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tm_core::daylog::{self, MINUTE_MS};
use tm_core::settings::{Settings, Store};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible, SMTO_ABORTIFHUNG, SW_SHOWMINNOACTIVE,
    SendMessageTimeoutW, ShowWindowAsync, WM_ENDSESSION, WM_QUERYENDSESSION,
};
use windows::core::BOOL;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

/// 結束時一定收掉自己開的那一個。
struct Tm(Child);

impl Drop for Tm {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// 這個行程的所有最上層視窗。
fn windows_of(pid: u32) -> Vec<HWND> {
    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> BOOL {
        // SAFETY: data 是下面傳進來、呼叫期間有效的 Vec。
        unsafe { (*(data.0 as *mut Vec<HWND>)).push(window) };
        true.into()
    }
    let mut all: Vec<HWND> = Vec::new();
    // SAFETY: 同上。
    unsafe { EnumWindows(Some(visit), LPARAM(&raw mut all as isize)) }.unwrap();
    all.retain(|&window| {
        let mut owner = 0;
        // SAFETY: owner 是輸出。
        unsafe { GetWindowThreadProcessId(window, Some(&mut owner)) };
        owner == pid
    });
    all
}

fn visible(pid: u32) -> Vec<HWND> {
    let mut all = windows_of(pid);
    // SAFETY: 只查狀態。
    all.retain(|&window| unsafe { IsWindowVisible(window) }.as_bool());
    all
}

fn records(folder: &Path) -> usize {
    daylog::read(&daylog::folder_in(folder), 0, now())
        .unwrap()
        .0
        .len()
}

fn wait(what: &str, limit: Duration, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < limit, "等不到：{what}");
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn send(window: HWND, message: u32, wparam: usize) {
    let mut answer = 0;
    // SAFETY: 不帶指標。行程收到後可能直接結束，回傳失敗也沒關係。
    unsafe {
        SendMessageTimeoutW(
            window,
            message,
            WPARAM(wparam),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            5000,
            Some(&mut answer),
        )
    };
}

fn check(name: &str, in_tray: bool) {
    let folder: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/testdata")
        .join(format!("end-session-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    Store::new(folder.clone())
        .save(&Settings {
            hide_when_minimized: in_tray,
            ai_connection: false,
            ..Settings::default()
        })
        .unwrap();
    let mut tm = Tm(Command::new(env!("CARGO_BIN_EXE_tm"))
        .arg("--config-dir")
        .arg(&folder)
        .arg("--no-activate")
        .spawn()
        .unwrap());
    let pid = tm.0.id();
    wait("視窗", Duration::from_secs(30), || {
        !visible(pid).is_empty()
    });
    if in_tray {
        // 等系統匣接上再最小化。
        std::thread::sleep(Duration::from_secs(3));
        for window in visible(pid) {
            // SAFETY: 只動自己開的視窗。
            let _ = unsafe { ShowWindowAsync(window, SW_SHOWMINNOACTIVE) };
        }
        wait("縮到系統匣", Duration::from_secs(10), || {
            visible(pid).is_empty()
        });
    }
    // 第一筆（剛開啟）會馬上寫。
    wait("第一筆", Duration::from_secs(90), || {
        records(&folder) == 1
    });
    // 下一個整分鐘後第二筆做好了，但還沒湊滿五筆、只在記憶體裡。
    let next = (now() / MINUTE_MS + 1) * MINUTE_MS + 4000;
    std::thread::sleep(Duration::from_millis(next - now()));
    assert_eq!(records(&folder), 1, "第二筆不應該已經寫了");
    let targets = windows_of(pid);
    for &window in &targets {
        send(window, WM_QUERYENDSESSION, 0);
    }
    assert_eq!(tm.0.try_wait().unwrap(), None, "只問一聲不可以結束");
    for &window in &targets {
        send(window, WM_ENDSESSION, 1);
    }
    let mut status = None;
    wait("程式結束", Duration::from_secs(10), || {
        status = tm.0.try_wait().unwrap();
        status.is_some()
    });
    assert!(status.unwrap().success(), "{status:?}");
    assert_eq!(records(&folder), 2, "還沒寫的那一筆掉了");
    drop(tm);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
#[ignore = "開真的視窗、要等兩分鐘"]
fn ending_the_session_saves_what_is_not_written_yet() {
    check("window", false);
}

#[test]
#[ignore = "開真的視窗、要等兩分鐘"]
fn ending_the_session_saves_while_in_the_tray() {
    check("tray", true);
}
