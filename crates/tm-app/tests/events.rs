//! 效能頁的事件時間軸。資料是假的，不讀事件記錄。

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, ElementId, Entity, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext, point, px,
};
use tm_app::demo::DemoSource;
use tm_app::views::Command;
use tm_app::{DataSource, Main, Options, Page};
use tm_core::events::{self, Events, Log};
use tm_core::fake::FakeActions;
use tm_core::settings::{Theme, UpdateSpeed};

struct App {
    actions: Arc<FakeActions>,
    main: Entity<Main>,
    cx: VisualTestContext,
}

fn now_ms() -> u64 {
    tm_app::views::now_ms()
}

fn open(cx: &mut TestAppContext, events: Events) -> App {
    let actions = Arc::new(FakeActions::new());
    actions.set_events(events);
    let mut source = DemoSource::new(20);
    source.churn_every = 0;
    let options = Options {
        source: DataSource::Demo(Box::new(source)),
        config_dir: None,
        theme: Some(Theme::Light),
        page: Some(Page::Performance),
        prefill: 120,
        sample: false,
        stats: None,
        no_activate: true,
        low_memory: false,
        actions: actions.clone(),
        elevated: false,
        security: None,
    };
    cx.background_executor.allow_parking();
    cx.update(tm_app::init);
    let mut main = None;
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Main::new(options, window, cx));
        main = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let mut app = App {
        actions,
        main: main.unwrap(),
        cx: VisualTestContext::from_window(window.into(), cx),
    };
    app.cx.update(|window, _| window.activate_window());
    app.wait_for(|app| {
        let main = app.main.clone();
        app.cx.update(|_, cx| main.read(cx).snapshot.at_ms != 0)
    });
    app
}

impl App {
    fn settle(&mut self) {
        self.cx.run_until_parked();
        self.cx.update(|window, cx| window.render_frame(cx));
        self.cx.run_until_parked();
    }

    fn wait_for(&mut self, mut ready: impl FnMut(&mut Self) -> bool) {
        let start = Instant::now();
        while !ready(self) {
            assert!(start.elapsed() < Duration::from_secs(10), "背景資料逾時");
            std::thread::sleep(Duration::from_millis(5));
            self.settle();
        }
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.cx.update(|window, cx| window.click(id, cx));
        self.settle();
    }

    fn exists(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.cx.update(|window, _| window.try_find(id).is_some())
    }

    fn picked(&mut self) -> Option<u64> {
        let main = self.main.clone();
        self.cx.update(|_, cx| main.read(cx).perf.picked)
    }

    /// 捲到清單那裡。
    fn scroll_down(&mut self) {
        self.cx.simulate_event(ScrollEvent {
            position: point(px(600.), px(400.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-500.))),
            ..Default::default()
        });
        self.settle();
    }

    fn range(&mut self, id: &'static str) {
        self.click(id);
        self.wait_for(|app| app.exists("events-remark"));
    }
}

fn task(row: &events::Row) -> bool {
    matches!(&row.what, events::Happened::Ai(a) if a.task.is_some())
}

