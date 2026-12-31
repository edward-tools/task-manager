//! 效能頁的事件時間軸。資料是假的，不讀事件記錄。

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, ElementId, Entity, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext, point, px,
};
use tm_app::demo::DemoSource;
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
    assert!(app.exists(("event-row", day.len() - 1)));
    assert!(!app.exists(("event-row", day.len())));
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
