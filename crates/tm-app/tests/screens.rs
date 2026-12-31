//! 系統匣、小視窗、圖形摘要、快捷鍵、跨日歷史。系統匣用假的，不碰系統。

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, Modifiers, MouseButton, MouseDownEvent, SharedString,
    TestAppContext, VisualTestContext, point, px, size,
};
use tm_app::demo::DemoSource;
use tm_app::shell::Shell;
use tm_app::views::{Command, Device, MiniKind, Summary};
use tm_app::{DataSource, Main, Options, Page};
use tm_core::daylog::{MINUTE_MS, Minute, Program};
use tm_core::fake::FakeActions;
use tm_core::hotkey::Hotkey;
use tm_core::settings::{Settings, Store, Theme, TrayIcon};
use tm_core::timeline::Range;
use tm_win::tray::Event;

#[derive(Default)]
struct Told {
    icon: Option<bool>,
    tip: String,
    topmost: Option<bool>,
    hotkey: Option<Hotkey>,
    /// 這組快捷鍵假裝被別的程式占用。
    occupied: Option<Hotkey>,
    owner: bool,
    bar: Option<f32>,
}

#[derive(Clone, Default)]
struct FakeShell(Arc<Mutex<Told>>);

impl FakeShell {
    fn owner() -> Self {
        let shell = Self::default();
        shell.0.lock().unwrap().owner = true;
        shell
    }

    fn told(&self) -> std::sync::MutexGuard<'_, Told> {
        self.0.lock().unwrap()
    }
}

impl Shell for FakeShell {
    fn claim(&mut self) -> bool {
        self.told().owner
    }

    fn icon(&mut self, visible: bool) {
        self.told().icon = Some(visible);
    }

    fn status(&mut self, tip: String, bar: Option<f32>) {
        self.told().bar = bar;
        self.told().tip = tip;
    }

    fn topmost(&mut self, on: bool) {
        self.told().topmost = Some(on);
    }

    fn hotkey(&mut self, hotkey: Option<Hotkey>) -> Result<(), String> {
        let mut told = self.told();
        if hotkey.is_some() && told.occupied == hotkey {
            told.hotkey = None;
            return Err("這組快捷鍵已經被別的程式占用".into());
        }
        told.hotkey = hotkey;
        Ok(())
    }

    fn notify(&mut self, _: &str, _: &str) {}
}