#[gpui_kit::test]
fn the_list_follows_the_range_and_a_row_jumps_to_that_moment(cx: &mut TestAppContext) {
    let now = now_ms();
    let demo = events::demo(now, false);
    let day = demo.rows(now - 24 * 60 * 60 * 1000, now, None);
    let month = demo.rows(0, now, None);
    assert!(month.len() > day.len());
    let mut app = open(cx, demo);
    // 60 秒的圖不放清單。
    assert!(!app.exists(("event-row", 0usize)) && !app.exists("events-remark"));
    app.range("span-day");
    // 同一個編號的兩件收成一組（佔一個位置），清單最多先列 10 個。
    let grouped = day.iter().filter(|r| task(r)).count();
    let shown = (day.len() - grouped.saturating_sub(1)).min(10);
    assert!(app.exists(("event-row", shown - 1)));
    assert!(!app.exists(("event-row", shown)));
    assert!(app.exists(("chart-event", 0usize)));
    app.range("span-month");
    assert!(app.exists(("event-row", month.len().min(10) - 1)));
    assert!(app.exists(("chart-ai", 0usize)));

    app.range("span-30");
    app.scroll_down();
    app.click(("event-row", 0usize));
    assert_eq!(app.picked(), Some(day[0].first_ms));
    // 12 分鐘前 TM 只開著 2 分鐘（預先填的紀錄）。
    app.wait_for(|app| app.exists("event-gap"));
    // 60 秒的圖不畫事件記號。
    app.click("span-60");
    assert!(!app.exists(("chart-event", 0usize)) && !app.exists(("chart-ai", 0usize)));
    app.range("span-30");

    app.scroll_down();
    app.click(("event-open", 0usize));
    assert!(app.exists(("event-detail", 0usize)));
    app.scroll_down();
    app.click(("event-copy", 0usize));
    let copied = app.cx.read_from_clipboard().unwrap().text().unwrap();
    assert!(
        copied.contains("photo-editor.exe") && copied.contains("1000"),
        "{copied}"
    );
}

#[gpui_kit::test]
fn only_ten_rows_until_asked_for_all(cx: &mut TestAppContext) {
    let now = now_ms();
    let events = (0..15)
        .map(|n| events::Event {
            at_ms: now - (n + 1) * 60 * 60_000,
            what: events::Happened::ProgramCrash(format!("p{n}.exe")),
            sources: Vec::new(),
            path: None,
        })
        .collect();
    let mut app = open(cx, Events::new(events, Log::default(), Log::default()));
    app.range("span-week");
    assert!(app.exists(("event-row", 9usize)) && !app.exists(("event-row", 10usize)));
    app.scroll_down();
    app.click("events-all");
    assert!(app.exists(("event-row", 14usize)) && !app.exists("events-all"));
}

#[gpui_kit::test]
fn the_list_ends_where_the_paused_graph_ends(cx: &mut TestAppContext) {
    let mut app = open(cx, Events::default());
    let main = app.main.clone();
    let latest = app.cx.update(|_, cx| {
        main.update(cx, |m, cx| {
            m.set_speed(UpdateSpeed::Paused, cx);
            m.shown_history().latest().unwrap().at_ms
        })
    });
    std::thread::sleep(Duration::from_millis(100));
    let event = |at_ms, name: &str| events::Event {
        at_ms,
        what: events::Happened::ProgramCrash(name.into()),
        sources: Vec::new(),
        path: None,
    };
    let seen = vec![
        event(latest - 1_000, "before.exe"),
        event(latest + 50, "after.exe"),
    ];
    app.actions
        .set_events(Events::new(seen, Log::default(), Log::default()));
    app.range("span-30");
    app.wait_for(|app| app.exists(("event-row", 0usize)));
    assert!(!app.exists(("event-row", 1usize)));
}

#[gpui_kit::test]
fn nothing_recorded_partial_and_unreadable_say_different_things(cx: &mut TestAppContext) {
    let mut app = open(cx, Events::default());
    app.range("span-day");
    assert!(app.exists("events-none") && !app.exists(("events-note", 0usize)));

    let mut app = open(cx, events::demo(now_ms(), true));
    app.range("span-month");
    assert!(app.exists(("events-note", 0usize)));

    let short = Log {
        unreadable: false,
        since_ms: Some(now_ms() - 60 * 60_000),
    };
    let mut app = open(cx, Events::new(Vec::new(), short, short));
    app.range("span-day");
    assert!(app.exists("events-none-seen") && !app.exists("events-none"));

    let unreadable = Log {
        unreadable: true,
        since_ms: None,
    };
    let mut app = open(cx, Events::new(Vec::new(), unreadable, unreadable));
    app.range("span-day");
    assert!(app.exists(("events-note", 1usize)));
    assert!(
        !app.exists("events-none") && !app.exists("events-none-seen"),
        "讀不到不能說沒有問題"
    );
}

