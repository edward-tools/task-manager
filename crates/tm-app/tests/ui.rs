//! 在 GPUI 測試視窗裡用鍵盤與滑鼠操作整個畫面。資料是假的，不碰系統。

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Bounds, Entity, Modifiers, MouseButton, Pixels, ScrollDelta, ScrollEvent,
    SharedString, TestAppContext, VisualTestContext, point, px, size,
};
use tm_app::demo::DemoSource;
use tm_app::ui::table::{DataTable, RowKey};
use tm_app::views::{Command, Device, Summary};
use tm_app::{DataSource, Main, Options, Page};
use tm_core::action::{Action, ActionError, ServiceOp, SessionOp, WindowOp};
use tm_core::fake::FakeActions;
use tm_core::settings::{CpuGraph, Settings, Store, Theme, UpdateSpeed};
use tm_core::timeline::Range;
use tm_core::{
    AppHistory, AppHistorySample, Category, Connection, HistoryKind, ProcessKey, Reading, Service,
    Snapshot, Source, StartupItem, User,
};

struct App {
    main: Entity<Main>,
    cx: VisualTestContext,
    /// 假的動作：記下畫面叫了什麼。
    actions: Arc<FakeActions>,
    /// 開啟時那幾份背景取樣已經收完。
    quieted: bool,
}

fn config(name: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/testdata")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn open(cx: &mut TestAppContext, page: Page, config_dir: Option<PathBuf>) -> App {
    open_sized(cx, page, config_dir, None)
}

fn open_sized(
    cx: &mut TestAppContext,
    page: Page,
    config_dir: Option<PathBuf>,
    dimensions: Option<gpui_kit::Size<Pixels>>,
) -> App {
    let actions = Arc::new(FakeActions::new());
    let mut source = DemoSource::new(500);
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
        actions: actions.clone(),
        elevated: false,
        security: None,
    };
    let mut app = open_window(cx, options, dimensions);
    app.actions = actions;
    app.wait_for(|app| app.read(|m, _| m.snapshot.at_ms != 0));
    if matches!(
        page,
        Page::AppHistory | Page::Startup | Page::Users | Page::Services | Page::Connections
    ) {
        app.wait_for(|app| app.rows() > 0);
    }
    app
}

fn open_with(cx: &mut TestAppContext, options: Options) -> App {
    open_window(cx, options, None)
}

fn open_window(
    cx: &mut TestAppContext,
    options: Options,
    dimensions: Option<gpui_kit::Size<Pixels>>,
) -> App {
    // 允許真實背景執行緒喚醒 GPUI 測試排程器。
    cx.background_executor.allow_parking();
    cx.update(tm_app::init);
    let mut main = None;
    let build = |window: &mut gpui_kit::Window,
                 cx: &mut gpui_kit::Context<gpui_kit::base::Root>| {
        let view = cx.new(|cx| Main::new(options, window, cx));
        main = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    };
    let window = match dimensions {
        Some(dimensions) => cx.open_window(dimensions, build),
        None => cx.add_window(build),
    };
    let cx = VisualTestContext::from_window(window.into(), cx);
    let mut app = App {
        main: main.unwrap(),
        cx,
        actions: Arc::default(),
        quieted: false,
    };
    app.cx.update(|window, _| window.activate_window());
    app.settle();
    app
}

impl App {
    fn wait_for(&mut self, mut ready: impl FnMut(&mut Self) -> bool) {
        let start = Instant::now();
        while !ready(self) {
            assert!(start.elapsed() < Duration::from_secs(10), "背景資料逾時");
            std::thread::sleep(Duration::from_millis(5));
            self.settle();
        }
    }

    fn settle(&mut self) {
        self.cx.run_until_parked();
        self.cx.update(|window, cx| window.render_frame(cx));
        self.cx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.settle();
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

    fn read<R>(&mut self, read: impl FnOnce(&Main, &gpui_kit::App) -> R) -> R {
        let main = self.main.clone();
        self.cx.update(|_, cx| read(main.read(cx), cx))
    }

    fn table(&mut self) -> Entity<DataTable> {
        self.read(|main, _| main.table().unwrap())
    }

    fn rows(&mut self) -> usize {
        let table = self.table();
        self.cx.update(|_, cx| table.read(cx).rows.len())
    }

    /// 某一欄目前前幾列的字。
    fn column(&mut self, id: &'static str, count: usize) -> Vec<String> {
        let table = self.table();
        self.cx.update(|_, cx| {
            let table = table.read(cx);
            (0..count.min(table.rows.len()))
                .map(|row| table.cell(row, id).text.to_string())
                .collect()
        })
    }

    fn selected(&mut self) -> usize {
        let table = self.table();
        self.cx.update(|_, cx| table.read(cx).selection.len())
    }

    fn cursor(&mut self) -> Option<RowKey> {
        let table = self.table();
        self.cx
            .update(|_, cx| table.read(cx).selection.cursor().cloned())
    }

    fn bounds(&mut self, id: impl Into<gpui_kit::ElementId>) -> Bounds<Pixels> {
        self.cx.update(|window, _| window.find(id).bounds())
    }

    fn right_click(&mut self, id: impl Into<gpui_kit::ElementId>) {
        let center = self.bounds(id).center();
        self.cx
            .simulate_mouse_down(center, MouseButton::Right, Modifiers::default());
        self.cx
            .simulate_mouse_up(center, MouseButton::Right, Modifiers::default());
        self.settle();
    }

    fn wheel(&mut self, x: f32, y: f32) {
        let body = self.bounds("header-name");
        self.cx.simulate_event(ScrollEvent {
            position: point(body.center().x, body.bottom() + px(80.)),
            delta: ScrollDelta::Pixels(point(px(x), px(y))),
            ..Default::default()
        });
        self.settle();
    }

    /// 等背景不會再自己送資料來，塞進去的才不會被蓋掉。開啟時畫面要求的那一份最晚
    /// 半秒後才到；按 F5 等到之後取的那一份回來，前面的就都收完了。做兩次：第一次等到的
    /// 可能是先前那一份，F5 的還在路上。
    fn quiet(&mut self) {
        for _ in 0..2 {
            let at = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as u64;
            let main = self.main.clone();
            self.cx
                .update(|_, cx| main.update(cx, |m, cx| m.refresh_now(cx)));
            self.wait_for(|app| app.read(|m, _| m.snapshot.at_ms >= at));
        }
        self.quieted = true;
    }

    fn sample(&mut self, update: impl FnOnce(&mut Snapshot)) {
        if !self.quieted {
            self.quiet();
        }
        let main = self.main.clone();
        self.cx.update(|_, cx| {
            main.update(cx, |m, cx| {
                let mut snapshot = (*m.snapshot).clone();
                snapshot.at_ms += 1000;
                update(&mut snapshot);
                m.apply_snapshot(snapshot, cx);
            });
        });
        self.settle();
    }

    fn speed(&mut self, speed: UpdateSpeed) {
        let main = self.main.clone();
        self.cx.update(|_, cx| {
            main.update(cx, |main, cx| main.set_speed(speed, cx));
        });
        self.settle();
    }

    fn run(&mut self, command: Command) {
        let main = self.main.clone();
        self.cx.update(|window, cx| {
            main.update(cx, |main, cx| main.run(command, window, cx));
        });
        self.settle();
    }

    /// 詳細資料取消合併，一個程序一列。
    fn ungroup(&mut self) {
        self.run(Command::GroupByImage);
    }

    /// 某一欄整欄的字。
    fn all(&mut self, id: &'static str) -> Vec<String> {
        let count = self.rows();
        self.column(id, count)
    }

    fn search(&mut self, text: &str) {
        let main = self.main.clone();
        self.cx.update(|window, cx| {
            main.update(cx, |main, cx| main.set_search(text, window, cx));
        });
        self.settle();
    }
}

#[gpui_kit::test]
fn one_line_says_why_it_is_slow_and_leads_there(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    let busy = |percent: f32| {
        move |snapshot: &mut Snapshot| {
            Arc::make_mut(&mut snapshot.perf).cpu.total = Reading::Value(percent);
        }
    };
    for _ in 0..3 {
        app.sample(busy(99.0));
    }
    assert!(!app.exists("slow-go"), "短暫衝高就出現");
    for _ in 0..30 {
        if app.exists("slow-go") {
            break;
        }
        app.sample(busy(99.0));
    }
    assert!(app.exists("slow-go"));
    app.click("settings");
    assert!(!app.exists("slow-go"), "只放在處理程序頁與效能頁");
    app.click("processes");
    // 背景的示範取樣時間比塞進去的早，插進來會讓判斷重來：補到那一行在為止。
    for _ in 0..30 {
        if app.exists("slow-go") {
            break;
        }
        app.sample(busy(99.0));
    }
    app.click("slow-go");
    assert_eq!(app.read(|m, _| m.page), Page::Processes);
    assert_eq!(app.selected(), 1, "跳到占最多的程式");
    app.click("performance");
    for _ in 0..8 {
        app.sample(busy(1.0));
    }
    assert!(!app.exists("slow-go"));
}

#[gpui_kit::test]
fn a_program_curve_opens_pins_to_the_top_and_is_remembered(cx: &mut TestAppContext) {
    let dir = config("curve");
    let mut app = open(cx, Page::Processes, Some(dir.clone()));
    app.quiet();
    // 背景程序裡挑一個有路徑的，釘住後要跳到所有分類上面。
    let (key, path) = app.read(|m, _| {
        m.snapshot
            .processes
            .iter()
            .rev()
            .find_map(|p| {
                let path = p.info.path.get()?.to_lowercase();
                (p.info.category == Category::Background).then_some((p.key, path))
            })
            .unwrap()
    });
    assert!(!app.exists("curve-pin"));
    app.run(Command::ShowCurve(key));
    assert!(app.exists("curve-pin") && app.exists("curve-close"));
    app.click("curve-pin");
    let saved = Store::new(&dir).load().unwrap().0;
    assert_eq!(saved.pinned, std::slice::from_ref(&path));
    let table = app.table();
    let first = app.cx.update(|_, cx| table.read(cx).rows[0].key.clone());
    let RowKey::Process(first) = first else {
        panic!("釘住的沒有排最上面：{first:?}");
    };
    let top = app.read(|m, _| {
        let p = m
            .snapshot
            .processes
            .iter()
            .find(|p| p.key == first)
            .unwrap();
        p.info.path.get().unwrap().to_lowercase()
    });
    assert_eq!(top, path);
    app.click("curve-close");
    assert!(!app.exists("curve-pin"));
    app.run(Command::ShowCurve(key));
    app.click("curve-pin");
    assert!(Store::new(&dir).load().unwrap().0.pinned.is_empty());
}

/// 示範資料裡 Chrome 的路徑。
const PINNED_DEMO: &str = r#"{"pinned":["c:\\program files\\google chrome\\chrome.exe"]}"#;

#[gpui_kit::test]
fn a_pinned_program_leads_the_details_page_and_its_group_opens_curves(cx: &mut TestAppContext) {
    let dir = config("pin-details");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("settings.json"), PINNED_DEMO).unwrap();
    let mut app = open(cx, Page::Details, Some(dir));
    app.quiet();
    let table = app.table();
    let first = app.cx.update(|_, cx| table.read(cx).rows[0].key.clone());
    assert!(
        matches!(&first, RowKey::Image(name) if name.eq_ignore_ascii_case("chrome.exe")),
        "{first:?}"
    );
    app.right_click(("row", 0usize));
    app.click(SharedString::from("看這個程式的曲線"));
    assert!(app.exists("curve-close"));
}

#[gpui_kit::test]
fn a_pinned_program_can_be_removed_in_settings(cx: &mut TestAppContext) {
    let dir = config("unpin");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("settings.json"), PINNED_DEMO).unwrap();
    let tall = gpui_kit::size(px(1294.), px(3000.));
    let mut app = open_sized(cx, Page::Settings, Some(dir.clone()), Some(tall));
    app.click(("unpin", 0usize));
    assert!(Store::new(&dir).load().unwrap().0.pinned.is_empty());
    assert!(!app.exists(("unpin", 0usize)));
}

#[gpui_kit::test]
fn pinning_while_ctrl_holds_the_screen_keeps_the_points_recorded_meanwhile(
    cx: &mut TestAppContext,
) {
    let dir = config("frozen-pin");
    let mut app = open(cx, Page::Processes, Some(dir));
    app.quiet();
    let key = app.read(|m, _| {
        m.snapshot
            .processes
            .iter()
            .find(|p| p.info.path.get().is_some())
            .unwrap()
            .key
    });
    app.run(Command::ShowCurve(key));
    app.cx.simulate_modifiers_change(Modifiers::control());
    for _ in 0..3 {
        app.sample(|_| {});
    }
    let points = |app: &mut App| {
        app.read(|m, _| {
            let curves = m.companion.curves.lock().unwrap();
            let who = tm_core::curves::Who::of(
                m.snapshot.processes.iter().find(|p| p.key == key).unwrap(),
            );
            curves.samples(&who).map(|s| s.at_ms).collect::<Vec<_>>()
        })
    };
    let before = points(&mut app);
    app.click("curve-pin");
    let after = points(&mut app);
    assert!(after.len() >= before.len(), "{before:?} {after:?}");
    assert_eq!(after.last(), before.last());
}

#[gpui_kit::test]
fn every_page_renders(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    for &page in Page::ALL {
        app.click(page.id());
        assert_eq!(app.read(|m, _| m.page), page);
    }
    app.keys("ctrl-tab");
    assert_eq!(app.read(|m, _| m.page), Page::Processes);
}

#[gpui_kit::test]
fn sort_by_header_and_group_collapse(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    assert!(app.column("name", 1)[0].starts_with("應用程式 ("));
    let before = app.rows();
    app.click("header-cpu");
    let top: Vec<f32> = app
        .column("cpu", 4)
        .iter()
        .skip(1)
        .map(|t| t.trim_end_matches('%').parse().unwrap())
        .collect();
    assert!(top[0] >= top[1] && top[1] >= top[2], "{top:?}");
    app.click(("chevron", 0usize));
    assert!(app.rows() < before);
    app.click(("chevron", 0usize));
    assert_eq!(app.rows(), before);
}

#[gpui_kit::test]
fn keyboard_selection_and_end_task(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Details, None);
    app.ungroup();
    assert_eq!(app.rows(), 500);
    app.keys("down shift-down shift-down");
    assert_eq!(app.selected(), 3);
    app.keys("escape end");
    assert_eq!(app.selected(), 1);
    app.keys("ctrl-a");
    assert_eq!(app.selected(), 500);
    app.keys("escape");
    app.search("notepad");
    assert_eq!(app.rows(), 1);
    // 搜尋框沒有焦點，Delete 在清單上。
    app.keys("down delete");
    app.search("");
    app.wait_for(|app| app.rows() == 499);
    assert_eq!(app.rows(), 499);
}

#[gpui_kit::test]
fn system_process_warns_and_defaults_to_cancel(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Details, None);
    app.ungroup();
    app.search("lsass");
    let count = app.rows();
    app.keys("down delete");
    assert!(app.exists("dialog"));
    app.keys("enter");
    assert!(!app.exists("dialog"));
    assert_eq!(app.rows(), count);
    app.keys("delete");
    app.click("dialog-ok");
    app.wait_for(|app| app.rows() == count - 1);
    assert_eq!(app.rows(), count - 1);
}

#[gpui_kit::test]
fn search_by_port_and_empty_result(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    app.search(":8188");
    assert!(
        app.column("name", 5)
            .iter()
            .any(|n| n.starts_with("ComfyUI"))
    );
    app.search("找不到的東西");
    assert!(app.exists("no-results"));
    app.click("reset-filter");
    assert!(!app.exists("no-results"));
}

#[gpui_kit::test]
fn missing_values_are_dashes(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Details, None);
    app.ungroup();
    app.search("lsass");
    let table = app.table();
    app.cx.update(|_, cx| {
        let cell = table.read(cx).cell(0, "cmdline");
        assert_eq!(cell.text.as_ref(), "—");
        assert_eq!(cell.missing, Some("需要系統管理員權限"));
    });
}

