//! 資安提醒的畫面。系統狀態是假的，不查這台電腦。

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, ElementId, Entity, TestAppContext, VisualTestContext};
use tm_app::demo::DemoSource;
use tm_app::{DataSource, Main, Options, Page};
use tm_core::fake::FakeActions;
use tm_core::security::{Places, Probe, Protection, SystemState};
use tm_core::settings::Theme;

#[derive(Default)]
struct FakeProbe {
    firewall_off: AtomicBool,
    asked: AtomicUsize,
    /// 時鐘往前撥多少毫秒。
    skew: AtomicU64,
}

impl Probe for FakeProbe {
    fn places(&self) -> Places {
        Places::default()
    }

    fn quick(&self) -> SystemState {
        self.asked.fetch_add(1, Ordering::SeqCst);
        SystemState::default()
    }

    fn slow(&self) -> SystemState {
        SystemState {
            protection: Some(Protection {
                firewall: Some(!self.firewall_off.load(Ordering::SeqCst)),
                ..Protection::default()
            }),
            entries: Some(Vec::new()),
            ..self.quick()
        }
    }

    fn now_ms(&self) -> u64 {
        tm_app::views::now_ms() + self.skew.load(Ordering::SeqCst)
    }
}

/// 語言是整個行程共用的、有一個測試會切換，所以一次跑一個。
static TURN: Mutex<()> = Mutex::new(());

struct App {
    _turn: MutexGuard<'static, ()>,
    main: Entity<Main>,
    cx: VisualTestContext,
    probe: Arc<FakeProbe>,
}