/// 事件記錄裡「剛剛」多了這幾件。
fn happen(app: &mut App, what: Vec<events::Happened>) {
    std::thread::sleep(Duration::from_millis(20));
    let at_ms = now_ms();
    let events = what
        .into_iter()
        .map(|what| events::Event {
            at_ms,
            what,
            sources: Vec::new(),
            path: None,
        })
        .collect();
    app.actions
        .set_events(Events::new(events, Log::default(), Log::default()));
}

/// 讓主視窗取幾次樣：背景讀事件、判斷、寫存證都在這之間做完。
fn check(app: &mut App) {
    let main = app.main.clone();
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(10));
        app.cx.update(|_, cx| {
            main.update(cx, |m, cx| {
                let mut snapshot = (*m.snapshot).clone();
                snapshot.at_ms = now_ms();
                m.apply_snapshot(snapshot, cx);
            });
        });
        app.settle();
    }
}

/// 存證放這個暫時的資料夾。
fn evidence(app: &mut App, name: &str) -> std::path::PathBuf {
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let main = app.main.clone();
    app.cx.update(|_, cx| {
        main.update(cx, |m, cx| m.evidence_in(folder.clone(), cx));
    });
    app.settle();
    check(app);
    folder
}

fn snapshots(app: &mut App) -> usize {
    let main = app.main.clone();
    app.cx.update(|_, cx| main.read(cx).incident_count())
}

#[gpui_kit::test]
fn ai_actions_of_one_request_are_one_group_and_can_be_shown_alone(cx: &mut TestAppContext) {
    let now = now_ms();
    let mut app = open(cx, events::demo(now, false));
    app.range("span-day");
    assert!(app.exists("events-ai-fm") && app.exists("events-ai-tm"));
    app.scroll_down();
    // 只看 FM：組裡只剩一件，不收成組。
    app.click("events-ai-fm");
    assert!(app.exists(("event-row", 0usize)) && !app.exists(("event-row", 1usize)));
    app.click("events-ai-fm");
    let position = (0..10usize)
        .find(|&i| app.exists(("event-task", i)))
        .expect("同一個編號的兩件收成一組");
    assert!(!app.exists(("event-row", position)));
    for _ in 0..4 {
        app.scroll_down();
    }
    app.click(("event-task", position));
    let inside = (0..30usize)
        .filter(|i| app.exists(("event-row", 100_000 + i)))
        .count();
    assert_eq!(inside, 2);
}

#[gpui_kit::test]
fn the_summary_lists_the_last_half_hour_and_can_be_copied_and_saved(cx: &mut TestAppContext) {
    let now = now_ms();
    let mut app = open(cx, events::demo(now, false));
    app.range("span-30");
    app.scroll_down();
    app.click("report-recent");
    app.wait_for(|app| app.exists("report-copy"));
    assert!(app.exists(("report-line", 0usize)));
    app.click("report-copy");
    let copied = app.cx.read_from_clipboard().unwrap().text().unwrap();
    assert!(copied.contains("photo-editor.exe"), "{copied}");
    let file = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("報告-{}.txt", std::process::id()));
    app.click("report-save");
    app.cx.simulate_new_path_selection(|_| Some(file.clone()));
    app.wait_for(|_| std::fs::read_to_string(&file).is_ok_and(|t| !t.is_empty()));
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(saved.contains("photo-editor.exe") && saved.contains("\r\n"));
    std::fs::remove_file(file).unwrap();
    app.click("sheet-close");
    assert!(!app.exists("sheet"));
}

#[gpui_kit::test]
fn serious_events_alert_once_and_leave_a_snapshot(cx: &mut TestAppContext) {
    let mut app = open(cx, Events::default());
    // 示範畫面有兩份。
    assert_eq!(snapshots(&mut app), 2);
    let folder = evidence(&mut app, "嚴重");
    assert_eq!(snapshots(&mut app), 0);
    happen(&mut app, vec![events::Happened::Hardware]);
    check(&mut app);
    assert!(app.exists(("alert-ignore", 0usize)));
    assert_eq!(snapshots(&mut app), 1);
    // 6 小時內的同一種不再跳。
    happen(&mut app, vec![events::Happened::Hardware]);
    check(&mut app);
    assert!(!app.exists(("alert-ignore", 1usize)));
    app.click(("alert-ignore", 0usize));
    assert!(!app.exists(("alert-ignore", 0usize)));
    std::fs::remove_dir_all(folder).unwrap();
}