#[gpui_kit::test]
fn columns_hide_move_and_are_remembered(cx: &mut TestAppContext) {
    let dir = config("columns");
    let mut app = open(cx, Page::Processes, Some(dir.clone()));
    let table = app.table();
    app.cx.update(|_, cx| {
        table.update(cx, |table, cx| {
            table.toggle_column("disk", cx);
            table.toggle_column("pid", cx);
            table.shift_column("memory", -1, cx);
        });
    });
    app.settle();
    assert!(!app.exists("header-disk"));
    assert!(app.exists("header-pid"));
    let saved = Store::new(&dir).load().unwrap().0;
    let columns = &saved.tables["processes"].columns;
    let at = |id: &str| columns.iter().position(|c| c.id == id).unwrap();
    assert!(at("memory") < at("cpu"));
    assert!(!columns[at("disk")].visible);
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
fn tree_view_has_totals(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    app.click("view");
    assert!(app.exists("context-menu"));
    app.click(gpui_kit::SharedString::from("樹狀檢視"));
    assert!(app.read(|m, _| m.settings.tree_view));
    let table = app.table();
    app.cx.update(|_, cx| {
        let table = table.read(cx);
        assert!(table.rows.iter().all(|r| !r.group));
        assert!(table.rows.iter().any(|r| r.depth > 0));
    });
}

#[gpui_kit::test]
fn context_menu_and_go_to_details(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    app.keys("down down");
    app.keys("shift-f10");
    assert!(app.exists("context-menu"));
    app.click(gpui_kit::SharedString::from("移至詳細資料"));
    assert_eq!(app.read(|m, _| m.page), Page::Details);
    assert_eq!(app.selected(), 1);
    let table = app.table();
    app.cx.update(|_, cx| {
        assert!(matches!(
            table.read(cx).selection.cursor(),
            Some(RowKey::Process(_))
        ));
    });
}

#[gpui_kit::test]
fn performance_devices_and_look_back(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    for (index, expected) in [
        (1usize, Device::Memory),
        (2, Device::Disk(0)),
        (4, Device::Network(1)),
        (6, Device::Gpu(0)),
        (7, Device::Npu(0)),
        (0, Device::Cpu),
    ] {
        app.click(("device", index));
        assert_eq!(app.read(|m, _| m.perf.device), expected);
    }
    app.click("span-30");
    app.click(("chart", 0usize));
    assert!(app.read(|m, _| m.perf.picked.is_some()));
    assert!(app.exists("picked"));
}

#[gpui_kit::test]
fn clicking_a_top_program_selects_its_row_on_the_processes_page(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    assert!(app.exists(("top", 4usize)));
    // 之前收起來的分組也要打開。
    app.run(Command::ExpandAll(false));
    app.click(("top", 0usize));
    assert_eq!(app.read(|m, _| m.page), Page::Processes);
    assert!(matches!(app.cursor(), Some(RowKey::Process(_))));
    assert_eq!(app.selected(), 1);
}

#[gpui_kit::test]
fn the_per_processor_segment_toggles_without_leaving_the_time_range(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    app.click("span-30");
    app.click("span-logical");
    assert!(app.read(|m, _| m.perf.logical && m.perf.range == Range::HalfHour));
    assert!(app.exists(("core", 0usize)));
    app.click("span-logical");
    assert!(app.read(|m, _| !m.perf.logical && m.perf.range == Range::HalfHour));
}

/// 視窗縮到最小（640×420）時，每一頁的命令按鈕與效能頁的分段切換都還在畫面裡、點得到。
#[gpui_kit::test]
fn the_smallest_window_keeps_every_button_reachable(cx: &mut TestAppContext) {
    let smallest = gpui_kit::size(gpui_kit::px(640.), gpui_kit::px(420.));
    let pages: [(Page, &[&str]); 5] = [
        (
            Page::Processes,
            &[
                "run-new",
                "file-users",
                "end-task",
                "restart",
                "efficiency",
                "export",
                "view",
            ],
        ),
        (
            Page::Services,
            &[
                "run-new",
                "start",
                "stop",
                "restart",
                "open-services",
                "export",
            ],
        ),
        (
            Page::Startup,
            &[
                "run-new",
                "enable",
                "disable",
                "reveal",
                "search-online",
                "properties",
                "export",
            ],
        ),
        (
            Page::Performance,
            &["run-new", "view", "span-60", "span-30", "span-logical"],
        ),
        (Page::Settings, &["speed-Normal", "theme-System"]),
    ];
    for (page, ids) in pages {
        let mut app = open_sized(cx, page, None, Some(smallest));
        for &id in ids {
            let bounds = app.bounds(id);
            assert!(
                bounds.size.width > gpui_kit::px(8.)
                    && bounds.left() >= gpui_kit::px(0.)
                    && bounds.right() <= smallest.width,
                "{page:?} 的 {id} 跑到畫面外：{bounds:?}"
            );
        }
    }
}

#[gpui_kit::test]
fn hidden_window_keeps_history_without_repaint(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    app.quiet();
    let main = app.main.clone();
    let mut source = DemoSource::new(500);
    let (renders, points) = app.read(|m, _| (m.renders, m.history.len()));
    app.cx.update(|_, cx| {
        main.update(cx, |main, cx| {
            main.set_visible(false, cx);
            let at = main.snapshot.at_ms + 1000;
            main.apply_snapshot(source.snapshot(at), cx);
        });
    });
    app.cx.run_until_parked();
    let (after, more) = app.read(|m, _| (m.renders, m.history.len()));
    assert_eq!(after, renders);
    assert_eq!(more, points + 1);
}

#[gpui_kit::test]
fn logical_processors_from_menus_and_remembered(cx: &mut TestAppContext) {
    let dir = config("logical");
    let mut app = open(cx, Page::Performance, Some(dir.clone()));
    app.click("view");
    app.click(gpui_kit::SharedString::from("將圖表變更為：邏輯處理器"));
    assert!(app.read(|m, _| m.perf.logical));
    assert!(app.exists(("core", 31usize)));
    assert_eq!(
        Store::new(&dir).load().unwrap().0.cpu_graph,
        CpuGraph::Logical
    );
    app.cx
        .update(|window, cx| window.right_click("perf-detail", cx));
    app.settle();
    app.click(gpui_kit::SharedString::from("將圖表變更為：整體使用率"));
    assert!(!app.read(|m, _| m.perf.logical));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
fn every_logical_processor_gets_a_cell(cx: &mut TestAppContext) {
    let dir = config("many-cores");
    let store = Store::new(&dir);
    let settings = tm_core::settings::Settings {
        cpu_graph: CpuGraph::Logical,
        ..Default::default()
    };
    store.save(&settings).unwrap();
    let mut app = open(cx, Page::Performance, Some(dir.clone()));
    assert!(app.read(|m, _| m.perf.logical));
    app.quiet();
    let main = app.main.clone();
    let mut source = DemoSource::new(10);
    app.cx.update(|_, cx| {
        main.update(cx, |main, cx| {
            let mut snapshot = source.snapshot(main.snapshot.at_ms + 1000);
            let mut hardware = (*snapshot.hardware).clone();
            hardware.logical = 384;
            snapshot.hardware = std::sync::Arc::new(hardware);
            main.apply_snapshot(snapshot, cx);
        });
    });
    app.settle();
    assert!(app.exists(("core", 383usize)));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
fn details_merge_same_image_and_keep_expansion(cx: &mut TestAppContext) {
    let dir = config("by-image");
    let mut app = open(cx, Page::Details, Some(dir.clone()));
    let grouped = app.rows();
    assert!(grouped < 100, "{grouped}");
    app.search("chrome.exe");
    // 搜尋時自動展開：一列合成加 23 個程序。
    assert_eq!(app.rows(), 24);
    app.search("");
    assert_eq!(app.rows(), grouped);

    app.click("header-memory");
    app.search("chrome.exe");
    app.keys("down");
    assert_eq!(app.column("image", 1)[0], "chrome.exe (23)");
    assert_eq!(app.column("pid", 1)[0], "");
    assert_eq!(app.column("user", 1)[0], "demo");
    // 合成列代表整組：23 個都是對象；這裡在 Windows 的確認視窗按「否」，什麼都不變。
    assert_eq!(app.read(|m, cx| m.targets(cx).len()), 23);
    app.actions.answer_with(|_| Err(ActionError::Cancelled));
    app.keys("delete");
    assert_eq!(app.actions.performed().len(), 1);
    assert_eq!(app.rows(), 24);
    assert!(app.read(|m, _| m.notice.is_none()));
    app.search("");

    let at = app
        .all("image")
        .iter()
        .position(|t| t == "chrome.exe (23)")
        .unwrap();
    app.click(("chevron", at));
    assert_eq!(app.rows(), grouped + 23);
    app.click("header-cpu");
    app.quiet();
    let main = app.main.clone();
    let mut source = DemoSource::new(500);
    app.cx.update(|_, cx| {
        main.update(cx, |main, cx| {
            let next = source.snapshot(main.snapshot.at_ms + 1000);
            main.apply_snapshot(next, cx);
        });
    });
    app.settle();
    assert_eq!(app.rows(), grouped + 23);

    // 左右鍵收合、展開。
    let table = app.table();
    let key = RowKey::Image("chrome.exe".into());
    app.cx.update(|window, cx| {
        table.update(cx, |table, cx| {
            let order: Vec<RowKey> = table.rows.iter().map(|r| r.key.clone()).collect();
            table.selection.click(key.clone(), false, false, &order);
            window.focus(&table.focus, cx);
        });
    });
    app.keys("left");
    assert_eq!(app.rows(), grouped);
    app.keys("right");
    assert_eq!(app.rows(), grouped + 23);
    app.run(Command::ExpandAll(false));
    assert_eq!(app.rows(), grouped);
    app.run(Command::ExpandAll(true));
    assert!(app.rows() > 500);

    app.click("view");
    app.click(gpui_kit::SharedString::from("依檔名分組"));
    assert_eq!(app.rows(), 500);
    assert!(Store::new(&dir).load().unwrap().0.details_ungrouped);
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
fn processes_page_marks_efficiency_and_opens_windows_and_services(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    let names = app.all("name");
    let at = |prefix: &str| names.iter().position(|n| n.starts_with(prefix)).unwrap();
    let edge = at("Microsoft Edge (15)");
    let notepad = at("記事本");
    let table = app.table();
    let (leaf, plain, expander, gpu) = app.cx.update(|_, cx| {
        let table = table.read(cx);
        (
            table.cell(edge, "status").leaf,
            table.cell(notepad, "status").leaf,
            table.rows[notepad].expander,
            table.cell(notepad, "gpu").text.to_string(),
        )
    });
    // 收起來的那列也有葉子。
    assert!(leaf);
    assert!(!plain);
    assert!(app.exists(("leaf", edge)));
    // 只有一個程序、但有視窗：也能展開。
    assert_eq!(expander, Some(false));
    assert!(gpu == "0%" || !gpu.starts_with("0.0"), "{gpu}");
    let before = app.rows();
    app.click(("chevron", notepad));
    assert_eq!(app.rows(), before + 1);
    assert_eq!(
        app.column("name", notepad + 2)[notepad + 1],
        "未命名 - 記事本"
    );
    app.search("svchost");
    let all = app.all("name");
    let host = all.iter().position(|n| n.starts_with("服務主機")).unwrap();
    let count = app.rows();
    app.click(("chevron", host));
    assert!(app.rows() > count);
}

#[gpui_kit::test]
fn icons_are_uploaded_once(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    // 六張假圖示，幾百列共用。
    let count = app.read(|m, _| m.icons.len());
    assert!((1..=6).contains(&count), "{count}");
    let table = app.table();
    app.cx.update(|_, cx| {
        assert!(table.read(cx).rows.iter().any(|r| r.image.is_some()));
    });
}

#[gpui_kit::test]
fn users_expand_into_their_processes(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Users, None);
    assert_eq!(app.rows(), 1);
    app.click(("chevron", 0usize));
    assert!(app.rows() > 100);
    let table = app.table();
    app.cx.update(|_, cx| {
        assert!(table.read(cx).rows[1].image.is_some());
    });
    app.click(("chevron", 0usize));
    assert_eq!(app.rows(), 1);
}

struct Fixture {
    demo: DemoSource,
    delay: Duration,
    calls: mpsc::Sender<&'static str>,
    revision: Arc<AtomicUsize>,
    owner: Option<ProcessKey>,
}

impl Fixture {
    fn call(&self, name: &'static str) -> usize {
        let revision = self.revision.load(Ordering::SeqCst);
        let _ = self.calls.send(name);
        std::thread::sleep(self.delay);
        revision
    }
}

impl Source for Fixture {
    fn snapshot(&mut self, now_ms: u64) -> Snapshot {
        let revision = self.call("snapshot");
        let mut snapshot = self.demo.snapshot(now_ms);
        let process = &mut snapshot.processes[0];
        let owner = *self.owner.get_or_insert(process.key);
        process.key.created = owner.created + u64::from(revision >= 2);
        Arc::make_mut(&mut process.info).name = if revision >= 2 {
            "新程序"
        } else {
            "原程序"
        }
        .into();
        snapshot
    }

    fn services(&mut self) -> Reading<Vec<Service>> {
        let revision = self.call("services");
        self.demo.services().map(|mut items| {
            items.truncate(2);
            items[0].pid = Some(7);
            items[1].pid = Some(512);
            reorder_fixture(items, revision)
        })
    }

    fn startup(&mut self) -> Reading<Vec<StartupItem>> {
        let revision = self.call("startup");
        self.demo.startup().map(|mut items| {
            items.truncate(2);
            items[0].name = "同名項目".into();
            items[1].name = "同名項目".into();
            let run = |view_32_bit| tm_core::StartupSource::Registry {
                scope: tm_core::StartupScope::CurrentUser,
                view_32_bit,
                key: "Run".into(),
                value_name: "同名項目".into(),
            };
            items[0].source = run(true);
            items[1].source = run(false);
            items[0].disabled_at = Reading::Value("2026/12/2".into());
            items[1].disabled_at = Reading::Value("2026/12/10".into());
            items[0].disabled_at_ms = Reading::Value(1_796_169_600_000);
            items[1].disabled_at_ms = Reading::Value(1_796_860_800_000);
            reorder_fixture(items, revision)
        })
    }

    fn users(&mut self) -> Reading<Vec<User>> {
        self.call("users");
        self.demo.users()
    }

    fn connections(&mut self) -> Reading<Vec<Connection>> {
        let revision = self.call("connections");
        let owner = self.owner.unwrap();
        let socket = |local_port, process| Connection {
            protocol: "TCP".into(),
            local_address: "127.0.0.1".into(),
            local_port,
            remote: None,
            state: "接聽中".into(),
            pid: owner.pid,
            process_key: process,
            container: None,
        };
        match revision {
            0 => Reading::Value(vec![socket(90, Some(owner)), socket(8000, Some(owner))]),
            1 => Reading::Value(vec![socket(8000, Some(owner)), socket(90, Some(owner))]),
            2 => Reading::Value(vec![socket(90, Some(owner)), socket(8000, None)]),
            3 => Reading::Value(vec![socket(
                90,
                Some(ProcessKey {
                    created: owner.created + 1,
                    ..owner
                }),
            )]),
            4 => Reading::Value(Vec::new()),
            _ => Reading::NeedsAdmin,
        }
    }

    fn app_history(&mut self) -> Reading<Vec<AppHistory>> {
        let revision = self.call("history");
        self.demo.app_history().map(|mut items| {
            items.truncate(2);
            items[0].name = "同名程式".into();
            items[1].name = "另一個程式".into();
            items[0].network_bytes = Reading::Value(900 * 1024);
            items[1].network_bytes = Reading::Value(2 * 1024 * 1024);
            reorder_fixture(items, revision)
        })
    }
}

fn reorder_fixture<T>(mut items: Vec<T>, revision: usize) -> Vec<T> {
    if revision >= 2 {
        items.remove(0);
    } else if revision == 1 {
        items.reverse();
    }
    items
}

fn fixture(
    page: Page,
    delay: Duration,
) -> (Options, Arc<AtomicUsize>, mpsc::Receiver<&'static str>) {
    let (calls, receiver) = mpsc::channel();
    let revision = Arc::new(AtomicUsize::new(0));
    let mut demo = DemoSource::new(500);
    demo.churn_every = 0;
    let options = Options {
        source: DataSource::Live(Box::new(Fixture {
            demo,
            delay,
            calls,
            revision: revision.clone(),
            owner: None,
        })),
        config_dir: None,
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
    (options, revision, receiver)
}

#[gpui_kit::test]
fn two_second_source_leaves_page_switches_scroll_and_f5_responsive(cx: &mut TestAppContext) {
    let delay = Duration::from_secs(2);
    let (options, _, calls) = fixture(Page::Processes, delay);
    let start = Instant::now();
    let mut app = open_with(cx, options);
    assert_eq!(calls.recv_timeout(delay).unwrap(), "snapshot");
    assert!(app.exists("data-status"));
    app.click("settings");
    app.click("processes");
    assert_eq!(app.read(|m, _| m.page), Page::Processes);
    assert!(start.elapsed() < delay);
    app.wait_for(|app| app.rows() > 100);
    assert_eq!(app.read(|m, _| m.history.len()), 1);

    let start = Instant::now();
    app.click("services");
    assert_eq!(calls.recv_timeout(delay).unwrap(), "services");
    assert!(app.exists("data-status"));
    app.click("processes");
    app.wheel(0., -500.);
    let table = app.table();
    assert!(
        app.cx
            .update(|_, cx| { table.read(cx).scroll.0.borrow().base_handle.offset().y < px(0.) })
    );
    app.keys("f5");
    assert!(start.elapsed() < delay);
    assert_eq!(app.read(|m, _| m.history.len()), 1);
    app.wait_for(|app| app.read(|m, _| m.history.len()) == 2);
}

#[gpui_kit::test]
fn list_selection_survives_source_reordering_and_sort_then_clears_on_removal(
    cx: &mut TestAppContext,
) {
    for (page, changed, sort) in [
        (Page::Services, "pid", "pid"),
        (Page::Startup, "disabled", "disabled"),
        (Page::AppHistory, "network", "network"),
        (Page::Connections, "port", "port"),
    ] {
        let (options, revision, _) = fixture(page, Duration::ZERO);
        let mut app = open_with(cx, options);
        app.wait_for(|app| app.rows() == 2);
        app.keys("home");
        let first = app.cursor().unwrap();
        let before = app.column(changed, 1);
        revision.store(1, Ordering::SeqCst);
        app.keys("f5");
        app.wait_for(|app| app.column(changed, 1) != before);
        assert_eq!(app.cursor(), Some(first.clone()), "{page:?}");

        if page == Page::Startup {
            app.run(Command::Column("disabled"));
        }
        app.click(SharedString::from(format!("header-{sort}")));
        if page == Page::Startup {
            assert_eq!(app.column(changed, 1), before);
            app.click("header-disabled");
        }
        assert_eq!(app.cursor(), Some(first), "{page:?}");
        assert_ne!(app.column(changed, 1), before, "{page:?}");

        revision.store(
            if page == Page::Connections { 3 } else { 2 },
            Ordering::SeqCst,
        );
        app.keys("f5");
        app.wait_for(|app| app.rows() == 1);
        assert_eq!(app.selected(), 0, "{page:?}");
        assert_eq!(app.cursor(), None, "{page:?}");
    }
}

#[gpui_kit::test]
fn connections_refresh_at_speed_and_respect_pause_and_process_identity(cx: &mut TestAppContext) {
    let dir = config("connections");
    Store::new(&dir)
        .save(&Settings {
            speed: UpdateSpeed::High,
            ..Default::default()
        })
        .unwrap();
    let (mut options, revision, calls) = fixture(Page::Connections, Duration::ZERO);
    options.sample = true;
    options.config_dir = Some(dir.clone());
    let mut app = open_with(cx, options);
    app.wait_for(|app| app.rows() == 2);
    assert_eq!(app.column("name", 1), ["原程序"]);
    assert_eq!(
        calls.try_iter().collect::<Vec<_>>(),
        ["snapshot", "connections"]
    );

    revision.store(2, Ordering::SeqCst);
    app.wait_for(|app| app.column("name", 1) != ["原程序"]);
    assert_eq!(app.column("name", 2), ["擁有者不明", "擁有者不明"]);
    assert!(app.read(|m, _| {
        m.snapshot
            .processes
            .iter()
            .any(|p| &*p.info.name == "新程序")
    }));
    app.click("settings");
    app.click("speed-Paused");
    app.click("connections");
    assert!(app.read(|m, _| m.settings.speed == UpdateSpeed::Paused));
    revision.store(3, Ordering::SeqCst);
    app.keys("f5");
    app.wait_for(|app| app.rows() == 1);
    assert_eq!(app.column("name", 1), ["新程序"]);
    calls.try_iter().for_each(drop);
    assert_eq!(
        calls.recv_timeout(Duration::from_millis(750)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );

    revision.store(4, Ordering::SeqCst);
    app.keys("f5");
    app.wait_for(|app| app.exists("data-status"));
    assert!(app.exists("connections-empty"));
    revision.store(5, Ordering::SeqCst);
    app.keys("f5");
    app.wait_for(|app| app.exists("list-unavailable"));
    assert!(!app.exists("connections-empty"));
    let _ = std::fs::remove_dir_all(dir);
}

/// 記錄者角色：暫停更新的視窗要讓出來，別的視窗才記得下去；恢復後再拿回來。
#[gpui_kit::test]
fn pausing_gives_up_the_recorder_role(cx: &mut TestAppContext) {
    let dir = config("pause-role");
    let (mut options, _, _) = fixture(Page::Processes, Duration::ZERO);
    options.config_dir = Some(dir.clone());
    let mut app = open_with(cx, options);
    app.wait_for(|app| app.read(|m, _| m.snapshot.at_ms != 0));
    let mut other = tm_win::recorder::Recorder::new(&dir);
    let mut free = move || {
        let free = other.claim();
        other.release();
        free
    };
    app.sample(|_| {});
    assert!(!free(), "更新中要握著角色");
    app.speed(UpdateSpeed::Paused);
    assert!(free(), "暫停就要放掉");
    // 暫停中按 F5 也不可以拿回來。
    app.sample(|_| {});
    assert!(free());
    app.speed(UpdateSpeed::Normal);
    app.sample(|_| {});
    assert!(!free(), "恢復後要再拿");
    drop(app);
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
fn a_window_that_starts_paused_never_takes_the_role(cx: &mut TestAppContext) {
    let dir = config("start-paused");
    Store::new(&dir)
        .save(&Settings {
            speed: UpdateSpeed::Paused,
            ..Default::default()
        })
        .unwrap();
    let (mut options, _, _) = fixture(Page::Processes, Duration::ZERO);
    options.config_dir = Some(dir.clone());
    let mut app = open_with(cx, options);
    app.wait_for(|app| app.read(|m, _| m.snapshot.at_ms != 0));
    app.sample(|_| {});
    assert!(tm_win::recorder::Recorder::new(&dir).claim());
    drop(app);
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
fn search_opens_collapsed_categories_and_users_then_restores_them(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    app.run(Command::ExpandAll(false));
    assert_eq!(app.rows(), 3);
    app.search("chrome.exe");
    assert!(app.rows() >= 24);
    app.keys("home enter");
    app.search("");
    assert_eq!(app.rows(), 3);
    app.click("users");
    app.wait_for(|app| app.rows() == 1);
    app.search("notepad");
    assert_eq!(app.rows(), 2);
    assert_eq!(app.column("name", 2)[1], "記事本");
    app.search("");
    assert_eq!(app.rows(), 1);
}

#[gpui_kit::test]
fn process_selection_and_expansion_follow_creation_time_and_live_images(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Details, None);
    app.ungroup();
    app.keys("home");
    let Some(RowKey::Process(key)) = app.cursor() else {
        panic!("expected process");
    };
    let image = app.read(|m, _| {
        let p = m.snapshot.processes.iter().find(|p| p.key == key).unwrap();
        tm_core::rows::image_key(&p.info.image)
    });
    let main = app.main.clone();
    app.cx.update(|_, cx| {
        main.update(cx, |m, _| {
            m.expansion.toggled.insert(key);
            m.expansion.open_images.insert(image.clone());
        })
    });
    app.click("header-pid");
    app.search("完全找不到的程序");
    assert_eq!(app.cursor(), Some(RowKey::Process(key)));
    assert!(!app.read(|m, cx| m.can_act(cx)));
    app.search("");
    app.sample(|snapshot| snapshot.processes.reverse());
    assert_eq!(app.cursor(), Some(RowKey::Process(key)));
    app.sample(|snapshot| {
        let p = snapshot
            .processes
            .iter_mut()
            .find(|p| p.key == key)
            .unwrap();
        p.key.created += 1;
    });
    assert_eq!(app.cursor(), None);
    assert!(app.read(
        |m, _| !m.expansion.toggled.contains(&key) && m.expansion.open_images.contains(&image)
    ));
    app.sample(|snapshot| {
        snapshot
            .processes
            .retain(|p| tm_core::rows::image_key(&p.info.image) != image)
    });
    assert!(app.read(|m, _| m.expansion.open_images.is_empty()));
}

#[gpui_kit::test]
fn resource_headers_use_primary_network_and_totals_show_known_parts(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    app.sample(|snapshot| {
        let perf = Arc::make_mut(&mut snapshot.perf);
        perf.networks[0].send_bps = Reading::Value(700);
        perf.networks[0].receive_bps = Reading::Value(300);
        perf.networks[0].details.utilization = Reading::Value(13.);
        perf.networks[1].send_bps = Reading::Value(100);
        perf.networks[1].receive_bps = Reading::Value(50);
        perf.networks[1].details.utilization = Reading::Value(85.);
        let mut disconnected = perf.networks[1].clone();
        disconnected.connected = false;
        disconnected.receive_bps = Reading::Value(100_000_000);
        disconnected.details.utilization = Reading::Value(100.);
        perf.networks.push(disconnected);
        snapshot
            .processes
            .retain(|p| p.info.category == tm_core::Category::App);
        for process in &mut snapshot.processes {
            process.network = Reading::Value(0);
        }
        snapshot.processes[0].network = Reading::NeedsAdmin;
    });
    let table = app.table();
    app.cx.update(|_, cx| {
        let table = table.read(cx);
        let network = table.columns.iter().find(|c| c.id == "network").unwrap();
        assert_eq!(network.summary.as_deref(), Some("13%"));
        // 有一個讀不到，群組列照樣顯示已知的合計。
        assert_ne!(table.cell(0, "network").text.as_ref(), "—");
        assert_eq!(table.cell(0, "network").missing, None);
    });
    app.sample(|snapshot| {
        for process in &mut snapshot.processes {
            process.network = Reading::NeedsAdmin;
        }
    });
    app.cx.update(|_, cx| {
        let table = table.read(cx);
        assert_eq!(table.cell(0, "network").text.as_ref(), "—");
        assert_eq!(table.cell(0, "network").missing, Some("需要系統管理員權限"));
    });
    app.sample(|snapshot| snapshot.processes[1].network = Reading::Value(2_000_000));
    assert!(app.column("network", 1)[0].starts_with("2.0"));
}

#[gpui_kit::test]
fn home_end_and_horizontal_scroll_with_a_wide_saved_name_column(cx: &mut TestAppContext) {
    let (options, _, _) = fixture(Page::Processes, Duration::ZERO);
    let mut app = open_window(cx, options, Some(size(px(640.), px(460.))));
    app.wait_for(|app| app.rows() > 100);
    let table = app.table();
    app.cx.update(|_, cx| {
        table.update(cx, |table, cx| {
            table.columns[0].width = 900.;
            cx.notify();
        });
    });
    app.settle();
    let (first, last, last_index) = app.cx.update(|_, cx| {
        let rows = &table.read(cx).rows;
        (
            rows.first().unwrap().key.clone(),
            rows.last().unwrap().key.clone(),
            rows.len() - 1,
        )
    });
    app.keys("end");
    assert_eq!(app.cursor(), Some(last));
    assert!(app.exists(("row", last_index)));
    app.keys("escape home");
    assert_eq!(app.cursor(), Some(first));

    let name = app.bounds("header-name");
    let thumb = app.bounds("hscroll-thumb");
    assert!(name.right() < px(600.));
    app.wheel(-1500., 0.);
    assert_eq!(app.bounds("header-name"), name);
    assert!(app.bounds("hscroll-thumb").left() > thumb.left());
    let power = app.bounds("header-power");
    assert!(power.left() >= name.right() && power.right() <= px(640.));
    assert!(
        app.cx
            .update(|_, cx| table.read(cx).columns[0].width == 900.)
    );
}

#[gpui_kit::test]
fn clicking_near_the_end_of_a_sleep_gap_shows_no_processes(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    app.sample(|snapshot| {
        snapshot.at_ms += 90_000;
        snapshot.restarted = true;
    });
    app.click("span-30");
    let chart = app.bounds(("chart", 0usize));
    app.cx.simulate_click(
        point(
            chart.right() - chart.size.width * (3. / 1800.),
            chart.center().y,
        ),
        Modifiers::default(),
    );
    app.settle();
    assert!(app.exists("picked-no-data"));
}

#[gpui_kit::test]
fn resource_and_engine_menus_apply_and_restore_saved_choices(cx: &mut TestAppContext) {
    let dir = config("resource-and-engine");
    let mut app = open(cx, Page::Processes, Some(dir.clone()));
    app.sample(|snapshot| {
        for process in &mut snapshot.processes {
            process.network = Reading::Value(20_000_000);
        }
    });
    for id in ["disk", "network", "memory"] {
        let header = SharedString::from(format!("header-{id}"));
        app.right_click(header.clone());
        app.click("百分比");
        assert!(app.column(id, 1)[0].ends_with('%'), "{id}");
        app.right_click(header);
        assert!(app.read(|m, _| {
            m.menu.as_ref().unwrap().items.iter().any(|item| {
                matches!(item,
                    tm_app::ui::popup::Item::Command { label, checked: Some(true), .. }
                        if label.as_ref() == "百分比"
                )
            })
        }));
        app.keys("escape");
    }
    app.click("performance");
    app.run(Command::Device(Device::Gpu(0)));
    assert!(app.exists(("chart", 1usize)));
    app.right_click(("chart", 0usize));
    app.click("將圖表變更為：單一引擎");
    assert!(!app.exists(("chart", 1usize)));
    let saved = Store::new(&dir).load().unwrap().0;
    assert!(
        saved.memory_percent
            && saved.disk_percent
            && saved.network_percent
            && saved.gpu_single_engine
    );
    let mut reopened = open(cx, Page::Performance, Some(dir.clone()));
    reopened.run(Command::Device(Device::Gpu(0)));
    assert!(!reopened.exists(("chart", 1usize)));
    reopened.right_click(("chart", 0usize));
    reopened.click("將圖表變更為：多個引擎");
    assert!(reopened.exists(("chart", 1usize)));
    reopened.click("processes");
    reopened.right_click("header-network");
    reopened.click("數值");
    assert!(!Store::new(&dir).load().unwrap().0.network_percent);
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
#[ignore = "效能頁重畫量測"]
fn measure_performance_hover_redraw(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    let main = app.main.clone();
    let mut source = DemoSource::new(10);
    app.cx.update(|_, cx| {
        main.update(cx, |main, cx| {
            let first = main.snapshot.at_ms;
            for second in 1..=1800 {
                main.apply_snapshot(source.snapshot(first + second * 1000), cx);
            }
            main.perf.range = Range::HalfHour;
        });
    });
    app.settle();
    for device in [Device::Network(1), Device::Gpu(0), Device::Cpu] {
        let mut times = Vec::new();
        let logical = device == Device::Cpu;
        for frame in 0..70 {
            let start = Instant::now();
            app.cx.update(|window, cx| {
                main.update(cx, |main, cx| {
                    main.perf.device = device;
                    main.perf.logical = logical;
                    main.perf.hover = Some((0, 10. + frame as f32));
                    cx.notify();
                });
                window.render_frame(cx);
            });
            if frame >= 10 {
                times.push(start.elapsed().as_micros());
            }
        }
        times.sort_unstable();
        println!("{device:?}: median={} us, p95={} us", times[30], times[56]);
    }
}

#[gpui_kit::test]
fn selection_of_a_connection_without_owner_survives_refresh(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Connections, None);
    let table = app.table();
    let key = app.cx.update(|_, cx| {
        table.update(cx, |table, cx| {
            let order: Vec<RowKey> = table.rows.iter().map(|r| r.key.clone()).collect();
            // 假資料最後兩筆是沒有擁有者的 TIME_WAIT。
            let key = order.last().unwrap().clone();
            table.selection.click(key.clone(), false, false, &order);
            cx.notify();
            key
        })
    });
    for _ in 0..2 {
        app.keys("f5");
        std::thread::sleep(Duration::from_millis(50));
        app.settle();
        assert_eq!(app.cursor(), Some(key.clone()));
        assert_eq!(app.selected(), 1);
    }
}

#[gpui_kit::test]
fn hovered_lists_keep_their_order_across_refresh(cx: &mut TestAppContext) {
    for (page, changed) in [
        (Page::Services, "pid"),
        (Page::Startup, "name"),
        (Page::AppHistory, "network"),
        (Page::Connections, "port"),
    ] {
        let (options, revision, _) = fixture(page, Duration::ZERO);
        let mut app = open_with(cx, options);
        app.wait_for(|app| app.rows() == 2);
        let table = app.table();
        let keys = |app: &mut App| {
            app.cx.update(|_, cx| {
                let rows = &table.read(cx).rows;
                rows.iter().map(|r| r.key.clone()).collect::<Vec<_>>()
            })
        };
        let before = keys(&mut app);
        app.cx
            .update(|_, cx| table.update(cx, |table, _| table.hovered = true));
        revision.store(1, Ordering::SeqCst);
        app.keys("f5");
        std::thread::sleep(Duration::from_millis(100));
        app.settle();
        assert_eq!(keys(&mut app), before, "{page:?} {changed}");
        // 滑鼠移開就照來源（或排序）的順序。
        app.cx
            .update(|_, cx| table.update(cx, |table, _| table.hovered = false));
        app.keys("f5");
        app.wait_for(|app| keys(app) != before);
    }
}

#[gpui_kit::test]
fn single_engine_view_picks_an_engine_and_remembers_it(cx: &mut TestAppContext) {
    let dir = config("engine-choice");
    let mut app = open(cx, Page::Performance, Some(dir.clone()));
    app.run(Command::Device(Device::Gpu(0)));
    app.right_click(("chart", 0usize));
    app.click("將圖表變更為：單一引擎");
    app.click("engine-picker");
    app.click("影片解碼");
    assert!(app.exists("engine-picker"));
    let saved = Store::new(&dir).load().unwrap().0;
    assert_eq!(saved.gpu_engine.as_deref(), Some("Video Decode"));
    app.run(Command::Device(Device::Npu(0)));
    app.right_click(("chart", 0usize));
    app.click("將圖表變更為：單一引擎");
    assert!(Store::new(&dir).load().unwrap().0.npu_single_engine);
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
fn history_merges_same_names_and_hides_desktop_programs_by_default(cx: &mut TestAppContext) {
    let (mut options, _, _) = fixture(Page::AppHistory, Duration::ZERO);
    options.source = DataSource::Live(Box::new(Merging(DemoSource::new(50))));
    let mut app = open_with(cx, options);
    // 預設只有市集應用程式。
    app.wait_for(|app| app.rows() == 1);
    assert_eq!(app.column("name", 1), ["市集應用"]);
    let main = app.main.clone();
    app.cx
        .update(|_, cx| main.update(cx, |main, _| main.settings.all_history = true));
    app.keys("f5");
    app.wait_for(|app| app.rows() == 3);
    assert_eq!(app.column("name", 3), ["同名", "市集應用", "系統"]);
    app.keys("home enter");
    app.wait_for(|app| app.rows() == 5);
    assert_eq!(
        app.column("name", 3),
        ["同名", r"C:\a\x.exe", r"C:\b\x.exe"]
    );
}

struct Merging(DemoSource);

impl Source for Merging {
    fn snapshot(&mut self, now_ms: u64) -> Snapshot {
        let mut snapshot = self.0.snapshot(now_ms);
        // 這個測試只看查到的歷程：不讓自己記的 CPU 時間多出列。
        for process in &mut snapshot.processes {
            process.cpu_seconds = Reading::Unsupported;
        }
        snapshot
    }
    fn services(&mut self) -> Reading<Vec<Service>> {
        self.0.services()
    }
    fn startup(&mut self) -> Reading<Vec<StartupItem>> {
        self.0.startup()
    }
    fn users(&mut self) -> Reading<Vec<User>> {
        self.0.users()
    }
    fn connections(&mut self) -> Reading<Vec<Connection>> {
        self.0.connections()
    }
    fn app_history(&mut self) -> Reading<Vec<AppHistory>> {
        self.0.app_history().map(|items| {
            let base = items[0].clone();
            let make = |id: &str, name: &str, kind| AppHistory {
                attribution_id: id.into(),
                path: id.into(),
                name: name.into(),
                kind,
                ..base.clone()
            };
            vec![
                make(r"C:\a\x.exe", "同名", HistoryKind::Program),
                make("Store_abc", "市集應用", HistoryKind::Package),
                make(r"C:\b\x.exe", "同名", HistoryKind::Program),
                make("", "系統", HistoryKind::System),
            ]
        })
    }
}

#[gpui_kit::test]
fn low_memory_window_lists_apps_and_asks_before_ending(cx: &mut TestAppContext) {
    let (mut options, _, _) = fixture(Page::Processes, Duration::ZERO);
    options.source = DataSource::Demo(Box::new(DemoSource::new(100)));
    options.low_memory = true;
    let mut app = open_window(cx, options, None);
    app.wait_for(|app| app.exists(("memory-app", 0usize)));
    app.click(("memory-app", 0usize));
    app.click("memory-end");
    assert!(app.read(|m, _| m.dialog.as_ref().is_some_and(|d| d.title.contains("結束"))));
}

#[gpui_kit::test]
fn alt_keys_switch_pages(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    app.keys("alt-0");
    assert!(app.read(|m, _| m.page == Page::Settings));
    app.keys("alt-6");
    assert!(app.read(|m, _| m.page == Page::Details));
}

#[gpui_kit::test]
fn performance_copy_network_table_and_summary_views(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    // 測試平台的假剪貼簿，不碰使用者的。
    app.keys("ctrl-c");
    let copied = app
        .cx
        .update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert!(copied.is_some_and(|text| text.contains("使用率\t")));
    app.click("net-details");
    assert!(app.exists("net-table"));
    app.click("net-close");
    assert!(!app.exists("net-table"));
    app.run(Command::Graphs);
    assert!(app.read(|m, _| m.settings.hide_graphs));
    // 圖形摘要是另外的小視窗（細節見 screens.rs）。
    app.run(Command::Summary(Summary::Graph));
    app.wait_for(|app| app.read(|m, _| m.mini_window().is_some()));
    app.run(Command::Summary(Summary::List));
    assert!(!app.exists("perf-detail"));
    app.run(Command::Summary(Summary::Off));
    assert!(app.exists("perf-detail"));
}

impl App {
    fn ctrl_click(&mut self, id: impl Into<gpui_kit::ElementId>) {
        let center = self.bounds(id).center();
        let ctrl = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        self.cx.simulate_mouse_down(center, MouseButton::Left, ctrl);
        self.cx.simulate_mouse_up(center, MouseButton::Left, ctrl);
        self.settle();
    }

    fn menu(&mut self, label: &'static str) {
        self.click(SharedString::from(label));
    }

    /// 詳細資料頁（不合併），只留這一個並選起來。
    fn pick_detail(&mut self, query: &str) {
        self.search(query);
        self.keys("down");
    }

    fn last_action(&mut self) -> Action {
        self.actions.performed().pop().expect("沒有送出任何動作")
    }

    fn dialog_title(&mut self) -> String {
        self.read(|m, _| {
            m.dialog
                .as_ref()
                .map_or_else(String::new, |d| d.title.to_string())
        })
    }

    fn notice(&mut self) -> String {
        self.read(|m, _| {
            m.notice
                .as_ref()
                .map_or_else(String::new, ToString::to_string)
        })
    }
}

fn details(cx: &mut TestAppContext) -> App {
    let mut app = open(cx, Page::Details, None);
    app.ungroup();
    app
}

#[gpui_kit::test]
fn priority_realtime_defaults_to_cancel_and_others_confirm_with_enter(cx: &mut TestAppContext) {
    let mut app = details(cx);
    app.pick_detail("notepad");
    app.keys("shift-f10");
    app.menu("設定優先順序");
    app.menu("即時");
    assert!(app.dialog_title().contains("即時"));
    app.keys("enter");
    assert!(!app.exists("dialog"));
    assert!(app.actions.performed().is_empty());
    app.keys("shift-f10");
    app.menu("設定優先順序");
    app.menu("高");
    app.click("dialog-ok");
    assert!(matches!(
        app.last_action(),
        Action::SetPriority {
            priority: tm_core::Priority::High,
            ..
        }
    ));
    // 成功不跳任何東西。
    assert!(!app.exists("dialog"));
    assert_eq!(app.notice(), "");
}

#[gpui_kit::test]
fn end_tree_lists_members_first_and_failures_say_why(cx: &mut TestAppContext) {
    let mut app = details(cx);
    app.pick_detail("notepad");
    app.keys("shift-f10");
    app.menu("結束處理程序樹狀目錄");
    let body = app.read(|m, _| m.dialog.as_ref().unwrap().body.to_string());
    assert!(body.contains("會結束 3 個"), "{body}");
    assert!(body.contains("孫程式.exe"));
    app.actions.answer_with(|_| Err(ActionError::Denied));
    app.click("dialog-ok");
    assert!(matches!(app.last_action(), Action::EndTree { .. }));
    assert_eq!(app.notice(), "無法結束：Windows 不允許");
    assert_eq!(app.rows(), 1);
}

#[gpui_kit::test]
fn affinity_dialog_sends_the_checked_processors(cx: &mut TestAppContext) {
    let mut app = details(cx);
    app.pick_detail("notepad");
    app.keys("shift-f10");
    app.menu("設定親和性");
    app.click(("cpu", 0usize));
    app.click("dialog-ok");
    assert!(matches!(
        app.last_action(),
        Action::SetAffinity { affinity, .. } if affinity.mask == 0xfffe
    ));
    // 一個都不勾按確定：什麼都不做。
    app.keys("shift-f10");
    app.menu("設定親和性");
    app.click("cpu-all");
    app.click("dialog-ok");
    assert_eq!(app.actions.performed().len(), 1);
}

#[gpui_kit::test]
fn window_sub_rows_and_wait_chain_and_efficiency(cx: &mut TestAppContext) {
    let mut app = details(cx);
    app.pick_detail("notepad");
    app.keys("shift-f10");
    app.menu("分析等待鏈結");
    assert!(app.exists("wait-chain"));
    app.keys("escape");
    app.keys("shift-f10");
    app.menu("效率模式");
    assert!(app.dialog_title().contains("效率模式"));
    app.click("dialog-ok");
    assert!(matches!(
        app.last_action(),
        Action::SetEfficiency { on: true, .. }
    ));
    let main = app.main.clone();
    app.cx
        .update(|_, cx| main.update(cx, |m, _| m.settings.efficiency_without_asking = true));
    // 假資料照著開了效率模式；再按一次是關掉，關不用問。
    app.wait_for(|app| {
        app.read(|m, cx| {
            let key = m.targets(cx)[0];
            m.snapshot
                .processes
                .iter()
                .any(|p| p.key == key && p.efficiency)
        })
    });
    app.keys("shift-f10");
    app.menu("效率模式");
    assert!(matches!(
        app.last_action(),
        Action::SetEfficiency { on: false, .. }
    ));
}

#[gpui_kit::test]
fn switch_to_uses_the_window_and_restart_and_location(cx: &mut TestAppContext) {
    let mut app = details(cx);
    app.pick_detail("notepad");
    app.keys("alt-r");
    assert!(matches!(app.last_action(), Action::Restart { .. }));
    app.keys("alt-o");
    assert!(matches!(app.last_action(), Action::OpenFileLocation(_)));
    app.keys("alt-i");
    assert!(matches!(app.last_action(), Action::Properties(_)));
    app.keys("alt-l");
    assert!(matches!(app.last_action(), Action::SearchOnline { .. }));

    app.click("processes");
    app.search("notepad");
    // 第一列是分組標題，下一列才是記事本。
    app.keys("home down shift-f10");
    app.menu("切換至");
    assert!(matches!(
        app.last_action(),
        Action::Window {
            op: WindowOp::SwitchTo,
            ..
        }
    ));
}

#[gpui_kit::test]
fn run_new_task_from_the_keyboard(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    app.click("run-new");
    assert!(app.exists("dialog"));
    app.cx.simulate_input("notepad");
    app.settle();
    app.click("run-elevated");
    app.click("dialog-ok");
    assert_eq!(
        app.last_action(),
        Action::Run {
            command: "notepad".to_owned(),
            elevated: true
        }
    );
    app.keys("alt-n");
    app.cx.simulate_input("cmd");
    app.settle();
    app.keys("enter");
    assert_eq!(
        app.last_action(),
        Action::Run {
            command: "cmd".to_owned(),
            elevated: false
        }
    );
    assert!(!app.exists("dialog"));
    app.keys("alt-n");
    app.keys("escape");
    assert!(!app.exists("dialog"));
    assert_eq!(app.actions.performed().len(), 2);
}

#[gpui_kit::test]
fn services_stop_and_the_list_follows(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Services, None);
    app.search("Spooler");
    app.keys("down");
    app.click("stop");
    assert_eq!(
        app.last_action(),
        Action::Service {
            name: "Spooler".to_owned(),
            op: ServiceOp::Stop
        }
    );
    app.wait_for(|app| app.column("status", 1) == ["已停止"]);
    // 停了就只能啟動。
    app.keys("shift-f10");
    app.menu("停止");
    assert_eq!(app.actions.performed().len(), 1);
    app.menu("啟動");
    app.wait_for(|app| app.column("status", 1) != ["已停止"]);
}

#[gpui_kit::test]
fn startup_disable_and_enable(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Startup, None);
    app.search("Ollama");
    app.keys("down");
    app.click("disable");
    assert!(matches!(
        app.last_action(),
        Action::Startup { enable: false, .. }
    ));
    app.wait_for(|app| app.column("state", 1) == ["已停用"]);
    app.click("enable");
    assert!(matches!(
        app.last_action(),
        Action::Startup { enable: true, .. }
    ));
    app.click("load-elevated");
    assert_eq!(app.last_action(), Action::LoadElevatedData);
}

#[gpui_kit::test]
fn user_session_actions(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Users, None);
    app.keys("home shift-f10");
    app.menu("登出");
    assert!(app.dialog_title().contains("登出"));
    app.keys("enter");
    assert!(app.actions.performed().is_empty());
    app.keys("shift-f10");
    app.menu("傳送訊息");
    app.cx.simulate_input("標題");
    app.settle();
    app.click("dialog-ok");
    assert!(matches!(
        app.last_action(),
        Action::Session {
            session: 1,
            op: SessionOp::Message { title, .. },
            ..
        } if title == "標題"
    ));
    app.click("disconnect");
    app.click("dialog-ok");
    assert!(matches!(
        app.last_action(),
        Action::Session {
            op: SessionOp::Disconnect,
            ..
        }
    ));
    app.keys("shift-f10");
    app.menu("連線");
    app.cx.simulate_input("x");
    app.settle();
    app.keys("enter");
    assert!(matches!(
        app.last_action(),
        Action::Session {
            op: SessionOp::Connect { .. },
            ..
        }
    ));
}

#[gpui_kit::test]
fn history_delete_and_export(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::AppHistory, None);
    app.click("clear-history");
    assert_eq!(app.last_action(), Action::DeleteAppHistory);
    let rows = app.rows();
    app.click("export");
    app.cx
        .simulate_new_path_selection(|folder| Some(folder.join("out.csv")));
    app.settle();
    match app.last_action() {
        Action::ExportCsv {
            path,
            header,
            rows: written,
        } => {
            assert!(path.ends_with("out.csv"));
            assert_eq!(header[0], "名稱");
            assert_eq!(written.len(), rows);
        }
        other => panic!("{other:?}"),
    }
}

#[gpui_kit::test]
fn dump_asks_where_then_offers_to_open_the_folder(cx: &mut TestAppContext) {
    let mut app = details(cx);
    app.pick_detail("notepad");
    app.keys("shift-f10");
    app.menu("建立傾印檔案");
    app.cx
        .simulate_new_path_selection(|folder| Some(folder.join("n.DMP")));
    app.wait_for(|app| app.dialog_title() == "已建立傾印檔案");
    app.click("dialog-ok");
    assert!(matches!(app.last_action(), Action::OpenFileLocation(_)));
}

#[gpui_kit::test]
fn run_as_administrator_item_sends_relaunch(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    app.actions.answer_with(|_| Err(ActionError::Cancelled));
    app.click("run-as-admin");
    assert_eq!(app.last_action(), Action::RelaunchElevated);
    assert_eq!(app.notice(), "");
}

/// 沒提權：歷程的 CPU 時間是開著時自己記的。
#[gpui_kit::test]
fn history_cpu_time_is_recorded_while_running(cx: &mut TestAppContext) {
    let (mut options, _, _) = fixture(Page::AppHistory, Duration::ZERO);
    let mut demo = DemoSource::new(50);
    demo.churn_every = 0;
    options.source = DataSource::Live(Box::new(Recording(demo, 0)));
    let mut app = open_with(cx, options);
    app.wait_for(|app| app.rows() == 1);
    for _ in 0..3 {
        app.keys("f5");
    }
    app.wait_for(|app| {
        app.column("cputime", 1) != ["—"] && app.column("cputime", 1) != ["0:00:00"]
    });
}

/// 第一個程序屬於歷程裡那個套件，每取一次多用 10 秒 CPU。
struct Recording(DemoSource, u64);

impl Source for Recording {
    fn snapshot(&mut self, now_ms: u64) -> Snapshot {
        let mut snapshot = self.0.snapshot(now_ms);
        self.1 += 10;
        snapshot.processes.truncate(1);
        let process = &mut snapshot.processes[0];
        process.cpu_seconds = Reading::Value(self.1);
        Arc::make_mut(&mut process.info).traits.package_name =
            Reading::Value("Store_1.0.0.0_x64__abc".into());
        snapshot
    }
    fn services(&mut self) -> Reading<Vec<Service>> {
        self.0.services()
    }
    fn startup(&mut self) -> Reading<Vec<StartupItem>> {
        self.0.startup()
    }
    fn users(&mut self) -> Reading<Vec<User>> {
        self.0.users()
    }
    fn connections(&mut self) -> Reading<Vec<Connection>> {
        self.0.connections()
    }
    fn app_history(&mut self) -> Reading<Vec<AppHistory>> {
        self.0.app_history().map(|items| {
            vec![AppHistory {
                attribution_id: "Store_abc!App".into(),
                name: "市集應用".into(),
                kind: HistoryKind::Package,
                cpu_seconds: Reading::Unsupported,
                ..items[0].clone()
            }]
        })
    }
}

/// 畫面還沒重畫、清單已經換了順序時按下去：要認按到的那一列，不是那個位置。
#[gpui_kit::test]
fn a_click_keeps_the_row_it_was_aimed_at_when_the_list_moves(cx: &mut TestAppContext) {
    for button in [MouseButton::Left, MouseButton::Right] {
        let mut app = details(cx);
        app.quiet();
        let table = app.table();
        let target = app.cx.update(|_, cx| table.read(cx).rows[3].key.clone());
        let gone = app.cx.update(|_, cx| table.read(cx).rows[1].key.clone());
        let RowKey::Process(gone) = gone else {
            panic!("第二列要是程序")
        };
        let position = app.bounds(("row", 3usize)).center();
        let main = app.main.clone();
        app.cx.update(|window, cx| {
            main.update(cx, |m, cx| {
                let mut snapshot = (*m.snapshot).clone();
                snapshot.at_ms += 1000;
                snapshot.processes.retain(|p| p.key != gone);
                m.apply_snapshot(snapshot, cx);
            });
            window.dispatch_event(
                gpui_kit::PlatformInput::MouseDown(gpui_kit::MouseDownEvent {
                    button,
                    position,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }),
                cx,
            );
        });
        app.settle();
        assert_eq!(app.cursor(), Some(target), "{button:?}");
    }
}

#[gpui_kit::test]
fn a_menu_acts_on_what_was_selected_when_it_opened(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Details, None);
    app.search("msedge");
    app.keys("home");
    assert!(matches!(app.cursor(), Some(RowKey::Image(_))));
    let before: Vec<ProcessKey> = app.read(|m, cx| m.targets(cx));
    app.keys("shift-f10");
    let late = ProcessKey {
        pid: 999_992,
        created: u64::MAX,
    };
    app.sample(|snapshot| {
        let mut added = snapshot
            .processes
            .iter()
            .find(|p| &*p.info.image == "msedge.exe")
            .unwrap()
            .clone();
        added.key = late;
        snapshot.processes.push(added);
    });
    app.menu("結束工作");
    if app.exists("dialog-ok") {
        app.click("dialog-ok");
    }
    app.wait_for(|app| app.actions.performed().len() >= before.len());
    let ended: Vec<ProcessKey> = app
        .actions
        .performed()
        .iter()
        .map(|a| match a {
            Action::EndProcess { key } => *key,
            other => panic!("{other:?}"),
        })
        .collect();
    assert!(!ended.contains(&late), "選單開著時才出現的程序被一起結束");
    assert_eq!(ended.len(), before.len());
}

#[gpui_kit::test]
fn hidden_or_unpicked_rows_are_never_acted_on(cx: &mut TestAppContext) {
    // 服務：搜尋藏掉、Ctrl 取消選取。
    let mut app = open(cx, Page::Services, None);
    app.search("Spooler");
    app.keys("down");
    app.search("zzz-nothing");
    app.click("stop");
    assert!(app.actions.performed().is_empty(), "搜尋藏掉的服務被停止");
    app.search("Spooler");
    app.ctrl_click(("row", 0usize));
    if app.selected() != 0 {
        app.ctrl_click(("row", 0usize));
    }
    assert_eq!(app.selected(), 0);
    app.click("stop");
    assert!(app.actions.performed().is_empty(), "取消選取的服務被停止");

    let mut app = open(cx, Page::Startup, None);
    app.search("Ollama");
    app.keys("down");
    app.ctrl_click(("row", 0usize));
    assert_eq!(app.selected(), 0);
    app.click("disable");
    assert!(app.actions.performed().is_empty(), "取消選取的啟動項被停用");

    let mut app = open(cx, Page::Users, None);
    app.keys("home");
    app.ctrl_click(("row", 0usize));
    assert_eq!(app.selected(), 0);
    app.click("disconnect");
    assert!(!app.exists("dialog"), "沒選使用者卻能中斷連線");
}

#[gpui_kit::test]
fn a_service_sub_row_stops_by_service_name(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    app.search("svchost");
    let table = app.table();
    let key = app.cx.update(|_, cx| {
        table
            .read(cx)
            .rows
            .iter()
            .find_map(|row| match row.key {
                RowKey::Process(key) => Some(key),
                _ => None,
            })
            .unwrap()
    });
    app.run(Command::Toggle(RowKey::Process(key)));
    let sub = app.cx.update(|_, cx| {
        table
            .read(cx)
            .rows
            .iter()
            .find(|row| matches!(row.key, RowKey::Sub(_, true, ..)))
            .unwrap()
            .key
            .clone()
    });
    app.cx
        .update(|_, cx| table.update(cx, |table, cx| table.select(sub, cx)));
    app.settle();
    app.keys("shift-f10");
    app.menu("停止");
    let Action::Service { name, .. } = app.last_action() else {
        panic!("不是服務動作")
    };
    assert!(
        ["Dhcp", "Dnscache", "AudioSrv", "EventLog", "wuauserv"].contains(&name.as_str()),
        "送出的是「{name}」，不是服務名稱"
    );
}

#[gpui_kit::test]
fn a_dialog_keeps_the_page_behind_it_still(cx: &mut TestAppContext) {
    let mut app = details(cx);
    app.search("lsass");
    let count = app.rows();
    app.keys("down delete");
    assert!(app.exists("dialog"));
    app.keys("ctrl-tab");
    assert_eq!(app.read(|m, _| m.page), Page::Details);
    app.keys("ctrl-shift-tab");
    assert_eq!(app.read(|m, _| m.page), Page::Details);
    app.keys("ctrl-f delete enter");
    assert!(app.actions.performed().is_empty());
    assert_eq!(app.rows(), count);
}

#[gpui_kit::test]
fn service_details_do_not_follow_a_reused_pid(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Services, None);
    app.search("Spooler");
    app.keys("down");
    // 服務清單還是舊的，同一個 PID 已經換了程式。
    app.sample(|snapshot| {
        for p in &mut snapshot.processes {
            p.key.created += 1_000_000;
        }
    });
    app.keys("shift-f10");
    app.menu("移至詳細資料");
    assert_eq!(app.read(|m, _| m.page), Page::Services);
    assert!(app.notice().contains("已經不在"), "{}", app.notice());
}

#[gpui_kit::test]
fn a_broken_cpu_record_is_kept_and_reported(cx: &mut TestAppContext) {
    let folder = config("broken-record");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("cpu-history.json"), "{壞").unwrap();
    let (mut options, _, _) = fixture(Page::Processes, Duration::ZERO);
    options.config_dir = Some(folder.clone());
    let mut app = open_with(cx, options);
    app.wait_for(|app| app.read(|m, _| m.snapshot.at_ms != 0));
    assert!(app.notice().contains("CPU 時間紀錄"), "{}", app.notice());
    let kept = std::fs::read_dir(&folder)
        .unwrap()
        .filter_map(Result::ok)
        .find(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("cpu-history.broken-")
        })
        .expect("壞掉的檔案沒有留下來");
    assert_eq!(std::fs::read_to_string(kept.path()).unwrap(), "{壞");
    std::fs::remove_dir_all(&folder).unwrap();
}