fn folder(name: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/testdata")
        .join(format!("screens-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

struct App {
    main: Entity<Main>,
    cx: VisualTestContext,
}

fn open(cx: &mut TestAppContext, page: Page, config_dir: Option<PathBuf>) -> App {
    let mut source = DemoSource::new(50);
    source.churn_every = 0;
    let options = Options {
        source: DataSource::Demo(Box::new(source)),
        config_dir,
        theme: Some(Theme::Light),
        page: Some(page),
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
    let window = cx.open_window(size(px(1100.), px(1400.)), |window, cx| {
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
    app.wait_for(|app| app.read(|m| m.snapshot.at_ms != 0));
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
        loop {
            self.settle();
            if ready(self) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "背景資料逾時");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn read<R>(&mut self, read: impl FnOnce(&Main) -> R) -> R {
        let main = self.main.clone();
        self.cx.update(|_, cx| read(main.read(cx)))
    }

    fn update(
        &mut self,
        update: impl FnOnce(&mut Main, &mut gpui_kit::Window, &mut gpui_kit::Context<Main>),
    ) {
        let main = self.main.clone();
        self.cx
            .update(|window, cx| main.update(cx, |m, cx| update(m, window, cx)));
        self.settle();
    }

    fn run(&mut self, command: Command) {
        self.update(|m, window, cx| m.run(command, window, cx));
    }

    fn click(&mut self, id: impl Into<gpui_kit::ElementId>) {
        let id = id.into();
        self.cx.update(|window, cx| window.click(id, cx));
        self.settle();
    }

    fn exists(&mut self, id: impl Into<gpui_kit::ElementId>) -> bool {
        let id = id.into();
        self.cx.update(|window, _| window.try_find(id).is_some())
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.settle();
    }

    fn attach(&mut self, shell: &FakeShell) {
        let shell = Box::new(shell.clone());
        let (_, events) = async_channel::unbounded();
        self.update(|m, window, cx| m.attach_shell(shell, events, window, cx));
    }

    fn sample(&mut self) {
        self.update(|m, _, cx| {
            let mut snapshot = (*m.snapshot).clone();
            snapshot.at_ms += 1000;
            m.apply_snapshot(snapshot, cx);
        });
    }

    /// 小視窗的畫面。
    fn mini(&mut self) -> VisualTestContext {
        self.wait_for(|app| app.read(|m| m.mini_window().is_some()));
        let window: AnyWindowHandle = self.read(|m| m.mini_window().unwrap());
        let mut cx = VisualTestContext::from_window(window, &self.cx);
        cx.update(|window, cx| window.render_frame(cx));
        cx
    }
}

fn found(cx: &mut VisualTestContext, id: impl Into<gpui_kit::ElementId>) -> bool {
    let id = id.into();
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
}

fn saved(folder: &std::path::Path) -> Settings {
    Store::new(folder).load().unwrap().0
}

#[gpui_kit::test]
fn the_tray_icon_follows_the_setting_and_opens_the_window(cx: &mut TestAppContext) {
    let dir = folder("tray");
    let mut app = open(cx, Page::Processes, Some(dir.clone()));
    let shell = FakeShell::owner();
    app.attach(&shell);
    // 預設跟內建一樣：開著就有圖示，提示是四個數字。
    assert_eq!(shell.told().icon, Some(true));
    app.sample();
    assert!(shell.told().tip.starts_with("CPU "));
    assert!(shell.told().tip.contains("\n網路 "));

    // 右鍵選單「最上層顯示」。
    app.update(|m, w, cx| m.tray_event(Event::ToggleTopmost, w, cx));
    assert!(app.read(|m| m.settings.always_on_top));
    assert_eq!(shell.told().topmost, Some(true));
    assert!(saved(&dir).always_on_top);

    // 只在藏起來時顯示。
    app.click(Page::Settings.id());
    app.click("tray-hidden-only");
    assert!(saved(&dir).tray_only_when_hidden);
    assert_eq!(shell.told().icon, Some(false));
    app.update(|m, _, _| m.hidden = true);
    app.sample();
    assert_eq!(shell.told().icon, Some(true));
    app.update(|m, w, cx| m.tray_event(Event::Open, w, cx));
    assert!(!app.read(|m| m.hidden));
    assert_eq!(shell.told().icon, Some(false));
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn a_second_window_shows_no_second_icon(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    let shell = FakeShell::default();
    app.attach(&shell);
    app.sample();
    assert_eq!(shell.told().icon, Some(false));
    // 原本負責的視窗關了，下一次取樣就接手。
    shell.told().owner = true;
    app.sample();
    assert_eq!(shell.told().icon, Some(true));
}

#[gpui_kit::test]
fn the_hotkey_is_captured_refused_saved_and_cleared(cx: &mut TestAppContext) {
    let dir = folder("hotkey");
    let mut app = open(cx, Page::Settings, Some(dir.clone()));
    let shell = FakeShell::owner();
    app.attach(&shell);
    assert_eq!(shell.told().hotkey, None, "預設不設");

    app.click("hotkey-set");
    // 內建工作管理員的那一組不收，繼續等。
    app.keys("ctrl-shift-escape");
    assert_eq!(app.read(|m| m.settings.hotkey.clone()), None);
    assert!(app.read(|m| m.hotkey_problem.clone()).is_some());
    app.keys("ctrl-alt-t");
    assert_eq!(saved(&dir).hotkey.as_deref(), Some("Ctrl+Alt+T"));
    assert_eq!(shell.told().hotkey, Hotkey::parse("Ctrl+Alt+T"));
    // 收完就不再攔按鍵。
    app.keys("ctrl-alt-y");
    assert_eq!(saved(&dir).hotkey.as_deref(), Some("Ctrl+Alt+T"));

    // 被占用：說明，原本那組留著。
    shell.told().occupied = Hotkey::parse("Ctrl+Alt+U");
    app.click("hotkey-set");
    app.keys("ctrl-alt-u");
    assert_eq!(saved(&dir).hotkey.as_deref(), Some("Ctrl+Alt+T"));
    assert_eq!(shell.told().hotkey, Hotkey::parse("Ctrl+Alt+T"));
    assert!(
        app.read(|m| m.hotkey_problem.clone())
            .is_some_and(|p| p.contains("占用"))
    );

    app.click("hotkey-clear");
    assert_eq!(saved(&dir).hotkey, None);
    assert_eq!(shell.told().hotkey, None);
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn a_saved_hotkey_is_registered_again_after_reopening(cx: &mut TestAppContext) {
    let dir = folder("hotkey-again");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("settings.json"), r#"{"hotkey":"Ctrl+Alt+F9"}"#).unwrap();
    let mut app = open(cx, Page::Processes, Some(dir.clone()));
    let shell = FakeShell::owner();
    app.attach(&shell);
    assert_eq!(shell.told().hotkey, Hotkey::parse("Ctrl+Alt+F9"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn the_small_window_shows_chosen_items_and_remembers_them(cx: &mut TestAppContext) {
    let dir = folder("mini");
    let mut app = open(cx, Page::Performance, Some(dir.clone()));
    app.run(Command::MiniOpen);
    let mut mini = app.mini();
    for id in [
        "mini-cpu",
        "mini-memory",
        "mini-disk",
        "mini-network",
        "mini-gpu",
    ] {
        assert!(found(&mut mini, id), "{id}");
    }
    app.run(Command::MiniItem("gpu"));
    assert!(!found(&mut mini, "mini-gpu"));
    assert!(found(&mut mini, "mini-cpu"));
    assert_eq!(saved(&dir).mini.hidden, ["gpu"]);

    // 右鍵選單開得起來。
    let at = point(px(60.), px(80.));
    mini.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    mini.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    assert!(found(&mut mini, "mini-menu"));
    assert!(found(&mut mini, SharedString::from("最上層顯示")));

    // 固定最上層可以關，重開記得。
    app.run(Command::MiniPin);
    assert!(saved(&dir).mini.unpinned);

    app.run(Command::MiniClose);
    assert_eq!(app.read(|m| m.mini_kind()), None);
    assert!(app.read(|m| m.mini_window()).is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn the_small_window_can_list_busiest_and_pinned_programs(cx: &mut TestAppContext) {
    let dir = folder("mini-programs");
    let mut app = open(cx, Page::Performance, Some(dir.clone()));
    app.run(Command::MiniOpen);
    let mut mini = app.mini();
    assert!(!found(&mut mini, "mini-top-0"));
    let height = |mini: &mut VisualTestContext| {
        mini.run_until_parked();
        mini.update(|window, cx| {
            window.render_frame(cx);
            f32::from(window.bounds().size.height)
        })
    };
    let before = height(&mut mini);
    app.run(Command::MiniExtra("top"));
    found(&mut mini, "mini-top-0");
    assert_eq!(height(&mut mini), before + 88.);
    mini.simulate_resize(gpui_kit::size(gpui_kit::px(260.), gpui_kit::px(60.)));
    for id in ["mini-top-0", "mini-top-1", "mini-top-2"] {
        assert!(found(&mut mini, id), "{id}");
    }
    assert!(!found(&mut mini, "mini-top-3"));
    app.run(Command::MiniExtra("pinned"));
    assert!(found(&mut mini, "mini-pinned-0"));
    let shown = saved(&dir).mini;
    assert!(shown.top && shown.pinned);
    // 拉得比清單還矮：關掉再開一樣高，不會愈開愈高。
    mini.simulate_resize(gpui_kit::size(gpui_kit::px(260.), gpui_kit::px(150.)));
    app.run(Command::MiniClose);
    app.run(Command::MiniOpen);
    let mut mini = app.mini();
    assert_eq!(height(&mut mini), 150.);
    // 清單關掉後不會小於下限；這樣存下來的再開也一樣。
    app.run(Command::MiniExtra("top"));
    app.run(Command::MiniExtra("pinned"));
    assert!(!found(&mut mini, "mini-pinned-0"));
    assert_eq!(height(&mut mini), 130.);
    app.run(Command::MiniClose);
    app.run(Command::MiniOpen);
    let mut mini = app.mini();
    assert_eq!(height(&mut mini), 130.);
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn the_tray_bar_shows_the_chosen_number(cx: &mut TestAppContext) {
    let dir = folder("tray-icon");
    let mut app = open(cx, Page::Settings, Some(dir.clone()));
    let shell = FakeShell::owner();
    app.attach(&shell);
    let cpu = shell.told().bar;
    app.update(|m, _, cx| m.set_tray_icon(TrayIcon::Memory, cx));
    let memory = shell.told().bar;
    assert!(memory.is_some() && memory != cpu, "{cpu:?} {memory:?}");
    assert!(!shell.told().tip.contains("GPU"));
    app.update(|m, _, cx| m.set_tray_icon(TrayIcon::Gpu, cx));
    assert!(shell.told().tip.contains("\nGPU "));
    assert_eq!(saved(&dir).tray_icon, TrayIcon::Gpu);
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn closing_the_small_window_by_itself_is_noticed(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    app.run(Command::MiniOpen);
    let mut mini = app.mini();
    mini.update(|window, _| window.remove_window());
    app.wait_for(|app| app.read(|m| m.mini_kind().is_none()));
    app.run(Command::MiniOpen);
    app.mini();
}

#[gpui_kit::test]
fn graph_summary_is_only_the_chart_and_a_double_click_returns(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    app.update(|m, _, _| m.perf.device = Device::Memory);
    app.run(Command::Summary(Summary::Graph));
    assert_eq!(app.read(|m| m.mini_kind()), Some(MiniKind::Graph));
    let mut mini = app.mini();
    assert!(found(&mut mini, "summary"));
    assert!(!found(&mut mini, "mini-rows"));

    let at = point(px(150.), px(120.));
    mini.simulate_event(MouseDownEvent {
        position: at,
        button: MouseButton::Left,
        click_count: 2,
        ..Default::default()
    });
    app.wait_for(|app| app.read(|m| m.mini_kind().is_none()));
    assert_eq!(app.read(|m| m.perf.summary), Summary::Off);
    assert!(app.exists("perf-detail"));
}

/// 磁碟卡片點某一刻只列讀寫最多的程式；舊紀錄寫「當時沒記」；匯出的是那一段。
#[gpui_kit::test]
fn a_picked_moment_lists_the_programs_for_the_card_and_exports_them(cx: &mut TestAppContext) {
    let dir = folder("picked");
    write_history(&dir);
    let mut app = open(cx, Page::Performance, Some(dir.clone()));
    app.run(Command::Device(Device::Disk(0)));
    app.click("span-30");
    // 30 分鐘的圖右邊是現在：點 30 秒前。
    let chart = app
        .cx
        .update(|window, _| window.find(("chart", 0usize)).bounds());
    let at = point(
        chart.right() - chart.size.width * (30. / 1800.),
        chart.center().y,
    );
    app.cx.simulate_click(at, Modifiers::default());
    app.settle();
    assert!(app.exists("export-picked"));
    assert!(!app.exists("picked-no-data"));
    let (header, rows) = app.read(|m| m.picked_table()).unwrap();
    assert_eq!(header, ["開始時間", "結束時間", "項目", "程式", "數值"]);
    assert!(
        rows.iter()
            .any(|r| r[2] == "磁碟讀寫" && r[4].ends_with("MB/秒"))
    );
    assert!(
        rows.iter()
            .any(|r| r[2] == "網路收送" && r[4].ends_with("Mbps"))
    );
    assert!(rows.iter().any(|r| r[2] == "GPU" && r[3] == "整台電腦"));
    app.click("unpick");
    app.click("span-day");
    app.wait_for(|app| app.exists("long-since"));
    app.click_hours_ago(6.5);
    assert!(app.exists("picked-none"));
    let (_, rows) = app.read(|m| m.picked_table()).unwrap();
    assert!(
        rows.iter()
            .any(|r| r[2] == "磁碟讀寫" && r[3] == "當時沒記" && r[4] == "—")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 六到七小時前開過一小時，之後關著。
fn write_history(folder: &std::path::Path) {
    let now = tm_app::views::now_ms() / MINUTE_MS * MINUTE_MS;
    let history = folder.join("history");
    std::fs::create_dir_all(&history).unwrap();
    let mut days = std::collections::BTreeMap::<u64, String>::new();
    for ago in 360..420u64 {
        let record = Minute {
            at_ms: now - ago * MINUTE_MS,
            samples: 60,
            covered_ms: MINUTE_MS,
            cpu_percent: Some(40.0),
            top_cpu: vec![Program {
                name: "compiler.exe".into(),
                value: 31.0,
            }],
            ..Minute::default()
        };
        let day = record.at_ms / (24 * 60 * MINUTE_MS);
        let line = days.entry(day).or_default();
        line.push_str(&serde_json::to_string(&record).unwrap());
        line.push('\n');
    }
    for (day, text) in days {
        std::fs::write(history.join(format!("day-{day}.jsonl")), text).unwrap();
    }
}

impl App {
    /// 點圖上「幾小時前」的位置（24 小時範圍）。
    fn click_hours_ago(&mut self, hours: f32) {
        let chart = self
            .cx
            .update(|window, _| window.find(("chart", 0usize)).bounds());
        let at = point(
            chart.right() - chart.size.width * (hours / 24.),
            chart.center().y,
        );
        self.cx.simulate_click(at, Modifiers::default());
        self.settle();
    }
}

#[gpui_kit::test]
fn day_history_reads_the_files_and_leaves_closed_time_empty(cx: &mut TestAppContext) {
    let dir = folder("day");
    write_history(&dir);
    let mut app = open(cx, Page::Performance, Some(dir.clone()));
    app.click("span-day");
    assert_eq!(app.read(|m| m.perf.range), Range::Day);
    app.wait_for(|app| app.exists("long-since"));
    let (known, at_twelve) = app.read(|m| {
        let (_, now, line) = m.long.data.as_ref().unwrap();
        (
            line.slots.iter().flatten().count(),
            line.slot_at(now - 12 * 60 * MINUTE_MS).unwrap().1.cloned(),
        )
    });
    // 一小時的紀錄約 20 格（一格 3 分鐘），加上記憶體裡剛剛那兩分鐘；其他全空。
    assert!((19..=24).contains(&known), "{known}");
    assert_eq!(at_twelve, None, "沒開著的時段不可以是 0");

    app.click_hours_ago(12.);
    assert!(app.exists("picked-no-data"));
    // 沒有紀錄的地方沒得匯出。
    assert!(app.exists("unpick") && !app.exists("export-picked"));
    app.click_hours_ago(6.5);
    assert!(app.exists("picked"));
    assert!(!app.exists("picked-no-data"));
    let top = app.read(|m| {
        let (_, _, line) = m.long.data.as_ref().unwrap();
        let record = line.slot_at(m.perf.picked.unwrap()).unwrap().1.unwrap();
        record.top_cpu[0].name.clone()
    });
    assert_eq!(top, "compiler.exe");

    // 其他範圍與裝置都畫得出來；NPU 沒記，說明白。
    for (id, range) in [("span-week", Range::Week), ("span-month", Range::Month)] {
        app.click(id);
        app.wait_for(|app| app.read(|m| m.long.data.as_ref().is_some_and(|d| d.0 == range)));
        assert!(app.exists("long-since"));
    }
    for index in [1usize, 2, 4, 6] {
        app.click(("device", index));
        assert!(app.exists(("chart", 0usize)));
    }
    app.click(("device", 7usize));
    assert!(!app.exists(("chart", 0usize)));
    app.click("span-60");
    assert!(app.exists(("chart", 0usize)));
    // 跨日紀錄沒有分顆：按「每顆 CPU」回到 60 秒。
    app.click(("device", 0usize));
    app.click("span-week");
    app.click("span-logical");
    assert!(app.read(|m| m.perf.logical && m.perf.range == Range::Minute));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 視窗縮到最小時，五個時間範圍都還點得到。
#[gpui_kit::test]
fn the_smallest_window_keeps_every_range_reachable(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    app.cx.simulate_resize(size(px(640.), px(420.)));
    app.settle();
    for id in ["span-60", "span-30", "span-day", "span-week", "span-month"] {
        let bounds = app.cx.update(|window, _| window.find(id).bounds());
        assert!(
            bounds.right() <= px(640.) && bounds.left() >= px(0.),
            "{id}"
        );
        app.click(id);
    }
    assert_eq!(app.read(|m| m.perf.range), Range::Month);
}

#[gpui_kit::test]
fn a_refused_key_says_why_while_still_listening(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Settings, None);
    app.click("hotkey-set");
    app.keys("ctrl-shift-escape");
    let why = app
        .read(|m| m.hotkey_problem.clone())
        .expect("要有拒絕原因");
    let note = app.read(|m| m.hotkey_note());
    assert!(note.contains(why.as_ref()), "{note}");
    assert!(note.contains("Esc"), "{note}");
    // 取消之後原因不留著。
    app.keys("escape");
    assert_eq!(app.read(|m| m.hotkey_problem.clone()), None);
}

#[gpui_kit::test]
fn leaving_the_hotkey_row_stops_listening(cx: &mut TestAppContext) {
    let dir = folder("hotkey-leave");
    let mut app = open(cx, Page::Settings, Some(dir.clone()));
    let shell = FakeShell::owner();
    app.attach(&shell);
    let nothing_taken = |app: &mut App, after: &str| {
        app.keys("ctrl-alt-y");
        assert_eq!(app.read(|m| m.settings.hotkey.clone()), None, "{after}");
    };

    app.click("hotkey-set");
    app.click("search-box");
    nothing_taken(&mut app, "點搜尋框");

    app.click("hotkey-set");
    app.keys("ctrl-alt-t");
    app.click("hotkey-set");
    app.click("hotkey-clear");
    nothing_taken(&mut app, "按清除");

    app.click("hotkey-set");
    app.click(Page::Processes.id());
    nothing_taken(&mut app, "換頁");

    app.click(Page::Settings.id());
    app.click("hotkey-set");
    app.cx.deactivate_window();
    app.settle();
    app.cx.update(|window, _| window.activate_window());
    app.settle();
    nothing_taken(&mut app, "視窗失去焦點");
    std::fs::remove_dir_all(dir).unwrap();
}

/// 模擬另一個視窗存了新的快捷鍵與圖示設定。
fn save_elsewhere(dir: &std::path::Path, hotkey: Option<&str>, tray_only: bool) {
    let store = Store::new(dir);
    let base = saved(dir);
    let mut next = base.clone();
    next.hotkey = hotkey.map(str::to_owned);
    next.tray_only_when_hidden = tray_only;
    store.save_changes(&base, &next).unwrap();
}

#[gpui_kit::test]
fn the_window_taking_over_the_tray_uses_the_latest_saved_values(cx: &mut TestAppContext) {
    let dir = folder("takeover");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("settings.json"), r#"{"hotkey":"Ctrl+Alt+F9"}"#).unwrap();
    let mut app = open(cx, Page::Processes, Some(dir.clone()));
    let shell = FakeShell::default();
    app.attach(&shell);
    // 另一個視窗改完就關了。
    save_elsewhere(&dir, Some("Ctrl+Alt+F8"), true);
    shell.told().owner = true;
    app.sample();
    assert_eq!(shell.told().hotkey, Hotkey::parse("Ctrl+Alt+F8"));
    assert_eq!(shell.told().icon, Some(false));

    // 已經是負責人：別的視窗清掉，這裡也要解除。
    save_elsewhere(&dir, None, false);
    app.update(|m, w, cx| m.follow_shared_settings(w, cx));
    assert_eq!(shell.told().hotkey, None);
    assert_eq!(shell.told().icon, Some(true));
    assert_eq!(saved(&dir).hotkey, None);
    std::fs::remove_dir_all(dir).unwrap();
}

/// 設定頁不會每秒重畫：接手時換了設定，要自己重畫才看得到新值。
#[gpui_kit::test]
fn taking_over_with_new_settings_redraws_the_settings_page(cx: &mut TestAppContext) {
    let dir = folder("takeover-redraw");
    let mut app = open(cx, Page::Settings, Some(dir.clone()));
    let shell = FakeShell::default();
    app.attach(&shell);
    save_elsewhere(&dir, Some("Ctrl+Alt+F8"), false);
    let redraws = Arc::new(Mutex::new(0));
    let count = redraws.clone();
    let main = app.main.clone();
    let _watch = app
        .cx
        .update(|_, cx| cx.observe(&main, move |_, _| *count.lock().unwrap() += 1));
    app.sample();
    assert_eq!(*redraws.lock().unwrap(), 0, "取樣本身不重畫設定頁");
    shell.told().owner = true;
    app.sample();
    assert_eq!(shell.told().hotkey, Hotkey::parse("Ctrl+Alt+F8"));
    assert!(*redraws.lock().unwrap() > 0, "設定頁還停在舊的快捷鍵");
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn a_failed_registration_redraws_even_when_paused(cx: &mut TestAppContext) {
    let dir = folder("takeover-fail");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("settings.json"), r#"{"hotkey":"Ctrl+Alt+F9"}"#).unwrap();
    let mut app = open(cx, Page::Processes, Some(dir.clone()));
    let shell = FakeShell::default();
    shell.told().occupied = Hotkey::parse("Ctrl+Alt+F9");
    app.attach(&shell);
    let redraws = Arc::new(Mutex::new(0));
    let count = redraws.clone();
    let main = app.main.clone();
    let _watch = app
        .cx
        .update(|_, cx| cx.observe(&main, move |_, _| *count.lock().unwrap() += 1));
    shell.told().owner = true;
    app.cx.executor().advance_clock(Duration::from_millis(2100));
    app.settle();
    assert!(app.read(|m| m.hotkey_problem.clone()).is_some());
    assert!(*redraws.lock().unwrap() > 0, "沒有重畫就看不到原因");
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn a_history_that_cannot_be_read_is_not_retried_every_second(cx: &mut TestAppContext) {
    let dir = folder("unreadable");
    std::fs::create_dir_all(&dir).unwrap();
    // 紀錄資料夾的位置被一個檔占住：讀會失敗。
    std::fs::write(dir.join("history"), "x").unwrap();
    let mut app = open(cx, Page::Performance, Some(dir.clone()));
    app.click("span-day");
    app.wait_for(|app| app.read(|m| m.long.error.is_some()));
    // 就算現在讀得到了，也要等到重讀間隔。
    std::fs::remove_file(dir.join("history")).unwrap();
    write_history(&dir);
    for _ in 0..5 {
        app.sample();
        std::thread::sleep(Duration::from_millis(50));
        app.settle();
    }
    assert!(app.read(|m| m.long.error.is_some()), "每秒都在重試");
    // 換範圍立刻重讀，舊的錯誤不留著。
    let main = app.main.clone();
    let left = app.cx.update(|window, cx| {
        window.click("span-week", cx);
        main.read(cx).long.error.clone()
    });
    assert_eq!(left, None);
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn a_broken_old_record_file_is_mentioned_and_the_rest_still_shows(cx: &mut TestAppContext) {
    let dir = folder("broken-old");
    write_history(&dir);
    let old = tm_app::views::now_ms() / (24 * 60 * MINUTE_MS) - 3;
    std::fs::write(
        dir.join("history").join(format!("day-{old}.jsonl")),
        "壞掉了\n",
    )
    .unwrap();
    let mut app = open(cx, Page::Performance, Some(dir.clone()));
    app.click("span-week");
    app.wait_for(|app| app.exists("long-since"));
    assert!(app.exists("long-warning"));
    assert!(app.exists(("chart", 0usize)));
    assert!(app.read(|m| {
        let (_, _, line) = m.long.data.as_ref().unwrap();
        line.slots.iter().flatten().count() >= 3
    }));
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn the_pin_setting_reaches_the_open_small_window(cx: &mut TestAppContext) {
    let dir = folder("pin");
    let mut app = open(cx, Page::Settings, Some(dir.clone()));
    app.run(Command::MiniOpen);
    app.mini();
    let on_top = |app: &mut App| {
        let main = app.main.clone();
        app.cx.update(|_, cx| main.read(cx).mini_on_top(cx))
    };
    assert_eq!(on_top(&mut app), Some(true));
    app.click("mini-pinned");
    assert!(saved(&dir).mini.unpinned);
    assert_eq!(on_top(&mut app), Some(false));
    app.click("mini-pinned");
    assert_eq!(on_top(&mut app), Some(true));
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn a_moved_small_window_is_remembered_when_closed_at_once(cx: &mut TestAppContext) {
    let dir = folder("mini-place");
    let mut app = open(cx, Page::Performance, Some(dir.clone()));
    let resize = |app: &mut App, width: f32| {
        let mini = app.mini();
        mini.simulate_resize(size(px(width), px(300.)));
        mini.run_until_parked();
        mini
    };
    // 不推進測試時鐘：延後的存檔還沒跑就關掉。
    app.run(Command::MiniOpen);
    resize(&mut app, 333.);
    app.run(Command::MiniClose);
    assert_eq!(saved(&dir).mini.place.map(|p| p.width), Some(333));

    // 自己關掉（Alt+F4）。
    app.run(Command::MiniOpen);
    let mut mini = resize(&mut app, 344.);
    mini.update(|window, _| window.remove_window());
    app.wait_for(|app| app.read(|m| m.mini_kind().is_none()));
    assert_eq!(saved(&dir).mini.place.map(|p| p.width), Some(344));

    // 圖形摘要點兩下回主視窗。
    app.run(Command::Summary(Summary::Graph));
    resize(&mut app, 355.);
    app.run(Command::Summary(Summary::Off));
    assert_eq!(saved(&dir).mini.graph_place.map(|p| p.width), Some(355));

    // 結束程式。
    app.run(Command::MiniOpen);
    resize(&mut app, 366.);
    cx.quit();
    assert_eq!(saved(&dir).mini.place.map(|p| p.width), Some(366));
    std::fs::remove_dir_all(dir).unwrap();
}