/// FM 紀錄很多筆：背景整理好才出現；展開一組只先列一段，按了再多列。
#[gpui_kit::test]
fn a_large_log_is_listed_and_a_big_group_opens_in_parts(cx: &mut TestAppContext) {
    let now = now_ms();
    let events = (0..5_000_u64)
        .map(|n| events::Event {
            at_ms: now - (5_000 - n) * 1000,
            what: events::Happened::Ai(events::AiAction {
                app: events::AiApp::Fm,
                task: Some("big".into()),
                tool: "compress".into(),
                target: format!(r"D:\示範\{n}"),
                result: "done".into(),
                confirmation: "not_asked".into(),
            }),
            sources: Vec::new(),
            path: None,
        })
        .collect();
    let mut app = open(cx, Events::new(events, Log::default(), Log::default()));
    app.range("span-day");
    app.wait_for(|app| app.exists(("event-task", 0usize)));
    app.scroll_down();
    app.click(("event-task", 0usize));
    assert!(app.exists(("event-row", 100_199usize)));
    assert!(!app.exists(("event-row", 100_200usize)));
    assert!(app.exists(("events-task-all", 0usize)));
}

/// 提醒的「查看」：範圍放大到裝得下，那一列列得出來、而且在畫面裡。
#[gpui_kit::test]
fn looking_at_an_old_serious_event_widens_the_range_and_shows_its_row(cx: &mut TestAppContext) {
    const DAY: u64 = 24 * 60 * 60_000;
    let now = now_ms();
    let crash = |at_ms, name: String| events::Event {
        at_ms,
        what: events::Happened::ProgramCrash(name),
        sources: Vec::new(),
        path: None,
    };
    for (ago, span) in [(3 * DAY, 7 * DAY), (20 * DAY, 30 * DAY)] {
        let old = now - ago;
        let mut list = vec![crash(old, "old.exe".into())];
        list.extend((0..30).map(|n| crash(old + (n + 1) * 60_000, format!("p{n}.exe"))));
        let mut app = open(cx, Events::new(list, Log::default(), Log::default()));
        let main = app.main.clone();
        app.cx
            .update(|_, cx| main.update(cx, |m, cx| m.show_moment(old, cx)));
        app.settle();
        app.wait_for(|app| app.exists(("event-row", 30usize)));
        app.settle();
        app.settle();
        let (row, height) = app.cx.update(|window, _| {
            (
                window.find(("event-row", 30usize)).bounds(),
                window.viewport_size().height,
            )
        });
        assert!(row.top() > px(0.) && row.bottom() <= height, "{row:?}");
        let range = app.cx.update(|_, cx| main.read(cx).perf.range);
        assert_eq!(range.span_ms(), span);
        assert_eq!(app.picked(), Some(old));
    }
}