#[gpui_kit::test]
fn two_windows_do_not_overwrite_each_others_settings(cx: &mut TestAppContext) {
    let folder = config("two-windows");
    let mut first = open(cx, Page::Processes, Some(folder.clone()));
    let mut options = fixture(Page::Processes, Duration::ZERO).0;
    options.config_dir = Some(folder.clone());
    let mut second = open_with(cx, options);
    first.run(Command::Graphs);
    second.run(Command::GroupByImage);
    let (saved, _) = Store::new(&folder).load().unwrap();
    assert!(saved.hide_graphs, "第一個視窗改的被蓋掉");
    assert!(saved.details_ungrouped);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[gpui_kit::test]
fn user_totals_stay_within_100_and_children_name_their_engine(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Users, None);
    app.sample(|snapshot| {
        for p in &mut snapshot.processes {
            p.gpu = Reading::Value(80.);
            p.npu = Reading::Value(80.);
            p.gpu_engine = Reading::Value("GPU 0 - 3D".into());
            p.gpu_engines = Arc::from([(
                tm_core::GpuEngineId {
                    adapter: 1,
                    physical: 0,
                    engine: 0,
                },
                80.,
            )]);
        }
    });
    assert_eq!(app.column("gpu", 1), ["100.0%"]);
    assert_eq!(app.column("npu", 1), ["100.0%"]);
    app.keys("home enter");
    assert_eq!(app.column("gpuengine", 2)[1], "GPU 0 - 3D");
}

