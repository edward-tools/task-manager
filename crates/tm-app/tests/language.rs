//! 切換畫面語言。語言是整個程序共用的，所以自己一個檔、只有一個測試。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Entity, TestAppContext, VisualTestContext, px, size};
use tm_app::demo::DemoSource;
use tm_app::language::LanguageContext;
use tm_app::ui::table::TableEvent;
use tm_app::{DataSource, Main, Options, Page};
use tm_core::fake::FakeActions;
use tm_core::i18n::{Lang, Language};
use tm_core::settings::{Settings, Store, Theme};

struct App {
    main: Entity<Main>,
    cx: VisualTestContext,
}

fn folder(name: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/testdata")
        .join(format!("language-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn open(cx: &mut TestAppContext, config_dir: PathBuf, ask: bool) -> App {
    let mut source = DemoSource::new(50);
    source.churn_every = 0;
    let options = Options {
        source: DataSource::Demo(Box::new(source)),
        config_dir: Some(config_dir),
        theme: Some(Theme::Light),
        page: Some(Page::Settings),
        prefill: 30,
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
    cx.update(|cx| {
        cx.set_global(LanguageContext {
            ask,
            ..LanguageContext::default()
        });
    });
    let mut main = None;
    let window = cx.open_window(size(px(1100.), px(4000.)), |window, cx| {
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

    fn click(&mut self, id: &'static str) {
        self.cx.update(|window, cx| window.click(id, cx));
        self.settle();
    }

    fn exists(&mut self, id: &'static str) -> bool {
        self.cx.update(|window, _| window.try_find(id).is_some())
    }

    fn show(&mut self, page: Page) {
        let main = self.main.clone();
        self.cx
            .update(|window, cx| main.update(cx, |m, cx| m.show_page(page, window, cx)));
        self.settle();
    }

    /// 目前這張表的欄寬。
    fn widths(&mut self) -> Vec<f32> {
        let main = self.main.clone();
        self.cx.update(|_, cx| {
            let table = main.read(cx).table().expect("這一頁有表格");
            table.read(cx).columns.iter().map(|c| c.width).collect()
        })
    }

    /// 目前這張表的欄名。
    fn titles(&mut self) -> Vec<String> {
        let main = self.main.clone();
        self.cx.update(|_, cx| {
            let table = main.read(cx).table().expect("這一頁有表格");
            table
                .read(cx)
                .columns
                .iter()
                .map(|c| c.title.to_string())
                .collect()
        })
    }
}

/// 照存起來的語言重開一次，回傳處理程序頁的欄寬。
fn reopened(cx: &mut TestAppContext, dir: &Path) -> Vec<f32> {
    tm_core::i18n::set(Lang::En);
    let mut app = open(cx, dir.to_path_buf(), false);
    app.show(Page::Processes);
    app.widths()
}

fn saved(folder: &Path) -> Settings {
    Store::new(folder).load().unwrap().0
}

fn chinese(text: &str) -> bool {
    text.chars().any(|c| matches!(c, '\u{4E00}'..='\u{9FFF}'))
}

const PAGES: [Page; 6] = [
    Page::Processes,
    Page::AppHistory,
    Page::Startup,
    Page::Users,
    Page::Details,
    Page::Services,
];

#[gpui_kit::test]
fn switching_the_language_changes_the_screen_and_is_saved(cx: &mut TestAppContext) {
    tm_core::i18n::set(Lang::Zh);
    let dir = folder("switch");
    let mut app = open(cx, dir.clone(), false);
    assert!(app.read(|m| m.dialog.is_none()));
    // 先把表格建起來：切換時快取住的欄名要跟著換。
    app.show(Page::Processes);
    let processes = app.titles();
    let zh_widths = app.widths();
    assert!(processes.iter().any(|t| t == "名稱"), "{processes:?}");
    app.show(Page::Settings);
    app.click("language-En");
    assert_eq!(saved(&dir).language, Some(Language::En));
    assert_eq!(Page::Processes.label(), "Processes");
    for page in PAGES {
        app.show(page);
        let titles = app.titles();
        assert!(!titles.iter().any(|t| chinese(t)), "{page:?}: {titles:?}");
    }
    // 中文時就建好的表，切成英文後欄寬要放得下英文欄名。
    app.show(Page::Processes);
    assert!(app.widths().iter().zip(&zh_widths).any(|(en, zh)| en > zh));
    for page in [Page::Performance, Page::Connections, Page::LocalAi] {
        app.show(page);
    }
    app.show(Page::Settings);
    app.click("language-Zh");
    assert_eq!(saved(&dir).language, Some(Language::Zh));
    assert_eq!(Page::Processes.label(), "處理程序");
    app.show(Page::Processes);
    assert_eq!(app.titles(), processes);
    // 切到英文放寬的欄，切回來要回到原本的寬度。
    assert_eq!(app.widths(), zh_widths);

    // 中文介面排過序（欄位設定整張存起來），改英文再重開：沒拉過的欄用英文預設。
    let main = app.main.clone();
    app.cx.update(|_, cx| {
        let table = main.read(cx).table().unwrap().clone();
        table.update(cx, |table, cx| {
            // 第二欄當作使用者拉過的。
            table.columns[1].width = 333.;
            table.columns[1].custom = true;
            cx.emit(TableEvent::Sort("cpu"));
        });
    });
    app.settle();
    let mut settings = saved(&dir);
    assert!(settings.tables.contains_key(Page::Processes.id()));
    settings.language = Some(Language::En);
    Store::new(&dir).save(&settings).unwrap();
    let en_widths = reopened(cx, &dir);
    assert_eq!(en_widths[1], 333.);
    assert!(
        en_widths
            .iter()
            .zip(&zh_widths)
            .skip(2)
            .any(|(en, zh)| en > zh)
    );

    // 1.1.2 存的檔沒有記是不是拉過：跟預設一樣的跟著語言走，不一樣的留著。
    for table in settings.tables.values_mut() {
        for (at, column) in table.columns.iter_mut().enumerate() {
            column.custom = None;
            column.width = if at == 1 { 333. } else { zh_widths[at] };
        }
    }
    Store::new(&dir).save(&settings).unwrap();
    assert_eq!(reopened(cx, &dir), en_widths);
    tm_core::i18n::set(Lang::Zh);

    // 第一次開啟的詢問：兩種語言並列，沒有取消鈕；選了就存起來。
    let dir = folder("ask");
    let mut app = open(cx, dir.clone(), true);
    assert!(app.read(|m| m.dialog.is_some()));
    assert!(app.exists("ask-language-System"));
    assert!(app.exists("ask-language-Zh"));
    assert!(!app.exists("dialog-cancel"));
    assert!(!app.exists("dialog-ok"));
    app.click("ask-language-En");
    assert!(app.read(|m| m.dialog.is_none()));
    assert_eq!(saved(&dir).language, Some(Language::En));
    assert_eq!(Page::Settings.label(), "Settings");
    tm_core::i18n::set(Lang::Zh);
}
