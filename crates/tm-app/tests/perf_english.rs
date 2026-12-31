//! 英文畫面的效能頁：字比中文長，最小視窗也要點得到；匯出不能夾中文。

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Bounds, ElementId, Entity, Modifiers, Pixels, Size, TestAppContext,
    VisualTestContext, point, px, size,
};
use tm_app::demo::DemoSource;
use tm_app::{DataSource, Main, Options, Page};
use tm_core::fake::FakeActions;
use tm_core::i18n::{self, Lang};
use tm_core::settings::Theme;

struct App {
    main: Entity<Main>,
    cx: VisualTestContext,
}

impl App {
    fn settle(&mut self) {
        self.cx.run_until_parked();
        self.cx.update(|window, cx| window.render_frame(cx));
        self.cx.run_until_parked();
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

    fn bounds(&mut self, id: impl Into<ElementId>) -> Bounds<Pixels> {
        let id = id.into();
        self.cx.update(|window, _| window.find(id).bounds())
    }
}

fn open(cx: &mut TestAppContext, dimensions: Size<Pixels>) -> App {
    let mut source = DemoSource::new(500);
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
        actions: Arc::new(FakeActions::new()),
        elevated: false,
        security: None,
    };
    cx.background_executor.allow_parking();
    cx.update(tm_app::init);
    let mut main = None;
    let window = cx.open_window(dimensions, |window, cx| {
        let view = cx.new(|cx| Main::new(options, window, cx));
        main = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx);
    let mut app = App {
        main: main.unwrap(),
        cx,
    };
    app.cx.update(|window, _| window.activate_window());
    app.settle();
    let start = Instant::now();
    while app.cx.update(|_, cx| app.main.read(cx).snapshot.at_ms == 0) {
        assert!(start.elapsed() < Duration::from_secs(10), "背景資料逾時");
        std::thread::sleep(Duration::from_millis(5));
        app.settle();
    }
    app
}

fn chinese(text: &str) -> bool {
    text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}

#[gpui_kit::test]
fn the_smallest_english_window_keeps_the_performance_controls_reachable(cx: &mut TestAppContext) {
    let _en = i18n::pin(Lang::En);
    let smallest = size(px(640.), px(420.));
    let mut app = open(cx, smallest);
    for id in [
        "run-new",
        "copy",
        "resmon",
        "net-details",
        "view",
        "span-60",
        "span-30",
        "span-day",
        "span-week",
        "span-month",
        "span-logical",
    ] {
        let bounds = app.bounds(id);
        assert!(
            bounds.size.width > px(8.)
                && bounds.left() >= px(0.)
                && bounds.right() <= smallest.width,
            "{id} 跑到畫面外：{bounds:?}"
        );
    }
}

#[gpui_kit::test]
fn the_english_export_has_no_chinese(cx: &mut TestAppContext) {
    let _en = i18n::pin(Lang::En);
    let mut app = open(cx, size(px(1280.), px(900.)));
    app.click("span-30");
    let chart = app.bounds(("chart", 0usize));
    let at = point(
        chart.right() - chart.size.width * (30. / 1800.),
        chart.center().y,
    );
    app.cx.simulate_click(at, Modifiers::default());
    app.settle();
    assert!(app.exists("export-picked"));
    let (header, rows) = app
        .cx
        .update(|_, cx| app.main.read(cx).picked_table())
        .unwrap();
    assert_eq!(
        header,
        ["Start time", "End time", "Item", "Program", "Value"]
    );
    // 第 4 欄是程式名稱（示範資料是中文），其他欄要是英文。
    for cell in rows.iter().flat_map(|r| [&r[2], &r[4]]) {
        assert!(!chinese(cell), "{cell}");
    }
    assert!(rows.iter().any(|r| r[3] == "Whole PC"));
    assert!(app.exists("Utilization"));
}