/// 系統沒有任何網路紀錄，只有本程式自己記到的 CPU 時間。
struct OnlyRecorded(DemoSource, u64);

impl Source for OnlyRecorded {
    fn snapshot(&mut self, now_ms: u64) -> Snapshot {
        let mut snapshot = self.0.snapshot(now_ms);
        self.1 += 10;
        snapshot.processes.truncate(3);
        for p in &mut snapshot.processes {
            p.cpu_seconds = Reading::Value(self.1);
        }
        snapshot
    }
    fn services(&mut self) -> Reading<Vec<Service>> {
        self.0.services()
    }
    fn startup(&mut self) -> Reading<Vec<StartupItem>> {
        self.0.startup()
    }
    fn users(&mut self) -> Reading<Vec<User>> {
        self.0.users()
    }
    fn connections(&mut self) -> Reading<Vec<Connection>> {
        self.0.connections()
    }
    fn app_history(&mut self) -> Reading<Vec<AppHistory>> {
        Reading::Value(Vec::new())
    }
}

#[gpui_kit::test]
fn history_shows_recorded_cpu_time_without_any_network_record(cx: &mut TestAppContext) {
    let (mut options, _, _) = fixture(Page::Processes, Duration::ZERO);
    let mut demo = DemoSource::new(50);
    demo.churn_every = 0;
    options.source = DataSource::Live(Box::new(OnlyRecorded(demo, 0)));
    let mut app = open_with(cx, options);
    let main = app.main.clone();
    app.cx
        .update(|_, cx| main.update(cx, |main, _| main.settings.all_history = true));
    app.quiet();
    app.click("history");
    app.wait_for(|app| app.rows() > 0);
    assert!(!app.exists("history-empty"), "自己記到的 CPU 時間被蓋掉");
}

