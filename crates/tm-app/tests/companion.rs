//! 主程式端的接線：取樣 → 跨日歷史與「AI 連線」。經測試專用的管道名稱，不讀任何真的清單。
#![cfg(windows)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tm_ai::client::Client;
use tm_ai::feed::Own;
use tm_ai::service::{Answer, Ask, Event};
use tm_ai::tools::Code;
use tm_app::companion::{AiState, Companion};
use tm_core::fake::FakeActions;
use tm_core::history::History;
use tm_core::{Reading, Snapshot, daylog};

fn snapshot(at_ms: u64) -> Snapshot {
    let mut perf = tm_core::PerfSample::default();
    perf.cpu.total = Reading::Value(25.0);
    Snapshot {
        at_ms,
        perf: Arc::new(perf),
        ..Snapshot::default()
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn folder(name: &str) -> PathBuf {
    let folder =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

/// 跟主畫面一樣：先放進最近 30 分鐘的紀錄，再交給背景。
fn publish(
    companion: &mut Companion,
    history: &mut History,
    at_ms: u64,
    recording: bool,
    ai: bool,
) {
    let snapshot = snapshot(at_ms);
    history.push(&snapshot);
    companion.publish(&snapshot, history, recording, ai);
}

fn history(client: &mut Client) -> Answer {
    client.ask(&Ask {
        tool: "history".to_owned(),
        args: Default::default(),
    })
}

#[test]
fn one_switch_turns_ai_on_and_off_and_history_is_recorded() {
    let folder = folder("companion");
    let pipe = format!(r"\\.\pipe\tm-app-test-{}", std::process::id());
    let mut companion = Companion::new(Some(&folder), false, Arc::new(FakeActions::new()));
    companion.use_pipe(pipe.clone());
    // 這個測試只查歷史，用不到資料來源。
    companion.use_feed(Arc::new(Own::new(Box::new(|| {
        unreachable!("歷史不需要資料來源")
    }))));
    let mut client = Client::new(Some(pipe)).unwrap();
    client.assume_running(|| true);
    let off = |answer: Answer| {
        assert!(
            matches!(
                answer,
                Answer::Error {
                    code: Code::AiOff,
                    ..
                }
            ),
            "{answer:?}"
        );
    };

    let mut seen = History::default();
    // 早兩分鐘的那筆讓跨日歷史有一個完整的分鐘可寫。
    publish(&mut companion, &mut seen, now() - 120_000, true, false);
    publish(&mut companion, &mut seen, now() - 2000, true, false);
    off(history(&mut client));

    publish(&mut companion, &mut seen, now() - 1000, true, true);
    assert!(companion.serving_ai());
    let Answer::Data(data) = history(&mut client) else {
        panic!("開了要能用");
    };
    // 打開前就在記憶體裡的秒級資料，一打開就查得到。
    assert_eq!(data["points"].as_array().unwrap().len(), 3, "{data}");
    assert_eq!(data["points"][0]["cpu_percent"], 25.0);
    let events = companion.take_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Log { refused: None, .. }))
    );

    companion.set_ai(false, &seen);
    off(history(&mut client));
    // 關掉後再打開可以接著用（舊的管道在背景收掉，需要一點時間）。
    for _ in 0..3 {
        companion.set_ai(true, &seen);
        if companion.serving_ai() {
            break;
        }
        std::thread::sleep(Duration::from_secs(6));
    }
    assert!(companion.serving_ai());
    companion.set_ai(false, &seen);

    companion.hand_over();
    let (records, warning) = daylog::read(&daylog::folder_in(&folder), 0, now()).unwrap();
    assert!(!records.is_empty(), "取樣要寫進跨日歷史");
    assert_eq!(warning, None);
    assert_eq!(companion.take_warning(), None);
    drop(companion);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn demo_data_is_neither_recorded_nor_served() {
    let folder = folder("companion-demo");
    let mut companion = Companion::new(Some(&folder), true, Arc::new(FakeActions::new()));
    publish(&mut companion, &mut History::default(), now(), true, true);
    companion.hand_over();
    assert!(!companion.serving_ai());
    assert!(!folder.exists());
}

#[test]
fn a_window_that_is_not_the_recorder_writes_nothing() {
    let folder = folder("companion-reader");
    let mut companion = Companion::new(Some(&folder), false, Arc::new(FakeActions::new()));
    publish(&mut companion, &mut History::default(), now(), false, false);
    companion.hand_over();
    assert!(!folder.exists());
}

/// 開兩個視窗：一個服務、另一個說得出來是別人在服務。
#[test]
fn a_second_window_says_another_one_is_serving() {
    let folder = folder("companion-two");
    let pipe = format!(r"\\.\pipe\tm-app-two-{}", std::process::id());
    let open = || {
        let mut companion = Companion::new(Some(&folder), false, Arc::new(FakeActions::new()));
        companion.use_pipe(pipe.clone());
        companion.use_feed(Arc::new(Own::new(Box::new(|| Box::new(Slow)))));
        companion.set_ai(true, &History::default());
        companion
    };
    let (first, second) = (open(), open());
    assert_eq!(first.ai_state(), AiState::Serving);
    assert_eq!(second.ai_state(), AiState::OtherWindow);
    let _ = std::fs::remove_dir_all(&folder);
}

/// 服務清單一直讀不完的假來源。
struct Slow;

impl tm_core::Source for Slow {
    fn snapshot(&mut self, now_ms: u64) -> Snapshot {
        snapshot(now_ms)
    }
    fn services(&mut self) -> Reading<Vec<tm_core::Service>> {
        Reading::Loading
    }
    fn startup(&mut self) -> Reading<Vec<tm_core::StartupItem>> {
        Reading::Loading
    }
    fn users(&mut self) -> Reading<Vec<tm_core::User>> {
        Reading::Unsupported
    }
    fn connections(&mut self) -> Reading<Vec<tm_core::Connection>> {
        Reading::Unsupported
    }
    fn app_history(&mut self) -> Reading<Vec<tm_core::AppHistory>> {
        Reading::Unsupported
    }
}

/// 有要求還在做的時候關視窗：不可以等它做完，管道要馬上讓給下一個視窗。
#[test]
fn closing_the_window_does_not_wait_for_ai_requests() {
    let folder = folder("companion-close");
    let pipe = format!(r"\\.\pipe\tm-app-close-{}", std::process::id());
    let open = |folder: &PathBuf| {
        let mut companion = Companion::new(Some(folder), false, Arc::new(FakeActions::new()));
        companion.use_pipe(pipe.clone());
        companion.use_feed(Arc::new(Own::new(Box::new(|| Box::new(Slow)))));
        companion.set_ai(true, &History::default());
        companion
    };
    let companion = open(&folder);
    assert!(companion.serving_ai());
    let mut client = Client::new(Some(pipe.clone())).unwrap();
    client.assume_running(|| true);
    let asking = std::thread::spawn(move || {
        client.ask(&Ask {
            tool: "services".to_owned(),
            args: Default::default(),
        })
    });
    // 暖機（約 2 秒）之後停在等清單。
    std::thread::sleep(Duration::from_secs(4));
    let start = std::time::Instant::now();
    drop(companion);
    assert!(
        start.elapsed() < Duration::from_millis(500),
        "{:?}",
        start.elapsed()
    );
    std::thread::sleep(Duration::from_millis(500));
    assert!(open(&folder).serving_ai(), "下一個視窗要接得起來");
    let _ = asking.join();
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn turning_ai_off_and_straight_back_on_never_claims_another_window() {
    let folder = folder("companion-again");
    let pipe = format!(r"\\.\pipe\tm-app-again-{}", std::process::id());
    let mut companion = Companion::new(Some(&folder), false, Arc::new(FakeActions::new()));
    companion.use_pipe(pipe);
    companion.use_feed(Arc::new(Own::new(Box::new(|| {
        unreachable!("用不到資料來源")
    }))));
    let seen = History::default();
    let woken = companion.woken();
    companion.set_ai(true, &seen);
    for _ in 0..50 {
        companion.set_ai(false, &seen);
        companion.set_ai(true, &seen);
        let start = std::time::Instant::now();
        // 舊的收完會叫醒畫面，畫面再叫一次 `set_ai`。
        while !companion.serving_ai() {
            assert_ne!(companion.ai_state(), AiState::OtherWindow);
            assert!(start.elapsed() < Duration::from_secs(2), "沒有接回來");
            if woken.try_recv().is_ok() {
                companion.set_ai(true, &seen);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