/// 很多筆（要放背景整理）時換篩選：整理好之前不先放上一個條件的清單；
/// 整理到一半又換了，回來的那一份不要。
#[gpui_kit::test]
fn a_new_filter_never_shows_the_previous_list(cx: &mut TestAppContext) {
    let now = now_ms();
    let mut list: Vec<events::Event> = (0..5_000_u64)
        .map(|n| events::Event {
            at_ms: now - (5_000 - n) * 1000,
            what: events::Happened::Ai(events::AiAction {
                app: events::AiApp::Fm,
                task: Some("big".into()),
                tool: "compress".into(),
                target: format!(r"D:\示範\{n}"),
                result: "done".into(),
                confirmation: "unknown".into(),
            }),
            sources: Vec::new(),
            path: None,
        })
        .collect();
    list.push(events::Event {
        at_ms: now - 6_000_000,
        what: events::Happened::ProgramCrash("a.exe".into()),
        sources: Vec::new(),
        path: None,
    });
    let mut app = open(cx, Events::new(list, Log::default(), Log::default()));
    app.range("span-day");
    app.wait_for(|app| app.exists(("event-task", 0usize)));
    app.scroll_down();
    // 按下去、畫一次、背景還沒跑：舊的那一組不能在。
    let (group, row) = app.cx.update(|window, cx| {
        window.click("events-windows", cx);
        window.render_frame(cx);
        (
            window.try_find(("event-task", 0usize)).is_some(),
            window.try_find(("event-row", 0usize)).is_some(),
        )
    });
    assert!(!group && !row, "{group} {row}");
    app.settle();
    app.wait_for(|app| app.exists(("event-row", 0usize)));
    assert!(!app.exists(("event-task", 0usize)));
    // 連按兩次（回到全部又切走）：最後停在只看 Windows 的。
    app.cx.update(|window, cx| {
        window.click("events-windows", cx);
        window.render_frame(cx);
        window.click("events-windows", cx);
        window.render_frame(cx);
    });
    app.settle();
    app.settle();
    assert!(app.exists(("event-row", 0usize)) && !app.exists(("event-task", 0usize)));
}

/// 藍屏的回報（1001）晚到、併進 41 那一列：按「查看」仍選到那一列。
#[gpui_kit::test]
fn looking_at_a_late_blue_screen_report_picks_the_merged_row(cx: &mut TestAppContext) {
    let now = now_ms();
    let (first, late) = (now - 60 * 60_000, now - 55 * 60_000);
    let crash = |at_ms, provider: &str, id| events::Event {
        at_ms,
        what: events::Happened::Crash { code: Some(0x154) },
        sources: vec![events::Source {
            provider: provider.into(),
            id: Some(id),
            message: String::new(),
        }],
        path: None,
    };
    let data = Events::new(
        vec![
            crash(first, events::KERNEL_POWER, 41),
            crash(late, events::BUGCHECK, 1001),
        ],
        Log::default(),
        Log::default(),
    );
    assert_eq!(data.events.len(), 1);
    let mut app = open(cx, data);
    let main = app.main.clone();
    app.cx
        .update(|_, cx| main.update(cx, |m, cx| m.show_moment(late, cx)));
    app.settle();
    app.wait_for(|app| app.picked() == Some(first));
    assert!(app.exists(("event-row", 0usize)));
}

/// 30 分鐘的圖上按「查看」：回報在範圍內、併進的那一筆在範圍外，範圍照那一筆放大。
/// 讀完才知道併了的也一樣。
#[gpui_kit::test]
fn a_report_merged_into_an_older_row_widens_from_half_an_hour(cx: &mut TestAppContext) {
    let now = now_ms();
    let (first, late) = (now - 45 * 60_000, now - 10 * 60_000);
    let data = || {
        let crash = |at_ms, provider: &str, id| events::Event {
            at_ms,
            what: events::Happened::Crash { code: Some(0x154) },
            sources: vec![events::Source {
                provider: provider.into(),
                id: Some(id),
                message: String::new(),
            }],
            path: None,
        };
        Events::new(
            vec![
                crash(first, events::KERNEL_POWER, 41),
                crash(late, events::BUGCHECK, 1001),
            ],
            Log::default(),
            Log::default(),
        )
    };
    for loaded in [true, false] {
        let mut app = open(cx, if loaded { data() } else { Events::default() });
        app.range("span-30");
        if !loaded {
            app.actions.set_events(data());
        }
        let main = app.main.clone();
        app.cx
            .update(|_, cx| main.update(cx, |m, cx| m.show_moment(late, cx)));
        app.settle();
        app.wait_for(|app| app.picked() == Some(first) && app.exists(("event-row", 0usize)));
        let range = app.cx.update(|_, cx| main.read(cx).perf.range);
        assert_eq!(range.span_ms(), 24 * 60 * 60_000, "loaded={loaded}");
    }
}