#[gpui_kit::test]
fn resetting_settings_asks_first(cx: &mut TestAppContext) {
    // 「重設設定」在設定頁最下面，視窗開高一點才點得到。
    let tall = size(px(1280.), px(2800.));
    let mut app = open_sized(cx, Page::Settings, None, Some(tall));
    let main = app.main.clone();
    app.cx
        .update(|_, cx| main.update(cx, |main, _| main.settings.hide_graphs = true));
    app.click("reset");
    assert!(app.read(|m, _| m.settings.hide_graphs), "沒問就重設了");
    assert!(app.dialog_title().contains("重設"));
    app.click("dialog-ok");
    assert!(!app.read(|m, _| m.settings.hide_graphs));
    assert_eq!(app.notice(), "重設完成");
}

#[gpui_kit::test]
fn performance_page_can_run_a_new_task(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    app.click("run-new");
    assert_eq!(app.dialog_title(), "建立新工作");
}

#[gpui_kit::test]
fn process_menu_switches_disk_and_network_values(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    app.keys("down down shift-f10");
    app.menu("資源值：磁碟以百分比顯示");
    assert!(app.read(|m, _| m.settings.disk_percent));
    app.keys("shift-f10");
    app.menu("資源值：網路以百分比顯示");
    assert!(app.read(|m, _| m.settings.network_percent));
}

#[gpui_kit::test]
fn lists_that_do_not_use_processes_are_not_rebuilt_every_sample(cx: &mut TestAppContext) {
    for page in [Page::Services, Page::Startup, Page::AppHistory] {
        let mut app = open(cx, page, None);
        app.quiet();
        let table = app.table();
        let rebuilt = Arc::new(AtomicUsize::new(0));
        let counter = rebuilt.clone();
        let _watch = app.cx.update(|_, cx| {
            cx.observe(&table, move |_, _| {
                counter.fetch_add(1, Ordering::SeqCst);
            })
        });
        app.settle();
        let before = rebuilt.load(Ordering::SeqCst);
        app.sample(|_| {});
        app.sample(|_| {});
        assert_eq!(rebuilt.load(Ordering::SeqCst), before, "{page:?}");
    }
}

#[gpui_kit::test]
fn confirm_before_end_is_a_setting(cx: &mut TestAppContext) {
    let mut app = details(cx);
    app.pick_detail("notepad");
    let main = app.main.clone();
    app.cx
        .update(|_, cx| main.update(cx, |m, _| m.settings.confirm_end = true));
    app.keys("delete");
    assert!(
        app.dialog_title().contains("要結束"),
        "{}",
        app.dialog_title()
    );
    // 預設停在取消。
    app.keys("enter");
    assert!(app.actions.performed().is_empty());
    app.keys("delete");
    app.click("dialog-ok");
    assert!(matches!(app.last_action(), Action::EndProcess { .. }));
}

#[gpui_kit::test]
fn local_ai_gpu_memory_counts_shared_memory(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::LocalAi, None);
    app.sample(|snapshot| {
        for p in &mut snapshot.processes {
            p.counters.gpu_dedicated = Reading::Value(0);
            p.counters.gpu_shared = Reading::Value(50 << 20);
        }
    });
    let shown = app.column("gpumemory", 1);
    assert!(!shown[0].starts_with('0'), "{shown:?}");
}

#[gpui_kit::test]
fn the_cpu_graph_can_show_numa_nodes(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    app.sample(|snapshot| {
        for (i, node) in Arc::make_mut(&mut snapshot.hardware)
            .numa_nodes
            .iter_mut()
            .enumerate()
        {
            *node = u16::from(i >= 16);
        }
    });
    app.run(Command::Numa);
    assert!(app.exists(("node", 0usize)));
    assert!(app.exists(("node", 1usize)));
    assert!(app.read(|m, _| m.settings.cpu_graph == CpuGraph::Numa));
    app.run(Command::Logical(false));
    assert!(!app.exists(("node", 0usize)));
}

/// 收合起來的群組：電源用量寫整組合起來的值，不是只寫父程序的。
#[gpui_kit::test]
fn collapsed_groups_show_the_power_of_the_whole_group(cx: &mut TestAppContext) {
    use tm_core::PowerLevel;

    for (page, title) in [(Page::Processes, "name"), (Page::Details, "image")] {
        let mut app = open(cx, page, None);
        app.sample(|snapshot| {
            for p in &mut snapshot.processes {
                p.cpu = Reading::Value(2.);
                p.gpu = Reading::Unsupported;
                p.gpu_engines = [].into();
                p.disk = Reading::Unsupported;
                p.power = Reading::Value(PowerLevel::VeryLow);
            }
        });
        let table = app.table();
        let shown = app.cx.update(|_, cx| {
            let table = table.read(cx);
            (0..table.rows.len())
                .find(|&row| {
                    // 至少合了兩個程序、而且收著的那一列。
                    let name = table.cell(row, title).text;
                    name.ends_with(')')
                        && table.cell(row, "pid").text != name
                        && !name.starts_with("應用程式 (")
                        && !name.starts_with("背景處理程序 (")
                        && !name.starts_with("Windows 處理程序 (")
                })
                .map(|row| table.cell(row, "power").text.to_string())
        });
        let shown = shown.expect("找不到合併的列");
        assert!(!shown.is_empty() && shown != "非常低", "{page:?}：{shown}");
    }
}

/// 有危險警告就一定顯示危險的那一個，不可以被「結束前確認」蓋掉。
#[gpui_kit::test]
fn a_critical_process_warning_wins_over_the_general_confirmation(cx: &mut TestAppContext) {
    let mut app = details(cx);
    let main = app.main.clone();
    app.cx
        .update(|_, cx| main.update(cx, |m, _| m.settings.confirm_end = true));
    let keys = app.read(|m, _| {
        let of = |image: &str| {
            let p = m.snapshot.processes.iter();
            p.clone()
                .find(|p| p.info.image.eq_ignore_ascii_case(image))
                .unwrap()
                .key
        };
        [of("notepad.exe"), of("svchost.exe")]
    });
    app.run(Command::Request(
        keys.into_iter()
            .map(|key| Action::EndProcess { key })
            .collect(),
    ));
    assert!(
        app.dialog_title().contains("系統處理程序"),
        "{}",
        app.dialog_title()
    );
}

/// 開著對話框或選單時，效能頁的 Ctrl+C 不可以關掉它。
#[gpui_kit::test]
fn copying_the_performance_page_leaves_an_open_overlay_alone(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    app.run(Command::RunNew);
    assert!(app.read(|m, _| m.dialog.is_some()));
    app.keys("ctrl-c");
    assert!(app.read(|m, _| m.dialog.is_some()), "對話框被關掉了");
    app.keys("escape");
    let main = app.main.clone();
    app.cx.update(|window, cx| {
        main.update(cx, |m, cx| {
            let items = vec![tm_app::ui::popup::Item::new("項目", Command::Close)];
            m.open_menu(Default::default(), items, window, cx);
        });
    });
    app.settle();
    app.keys("ctrl-c");
    assert!(app.read(|m, _| m.menu.is_some()), "選單被關掉了");
}

