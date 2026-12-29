//! 系統匣圖示與快捷鍵（真的掛上去，幾秒內拿掉）。整個檔只有一個測試：
//! 快捷鍵與控制代碼數是整個行程、整個系統共用的，不能同時跑。

use std::time::{Duration, Instant};

use tm_core::hotkey::Hotkey;
use tm_win::tray::{Event, Tray};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{
    GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources, GetProcessHandleCount,
};
use windows::Win32::UI::WindowsAndMessaging::{
    IsWindow, PostMessageW, RegisterWindowMessageW, WM_DISPLAYCHANGE,
};
use windows::core::w;

fn wait(what: &str, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < Duration::from_secs(10), "{what} 逾時");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn post(tray: &Tray, message: u32) {
    // SAFETY: 送給這個測試自己開的視窗。
    unsafe {
        PostMessageW(
            Some(HWND(tray.window() as *mut _)),
            message,
            WPARAM(0),
            LPARAM(0),
        )
    }
    .unwrap();
}

/// 使用者點了通知時，系統送給圖示視窗的訊息（`WM_APP + 1`、`NIN_BALLOONUSERCLICK`）。
fn click_notice(tray: &Tray) {
    // SAFETY: 送給這個測試自己開的視窗。
    unsafe {
        PostMessageW(
            Some(HWND(tray.window() as *mut _)),
            0x8001,
            WPARAM(0),
            LPARAM(0x405),
        )
    }
    .unwrap();
}

fn resources() -> (u32, u32, u32) {
    let mut handles = 0;
    // SAFETY: 只查詢自己這個行程。
    unsafe {
        let process = GetCurrentProcess();
        GetProcessHandleCount(process, &mut handles).unwrap();
        (
            GetGuiResources(process, GR_GDIOBJECTS),
            GetGuiResources(process, GR_USEROBJECTS),
            handles,
        )
    }
}

#[test]
fn icon_comes_back_and_goes_away_and_nothing_leaks() {
    let (events, received) = async_channel::unbounded();
    let tray = Tray::start(events.clone()).unwrap();
    let present = tray.presence();
    assert!(!present(), "沒要顯示就不掛圖示");
    tray.update("CPU 5%".into(), Some(5.0));
    tray.show(true);
    wait("掛上圖示", || tray.times_added() == 1);
    assert!(present());
    assert!(tray.registered(), "系統匣裡要查得到");

    // 檔案總管重開：只送給自己的視窗。
    // SAFETY: 名稱是常數字串。
    let created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    let before = tray.times_added();
    post(&tray, created);
    // 圖示其實還在（系統會拒絕重加），要用修改接回去，不能以為它不見了。
    tray.update("CPU 9%".into(), Some(90.0));
    // 快捷鍵指令有回覆：等到它，前面的指令就都做完了。
    assert_eq!(tray.set_hotkey(None), Ok(()));
    assert!(present() && tray.registered(), "圖示要接回來");
    assert!(tray.times_added() >= before);

    post(&tray, WM_DISPLAYCHANGE);
    wait("螢幕改變", || {
        received.try_recv() == Ok(Event::DisplayChanged)
    });

    // 圖示平常不顯示時發通知：暫時掛上，按了通知（用訊息模擬）就收掉。
    tray.show(false);
    wait("收掉圖示", || !present());
    tray.notify("測試通知", "這是工作管理員 TM 的測試，可以忽略。");
    wait("為了通知掛上", &present);
    assert!(tray.registered(), "系統匣裡要查得到");
    click_notice(&tray);
    wait("點通知", || {
        received.try_recv() == Ok(Event::Notification)
    });
    wait("點完收掉", || !present());
    // 平常就掛著的，按了通知之後照樣掛著。
    tray.show(true);
    wait("再掛上", &present);
    tray.notify("測試通知", "第二則，可以忽略。");
    click_notice(&tray);
    wait("點第二則", || {
        received.try_recv() == Ok(Event::Notification)
    });
    assert!(present());

    // 快捷鍵：很少人用的組合，馬上解除。
    let combo = Hotkey::parse("Ctrl+Alt+Shift+F22").unwrap();
    assert_eq!(tray.set_hotkey(Some(combo)), Ok(()));
    let other = Tray::start(events.clone()).unwrap();
    assert_eq!(other.set_hotkey(Some(combo)), Err(1409), "已經被占用");
    assert_eq!(tray.set_hotkey(None), Ok(()));
    assert_eq!(other.set_hotkey(Some(combo)), Ok(()));
    drop(other);
    // 放掉 Tray 時快捷鍵也解除了。
    assert_eq!(tray.set_hotkey(Some(combo)), Ok(()));
    assert_eq!(tray.set_hotkey(None), Ok(()));

    let window = tray.window();
    drop(tray);
    assert!(!present(), "程式結束圖示要消失");
    // SAFETY: 唯讀查詢。
    assert!(!unsafe { IsWindow(Some(HWND(window as *mut _))) }.as_bool());

    let cycle = |n: u32| {
        for i in 0..n {
            let tray = Tray::start(events.clone()).unwrap();
            tray.show(true);
            for cpu in [3.0, 40.0, 100.0] {
                tray.update(format!("CPU {cpu}%"), Some(cpu + i as f32 % 2.0));
            }
            assert_eq!(tray.set_hotkey(None), Ok(()));
            tray.show(false);
            tray.show(true);
        }
    };
    cycle(3);
    let before = resources();
    cycle(30);
    let after = resources();
    assert!(after.0 <= before.0 + 8, "GDI {before:?} -> {after:?}");
    assert!(after.1 <= before.1 + 8, "USER {before:?} -> {after:?}");
    assert!(after.2 <= before.2 + 30, "控制代碼 {before:?} -> {after:?}");
}