/// 記號很多（放背景做）時，做好之後圖上照樣有。
#[gpui_kit::test]
fn very_many_marks_still_reach_the_chart(cx: &mut TestAppContext) {
    let now = now_ms();
    let events = (0..9_000_u64)
        .map(|n| events::Event {
            at_ms: now - (9_000 - n) * 1000,
            what: events::Happened::ProgramCrash("a.exe".into()),
            sources: Vec::new(),
            path: None,
        })
        .collect();
    let mut app = open(cx, Events::new(events, Log::default(), Log::default()));
    app.range("span-day");
    app.wait_for(|app| app.exists(("chart-event", 0usize)));
}

/// 「安全」那一列展開看得到：看到什麼、為什麼、建議怎麼做。
#[gpui_kit::test]
fn a_security_row_expands_to_what_why_and_what_to_do(cx: &mut TestAppContext) {
    use tm_core::security::{Change, ChangeKind};
    let change = Change {
        at_ms: now_ms() - 60_000,
        kind: ChangeKind::Startup,
        name: "Updater".into(),
        replaced: false,
    };
    let seen = events::Event {
        at_ms: change.at_ms,
        what: events::Happened::Security(change),
        sources: Vec::new(),
        path: None,
    };
    let mut app = open(cx, Events::new(vec![seen], Log::default(), Log::default()));
    app.range("span-day");
    app.scroll_down();
    app.click(("event-open", 0usize));
    app.scroll_down();
    app.click(("event-copy", 0usize));
    let copied = app.cx.read_from_clipboard().unwrap().text().unwrap();
    for part in ["看到什麼：", "Updater", "為什麼值得看：", "建議："] {
        assert!(copied.contains(part), "{part}: {copied}");
    }
}

/// 對「反覆當機」按「別再提醒」：只忽略當機提醒，那支程式的用量提醒照舊。
#[gpui_kit::test]
fn ignoring_a_crash_loop_keeps_the_usage_alerts_of_that_program(cx: &mut TestAppContext) {
    let mut app = open(cx, Events::default());
    let folder = evidence(&mut app, "別再提醒");
    std::thread::sleep(Duration::from_millis(20));
    let now = now_ms();
    let crashes = (0..3)
        .map(|n| events::Event {
            at_ms: now - (2 - n) * 1000,
            what: events::Happened::ProgramCrash("a.exe".into()),
            sources: Vec::new(),
            path: Some(r"C:\tools\a.exe".into()),
        })
        .collect();
    app.actions
        .set_events(Events::new(crashes, Log::default(), Log::default()));
    check(&mut app);
    app.click(("alert-ignore", 0usize));
    assert!(!app.exists(("alert-ignore", 0usize)));
    let main = app.main.clone();
    app.cx.update(|window, cx| {
        main.update(cx, |m, cx| m.show_page(Page::Settings, window, cx));
    });
    app.settle();
    assert!(app.exists(("unignore-serious", 0usize)));
    assert!(!app.exists(("unignore", 0usize)));
    std::fs::remove_dir_all(folder).unwrap();
}

#[gpui_kit::test]
fn a_crash_leaves_a_snapshot_that_can_be_opened_and_cleared(cx: &mut TestAppContext) {
    let mut app = open(cx, Events::default());
    let folder = evidence(&mut app, "存證");
    happen(
        &mut app,
        vec![events::Happened::ProgramCrash("a.exe".into())],
    );
    check(&mut app);
    app.range("span-30");
    app.wait_for(|app| snapshots(app) == 1);
    app.scroll_down();
    app.scroll_down();
    app.click(("incident-open", 0usize));
    app.wait_for(|app| app.exists(("incident-program", 0usize)));
    assert!(app.exists(("incident-trigger", 0usize)));
    app.click("sheet-close");
    let main = app.main.clone();
    app.cx.update(|window, cx| {
        main.update(cx, |m, cx| m.run(Command::ClearIncidents, window, cx));
    });
    app.wait_for(|app| snapshots(app) == 0);
    std::fs::remove_dir_all(folder).unwrap();
}