/// CPU 圖三選一：兩個視窗各選一種，或舊設定檔兩個開關都開著，開起來都只有一種。
#[gpui_kit::test]
fn the_cpu_graph_is_one_of_three_after_two_windows_and_old_files(cx: &mut TestAppContext) {
    let folder = config("cpu-graph");
    let mut first = open(cx, Page::Performance, Some(folder.clone()));
    let mut second = open(cx, Page::Performance, Some(folder.clone()));
    first.run(Command::Logical(true));
    second.run(Command::Numa);
    let mut third = open(cx, Page::Performance, Some(folder.clone()));
    assert_eq!(
        third.read(|m, _| (m.perf.logical, m.perf.numa)),
        (false, true)
    );

    for (old, expected) in [
        (r#"{"logical_processors":true}"#, (true, false)),
        (r#"{"numa_nodes":true}"#, (false, true)),
        (
            r#"{"logical_processors":true,"numa_nodes":true}"#,
            (false, true),
        ),
    ] {
        std::fs::write(folder.join("settings.json"), old).unwrap();
        let mut app = open(cx, Page::Performance, Some(folder.clone()));
        assert_eq!(
            app.read(|m, _| (m.perf.logical, m.perf.numa)),
            expected,
            "{old}"
        );
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

/// 記到的 CPU 秒數；`snapshot` 裡第一個有路徑的程序跑到 `seconds`。
fn spend(app: &mut App, seconds: u64) -> String {
    let mut path = String::new();
    app.sample(|snapshot| {
        let p = snapshot
            .processes
            .iter_mut()
            .find(|p| p.display_pid().is_some() && p.info.path.get().is_some())
            .unwrap();
        p.cpu_seconds = Reading::Value(seconds);
        path = p.info.path.get().unwrap().to_string();
    });
    path
}

fn close(app: App) {
    let App { main, mut cx, .. } = app;
    drop(main);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
}

/// 紀錄檔裡這個路徑的秒數。程式關視窗時最多等一秒就放手、背景接著寫，
/// 機器很忙時不一定馬上看得到：等到至少 `want` 為止。
fn saved_soon(file: &std::path::Path, path: &str, want: u64) -> Option<u64> {
    let start = Instant::now();
    loop {
        let found = tm_core::cpu_record::CpuRecord::load(file).0.seconds(path);
        if found >= Some(want) || start.elapsed() > Duration::from_secs(30) {
            return found;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn recording_window(cx: &mut TestAppContext, folder: &std::path::Path) -> App {
    let (mut options, _, _) = fixture(Page::Processes, Duration::ZERO);
    options.config_dir = Some(folder.to_owned());
    let mut app = open_with(cx, options);
    app.wait_for(|app| app.read(|m, _| m.snapshot.at_ms != 0));
    // 紀錄照每一份的累計秒數算：不要 `quiet` 多取的那幾份。
    app.quieted = true;
    app
}

/// 關視窗時要把還沒存的最後一段補存；鎖被別人握著時最多等約 2 秒就放手。
#[gpui_kit::test]
fn closing_the_window_saves_the_last_part_without_hanging(cx: &mut TestAppContext) {
    let folder = config("flush");
    let file = folder.join("cpu-history.json");
    let mut app = recording_window(cx, &folder);
    spend(&mut app, 100);
    let path = spend(&mut app, 107);
    close(app);
    let first = saved_soon(&file, &path, 7);
    assert!(first.is_some_and(|s| s >= 7), "{first:?}");

    let mut app = recording_window(cx, &folder);
    spend(&mut app, 100);
    spend(&mut app, 130);
    let lock = std::fs::OpenOptions::new()
        .write(true)
        .open(folder.join("cpu-history.lock"))
        .unwrap();
    lock.lock().unwrap();
    let start = Instant::now();
    close(app);
    assert!(
        start.elapsed() < Duration::from_secs(4),
        "{:?}",
        start.elapsed()
    );
    drop(lock);
    let _ = std::fs::remove_dir_all(&folder);
}

/// 開啟時剛好讀不到紀錄檔：之後讀得到了就要照存，不可以整段不存。
#[gpui_kit::test]
fn a_record_that_could_not_be_read_once_is_saved_later(cx: &mut TestAppContext) {
    let folder = config("unreadable");
    let file = folder.join("cpu-history.json");
    std::fs::create_dir_all(&file).unwrap();
    let mut app = recording_window(cx, &folder);
    assert!(app.notice().contains("CPU 時間紀錄"), "{}", app.notice());
    std::fs::remove_dir(&file).unwrap();
    spend(&mut app, 100);
    let path = spend(&mut app, 109);
    close(app);
    let saved = saved_soon(&file, &path, 9);
    assert!(saved.is_some_and(|s| s >= 9), "{saved:?}");
    let _ = std::fs::remove_dir_all(&folder);
}

/// 第一個有路徑的程序目前的累計 CPU 秒數（開始記的基準）。
fn baseline(app: &mut App) -> u64 {
    app.read(|m, _| {
        let p = m.snapshot.processes.iter();
        p.clone()
            .find(|p| p.display_pid().is_some() && p.info.path.get().is_some())
            .and_then(|p| p.cpu_seconds.get().copied())
            .unwrap()
    })
}

/// 同一個設定資料夾同時只有一個視窗記 CPU 時間；它關掉後另一個接手，總秒數不多不少。
#[gpui_kit::test]
fn only_one_window_records_and_the_next_one_takes_over(cx: &mut TestAppContext) {
    let folder = config("takeover");
    let file = folder.join("cpu-history.json");
    let mut first = recording_window(cx, &folder);
    let mut second = recording_window(cx, &folder);
    let start = baseline(&mut first);
    spend(&mut first, 10_000);
    spend(&mut second, 10_000);
    let path = spend(&mut first, 10_030);
    // 第二個視窗多看到 5 秒，但它不是記錄者。
    spend(&mut second, 10_035);
    close(first);
    assert_eq!(
        saved_soon(&file, &path, 10_030 - start),
        Some(10_030 - start)
    );
    // 下一次取樣接手，從這一刻開始算：只多 10 秒。
    spend(&mut second, 10_035);
    spend(&mut second, 10_045);
    close(second);
    assert_eq!(
        saved_soon(&file, &path, 10_040 - start),
        Some(10_040 - start)
    );
    let _ = std::fs::remove_dir_all(&folder);
}

/// 沒有新的 CPU 時間就不寫檔。
#[gpui_kit::test]
fn nothing_new_means_nothing_is_written(cx: &mut TestAppContext) {
    let folder = config("idle");
    let mut app = recording_window(cx, &folder);
    app.sample(|_| {});
    close(app);
    assert!(!folder.join("cpu-history.json").exists());
    let _ = std::fs::remove_dir_all(&folder);
}

/// 「以系統管理員身分執行」：開新程式之前就要存好；按了取消，這個視窗繼續記。
#[gpui_kit::test]
fn relaunching_saves_before_the_new_program_starts(cx: &mut TestAppContext) {
    let folder = config("relaunch");
    let file = folder.join("cpu-history.json");
    let actions = Arc::new(FakeActions::new());
    let (mut options, _, _) = fixture(Page::Processes, Duration::ZERO);
    options.config_dir = Some(folder.clone());
    options.actions = actions.clone();
    let mut app = open_with(cx, options);
    app.wait_for(|app| app.read(|m, _| m.snapshot.at_ms != 0));
    let start = baseline(&mut app);
    spend(&mut app, 10_000);
    let path = spend(&mut app, 10_007);
    let seen = Arc::new(std::sync::Mutex::new(None));
    let asked = Instant::now();
    let want = 10_007 - start;
    actions.answer_with({
        let (folder, file, path, seen) = (folder.clone(), file.clone(), path.clone(), seen.clone());
        move |_| {
            // 存好了，而且角色放掉了，新開的那一個拿得到。
            let free = tm_win::recorder::Recorder::new(&folder).claim();
            // 滿一秒程式就放手了（忙的機器）；沒滿一秒的話，這時一定要已經存好。
            let saved = if asked.elapsed() < Duration::from_secs(1) {
                tm_core::cpu_record::CpuRecord::load(&file).0.seconds(&path)
            } else {
                saved_soon(&file, &path, want)
            };
            *seen.lock().unwrap() = saved.filter(|_| free);
            Err(ActionError::Cancelled)
        }
    });
    app.run(Command::Request(vec![Action::RelaunchElevated]));
    assert_eq!(*seen.lock().unwrap(), Some(10_007 - start));
    // 取消了：重新當記錄者，從這一刻起算。
    spend(&mut app, 10_020);
    spend(&mut app, 10_023);
    close(app);
    let total = saved_soon(&file, &path, 10_010 - start);
    assert_eq!(total, Some(10_010 - start));
    let _ = std::fs::remove_dir_all(&folder);
}

/// 多選時只要有系統關鍵程式，就顯示它的警告、預設取消；順序不影響。
#[gpui_kit::test]
fn a_critical_process_warning_wins_for_every_multi_action(cx: &mut TestAppContext) {
    let mut app = details(cx);
    let found = app.read(|m, _| {
        let of = |image: &str| {
            let p = m.snapshot.processes.iter();
            let p = p.clone().find(|p| p.info.image.eq_ignore_ascii_case(image));
            let p = p.unwrap();
            (p.key, p.info.display_name().into_owned())
        };
        [of("notepad.exe"), of("svchost.exe")]
    });
    let critical = found[1].1.clone();
    let keys = [found[0].0, found[1].0];
    let commands = [
        Command::Request(
            keys.iter()
                .map(|&key| Action::SetEfficiency { key, on: true })
                .collect(),
        ),
        Command::Request(
            keys.iter()
                .map(|&key| Action::SetPriority {
                    key,
                    priority: tm_core::Priority::High,
                })
                .collect(),
        ),
        Command::EndTrees(keys.to_vec()),
    ];
    for command in commands {
        app.run(command);
        let (title, default_cancel) = app.read(|m, _| {
            let dialog = m.dialog.as_ref().expect("沒有對話框");
            (dialog.title.to_string(), dialog.default_cancel)
        });
        assert!(title.contains(&critical) && default_cancel, "{title}");
        app.run(Command::Close);
    }
}

/// 處理程序頁收合的群組：電源用量趨勢跟電源用量一樣是整組的值。
#[gpui_kit::test]
fn collapsed_groups_show_the_power_trend_of_the_whole_group(cx: &mut TestAppContext) {
    use tm_core::PowerLevel;

    let mut app = open(cx, Page::Processes, None);
    app.sample(|snapshot| {
        for p in &mut snapshot.processes {
            p.power_trend = Reading::Value(PowerLevel::VeryLow);
            p.power_trend_score = 0.4;
        }
    });
    let table = app.table();
    let shown = app.cx.update(|_, cx| {
        let table = table.read(cx);
        (0..table.rows.len())
            .find(|&row| {
                let name = table.cell(row, "name").text;
                name.ends_with(')')
                    && table.cell(row, "pid").text != name
                    && !name.starts_with("應用程式 (")
                    && !name.starts_with("背景處理程序 (")
                    && !name.starts_with("Windows 處理程序 (")
            })
            .map(|row| table.cell(row, "powertrend").text.to_string())
    });
    let shown = shown.expect("找不到合併的列");
    assert!(!shown.is_empty() && shown != "非常低", "{shown}");
}

fn smallest() -> gpui_kit::Size<Pixels> {
    size(px(640.), px(420.))
}

impl App {
    /// 按下再放開（按鈕的 Enter、空白鍵要放開才算按下）。
    fn press(&mut self, key: &'static str) {
        let keystroke = gpui_kit::Keystroke::parse(key).unwrap();
        self.cx.simulate_event(gpui_kit::KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        self.cx.simulate_event(gpui_kit::KeyUpEvent { keystroke });
        self.settle();
    }

    fn a_process(&mut self, image: &str) -> ProcessKey {
        self.read(|m, _| {
            m.snapshot
                .processes
                .iter()
                .find(|p| &*p.info.image == image)
                .unwrap()
                .key
        })
    }

    fn assert_dialog_buttons_inside(&mut self, what: &str) {
        let view = smallest();
        for id in ["dialog-ok", "dialog-cancel"] {
            if !self.exists(id) {
                continue;
            }
            let b = self.bounds(id);
            assert!(
                b.top() >= px(0.) && b.bottom() <= view.height && b.right() <= view.width,
                "{what} 的 {id} 跑到畫面外：{b:?}"
            );
        }
        assert!(self.exists("dialog-cancel"), "{what} 沒有取消鈕");
    }
}

/// 最小視窗下，各種對話框的底部按鈕都在畫面裡；內容太長自己捲。
#[gpui_kit::test]
fn dialog_buttons_stay_inside_the_smallest_window(cx: &mut TestAppContext) {
    let mut app = open_sized(cx, Page::Details, None, Some(smallest()));
    let key = app.a_process("Notepad.exe");
    let user: SharedString = "使用者".into();
    let commands = [
        ("親和性", Command::Affinity(key)),
        ("等待鏈結", Command::WaitChain(key)),
        ("執行新工作", Command::RunNew),
        ("傳送訊息", Command::SendMessage(1, user.to_string().into())),
        ("連線", Command::Connect(1, user.to_string().into())),
    ];
    for (what, command) in commands {
        app.run(command);
        app.wait_for(|app| app.exists("dialog"));
        app.assert_dialog_buttons_inside(what);
        app.click("dialog-cancel");
        assert!(!app.exists("dialog"), "{what} 按不掉");
    }
    // 很長的內文（誰占用檔案、結束樹狀目錄那種）。
    app.run(Command::RunNew);
    let main = app.main.clone();
    app.cx.update(|_, cx| {
        main.update(cx, |m, cx| {
            let dialog = m.dialog.as_mut().unwrap();
            dialog.body = "某個程式（PID 1234）\n".repeat(80).into();
            dialog.form = None;
            cx.notify();
        })
    });
    app.settle();
    app.assert_dialog_buttons_inside("長內文");
}

/// 親和性清單只有外面一層捲軸：滾輪捲得到最後一顆 CPU。
#[gpui_kit::test]
fn the_affinity_list_scrolls_to_the_last_processor(cx: &mut TestAppContext) {
    let mut app = open_sized(cx, Page::Details, None, Some(smallest()));
    let key = app.a_process("Notepad.exe");
    app.run(Command::Affinity(key));
    app.wait_for(|app| app.exists("dialog"));
    let over = app.bounds(("cpu", 0usize)).center();
    app.cx.simulate_event(ScrollEvent {
        position: over,
        delta: ScrollDelta::Pixels(point(px(0.), px(-2000.))),
        ..Default::default()
    });
    app.settle();
    let last = app.bounds(("cpu", 15usize));
    let ok = app.bounds("dialog-ok");
    assert!(last.bottom() <= ok.top(), "{last:?} {ok:?}");
}

/// 前 5 名的大數字一行放得下。
#[gpui_kit::test]
fn huge_numbers_in_the_top_five_stay_on_one_line(cx: &mut TestAppContext) {
    let mut app = open_sized(
        cx,
        Page::Performance,
        None,
        Some(size(px(1100.), px(1000.))),
    );
    app.sample(|snapshot| {
        for p in &mut snapshot.processes {
            p.memory = Reading::Value(0);
            p.disk = Reading::Value(0);
            p.network = Reading::Value(0);
        }
        let p = snapshot
            .processes
            .iter_mut()
            .find(|p| p.key.pid != 0)
            .unwrap();
        p.cpu = Reading::Value(100.);
        p.gpu = Reading::Value(100.);
        // 999,999.9 MB、9,999.9 MB/秒、9,999.9 Mbps
        p.memory = Reading::Value(999_999 * 1024 * 1024 + 943_718);
        p.disk = Reading::Value(9_999 * 1024 * 1024 + 943_718);
        p.network = Reading::Value(9_999_900_000);
    });
    for column in 0..5usize {
        let chip = app.bounds(("top-chip", column));
        let text = app.bounds(("top-text", column));
        assert!(
            text.size.height <= px(20.)
                && text.left() >= chip.left()
                && text.right() <= chip.right(),
            "第 {column} 欄放不下：{chip:?} {text:?}"
        );
    }
}

/// 跳到前 5 名的程式：不展開不同程式的上層；程式不在了不清掉搜尋。
#[gpui_kit::test]
fn showing_a_program_leaves_unrelated_parents_and_the_search_alone(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    // 讓記事本變成 Chrome 開的：不同程式的父子。
    let child = app.a_process("Notepad.exe");
    let parent = app.a_process("chrome.exe");
    app.sample(|snapshot| {
        let p = snapshot
            .processes
            .iter_mut()
            .find(|p| p.key == child)
            .unwrap();
        let mut info = (*p.info).clone();
        info.parent_pid = Some(parent.pid);
        p.info = Arc::new(info);
    });
    app.run(Command::ShowProcess(child));
    assert_eq!(app.cursor(), Some(RowKey::Process(child)));
    assert!(!app.read(|m, _| m.expansion.toggled.contains(&parent)));
    app.search("note");
    app.run(Command::ShowProcess(ProcessKey {
        pid: 999_999,
        created: 1,
    }));
    assert!(app.read(|m, _| !m.query.is_empty()), "搜尋欄被清掉了");
    assert!(app.notice().contains("已經不在"));
}

/// 停在設定頁時，新取樣不重畫。
#[gpui_kit::test]
fn the_settings_page_does_not_repaint_on_every_sample(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Settings, None);
    app.quiet();
    let count = Arc::new(AtomicUsize::new(0));
    let main = app.main.clone();
    let seen = count.clone();
    let _watch = app.cx.update(|_, cx| {
        cx.observe(&main, move |_, _| {
            seen.fetch_add(1, Ordering::Relaxed);
        })
    });
    app.cx.run_until_parked();
    count.store(0, Ordering::Relaxed);
    app.cx.update(|_, cx| {
        main.update(cx, |m, cx| {
            let mut snapshot = (*m.snapshot).clone();
            snapshot.at_ms += 1000;
            m.apply_snapshot(snapshot, cx);
        })
    });
    app.cx.run_until_parked();
    assert_eq!(count.load(Ordering::Relaxed), 0);
}

/// 對話框按鈕用 Tab／Shift+Tab 切換、Enter 或空白鍵按下；預設行為不變。
#[gpui_kit::test]
fn dialog_buttons_work_from_the_keyboard(cx: &mut TestAppContext) {
    let mut app = details(cx);
    let key = app.a_process("Notepad.exe");
    // 即時優先順序：預設取消的危險確認框，而且不會讓程式消失。
    let ask = |app: &mut App| {
        app.run(Command::Request(vec![Action::SetPriority {
            key,
            priority: tm_core::Priority::Realtime,
        }]));
        assert!(app.exists("dialog"));
    };
    // 危險的動作：直接 Enter 仍是取消。
    ask(&mut app);
    app.press("enter");
    assert!(!app.exists("dialog"));
    assert!(app.actions.performed().is_empty());
    // Tab 到確定，空白鍵按下。
    ask(&mut app);
    app.press("tab");
    app.press("space");
    assert_eq!(app.actions.performed().len(), 1);
    // Tab、Tab、Shift+Tab 回到確定，Enter 按下。
    ask(&mut app);
    app.press("tab");
    app.press("tab");
    app.press("shift-tab");
    app.press("enter");
    assert_eq!(app.actions.performed().len(), 2);
    // 焦點在取消時 Enter 就是取消。
    ask(&mut app);
    app.press("tab");
    app.press("tab");
    app.press("enter");
    assert!(!app.exists("dialog"));
    assert_eq!(app.actions.performed().len(), 2);
    // 繞一圈仍留在對話框裡；Esc 照舊。
    ask(&mut app);
    for _ in 0..5 {
        app.press("tab");
    }
    app.press("space");
    assert_eq!(app.actions.performed().len(), 3);
    ask(&mut app);
    app.press("tab");
    app.press("escape");
    assert!(!app.exists("dialog"));
    assert_eq!(app.actions.performed().len(), 3);
}

/// 有輸入框的對話框：Tab 走得出輸入框；在輸入框按 Enter 仍是確定。
#[gpui_kit::test]
fn tab_leaves_the_input_of_the_run_dialog(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    app.run(Command::RunNew);
    app.cx.simulate_input("notepad");
    app.settle();
    app.press("enter");
    assert!(!app.exists("dialog"));
    assert_eq!(app.actions.performed().len(), 1);
    app.run(Command::RunNew);
    app.cx.simulate_input("notepad");
    app.settle();
    // 輸入框 → 瀏覽 → 開關 → 確定 → 取消
    for _ in 0..4 {
        app.press("tab");
    }
    app.press("enter");
    assert!(!app.exists("dialog"));
    assert_eq!(app.actions.performed().len(), 1);
}

/// 記下被告知哪些動作做過的假來源。
struct Noted(DemoSource, Arc<std::sync::Mutex<Vec<Action>>>);

impl Source for Noted {
    fn snapshot(&mut self, now_ms: u64) -> Snapshot {
        self.0.snapshot(now_ms)
    }
    fn services(&mut self) -> Reading<Vec<Service>> {
        self.0.services()
    }
    fn startup(&mut self) -> Reading<Vec<StartupItem>> {
        self.0.startup()
    }
    fn users(&mut self) -> Reading<Vec<User>> {
        self.0.users()
    }
    fn connections(&mut self) -> Reading<Vec<Connection>> {
        self.0.connections()
    }
    fn app_history(&mut self) -> Reading<Vec<AppHistory>> {
        self.0.app_history()
    }
    fn applied(&mut self, action: &Action) {
        self.1.lock().unwrap().push(action.clone());
    }
}

#[gpui_kit::test]
fn a_failed_service_action_from_the_screen_still_drops_the_cached_list(cx: &mut TestAppContext) {
    let (mut options, _, _) = fixture(Page::Services, Duration::ZERO);
    let noted = Arc::new(std::sync::Mutex::new(Vec::new()));
    options.source = DataSource::Live(Box::new(Noted(DemoSource::new(50), noted.clone())));
    let actions = Arc::new(FakeActions::new());
    options.actions = actions.clone();
    actions.answer_with(|_| Err(ActionError::Failed("停了但開不回來".into())));
    let mut app = open_with(cx, options);
    let restart = Action::Service {
        name: "Spooler".into(),
        op: ServiceOp::Restart,
    };
    let (main, asked) = (app.main.clone(), restart.clone());
    app.cx.update(|window, cx| {
        main.update(cx, |main, cx| {
            main.run(tm_app::views::Command::Do(vec![asked]), window, cx);
        })
    });
    let seen = noted.clone();
    app.wait_for(move |_| !seen.lock().unwrap().is_empty());
    assert_eq!(*noted.lock().unwrap(), [restart]);
    assert!(app.notice().contains("停了但開不回來"));
}

/// 歷程的 CPU 時間一般權限就查得到：沒有要提權的按鈕。
#[gpui_kit::test]
fn app_history_needs_no_elevation(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::AppHistory, None);
    assert!(app.rows() > 0);
    assert!(!app.exists("load-elevated"));
}

/// 用了系統紀錄就不混進本程式自己記的。
#[gpui_kit::test]
fn system_history_is_not_mixed_with_recorded_cpu_time(cx: &mut TestAppContext) {
    let (mut options, _, _) = fixture(Page::AppHistory, Duration::ZERO);
    let mut demo = DemoSource::new(50);
    demo.churn_every = 0;
    options.source = DataSource::Live(Box::new(SystemRecorded(Recording(demo, 0))));
    let mut app = open_with(cx, options);
    app.wait_for(|app| app.rows() > 0);
    for _ in 0..3 {
        app.keys("f5");
    }
    std::thread::sleep(Duration::from_millis(1_500));
    app.keys("f5");
    assert_eq!(app.rows(), 1);
    assert_eq!(app.column("cputime", 1), ["0:01:05"]);
}

struct SystemRecorded(Recording);

impl Source for SystemRecorded {
    fn snapshot(&mut self, now_ms: u64) -> Snapshot {
        self.0.snapshot(now_ms)
    }
    fn services(&mut self) -> Reading<Vec<Service>> {
        self.0.services()
    }
    fn startup(&mut self) -> Reading<Vec<StartupItem>> {
        self.0.startup()
    }
    fn users(&mut self) -> Reading<Vec<User>> {
        self.0.users()
    }
    fn connections(&mut self) -> Reading<Vec<Connection>> {
        self.0.connections()
    }
    fn app_history(&mut self) -> Reading<Vec<AppHistory>> {
        let base = DemoSource::new(1).app_history().get().unwrap()[0].clone();
        Reading::Value(vec![AppHistory {
            attribution_id: "Store_abc!App".into(),
            name: "市集應用".into(),
            kind: HistoryKind::Package,
            cpu_seconds: Reading::Value(65),
            ..base
        }])
    }
    fn app_history_sample(&mut self) -> Reading<AppHistorySample> {
        self.app_history().map(|items| AppHistorySample {
            items,
            complete: true,
            started_at_unix_ms: None,
            started_date: None,
            note: None,
            cpu_since: Some("2026/1/2".into()),
            cpu_note: None,
            querying: false,
        })
    }
}

/// 本機迴路的流量不算進百分比（分母是實體網卡的連線速率）。
#[gpui_kit::test]
fn network_percent_leaves_out_loopback_traffic(cx: &mut TestAppContext) {
    for page in [Page::Processes, Page::Users] {
        let mut app = open(cx, page, None);
        let set = |app: &mut App, external: Reading<u64>| {
            app.sample(|snapshot| {
                for process in &mut snapshot.processes {
                    process.network = Reading::Value(2_000_000_000);
                    process.counters.network_external = external;
                }
            })
        };
        set(&mut app, Reading::Value(0));
        app.right_click("header-network");
        app.click("百分比");
        let zero = tm_core::format::percent(0.);
        let zeros = [zero.clone(), tm_core::format::bare_zero(zero)];
        let cells = app.column("network", 2);
        assert!(
            cells.iter().all(|c| zeros.contains(c)),
            "{page:?} {cells:?}"
        );
        // 沒有不含迴路的量就不硬除。
        set(&mut app, Reading::Unsupported);
        let cells = app.column("network", 2);
        assert!(cells.iter().all(|c| c == "—"), "{page:?} {cells:?}");
    }
}

/// 百分比的排序與底色跟顯示的數字用同一個量。
#[gpui_kit::test]
fn network_percent_colours_and_sorts_like_the_number(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    app.sample(|snapshot| {
        for process in &mut snapshot.processes {
            process.network = Reading::Value(2_000_000_000);
            process.counters.network_external = Reading::Value(0);
        }
    });
    app.right_click("header-network");
    app.click("百分比");
    let table = app.table();
    let heat = app
        .cx
        .update(|_, cx| table.read(cx).cell(0, "network").heat);
    assert_eq!(heat, Some(0));

    let mut app = open(cx, Page::Users, None);
    app.sample(|snapshot| {
        // 只有一個程序有對外流量，它的總量（含本機迴路）反而最小。
        let real = snapshot
            .processes
            .iter()
            .rposition(|p| p.info.traits.session_id == Reading::Value(1))
            .unwrap();
        for (i, process) in snapshot.processes.iter_mut().enumerate() {
            process.network = Reading::Value(if i == real { 1 } else { 1_000_000 });
            process.counters.network_external =
                Reading::Value(if i == real { 100_000_000 } else { 0 });
        }
    });
    app.right_click("header-network");
    app.click("百分比");
    app.click(("chevron", 0usize));
    // 第 0 列是使用者，第 1 列是排序後的第一個程序。
    app.click("header-network");
    let first = app.column("network", 2)[1].clone();
    app.click("header-network");
    let again = app.column("network", 2)[1].clone();
    let zero = tm_core::format::percent(0.);
    // 點一次是遞減，有對外流量的排最前面；再點一次遞增，換沒有的在前。
    assert!(first != zero && again == zero, "{first:?} {again:?}");
}

fn clipboard(app: &mut App) -> String {
    // 測試平台的假剪貼簿，不碰使用者的。
    app.cx
        .update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
        .unwrap_or_default()
}

#[gpui_kit::test]
fn settings_shows_a_command_to_paste_into_the_ai_tool(cx: &mut TestAppContext) {
    let tall = size(px(1280.), px(2800.));
    let mut app = open_sized(cx, Page::Settings, None, Some(tall));
    app.click("ai-copy");
    let text = clipboard(&mut app);
    let tool = app.read(|m, _| m.program_dir.join("tm-ai.exe").display().to_string());
    assert_eq!(
        text,
        format!("claude mcp add --scope user tm -- \"{tool}\" mcp")
    );
    assert_eq!(app.notice(), "已複製指令");
}

#[gpui_kit::test]
fn settings_opens_the_manual_and_copies_the_version(cx: &mut TestAppContext) {
    let tall = size(px(1280.), px(3200.));
    let mut app = open_sized(cx, Page::Settings, None, Some(tall));
    let program = config("about");
    let main = app.main.clone();
    let folder = program.clone();
    app.cx
        .update(|_, cx| main.update(cx, |main, _| main.program_dir = folder));

    // 檔案不在：講清楚，什麼都不開。
    app.click("manual");
    assert!(app.notice().starts_with("找不到使用說明"));
    assert!(app.actions.performed().is_empty());

    std::fs::create_dir_all(program.join("docs")).unwrap();
    std::fs::write(program.join("docs/使用說明.html"), "").unwrap();
    std::fs::write(program.join("docs/THIRD-PARTY-LICENSES.html"), "").unwrap();
    let opened = |app: &mut App, count: usize| {
        app.wait_for(|app| app.actions.performed().len() == count);
        match app.actions.performed().pop() {
            Some(Action::Run { command, .. }) => command,
            other => panic!("{other:?}"),
        }
    };
    app.click("manual");
    assert!(opened(&mut app, 1).contains("使用說明.html"));
    app.click("whats-new");
    assert!(opened(&mut app, 2).contains("tm-whats-new.html"));
    app.click("licenses");
    assert!(opened(&mut app, 3).contains("THIRD-PARTY-LICENSES.html"));
    app.keys("f1");
    assert!(opened(&mut app, 4).contains("使用說明.html"));

    app.click("copy-version");
    let text = clipboard(&mut app);
    assert!(text.contains(env!("CARGO_PKG_VERSION")), "{text}");
    assert!(text.contains("Windows 組建"), "{text}");

    // 只複製，什麼都不開。
    let before = app.actions.performed().len();
    app.click("copy-address");
    assert_eq!(
        clipboard(&mut app),
        "https://github.com/edward-tools/task-manager"
    );
    assert_eq!(app.notice(), "已複製網址");
    assert_eq!(app.actions.performed().len(), before);
}

#[gpui_kit::test]
fn rows_and_their_details_can_be_copied(cx: &mut TestAppContext) {
    let mut app = details(cx);
    app.pick_detail("notepad");
    app.keys("ctrl-c");
    let row = clipboard(&mut app);
    assert!(
        row.to_lowercase().starts_with("notepad") && row.contains('\t'),
        "{row}"
    );

    let copy = |app: &mut App, what: &'static str| {
        app.keys("shift-f10");
        app.menu("複製 ▸");
        app.menu(what);
        clipboard(app)
    };
    assert_eq!(copy(&mut app, "整列"), row);
    let name = copy(&mut app, "名稱");
    assert!(row.starts_with(&name), "{name}");
    let pid = copy(&mut app, "PID");
    assert!(pid.parse::<u32>().is_ok(), "{pid}");

    app.keys("shift-f10");
    app.menu("檢視完整命令列");
    let body = app.read(|m, _| m.dialog.as_ref().unwrap().body.to_string());
    assert!(!body.is_empty());
    app.click("dialog-ok");
    assert!(!app.exists("dialog"));
    assert_eq!(clipboard(&mut app), body);
    assert_eq!(copy(&mut app, "命令列"), body);
}

#[gpui_kit::test]
fn holding_ctrl_freezes_the_numbers_but_keeps_recording(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    let held = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    app.cx.simulate_modifiers_change(held);
    app.settle();
    assert!(app.exists("frozen"));
    let (shown, recorded) = app.read(|m, _| (m.snapshot.at_ms, m.history.len()));
    let main = app.main.clone();
    app.cx
        .update(|_, cx| main.update(cx, |main, cx| main.refresh_now(cx)));
    app.wait_for(|app| app.read(|m, _| m.history.len() > recorded));
    assert_eq!(app.read(|m, _| m.snapshot.at_ms), shown);
    app.cx.simulate_modifiers_change(Modifiers::default());
    app.settle();
    assert!(!app.exists("frozen"));
    assert!(app.read(|m, _| m.snapshot.at_ms) > shown);
}

/// 連線清單的列數照 `rows` 給。
struct Listing(DemoSource, Arc<AtomicUsize>, Arc<AtomicUsize>);

impl Source for Listing {
    fn snapshot(&mut self, now_ms: u64) -> Snapshot {
        self.0.snapshot(now_ms)
    }
    fn connections(&mut self) -> Reading<Vec<Connection>> {
        self.2.fetch_add(1, Ordering::SeqCst);
        let rows = self.1.load(Ordering::SeqCst);
        self.0.connections().map(|mut list| {
            list.truncate(rows);
            list
        })
    }
    fn services(&mut self) -> Reading<Vec<Service>> {
        self.0.services()
    }
    fn startup(&mut self) -> Reading<Vec<StartupItem>> {
        self.0.startup()
    }
    fn users(&mut self) -> Reading<Vec<User>> {
        self.0.users()
    }
    fn app_history(&mut self) -> Reading<Vec<AppHistory>> {
        self.0.app_history()
    }
}

#[gpui_kit::test]
fn holding_ctrl_keeps_the_list_until_released_or_refreshed(cx: &mut TestAppContext) {
    let rows = Arc::new(AtomicUsize::new(1));
    let reads = Arc::new(AtomicUsize::new(0));
    let (mut options, _, _) = fixture(Page::Connections, Duration::ZERO);
    let source = Listing(DemoSource::new(100), rows.clone(), reads.clone());
    options.source = DataSource::Live(Box::new(source));
    options.sample = true;
    let mut app = open_with(cx, options);
    app.speed(UpdateSpeed::High);
    app.wait_for(|app| app.rows() == 1);
    app.cx.simulate_modifiers_change(Modifiers {
        control: true,
        ..Modifiers::default()
    });
    app.settle();
    // 自己重讀到的先不換。
    rows.store(2, Ordering::SeqCst);
    let read = reads.load(Ordering::SeqCst);
    app.wait_for(|_| reads.load(Ordering::SeqCst) >= read + 3);
    assert_eq!(app.rows(), 1);
    // F5 要換。
    rows.store(3, Ordering::SeqCst);
    let main = app.main.clone();
    app.cx
        .update(|_, cx| main.update(cx, |main, cx| main.refresh_now(cx)));
    app.wait_for(|app| app.rows() == 3);
    // 放開就補上最新的。
    rows.store(4, Ordering::SeqCst);
    let read = reads.load(Ordering::SeqCst);
    app.wait_for(|_| reads.load(Ordering::SeqCst) >= read + 3);
    assert_eq!(app.rows(), 3);
    app.cx.simulate_modifiers_change(Modifiers::default());
    app.wait_for(|app| app.rows() == 4);
}

static ALWAYS_ON: tm_core::timeline::PowerLog = tm_core::timeline::PowerLog {
    since_ms: Some(0),
    events: Vec::new(),
};

#[gpui_kit::test]
fn the_day_chart_labels_a_pause_that_is_still_going(cx: &mut TestAppContext) {
    let dir = config("pausing-now");
    let (mut options, _, _) = fixture(Page::Performance, Duration::ZERO);
    options.config_dir = Some(dir.clone());
    let mut app = open_with(cx, options);
    app.wait_for(|app| app.read(|m, _| m.snapshot.at_ms != 0));
    // 三小時前就暫停了（剛暫停的那一格還有線，看不到原因）。
    let hour = 60 * 60 * 1000;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let paused = now - hour;
    // 開關機紀錄用固定的（一直開著）：用這台真的紀錄的話，剛開機的電腦會照實寫「關機」。
    app.cx.update(|_, cx| {
        app.main.update(cx, |m, _| m.use_power_log(|| &ALWAYS_ON));
    });
    // 先看過一次圖，去設定頁暫停，馬上回來也要標出來。
    app.click("span-day");
    app.wait_for(|app| app.read(|m, _| m.long_blank(paused).is_some()));
    let main = app.main.clone();
    app.cx
        .update(|window, cx| main.update(cx, |m, cx| m.show_page(Page::Settings, window, cx)));
    app.cx.update(|_, cx| {
        main.update(cx, |m, _| m.pause_record(now - 3 * hour));
    });
    app.speed(UpdateSpeed::Paused);
    app.cx
        .update(|window, cx| main.update(cx, |m, cx| m.show_page(Page::Performance, window, cx)));
    app.wait_for(|app| {
        app.read(|m, _| m.long_blank(paused)) == Some(tm_core::timeline::Blank::Paused)
    });
    drop(app);
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
fn cards_covered_by_the_network_table_are_not_asked(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    assert!(app.read(|m, _| m.watch() != Default::default()));
    app.run(Command::NetworkDetails);
    assert!(app.read(|m, _| m.watch() == Default::default()));
}

#[gpui_kit::test]
fn cpu_power_without_a_counter_shows_a_dash(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    app.sample(|s| Arc::make_mut(&mut s.perf).cpu.package_watts = Reading::Unsupported);
    assert!(app.exists("功耗"));
}

#[gpui_kit::test]
fn device_cards_can_be_hidden_reordered_and_remembered(cx: &mut TestAppContext) {
    let dir = config("cards");
    let mut app = open(cx, Page::Performance, Some(dir.clone()));
    let settings = |app: &mut App| app.read(|m, _| m.settings.clone());
    app.right_click(("device", 2usize));
    app.click("上移");
    assert_eq!(
        &settings(&mut app).device_order[..3],
        ["cpu", "disk:0", "memory"]
    );
    app.right_click(("device", 1usize));
    app.click("隱藏");
    assert_eq!(settings(&mut app).hidden_devices, ["memory"]);
    assert!(!app.exists(("device", 1usize)));
    app.click(("device", 3usize));
    assert_eq!(settings(&mut app).last_device.as_deref(), Some("disk:1"));
    drop(app);

    let mut again = open(cx, Page::Performance, Some(dir.clone()));
    assert!(!again.exists(("device", 1usize)));
    assert!(again.read(|m, _| m.perf.device == tm_app::views::Device::Disk(1)));
    again.right_click(("device", 0usize));
    again.click("顯示隱藏的裝置");
    assert!(again.exists(("device", 1usize)));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
fn the_view_menu_shows_who_keeps_the_computer_awake(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    app.click("view");
    app.menu("誰讓電腦不能睡眠");
    app.settle();
    let body = app.read(|m, _| m.dialog.as_ref().unwrap().body.to_string());
    assert!(body.starts_with("不讓電腦睡眠\n・程式："), "{body}");
    assert!(body.contains("理由：正在播放影片"), "{body}");
}

/// 各張卡片在這個視窗大小下，「最耗資源的程式」完整看得到幾列。
#[gpui_kit::test]
fn every_card_leaves_room_for_the_busiest_programs(cx: &mut TestAppContext) {
    for (width, height) in [(1280., 800.), (800., 560.)] {
        let mut app = open_sized(
            cx,
            Page::Performance,
            None,
            Some(size(px(width), px(height))),
        );
        app.wait_for(|app| app.read(|m, _| m.history.len() > 1));
        for card in 0..12usize {
            if !app.exists(("device", card)) {
                break;
            }
            app.click(("device", card));
            let device = app.read(|m, _| m.perf.device);
            let rows = (0..5usize)
                .filter(|&row| {
                    app.exists(("top", row)) && app.bounds(("top", row)).bottom() <= px(height)
                })
                .count();
            println!("{width}x{height} {device:?} {rows}");
            if height == 800. {
                assert!(rows >= 4, "{device:?} 只看得到 {rows} 列");
            }
        }
    }
}

#[gpui_kit::test]
fn a_card_that_shows_up_late_is_reselected_unless_one_was_clicked(cx: &mut TestAppContext) {
    let dir = config("late-card");
    Store::new(dir.clone())
        .save(&Settings {
            last_device: Some("net:晚出現的網卡".into()),
            ..Settings::default()
        })
        .unwrap();
    let arrive = |snapshot: &mut Snapshot| {
        let mut late = Arc::make_mut(&mut snapshot.perf).networks[0].clone();
        late.name = "晚出現的網卡".into();
        late.interface_id = 999;
        Arc::make_mut(&mut snapshot.perf).networks.push(late);
    };
    for clicked in [false, true] {
        let mut app = open(cx, Page::Performance, Some(dir.clone()));
        if clicked {
            app.click(("device", 1usize));
        } else {
            assert!(app.read(|m, _| m.perf.device == Device::Cpu));
        }
        let before = app.read(|m, _| m.perf.device);
        app.sample(arrive);
        let expected = if clicked {
            before
        } else {
            Device::Network(999)
        };
        assert!(app.read(|m, _| m.perf.device) == expected, "{clicked}");
        drop(app);
        Store::new(dir.clone())
            .save(&Settings {
                last_device: Some("net:晚出現的網卡".into()),
                ..Settings::default()
            })
            .unwrap();
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
fn disk_cards_follow_the_disk_and_one_card_always_stays(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, Some(config("disk-id")));
    app.sample(|s| Arc::make_mut(&mut s.perf).disks[0].id = Some("abc".into()));
    app.right_click(("device", 2usize));
    app.click("隱藏");
    assert_eq!(
        app.read(|m, _| m.settings.hidden_devices.clone()),
        ["disk#abc"]
    );
    // 換了編號還是同一顆。
    app.sample(|s| {
        Arc::make_mut(&mut s.perf).disks[0].id = Some("abc".into());
        Arc::make_mut(&mut s.perf).disks[0].disk_number = 7;
    });
    assert!(app.read(|m, _| m.perf.device != Device::Disk(7)));
    assert!(!app.exists(("device", 4usize)) || app.read(|m, _| m.perf.device != Device::Disk(7)));
    // 把剩下的裝置都拔掉、唯一的也收著：露出第一張。
    let main = app.main.clone();
    app.cx.update(|_, cx| {
        main.update(cx, |m, _| {
            m.settings.hidden_devices = vec!["cpu".into(), "memory".into()];
        })
    });
    app.sample(|s| {
        Arc::make_mut(&mut s.perf).disks.clear();
        Arc::make_mut(&mut s.perf).networks.clear();
        Arc::make_mut(&mut s.perf).gpus.clear();
        Arc::make_mut(&mut s.perf).npus.clear();
        Arc::make_mut(&mut s.perf).battery = None;
    });
    assert!(app.exists(("device", 0usize)));
    assert!(app.read(|m, _| m.perf.device == Device::Cpu));
}

#[gpui_kit::test]
fn locked_and_sleeping_disks_say_so(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    app.click(("device", 2usize));
    app.sample(|s| {
        Arc::make_mut(&mut s.perf).disks[0].asleep = true;
        Arc::make_mut(&mut s.perf).disks[0].volumes[0].locked = true;
    });
    app.keys("ctrl-c");
    let text = clipboard(&mut app);
    assert!(text.contains("休眠中") && text.contains("已鎖定"), "{text}");
}

#[gpui_kit::test]
fn a_computer_without_watts_says_so_instead_of_a_dash(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    app.wait_for(|app| app.read(|m, _| m.history.len() > 1));
    assert!(!app.exists("no-watts"));
    app.sample(|s| Arc::make_mut(&mut s.perf).cpu.package_watts = Reading::Unsupported);
    assert!(app.exists("no-watts"));
}

#[gpui_kit::test]
fn frozen_charts_stay_at_the_moment_they_were_stopped(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    let held = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    app.cx.simulate_modifiers_change(held);
    app.settle();
    let (shown, recorded) = app.read(|m, _| (m.shown_history().len(), m.history.len()));
    let main = app.main.clone();
    app.cx
        .update(|_, cx| main.update(cx, |main, cx| main.refresh_now(cx)));
    app.wait_for(|app| app.read(|m, _| m.history.len() > recorded));
    // 換卡片看到的也是那一刻。
    app.click(("device", 1usize));
    assert_eq!(app.read(|m, _| m.shown_history().len()), shown);
    app.cx.simulate_modifiers_change(Modifiers::default());
    app.settle();
    assert!(app.read(|m, _| m.shown_history().len() > shown));
}

#[gpui_kit::test]
fn ctrl_c_in_the_search_box_copies_the_search_text(cx: &mut TestAppContext) {
    let mut app = details(cx);
    app.search("notepad");
    app.keys("ctrl-f");
    app.keys("ctrl-c");
    assert_eq!(clipboard(&mut app), "notepad");
}

#[gpui_kit::test]
fn a_long_menu_shows_there_is_more_and_keeps_copy_near_the_top(cx: &mut TestAppContext) {
    let short = size(px(800.), px(360.));
    let mut app = open_sized(cx, Page::Details, None, Some(short));
    app.pick_detail("notepad");
    app.keys("shift-f10");
    app.settle();
    assert!(app.exists("menu-more-down"));
    assert!(!app.exists("menu-more-up"));
    assert!(app.bounds(SharedString::from("複製 ▸")).bottom() <= px(360.));
}

#[gpui_kit::test]
fn refusing_administrator_for_power_requests_says_why_nothing_shows(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes, None);
    app.actions.refuse_power_requests();
    app.click("view");
    app.menu("誰讓電腦不能睡眠");
    app.settle();
    assert_eq!(app.notice(), "沒有取得系統管理員權限，看不到清單");
}

#[gpui_kit::test]
fn a_hidden_disk_does_not_flash_before_its_serial_is_read(cx: &mut TestAppContext) {
    let dir = config("disk-waiting");
    Store::new(dir.clone())
        .save(&Settings {
            hidden_devices: vec!["disk#abc".into()],
            ..Settings::default()
        })
        .unwrap();
    let mut app = open(cx, Page::Performance, Some(dir.clone()));
    let main = app.main.clone();
    // 全部在同一次更新裡做，背景的假資料插不進來。
    app.cx.update(|_, cx| {
        main.update(cx, |m, cx| {
            // 讓 7 號碟過了 `later` 毫秒後變成 `id`，回傳有沒有列出來。
            let mut see = |id: Option<&str>, later: u64| {
                let mut snapshot = (*m.snapshot).clone();
                snapshot.at_ms += later;
                let disk = &mut Arc::make_mut(&mut snapshot.perf).disks[0];
                (disk.disk_number, disk.id) = (7, id.map(Into::into));
                disk.model = if id.is_some() { "型號" } else { "" }.into();
                m.apply_snapshot(snapshot, cx);
                m.devices().iter().any(|d| d.1 == Device::Disk(7))
            };
            // 剛插上、序號還沒讀到：先不畫。
            assert!(!see(None, 1000));
            // 讀到了：照常列出（藏不藏照設定）。
            assert!(see(Some("abc"), 1000));
            assert!(!see(None, 1000));
            // 一直讀不到：幾秒後照編號畫。
            assert!(see(None, 6000));
        });
    });
    drop(app);
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
fn a_waiting_disk_leaves_the_other_cards_where_they_belong(cx: &mut TestAppContext) {
    let dir = config("disk-waiting-cards");
    Store::new(dir.clone())
        .save(&Settings {
            hidden_devices: vec!["disk#abc".into()],
            ..Settings::default()
        })
        .unwrap();
    let mut app = open(cx, Page::Performance, Some(dir.clone()));
    let main = app.main.clone();
    // 全部在同一次更新裡做，背景的假資料插不進來。
    app.cx.update(|window, cx| {
        main.update(cx, |m, cx| {
            let mut snapshot = (*m.snapshot).clone();
            snapshot.at_ms += 1000;
            let disk = &mut Arc::make_mut(&mut snapshot.perf).disks[0];
            (disk.disk_number, disk.id, disk.model) = (7, None, "".into());
            m.apply_snapshot(snapshot, cx);
        });
        window.render_frame(cx);
        let expected: Vec<Device> = main.read(cx).devices().iter().map(|d| d.1).collect();
        assert!(!expected.contains(&Device::Disk(7)));
        // 畫出來的卡：照位置排，一張張點下去看是哪個裝置。
        let mut drawn: Vec<(usize, Bounds<Pixels>)> = (0..64usize)
            .filter_map(|i| {
                let card = window.try_find(("device", i))?;
                Some((i, card.bounds()))
            })
            .collect();
        drawn.sort_by(|a, b| {
            let (a, b) = (a.1.origin, b.1.origin);
            (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap()
        });
        let shown: Vec<Device> = drawn
            .iter()
            .map(|&(i, _)| {
                window.click(("device", i), cx);
                main.read(cx).perf.device
            })
            .collect();
        assert_eq!(shown, expected);
    });
    drop(app);
    let _ = std::fs::remove_dir_all(dir);
}

/// 暫停中補查用的來源：取樣一律沒有溫度與空間，只有補查拿得到。
struct OnlyWatched(DemoSource, Arc<Mutex<Held>>);

#[derive(Default)]
struct Held {
    /// 下一次補查回這個溫度。
    celsius: f32,
    /// 有放：那次補查等收到才回來。
    gate: Option<std::sync::mpsc::Receiver<()>>,
    finished: usize,
}

impl Source for OnlyWatched {
    fn snapshot(&mut self, now_ms: u64) -> Snapshot {
        let mut snapshot = self.0.snapshot(now_ms);
        let perf = Arc::make_mut(&mut snapshot.perf);
        for disk in &mut perf.disks {
            (disk.temperature_c, disk.volumes) = (Reading::Unsupported, Vec::new());
        }
        for card in &mut perf.gpus {
            card.temperature_c = Reading::Unsupported;
        }
        snapshot
    }
    fn watched_query(&self) -> tm_core::source::HardwareQuery {
        let held = self.1.clone();
        let (celsius, gate) = {
            let mut held = held.lock().unwrap();
            (held.celsius, held.gate.take())
        };
        // 示範資料的磁碟 0、1 與顯示卡。
        let mut snapshot = DemoSource::new(1).snapshot(1);
        let perf = Arc::make_mut(&mut snapshot.perf);
        let disk = tm_core::source::DiskReading {
            temperature_c: Reading::Value(celsius),
            volumes: perf.disks[0].volumes.clone(),
            asleep: false,
        };
        let card = tm_core::source::GpuReading {
            temperature_c: Reading::Value(celsius),
            asleep: false,
        };
        let readings = tm_core::source::Readings {
            disks: perf
                .disks
                .iter()
                .map(|d| (d.disk_number, disk.clone()))
                .collect(),
            gpus: perf.gpus.iter().map(|g| (g.adapter_id, card)).collect(),
        };
        Box::new(move || {
            if let Some(gate) = gate {
                let _ = gate.recv();
            }
            held.lock().unwrap().finished += 1;
            readings
        })
    }
    fn services(&mut self) -> Reading<Vec<Service>> {
        self.0.services()
    }
    fn startup(&mut self) -> Reading<Vec<StartupItem>> {
        self.0.startup()
    }
    fn users(&mut self) -> Reading<Vec<User>> {
        self.0.users()
    }
    fn connections(&mut self) -> Reading<Vec<Connection>> {
        self.0.connections()
    }
    fn app_history(&mut self) -> Reading<Vec<AppHistory>> {
        self.0.app_history()
    }
}

#[gpui_kit::test]
fn a_paused_performance_page_fills_in_readings_without_moving_the_graphs(cx: &mut TestAppContext) {
    let held = Arc::new(Mutex::new(Held {
        celsius: 55.,
        ..Held::default()
    }));
    let (mut options, _, _) = fixture(Page::Processes, Duration::ZERO);
    options.source = DataSource::Live(Box::new(OnlyWatched(DemoSource::new(50), held.clone())));
    let mut app = open_with(cx, options);
    app.wait_for(|app| app.rows() > 0);
    app.speed(UpdateSpeed::Paused);
    let shows = |app: &mut App, celsius: f32| {
        app.read(|m, _| {
            let perf = &m.snapshot.perf;
            let disk = perf.disks.first();
            disk.is_some_and(|d| {
                d.temperature_c == Reading::Value(celsius) && !d.volumes.is_empty()
            }) && perf.gpus[0].temperature_c == Reading::Value(celsius)
        })
    };
    let points = |app: &mut App| {
        app.read(|m, _| m.history.series(tm_core::history::SPAN_MS, |_| None).len())
    };
    let at = |app: &mut App| app.read(|m, _| m.snapshot.at_ms);

    app.click(Page::Performance.id());
    app.wait_for(|app| shows(app, 55.));
    let (before, first) = (points(&mut app), at(&mut app));

    // F5 換了一份：再補一次，圖只多 F5 那一點。
    held.lock().unwrap().celsius = 66.;
    app.keys("f5");
    app.wait_for(|app| shows(app, 66.));
    assert!(at(&mut app) > first);
    assert_eq!(points(&mut app), before + 1);

    // F5 後讓那次補查卡住，回傳放行用的一端。
    let stuck = |app: &mut App, celsius: f32| {
        let (open_gate, gate) = std::sync::mpsc::channel();
        {
            let mut held = held.lock().unwrap();
            (held.celsius, held.gate) = (celsius, Some(gate));
        }
        app.keys("f5");
        app.wait_for(|_| held.lock().unwrap().gate.is_none());
        open_gate
    };
    let release = |app: &mut App, open_gate: std::sync::mpsc::Sender<()>| {
        let done = held.lock().unwrap().finished;
        open_gate.send(()).unwrap();
        app.wait_for(|_| held.lock().unwrap().finished > done);
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(5));
            app.settle();
        }
    };

    // 晚到時畫面已經換一份：丟掉。
    let late = stuck(&mut app, 99.);
    held.lock().unwrap().celsius = 77.;
    app.keys("f5");
    app.wait_for(|app| shows(app, 77.));
    release(&mut app, late);
    assert!(shows(&mut app, 77.));

    // 晚到時已經恢復更新：丟掉。
    let late = stuck(&mut app, 88.);
    app.speed(UpdateSpeed::High);
    release(&mut app, late);
    assert!(!shows(&mut app, 88.));
}

#[gpui_kit::test]
fn temperatures_and_space_are_asked_only_when_someone_needs_them(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    let watch = app.read(|m, _| m.watch());
    assert!(watch.disk_space && watch.disk_temperature && !watch.gpus.is_empty());
    assert!(watch.power);
    // 換到別頁：瓦數不用每次讀。
    let main = app.main.clone();
    app.cx
        .update(|window, cx| main.update(cx, |m, cx| m.show_page(Page::Processes, window, cx)));
    assert!(app.read(|m, _| !m.watch().power));
    app.cx
        .update(|window, cx| main.update(cx, |m, cx| m.show_page(Page::Performance, window, cx)));
    assert!(app.read(|m, _| m.watch().power));
    let main = app.main.clone();
    app.cx.update(|_, cx| {
        main.update(cx, |m, cx| {
            // 縮到系統匣、沒開提醒：什麼都不查。
            m.set_visible(false, cx);
            m.settings.alerts.enabled = false;
            assert_eq!(m.watch(), Default::default());
            // 開了磁碟空間提醒：只查空間。
            m.settings.alerts.enabled = true;
            m.settings.alerts.disk_free_bytes = Some(1 << 30);
            let watch = m.watch();
            assert!(watch.disk_space && !watch.disk_temperature && watch.gpus.is_empty());
        });
    });
}

#[gpui_kit::test]
fn a_device_plugged_in_long_after_opening_does_not_take_over(cx: &mut TestAppContext) {
    let dir = config("very-late-card");
    Store::new(dir.clone())
        .save(&Settings {
            last_device: Some("net:晚出現的網卡".into()),
            ..Settings::default()
        })
        .unwrap();
    let mut app = open(cx, Page::Performance, Some(dir.clone()));
    app.sample(|s| s.at_ms += 60_000);
    app.sample(|s| {
        let perf = Arc::make_mut(&mut s.perf);
        let mut late = perf.networks[0].clone();
        (late.name, late.interface_id) = ("晚出現的網卡".into(), 999);
        perf.networks.push(late);
    });
    assert!(app.read(|m, _| m.perf.device == Device::Cpu));
    drop(app);
    let _ = std::fs::remove_dir_all(dir);
}

/// 右鍵選單裡有沒有這一項。
fn offers(app: &mut App, label: &str) -> bool {
    let label = label.to_owned();
    app.read(move |m, _| {
        m.menu.as_ref().is_some_and(|menu| {
            menu.items.iter().any(|item| {
                matches!(item, tm_app::ui::popup::Item::Command { label: l, .. }
                    if l.as_ref() == label)
            })
        })
    })
}

#[gpui_kit::test]
fn the_file_manager_item_only_shows_when_it_is_there(cx: &mut TestAppContext) {
    const ITEM: &str = "用檔案總管 FM 打開所在資料夾";
    // 選單很長：視窗開大一點，整張看得到。
    let mut app = open_sized(cx, Page::Details, None, Some(size(px(1280.), px(1200.))));
    app.quiet();
    // 合併的那一列不能開位置：一個程式一列。
    app.ungroup();
    app.right_click(("row", 0usize));
    assert!(offers(&mut app, "開啟檔案位置"));
    assert!(!offers(&mut app, ITEM), "沒找到 FM 不出現");
    app.keys("escape");
    let main = app.main.clone();
    app.cx.update(|_, cx| {
        main.update(cx, |main, _| {
            main.use_file_manager(Some(PathBuf::from(r"C:\假\fm.exe")));
        });
    });
    app.right_click(("row", 0usize));
    assert!(offers(&mut app, ITEM));
    assert!(offers(&mut app, "開啟檔案位置"), "原本的保留");
    app.click(ITEM);
    let opened = app.actions.performed();
    assert!(
        opened.iter().any(|a| matches!(a,
            Action::OpenInFileManager { manager, .. } if manager == r"C:\假\fm.exe")),
        "{opened:?}"
    );
    // 開的時候發現不能用了（被換成舊版）：說一聲，那一項拿掉。
    app.actions
        .answer_with(|_| Err(ActionError::failed(|| "找不到".to_owned())));
    app.right_click(("row", 0usize));
    app.click(ITEM);
    app.right_click(("row", 0usize));
    assert!(!offers(&mut app, ITEM));
    assert!(offers(&mut app, "開啟檔案位置"));
}

#[gpui_kit::test]
fn a_selection_from_outside_lands_on_the_right_program(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Performance, None);
    app.quiet();
    let key = app.read(|m, _| m.snapshot.processes[3].key);
    let ask = |app: &mut App, key: ProcessKey| {
        let main = app.main.clone();
        app.cx.update(|window, cx| {
            main.update(cx, |main, cx| main.select_process(key, window, cx));
        });
        app.settle();
    };
    ask(&mut app, key);
    app.wait_for(|app| app.read(|m, _| m.page == Page::Details));
    assert_eq!(app.cursor(), Some(RowKey::Process(key)));
    assert_eq!(app.selected(), 1);
    assert!(app.read(|m, _| m.notice.is_none()));
    // 編號一樣、建立時間不同：原本那個已經結束。
    let reused = ProcessKey {
        created: key.created + 1,
        ..key
    };
    app.click("performance");
    ask(&mut app, reused);
    app.wait_for(|app| app.read(|m, _| m.notice.is_some()));
    assert_eq!(
        app.read(|m, _| m.notice.clone().unwrap()),
        "那個程式已經結束"
    );
    assert_eq!(app.read(|m, _| m.page), Page::Performance);
    // 只選取：沒有叫任何動作。
    assert!(app.actions.performed().is_empty());
    // 下一次轉送成功，「已經結束」自己消失。
    ask(&mut app, key);
    app.wait_for(|app| app.read(|m, _| m.page == Page::Details));
    assert!(app.read(|m, _| m.notice.is_none()));
}

#[gpui_kit::test]
fn dragging_across_the_timeline_selects_a_range_and_a_click_still_picks_a_moment(
    cx: &mut TestAppContext,
) {
    let mut app = open(cx, Page::Performance, None);
    app.sample(|snapshot| snapshot.at_ms += 90_000);
    for range in ["span-30", "span-day"] {
        app.click(range);
        app.wait_for(|app| app.exists(("chart", 0usize)));
        let chart = app.bounds(("chart", 0usize));
        let at = |part: f32| point(chart.left() + chart.size.width * part, chart.center().y);
        let left = Some(MouseButton::Left);
        app.cx
            .simulate_mouse_down(at(0.3), MouseButton::Left, Modifiers::default());
        app.cx
            .simulate_mouse_move(at(0.7), left, Modifiers::default());
        app.cx
            .simulate_mouse_up(at(0.8), MouseButton::Left, Modifiers::default());
        app.settle();
        assert!(app.exists("selected"), "{range}");
        assert!(!app.exists("picked"), "{range}");
        assert!(app.exists("picked-report"), "{range}");
        assert!(!app.exists("export-picked"), "{range}");
        app.click("picked-report");
        assert!(app.exists("sheet"), "{range}");
        app.click("sheet-close");
        assert!(app.exists("selected"), "{range}");

        app.cx.simulate_click(at(0.5), Modifiers::default());
        app.settle();
        assert!(app.exists("picked"), "{range}");
        assert!(!app.exists("selected"), "{range}");
        app.click("unpick");
        assert!(!app.exists("picked") && !app.exists("selected"), "{range}");
    }
}

#[gpui_kit::test]
fn programs_left_by_ai_are_ticked_ended_or_kept(cx: &mut TestAppContext) {
    let actions = Arc::new(FakeActions::new());
    actions.answer_with(|_| Err(ActionError::Gone));
    let mut source = DemoSource::new(40).with_ai_left();
    source.churn_every = 0;
    let options = Options {
        source: DataSource::Demo(Box::new(source)),
        config_dir: None,
        theme: Some(Theme::Light),
        page: Some(Page::Processes),
        prefill: 0,
        sample: false,
        stats: None,
        no_activate: true,
        low_memory: false,
        actions: actions.clone(),
        elevated: false,
        security: None,
    };
    let mut app = open_with(cx, options);
    app.wait_for(|app| app.read(|m, _| m.snapshot.at_ms != 0));
    app.run(Command::AiLeft(true));
    // 三串；有在接受連線的那一個沒有勾。
    assert_eq!(app.rows(), 3);
    assert_eq!(app.selected(), 2);
    // 單純點一下就是取消或選取。
    app.click(("row", 0usize));
    let after = app.selected();
    assert!(after == 1 || after == 3, "{after}");
    app.click(("row", 0usize));
    assert_eq!(app.selected(), 2);
    let listed: Vec<ProcessKey> = app.read(|m, _| {
        m.snapshot
            .ai_left
            .iter()
            .filter(|row| !row.listening)
            .flat_map(|row| row.members.iter().copied())
            .collect()
    });
    app.run(Command::EndTask);
    assert!(app.exists("dialog-ok"), "一定先問");
    assert!(actions.performed().is_empty());
    app.click("dialog-ok");
    // 只結束視窗上列的那些，一個一個來；已經自己結束的不當成錯誤。
    app.wait_for(|_| actions.performed().len() == listed.len());
    let mut sent: Vec<ProcessKey> = actions
        .performed()
        .iter()
        .map(|a| match a {
            Action::EndProcess { key } => *key,
            other => panic!("{other:?}"),
        })
        .collect();
    let mut expected = listed.clone();
    sent.sort();
    expected.sort();
    assert_eq!(sent, expected);
    assert!(app.read(|m, _| m.notice.is_none()));
    // 「留著」：不再列。
    app.run(Command::AiLeft(false));
    app.run(Command::AiLeft(true));
    let before = app.rows();
    app.run(Command::KeepAiLeft);
    app.wait_for(|app| app.rows() < before);
    app.run(Command::AiLeft(false));
    assert!(app.rows() > 3);
}