fn open(cx: &mut TestAppContext, firewall_off: bool, config_dir: Option<PathBuf>) -> App {
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let probe = Arc::new(FakeProbe::default());
    probe.firewall_off.store(firewall_off, Ordering::SeqCst);
    let mut source = DemoSource::new(20);
    source.churn_every = 0;
    let options = Options {
        source: DataSource::Demo(Box::new(source)),
        config_dir,
        theme: Some(Theme::Light),
        page: Some(Page::Processes),
        prefill: 0,
        sample: false,
        stats: None,
        no_activate: true,
        low_memory: false,
        actions: Arc::new(FakeActions::new()),
        elevated: false,
        security: Some(probe.clone()),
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
        _turn: turn,
        main: main.unwrap(),
        cx: VisualTestContext::from_window(window.into(), cx),
        probe,
    };
    app.cx.update(|window, _| window.activate_window());
    let start = Instant::now();
    loop {
        app.settle();
        let main = app.main.clone();
        if app.cx.update(|_, cx| main.read(cx).snapshot.at_ms != 0) {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "背景資料逾時");
        std::thread::sleep(Duration::from_millis(5));
    }
    app.settle();
    app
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

    fn sample_again(&mut self) {
        let main = self.main.clone();
        self.cx.update(|_, cx| {
            let snapshot = (*main.read(cx).snapshot).clone();
            main.update(cx, |main, cx| main.apply_snapshot(snapshot, cx));
        });
        self.settle();
    }
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("tm-sec-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[gpui_kit::test]
fn nothing_to_say_leaves_the_window_as_before(cx: &mut TestAppContext) {
    let mut app = open(cx, false, None);
    assert!(app.probe.asked.load(Ordering::SeqCst) > 0);
    assert!(!app.exists("security-bar"));
}

#[gpui_kit::test]
fn a_finding_is_listed_and_can_be_dismissed_and_restored(cx: &mut TestAppContext) {
    let folder = folder("dismiss");
    let mut app = open(cx, true, Some(folder.clone()));
    assert!(app.exists("security-count"));
    assert!(!app.exists(("finding", 0usize)));
    app.click("security-show");
    assert!(app.exists(("finding", 0usize)));
    app.click(("finding-known", 0usize));
    assert!(!app.exists("security-bar"));
    let file = folder.join(tm_core::security::FILE_NAME);
    let book = tm_core::security::Book::load(&file);
    assert_eq!(book.ignored.len(), 1);
    // 再取樣也不再提。
    app.sample_again();
    assert!(!app.exists("security-bar"));
    let key = book.ignored[0].key.clone();
    let main = app.main.clone();
    app.cx.update(|_, cx| {
        main.update(cx, |main, cx| main.restore_finding(&key, cx));
    });
    app.sample_again();
    assert!(app.exists("security-bar"));
    std::fs::remove_dir_all(folder).unwrap();
}

#[gpui_kit::test]
fn turned_off_means_nothing_is_asked_or_shown(cx: &mut TestAppContext) {
    let folder = folder("off");
    std::fs::write(folder.join("settings.json"), r#"{"security_off":true}"#).unwrap();
    let mut app = open(cx, true, Some(folder.clone()));
    assert_eq!(app.probe.asked.load(Ordering::SeqCst), 0);
    assert!(!app.exists("security-bar"));
    std::fs::remove_dir_all(folder).unwrap();
}

#[gpui_kit::test]
fn the_timeline_can_show_only_security_changes(cx: &mut TestAppContext) {
    let folder = folder("timeline");
    let now = tm_app::views::now_ms();
    let book = tm_core::security::Book {
        changes: vec![tm_core::security::Change {
            at_ms: now - 60_000,
            kind: tm_core::security::ChangeKind::Service,
            name: "Sample".into(),
            replaced: false,
        }],
        ..Default::default()
    };
    book.save(&folder.join(tm_core::security::FILE_NAME))
        .unwrap();
    let mut app = open(cx, false, Some(folder.clone()));
    let main = app.main.clone();
    app.cx.update(|window, cx| {
        main.update(cx, |main, cx| main.show_page(Page::Performance, window, cx))
    });
    app.settle();
    app.click("span-day");
    let start = Instant::now();
    while !app.exists("events-security") {
        assert!(start.elapsed() < Duration::from_secs(10), "清單沒出來");
        std::thread::sleep(Duration::from_millis(5));
        app.settle();
    }
    app.click("events-security");
    assert!(app.exists("events-security"));
    std::fs::remove_dir_all(folder).unwrap();
}

#[gpui_kit::test]
fn switching_off_takes_effect_at_once_even_when_paused(cx: &mut TestAppContext) {
    let folder = folder("switch");
    let mut app = open(cx, true, Some(folder.clone()));
    assert!(app.exists("security-bar"));
    let file = folder.join(tm_core::security::FILE_NAME);
    // 別的視窗（或設定頁）把開關關掉：不等下一次取樣。
    let main = app.main.clone();
    let store = tm_core::settings::Store::new(&folder);
    let base = store.load().unwrap().0;
    let mut off = base.clone();
    off.security_off = true;
    store.save_changes(&base, &off).unwrap();
    app.cx.update(|window, cx| {
        main.update(cx, |main, cx| main.follow_shared_settings(window, cx));
    });
    app.settle();
    assert!(!app.exists("security-bar"));
    let book = tm_core::security::Book::load(&file);
    assert!(book.off && book.current.is_empty() && !book.entries_seeded);
    // 開回來馬上重查。
    let asked = app.probe.asked.load(Ordering::SeqCst);
    store.save_changes(&off, &base).unwrap();
    app.cx.update(|window, cx| {
        main.update(cx, |main, cx| main.follow_shared_settings(window, cx));
    });
    app.settle();
    assert!(app.probe.asked.load(Ordering::SeqCst) > asked);
    assert!(app.exists("security-bar"));
    std::fs::remove_dir_all(folder).unwrap();
}

#[gpui_kit::test]
fn the_mark_beside_a_name_follows_the_language(cx: &mut TestAppContext) {
    use tm_core::i18n::Language;
    use tm_core::security::{Book, Finding, Kind};

    let folder = folder("language");
    std::fs::write(folder.join("settings.json"), r#"{"language":"Zh"}"#).unwrap();
    let path = r"c:\demo\sample.exe";
    let book = Book {
        current: vec![Finding {
            path: path.into(),
            kind: Kind::UnsignedFromTemp,
            subject: "sample.exe".into(),
            signer: String::new(),
            other: String::new(),
            via: String::new(),
            mark: String::new(),
            first_seen_ms: 1,
        }],
        ..Default::default()
    };
    book.save(&folder.join(tm_core::security::FILE_NAME))
        .unwrap();
    let mut app = open(cx, false, Some(folder.clone()));
    app.sample_again();
    let main = app.main.clone();
    let note = |app: &mut App| {
        app.cx
            .update(|_, cx| main.read(cx).flagged_note(path))
            .unwrap()
    };
    let before = note(&mut app);
    let choose = |app: &mut App, language| {
        app.cx.update(|window, cx| {
            main.update(cx, |main, cx| main.choose_language(language, window, cx))
        });
        app.settle();
    };
    choose(&mut app, Language::En);
    let after = note(&mut app);
    choose(&mut app, Language::Zh);
    assert_ne!(before, after);
    assert!(after.is_ascii(), "{after}");
    std::fs::remove_dir_all(folder).unwrap();
}

#[gpui_kit::test]
fn what_another_window_changed_shows_up_here(cx: &mut TestAppContext) {
    use tm_core::security::{Book, Finding, Kind};

    let folder = folder("other-window");
    let file = folder.join(tm_core::security::FILE_NAME);
    let finding = |path: &str| Finding {
        kind: Kind::UnsignedFromTemp,
        subject: "sample.exe".into(),
        path: path.into(),
        signer: String::new(),
        other: String::new(),
        via: String::new(),
        mark: String::new(),
        first_seen_ms: 1,
    };
    let (mine, theirs) = (finding(r"c:\demo\a.exe"), finding(r"c:\demo\b.exe"));
    let book = Book {
        current: vec![mine.clone()],
        ..Default::default()
    };
    book.save(&file).unwrap();
    let mut app = open(cx, false, Some(folder.clone()));
    app.sample_again();
    let main = app.main.clone();
    let marked = |app: &mut App, f: &Finding| {
        app.cx
            .update(|_, cx| main.read(cx).flagged_note(&f.path).is_some())
    };
    let judge_again = |app: &mut App| {
        app.probe.skew.fetch_add(11_000, Ordering::SeqCst);
        app.sample_again();
    };
    judge_again(&mut app);
    assert!(marked(&mut app, &mine) && app.exists("security-bar"));
    // 筆數一樣、換了一件。
    let mut book = Book::load(&file);
    book.current = vec![theirs.clone()];
    book.save(&file).unwrap();
    judge_again(&mut app);
    assert!(!marked(&mut app, &mine) && marked(&mut app, &theirs));
    // 別的視窗按了「這個我知道」。
    let mut book = Book::load(&file);
    book.ignore(&theirs);
    book.save(&file).unwrap();
    judge_again(&mut app);
    assert!(!marked(&mut app, &theirs) && !app.exists("security-bar"));
    std::fs::remove_dir_all(folder).unwrap();
}

#[gpui_kit::test]
fn switching_off_while_paused_empties_the_timeline_of_security_changes(cx: &mut TestAppContext) {
    let folder = folder("timeline-off");
    let now = tm_app::views::now_ms();
    let book = tm_core::security::Book {
        changes: vec![tm_core::security::Change {
            at_ms: now - 60_000,
            kind: tm_core::security::ChangeKind::Service,
            name: "Sample".into(),
            replaced: false,
        }],
        ..Default::default()
    };
    book.save(&folder.join(tm_core::security::FILE_NAME))
        .unwrap();
    let mut app = open(cx, false, Some(folder.clone()));
    let main = app.main.clone();
    app.cx.update(|window, cx| {
        main.update(cx, |main, cx| main.show_page(Page::Performance, window, cx))
    });
    app.settle();
    app.click("span-day");
    let start = Instant::now();
    while !app.exists("events-security") {
        assert!(start.elapsed() < Duration::from_secs(10), "清單沒出來");
        std::thread::sleep(Duration::from_millis(5));
        app.settle();
    }
    app.click("events-security");
    // 不再取樣（跟暫停一樣），從別的視窗關掉。
    let store = tm_core::settings::Store::new(&folder);
    let base = store.load().unwrap().0;
    let mut off = base.clone();
    off.security_off = true;
    store.save_changes(&base, &off).unwrap();
    app.cx.update(|window, cx| {
        main.update(cx, |main, cx| main.follow_shared_settings(window, cx));
        assert_eq!(main.read(cx).security_events(), 0);
    });
    app.settle();
    assert!(!app.exists("events-security"));
    assert_eq!(app.cx.update(|_, cx| main.read(cx).security_events()), 0);
    std::fs::remove_dir_all(folder).unwrap();
}

#[gpui_kit::test]
fn switching_back_on_brings_the_security_changes_back(cx: &mut TestAppContext) {
    let folder = folder("timeline-on");
    let book = tm_core::security::Book {
        changes: vec![tm_core::security::Change {
            at_ms: tm_app::views::now_ms() - 60_000,
            kind: tm_core::security::ChangeKind::Service,
            name: "Sample".into(),
            replaced: false,
        }],
        ..Default::default()
    };
    book.save(&folder.join(tm_core::security::FILE_NAME))
        .unwrap();
    let mut app = open(cx, false, Some(folder.clone()));
    let main = app.main.clone();
    app.cx.update(|window, cx| {
        main.update(cx, |main, cx| main.show_page(Page::Performance, window, cx))
    });
    app.settle();
    app.click("span-day");
    let start = Instant::now();
    while !app.exists("events-security") {
        assert!(start.elapsed() < Duration::from_secs(10), "清單沒出來");
        std::thread::sleep(Duration::from_millis(5));
        app.settle();
    }
    let store = tm_core::settings::Store::new(&folder);
    let on = store.load().unwrap().0;
    let mut off = on.clone();
    off.security_off = true;
    // 不再取樣（跟暫停一樣）。一次 `update` 裡連切幾下，前一次的讀取還沒做完。
    let mut saved_off = false;
    let mut flip = |app: &mut App, turns: &[bool]| {
        app.cx.update(|window, cx| {
            for &turn_off in turns {
                let (from, to) = if saved_off { (&off, &on) } else { (&on, &off) };
                if turn_off != saved_off {
                    store.save_changes(from, to).unwrap();
                    saved_off = turn_off;
                }
                main.update(cx, |main, cx| main.follow_shared_settings(window, cx));
            }
        });
        app.settle();
        app.cx.update(|_, cx| main.read(cx).security_events())
    };
    assert_eq!(flip(&mut app, &[true]), 0);
    assert_eq!(flip(&mut app, &[false]), 1);
    assert_eq!(flip(&mut app, &[true, false]), 1);
    assert_eq!(flip(&mut app, &[true, false, true]), 0);
    assert_eq!(flip(&mut app, &[false, true, false]), 1);
    assert!(app.exists("events-security"));
    std::fs::remove_dir_all(folder).unwrap();
}
