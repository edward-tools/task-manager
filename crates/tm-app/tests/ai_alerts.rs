//! 「AI 連線」與提醒接到畫面上的行為。資料與動作都是假的；AI 走測試自己的管道名稱與設定資料夾。
#![cfg(windows)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, Modifiers, MouseButton, ScrollDelta, ScrollEvent,
    SharedString, TestAppContext, VisualTestContext, point, px, size,
};
use serde_json::{Value, json};
use tm_ai::client::Client;
use tm_ai::feed::Own;
use tm_ai::server::Server;
use tm_ai::service::{Answer, Ask, Config, Service};
use tm_ai::tools::Code;
use tm_app::companion::AiState;
use tm_app::demo::DemoSource;
use tm_app::shell::Shell;
use tm_app::views::Command;
use tm_app::{DataSource, Main, Options, Page};
use tm_core::action::Action;
use tm_core::fake::FakeActions;
use tm_core::hotkey::Hotkey;
use tm_core::settings::{Settings, Store, Theme, UpdateSpeed};
use tm_core::{Category, ProcessKey, ProcessKind, Reading, Snapshot, Source};
use tm_win::tray::Event;

/// 確認框的防誤按與間隔時間之後。
const SETTLED: Duration = Duration::from_millis(1100);

/// 假的系統匣：記下發了什麼通知、圖示掛不掛。
struct FakeShell {
    toasts: Arc<Mutex<Vec<(String, String)>>>,
    icon: Arc<Mutex<Option<bool>>>,
    events: (async_channel::Sender<Event>, async_channel::Receiver<Event>),
}

impl FakeShell {
    fn new(app: &App) -> Self {
        Self {
            toasts: app.toasts.clone(),
            icon: app.icon.clone(),
            events: async_channel::unbounded(),
        }
    }
}

impl Shell for FakeShell {
    fn claim(&mut self) -> bool {
        true
    }
    fn icon(&mut self, visible: bool) {
        *self.icon.lock().unwrap() = Some(visible);
    }
    fn status(&mut self, _: String, _: Option<f32>) {}
    fn topmost(&mut self, _: bool) {}
    fn hotkey(&mut self, _: Option<Hotkey>) -> Result<(), String> {
        Ok(())
    }
    fn notify(&mut self, title: &str, text: &str) {
        self.toasts
            .lock()
            .unwrap()
            .push((title.into(), text.into()));
    }
}

struct App {
    main: Entity<Main>,
    /// 系統匣圖示現在要不要顯示。
    icon: Arc<Mutex<Option<bool>>>,
    cx: VisualTestContext,
    actions: Arc<FakeActions>,
    pipe: String,
    folder: PathBuf,
    /// 發出去的 Windows 通知（標題、內容）。
    toasts: Arc<Mutex<Vec<(String, String)>>>,
}

fn next_name(name: &str) -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!(
        "{name}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    )
}

fn open(cx: &mut TestAppContext, page: Page) -> App {
    open_as(cx, page, false)
}

/// `elevated`＝TM 以系統管理員身分執行。
fn open_as(cx: &mut TestAppContext, page: Page, elevated: bool) -> App {
    let name = next_name("ai-alerts");
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(&name);
    let _ = std::fs::remove_dir_all(&folder);
    let actions = Arc::new(FakeActions::new());
    let mut source = DemoSource::new(500);
    source.churn_every = 0;
    let options = Options {
        // 不用 `Demo`：示範資料模式不開 AI 管道。
        source: DataSource::Live(Box::new(source)),
        config_dir: Some(folder.clone()),
        theme: Some(Theme::Light),
        page: Some(page),
        prefill: 0,
        sample: false,
        stats: None,
        no_activate: true,
        low_memory: false,
        actions: actions.clone(),
        elevated,
        security: None,
    };
    cx.background_executor.allow_parking();
    cx.update(tm_app::init);
    let mut main = None;
    // 設定頁很長，視窗開高一點讓每個控制項都點得到。
    let dimensions = size(px(1280.), px(2700.));
    let window = cx.open_window(dimensions, |window, cx| {
        let view = cx.new(|cx| Main::new(options, window, cx));
        main = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx);
    let mut app = App {
        main: main.unwrap(),
        cx,
        actions,
        pipe: format!(r"\\.\pipe\tm-app-{name}"),
        folder,
        toasts: Arc::default(),
        icon: Arc::default(),
    };
    let (pipe, shell) = (app.pipe.clone(), FakeShell::new(&app));
    let events = shell.events.1.clone();
    let main = app.main.clone();
    app.cx.update(|window, cx| {
        window.activate_window();
        main.update(cx, |main, cx| {
            main.companion.use_pipe(pipe);
            main.attach_shell(Box::new(shell), events, window, cx);
        });
    });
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
        while !ready(self) {
            assert!(start.elapsed() < Duration::from_secs(20), "等太久");
            thread::sleep(Duration::from_millis(20));
            // 畫面的定時工作用的是測試時鐘。
            self.cx.executor().advance_clock(Duration::from_millis(300));
            self.settle();
        }
    }

    /// 過一段真的時間（讓定時工作也跑）。
    fn pass(&mut self, time: Duration) {
        thread::sleep(time);
        self.cx.executor().advance_clock(time);
        self.settle();
    }

    fn read<R>(&mut self, read: impl FnOnce(&Main) -> R) -> R {
        let main = self.main.clone();
        self.cx.update(|_, cx| read(main.read(cx)))
    }

    fn click(&mut self, id: impl Into<gpui_kit::ElementId>) {
        self.cx.update(|window, cx| window.click(id.into(), cx));
        self.settle();
    }

    fn exists(&mut self, id: impl Into<gpui_kit::ElementId>) -> bool {
        self.cx
            .update(|window, _| window.try_find(id.into()).is_some())
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.settle();
    }

    /// 按下再放開（控制項在放開時才算按了一次）。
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

    fn title(&mut self) -> Option<String> {
        self.read(|m| m.dialog.as_ref().map(|d| d.title.to_string()))
    }

    /// 在另一條執行緒當 AI 工具問一件事，畫面照常跑。
    fn ask(&mut self, tool: &str, args: Value) -> Answer {
        let mut client = Client::new(Some(self.pipe.clone())).unwrap();
        client.assume_running(|| true);
        let ask = Ask {
            tool: tool.to_owned(),
            args: args.as_object().unwrap().clone(),
        };
        let asking = thread::spawn(move || client.ask(&ask));
        self.wait_for(|_| asking.is_finished());
        asking.join().unwrap()
    }

    fn turn_ai_on(&mut self) {
        let main = self.main.clone();
        self.cx.update(|window, cx| {
            main.update(cx, |main, cx| main.set_ai_connection(true, window, cx))
        });
        self.settle();
        assert!(self.read(|m| m.companion.serving_ai()));
    }

    fn process(&mut self, image: &str) -> ProcessKey {
        self.read(|m| {
            m.snapshot
                .processes
                .iter()
                .find(|p| &*p.info.image == image)
                .unwrap()
                .key
        })
    }

    fn end(&mut self, key: ProcessKey) -> Answer {
        self.ask(
            "end_process",
            json!({"pid": key.pid, "created_filetime": key.created.to_string()}),
        )
    }

    fn job_status(&mut self, answer: Answer) -> String {
        let Answer::Data(data) = answer else {
            panic!("{answer:?}");
        };
        let job = self.ask("job", json!({"id": data["job"]["id"]}));
        let Answer::Data(job) = job else {
            panic!("{job:?}");
        };
        job["job"]["status"].as_str().unwrap().to_owned()
    }

    fn saved(&self) -> Settings {
        Store::new(&self.folder).peek().unwrap_or_default()
    }
}

fn off(answer: &Answer) -> bool {
    matches!(
        answer,
        Answer::Error {
            code: Code::AiOff,
            ..
        }
    )
}

#[gpui_kit::test]
fn one_switch_in_settings_controls_ai_and_shows_in_the_sidebar(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Settings);
    assert!(!app.exists("ai-status"), "預設關");
    assert!(off(&app.ask("processes", json!({}))));

    app.click("ai-connection");
    assert!(app.saved().ai_connection);
    assert!(app.read(|m| m.companion.serving_ai()));
    assert!(matches!(app.ask("processes", json!({})), Answer::Data(_)));
    // 側欄的小狀態點了到設定頁。
    app.click("processes");
    app.click("ai-status");
    assert_eq!(app.read(|m| m.page), Page::Settings);

    app.click("ai-connection");
    assert!(!app.saved().ai_connection);
    assert!(!app.exists("ai-status"));
    assert!(off(&app.ask("processes", json!({}))));

    // 示範的程式資料夾沒有說明檔：照實說。
    app.click("ai-guide");
    let notice = app.read(|m| m.notice.clone()).unwrap();
    assert!(notice.contains("安裝到AI工具.md"), "{notice}");
    assert!(app.actions.performed().is_empty());
}

#[gpui_kit::test]
fn a_dangerous_ai_request_waits_for_the_user_and_defaults_to_cancel(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes);
    app.turn_ai_on();
    let critical = app.process("lsass.exe");
    let waiting = app.end(critical);
    app.wait_for(|app| app.title().is_some());
    let title = app.title().unwrap();
    assert!(
        title.starts_with("AI 要求：") && title.contains(&format!("PID {}", critical.pid)),
        "{title}"
    );
    assert!(app.read(|m| m.dialog.as_ref().unwrap().default_cancel));
    assert_eq!(app.toasts.lock().unwrap().len(), 1);

    // 剛跳出來時按什麼都不算。
    app.keys("enter");
    app.click("dialog-ok");
    assert!(app.title().is_some());
    assert!(app.actions.performed().is_empty());
    // Enter 是取消。
    app.pass(SETTLED);
    app.keys("enter");
    assert_eq!(app.title(), None);
    assert!(app.actions.performed().is_empty());
    assert_eq!(app.job_status(waiting), "failed");
    assert!(app.exists("ai-note"));

    // 再要一次、按確定才做。
    app.pass(SETTLED);
    let waiting = app.end(critical);
    app.wait_for(|app| app.title().is_some());
    app.pass(SETTLED);
    app.click("dialog-ok");
    assert_eq!(
        app.actions.performed(),
        [Action::EndProcess { key: critical }]
    );
    assert_eq!(app.job_status(waiting), "done");
    app.click("ai-note-ok");
    assert!(!app.exists("ai-note"));
}

#[gpui_kit::test]
fn ai_requests_wait_their_turn_and_never_swap_the_open_dialog(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes);
    app.turn_ai_on();
    let (first, second) = (app.process("lsass.exe"), app.process("csrss.exe"));
    // 使用者自己的對話框開著。
    app.click("run-new");
    app.end(first);
    app.pass(SETTLED);
    assert_eq!(app.title().as_deref(), Some("建立新工作"));
    app.keys("escape");
    // 剛關掉不馬上換成別的。
    assert_eq!(app.title(), None);
    app.wait_for(|app| app.title().is_some());
    let shown = app.title().unwrap();
    assert!(shown.contains(&format!("PID {}", first.pid)), "{shown}");
    app.end(second);
    app.pass(SETTLED);
    assert_eq!(app.title(), Some(shown));
    app.keys("escape");
    app.wait_for(|app| app.title().is_some());
    let next = app.title().unwrap();
    assert!(next.contains(&format!("PID {}", second.pid)), "{next}");

    assert_eq!(app.actions.ai_revoked(), 0);
    // 關掉 AI 連線：排隊與畫面上的都作廢，什麼都沒做。
    let main = app.main.clone();
    app.cx
        .update(|window, cx| main.update(cx, |main, cx| main.set_ai_connection(false, window, cx)));
    app.settle();
    assert_eq!(app.title(), None);
    assert_eq!(app.actions.ai_revoked(), 1);
    assert!(app.actions.performed().is_empty());
}

#[gpui_kit::test]
fn the_permission_switches_show_with_the_connection_and_are_saved(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Settings);
    assert!(!app.exists("ai-allow-services"));
    app.turn_ai_on();
    for id in [
        "ai-allow-look",
        "ai-allow-processes",
        "ai-allow-services",
        "ai-allow-startup",
        "ai-show-commands",
    ] {
        assert!(app.exists(id), "{id}");
    }
    // 全新安裝：全開、先問我。
    let saved = app.saved();
    assert!(saved.ai_ask_first);
    assert_eq!(saved.ai_allow(), tm_core::settings::AiAllow::ALL);
    app.click("ai-allow-services");
    app.click("ai-show-commands");
    app.click("ai-allow-look");
    let allow = app.saved().ai_allow();
    assert!(!allow.services && !allow.commands);
    assert!(allow.processes && allow.startup);
    app.click("ai-allow-services");
    assert!(app.saved().ai_allow().services);
}

#[gpui_kit::test]
fn a_minimized_window_still_tells_the_user_about_ai_requests(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes);
    app.turn_ai_on();
    let busy = app.process("chrome.exe");
    let main = app.main.clone();
    // 這裡看的是不用確認就做完的通知。
    app.cx.update(|_, cx| {
        main.update(cx, |main, cx| {
            main.settings.ai_ask_first = false;
            main.companion.set_ask_first(false);
            // 設定檔也要是關的：服務那一端做之前會看它。
            main.save(cx);
            main.set_visible(false, cx)
        })
    });
    let done = app.end(busy);
    assert_eq!(app.job_status(done), "done");
    app.wait_for(|app| !app.toasts.lock().unwrap().is_empty());
    let (title, body) = app.toasts.lock().unwrap()[0].clone();
    assert_eq!(title, "AI 要求");
    assert!(
        body.contains(&busy.pid.to_string()) && body.contains("已完成"),
        "{body}"
    );
}

#[gpui_kit::test]
fn switching_off_in_another_window_switches_this_one_off(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes);
    app.turn_ai_on();
    let store = Store::new(&app.folder);
    let base = store.load().unwrap().0;
    let mut other = base.clone();
    other.ai_connection = false;
    store.save_changes(&base, &other).unwrap();
    app.wait_for(|app| !app.read(|m| m.settings.ai_connection));
    assert!(!app.read(|m| m.companion.serving_ai()));
    assert!(off(&app.ask("processes", json!({}))));
}

/// 扮別的程式：直接改設定檔裡的幾個欄位。
fn rewrite(folder: &std::path::Path, changes: &[(&str, bool)]) {
    let file = Store::new(folder).file();
    let mut value: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    for (key, on) in changes {
        value[*key] = json!(on);
    }
    std::fs::write(file, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
}

/// 別人改設定檔：變嚴的 2 秒內跟上；放寬的要在畫面上同意，不套用就寫回去。
#[gpui_kit::test]
fn a_file_changed_from_outside_cannot_loosen_ai_without_the_user(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes);
    app.turn_ai_on();
    assert!(app.saved().ai_ask_first);
    // 變嚴：直接跟。
    rewrite(&app.folder, &[("ai_block_services", true)]);
    app.wait_for(|app| app.read(|m| m.settings.ai_block_services));
    assert_eq!(app.title(), None);

    // 放寬：先問，還沒回答前照舊。
    let loose = [("ai_ask_first", false), ("ai_block_services", false)];
    rewrite(&app.folder, &loose);
    app.wait_for(|app| app.title().is_some());
    assert_eq!(app.title().as_deref(), Some("要放寬 AI 的權限嗎？"));
    let body = app.read(|m| m.dialog.as_ref().unwrap().body.to_string());
    assert!(
        body.contains("關掉「AI 要改東西時先問我」") && body.contains("打開「控制服務"),
        "{body}"
    );
    assert!(app.read(|m| m.settings.ai_ask_first && m.settings.ai_block_services));
    // 剛跳出來時按什麼都不算。
    app.click("dialog-ok");
    assert!(app.title().is_some() && app.read(|m| m.settings.ai_ask_first));
    // 這時存別的設定：不帶進放寬的值，也不蓋掉檔案裡的。
    let main = app.main.clone();
    app.cx.update(|_, cx| {
        main.update(cx, |main, cx| {
            main.settings.tree_view = true;
            main.save(cx);
        })
    });
    let saved = app.saved();
    assert!(saved.tree_view && !saved.ai_ask_first && !saved.ai_block_services);
    assert!(app.read(|m| m.settings.ai_ask_first && m.settings.ai_block_services));

    // 不套用：寫回較嚴的值，不再問。
    app.pass(SETTLED);
    app.click("dialog-cancel");
    let saved = app.saved();
    assert!(saved.tree_view && saved.ai_ask_first && saved.ai_block_services);
    for _ in 0..3 {
        app.pass(Duration::from_millis(2100));
        assert_eq!(app.title(), None);
    }

    // 套用：照檔案的值。
    rewrite(&app.folder, &loose);
    app.wait_for(|app| app.title().is_some());
    app.pass(SETTLED);
    app.click("dialog-ok");
    assert!(app.read(|m| !m.settings.ai_ask_first && !m.settings.ai_block_services));
    assert!(!app.saved().ai_ask_first);
    app.pass(Duration::from_millis(2100));
    assert_eq!(app.title(), None);
}

/// 關著的 AI 連線被改成打開：同意前不開管道；改回去問題就收掉。
#[gpui_kit::test]
fn turning_the_connection_on_from_outside_waits_for_the_user(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes);
    app.turn_ai_on();
    let main = app.main.clone();
    app.cx
        .update(|window, cx| main.update(cx, |main, cx| main.set_ai_connection(false, window, cx)));
    app.settle();
    rewrite(&app.folder, &[("ai_connection", true)]);
    app.wait_for(|app| app.title().is_some());
    assert!(!app.read(|m| m.settings.ai_connection || m.companion.serving_ai()));
    rewrite(&app.folder, &[("ai_connection", false)]);
    app.wait_for(|app| app.title().is_none());

    rewrite(&app.folder, &[("ai_connection", true)]);
    app.wait_for(|app| app.title().is_some());
    app.pass(SETTLED);
    app.click("dialog-ok");
    app.wait_for(|app| app.read(|m| m.companion.serving_ai()));
}

#[gpui_kit::test]
fn held_admin_rights_show_on_screen_and_can_be_given_back(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes);
    assert!(!app.exists("admin-held") && !app.exists("admin-release"));
    app.actions.set_helper(true);
    app.wait_for(|app| app.exists("admin-release"));
    app.click("admin-release");
    assert!(!tm_core::action::Actions::helper_active(&*app.actions));
    assert!(!app.exists("admin-held"));
}

#[gpui_kit::test]
fn the_ai_action_log_can_be_opened_and_cleared(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Settings);
    app.turn_ai_on();
    let file = app.folder.join("ai-log.jsonl");
    // 按鈕在設定頁下面，捲過去。
    let scroll = |app: &mut App| {
        app.cx.simulate_event(ScrollEvent {
            position: point(px(600.), px(400.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-4000.))),
            ..Default::default()
        });
        app.settle();
    };
    scroll(&mut app);
    app.click("ai-log-open");
    assert!(app.actions.performed().is_empty());

    let busy = app.process("chrome.exe");
    let waiting = app.end(busy);
    app.wait_for(|app| app.title().is_some());
    app.pass(SETTLED);
    app.click("dialog-ok");
    assert_eq!(app.job_status(waiting), "done");
    let text = std::fs::read_to_string(&file).unwrap();
    let line: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!(line["tool"], "end_process");
    assert_eq!(line["result"], "done");
    assert_eq!(line["confirmation"], "allowed");

    app.click("ai-log-open");
    let opened = app.actions.performed().pop().unwrap();
    assert!(
        matches!(&opened, Action::Run { command, elevated: false } if command.contains("ai-log.jsonl")),
        "{opened:?}"
    );
    app.click("ai-log-clear");
    assert!(!file.exists());
}

#[gpui_kit::test]
fn the_new_switches_work_from_the_keyboard(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Settings);
    // 往回走：說明與關於五個按鈕、紀錄的兩個按鈕、複製指令、開啟說明、「先問我」開關、
    // AI 開關、提醒開關。
    for _ in 0..11 {
        app.press("shift-tab");
    }
    app.press("space");
    assert!(app.saved().ai_connection);
    // 提醒關著時，中間還有「清除存證」、「過去的提醒」的查看、「嚴重事件提醒」開關。
    for _ in 0..4 {
        app.press("shift-tab");
    }
    app.press("space");
    assert!(app.saved().alerts.enabled);
}

/// 整機 CPU 與記憶體用量固定的一份資料。
fn busy(base: &Snapshot, second: u64, cpu: f32, memory: f64) -> Snapshot {
    let mut snapshot = base.clone();
    snapshot.at_ms = base.at_ms + second * 1000;
    snapshot.restarted = false;
    let mut perf = (*base.perf).clone();
    perf.cpu.total = Reading::Value(cpu);
    perf.memory.in_use =
        Reading::Value((base.hardware.memory_total as f64 * memory / 100.0) as u64);
    snapshot.perf = Arc::new(perf);
    // 只看整機，單一程式不超過。
    for process in &mut snapshot.processes {
        process.cpu = Reading::Value(0.0);
    }
    snapshot
}

#[gpui_kit::test]
fn alerts_are_off_until_turned_on_then_tell_once_and_lead_to_the_page(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Settings);
    let base = DemoSource::new(20).snapshot(1_000_000);
    let feed = |app: &mut App, seconds: std::ops::Range<u64>, cpu: f32, memory: f64| {
        let main = app.main.clone();
        app.cx.update(|_, cx| {
            main.update(cx, |main, cx| {
                for second in seconds {
                    main.apply_snapshot(busy(&base, second, cpu, memory), cx);
                }
            })
        });
        app.settle();
    };
    feed(&mut app, 0..80, 99.0, 10.0);
    assert!(!app.exists("alert-note"), "預設關");
    assert!(!app.exists("alert-cpu-less"));

    app.click("alerts");
    assert!(app.saved().alerts.enabled);
    // 改門檻與時間、關掉一項，都存起來。
    app.click("alert-cpu-less");
    app.click("alert-for-10");
    app.click("alert-process-memory");
    let saved = app.saved().alerts;
    assert_eq!(saved.cpu_percent, Some(85.0));
    assert_eq!(saved.for_seconds, 10);
    assert_eq!(saved.process_memory_bytes, Some(4 << 30));
    app.click("alert-process-memory");
    assert_eq!(app.saved().alerts.process_memory_bytes, None);

    feed(&mut app, 100..130, 87.0, 10.0);
    assert!(app.exists("alert-note"));
    assert_eq!(app.toasts.lock().unwrap().len(), 1, "一直超過也只說一次");
    // 一分鐘內又有別的：只列在視窗上方，不再跳通知。
    feed(&mut app, 130..145, 87.0, 95.0);
    assert_eq!(app.toasts.lock().unwrap().len(), 1);
    app.click("alert-open");
    assert_eq!(app.read(|m| m.page), Page::Performance);
    app.click("alert-ok");
    assert!(!app.exists("alert-note"));
    // 降下來夠久、隔超過一分鐘再超過：再說一次，列出占最多的程式。
    feed(&mut app, 145..200, 1.0, 10.0);
    feed(&mut app, 200..230, 1.0, 95.0);
    let toasts = app.toasts.lock().unwrap().clone();
    assert_eq!(toasts.len(), 2);
    assert!(
        toasts[1].1.contains("記憶體不足") && toasts[1].1.contains("占最多："),
        "{}",
        toasts[1].1
    );
}

#[gpui_kit::test]
fn waiting_for_the_user_keeps_the_tray_icon_up(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes);
    let main = app.main.clone();
    app.cx.update(|_, cx| {
        main.update(cx, |main, _| main.settings.tray_only_when_hidden = true);
    });
    app.turn_ai_on();
    assert_eq!(*app.icon.lock().unwrap(), Some(false), "平常不顯示");
    let critical = app.process("lsass.exe");
    app.end(critical);
    app.wait_for(|app| app.title().is_some());
    assert_eq!(*app.icon.lock().unwrap(), Some(true));
    assert_eq!(app.toasts.lock().unwrap()[0].0, "AI 要求需要你確認");
    app.pass(SETTLED);
    app.keys("escape");
    let icon = app.icon.clone();
    app.wait_for(move |_| *icon.lock().unwrap() == Some(false));
}

#[gpui_kit::test]
fn buttons_in_the_small_window_leave_the_main_dialog_alone(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes);
    app.click("run-new");
    let main = app.main.clone();
    app.cx.update(|window, cx| {
        main.update(cx, |main, cx| {
            // 對話框開著時開小視窗（系統匣、快捷鍵叫出來的那一路）。
            let dialog = main.dialog.take();
            main.run(Command::MiniOpen, window, cx);
            main.dialog = dialog;
        });
    });
    app.wait_for(|app| app.read(|m| m.mini_window().is_some()));
    let mini: AnyWindowHandle = app.read(|m| m.mini_window().unwrap());
    let mut mini = VisualTestContext::from_window(mini, &app.cx);
    mini.update(|window, cx| {
        window.render_frame(cx);
        window.click(SharedString::from("mini-pin"), cx);
    });
    mini.run_until_parked();
    app.settle();
    assert!(app.saved().mini.unpinned, "小視窗的按鈕有作用");
    assert_eq!(app.title().as_deref(), Some("建立新工作"));
}

#[gpui_kit::test]
fn an_ai_confirmation_ends_hotkey_capture(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Settings);
    app.turn_ai_on();
    app.click("hotkey-set");
    let critical = app.process("lsass.exe");
    app.end(critical);
    app.wait_for(|app| app.title().is_some());
    app.pass(SETTLED);
    app.keys("escape");
    assert_eq!(app.title(), None, "按鍵還被快捷鍵攔著");
}

#[gpui_kit::test]
fn the_smallest_window_still_reaches_the_ai_status_and_settings(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes);
    app.turn_ai_on();
    app.cx.simulate_resize(size(px(640.), px(420.)));
    app.settle();
    // 側欄放不下就捲到底。
    app.cx.simulate_event(ScrollEvent {
        position: point(px(20.), px(300.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(-2000.))),
        ..Default::default()
    });
    app.settle();
    for id in ["ai-status", "settings"] {
        let bounds = app
            .cx
            .update(|window, _| window.find(SharedString::from(id)).bounds());
        assert!(
            bounds.top() >= px(0.) && bounds.bottom() <= px(420.),
            "{id} {bounds:?}"
        );
    }
    app.click("ai-status");
    assert_eq!(app.read(|m| m.page), Page::Settings);
}

impl App {
    fn update(
        &mut self,
        update: impl FnOnce(&mut Main, &mut gpui_kit::Window, &mut gpui_kit::Context<Main>),
    ) {
        let main = self.main.clone();
        self.cx
            .update(|window, cx| main.update(cx, |main, cx| update(main, window, cx)));
        self.settle();
    }

    fn activate(&mut self) {
        self.cx.update(|window, _| window.activate_window());
        self.settle();
    }

    /// 在確認鈕上按下滑鼠，拖到別的地方才放開。
    fn press_and_drag_off(&mut self) {
        let at = self.cx.update(|window, _| {
            window
                .find(SharedString::from("dialog-ok"))
                .bounds()
                .center()
        });
        self.cx
            .simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        self.cx.simulate_mouse_up(
            point(px(5.), px(5.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        self.settle();
    }

    /// 主視窗被要求重畫幾次（從呼叫這裡起算）。
    fn redraw_requests(&mut self) -> Arc<AtomicUsize> {
        let count = Arc::new(AtomicUsize::new(0));
        let (seen, main) = (count.clone(), self.main.clone());
        self.cx.update(|_, cx| {
            cx.observe(&main, move |_, _| {
                seen.fetch_add(1, Ordering::SeqCst);
            })
            .detach();
        });
        count
    }

    fn feed(&mut self, seconds: std::ops::Range<u64>, make: impl Fn(u64) -> Snapshot) {
        let main = self.main.clone();
        self.cx.update(|_, cx| {
            main.update(cx, |main, cx| {
                for second in seconds {
                    main.apply_snapshot(make(second), cx);
                }
            })
        });
        self.settle();
    }

    fn alerts_after_ten_seconds(&mut self) {
        self.update(|main, _, cx| {
            main.settings.alerts.enabled = true;
            main.settings.alerts.for_seconds = 10;
            main.save(cx);
        });
    }
}

#[gpui_kit::test]
fn the_confirmation_arms_only_once_the_user_can_see_it(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes);
    app.turn_ai_on();
    let critical = app.process("lsass.exe");
    // 使用者在別的視窗時要求才進來。
    app.cx.deactivate_window();
    app.end(critical);
    app.wait_for(|app| app.title().is_some());
    app.pass(SETTLED);
    app.activate();
    app.click("dialog-ok");
    assert!(app.actions.performed().is_empty(), "剛看到就算數了");
    // 看到之後又離開、再回來：重新算。
    app.pass(SETTLED);
    app.cx.deactivate_window();
    app.pass(SETTLED);
    app.activate();
    app.click("dialog-ok");
    assert!(app.actions.performed().is_empty(), "回來沒有重新算");
    app.pass(SETTLED);
    app.click("dialog-ok");
    assert_eq!(app.actions.performed().len(), 1);
}

#[gpui_kit::test]
fn nothing_pressed_before_it_arms_moves_focus_to_the_button(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes);
    app.turn_ai_on();
    let critical = app.process("lsass.exe");
    for attempt in ["tab", "shift-tab", "mouse"] {
        app.pass(SETTLED);
        app.end(critical);
        app.wait_for(|app| app.title().is_some());
        if attempt == "mouse" {
            app.press_and_drag_off();
        } else {
            app.press(attempt);
        }
        app.pass(SETTLED);
        app.press("enter");
        assert_eq!(app.title(), None, "{attempt}");
        assert!(
            app.actions.performed().is_empty(),
            "{attempt}：Enter 變成同意"
        );
    }
}

#[gpui_kit::test]
fn an_ai_notification_only_brings_the_window_back(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes);
    app.turn_ai_on();
    app.alerts_after_ten_seconds();
    let base = DemoSource::new(20).snapshot(1_000_000);
    app.feed(0..30, |second| busy(&base, second, 99.0, 10.0));
    app.pass(SETTLED);
    // 上面餵的是固定資料，換回真的清單。
    app.cx.simulate_keystrokes("f5");
    app.wait_for(|app| app.read(|m| m.snapshot.processes.len() > 100));
    let critical = app.process("lsass.exe");
    app.end(critical);
    app.wait_for(|app| app.title().is_some());
    let title = app.title();
    app.update(|main, window, cx| main.tray_event(Event::Notification, window, cx));
    assert_eq!(app.read(|m| m.page), Page::Processes, "AI 通知跳去提醒的頁");
    assert_eq!(app.title(), title);
}

#[gpui_kit::test]
fn an_alert_notification_leads_to_what_that_notification_said(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Settings);
    app.alerts_after_ten_seconds();
    let base = DemoSource::new(20).snapshot(1_000_000);
    app.feed(0..15, |second| busy(&base, second, 99.0, 10.0));
    assert_eq!(app.toasts.lock().unwrap().len(), 1);
    // 一分鐘內又有單一程式超過：只列在上方，沒有發通知。
    app.feed(15..30, |second| {
        let mut snapshot = busy(&base, second, 99.0, 10.0);
        snapshot.processes[0].cpu = Reading::Value(95.0);
        snapshot
    });
    assert_eq!(app.toasts.lock().unwrap().len(), 1);
    app.update(|main, window, cx| main.tray_event(Event::Notification, window, cx));
    assert_eq!(app.read(|m| m.page), Page::Performance);

    // 使用者的對話框開著：不換頁、不蓋掉，提醒列留著自己按。
    app.click("run-new");
    app.update(|main, window, cx| main.tray_event(Event::Notification, window, cx));
    assert_eq!(app.title().as_deref(), Some("建立新工作"));
    assert!(app.exists("alert-note"));
}

#[gpui_kit::test]
fn the_alert_bar_shows_and_goes_on_pages_that_do_not_redraw(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Settings);
    app.alerts_after_ten_seconds();
    let base = DemoSource::new(20).snapshot(1_000_000);
    app.feed(0..5, |second| busy(&base, second, 1.0, 10.0));
    let redraws = app.redraw_requests();
    app.feed(5..20, |second| busy(&base, second, 99.0, 10.0));
    let shown = redraws.load(Ordering::SeqCst);
    assert!(shown >= 1, "提醒列沒有要求重畫");
    app.feed(20..40, |second| busy(&base, second, 99.0, 10.0));
    assert_eq!(redraws.load(Ordering::SeqCst), shown, "沒有變化卻一直重畫");

    // 另一個視窗關掉提醒：提醒列跟著消失。
    let store = Store::new(&app.folder);
    let base_settings = store.load().unwrap().0;
    let mut other = base_settings.clone();
    other.alerts.enabled = false;
    store.save_changes(&base_settings, &other).unwrap();
    app.wait_for(|app| !app.read(|m| m.settings.alerts.enabled));
    assert!(!app.exists("alert-note"));
}

#[gpui_kit::test]
fn a_process_alert_can_be_acted_on_ignored_and_looked_up_later(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes);
    app.alerts_after_ten_seconds();
    app.update(|main, _, cx| {
        main.settings.confirm_end = true;
        main.save(cx);
    });
    // 用現在的時間：背景寫檔照系統時間清舊提醒，太舊的戳記會被清掉。
    let base = DemoSource::new(20).snapshot(tm_app::views::now_ms());
    let (at, key, path) = base
        .processes
        .iter()
        .enumerate()
        .find_map(|(i, p)| {
            let path = p.info.path.get()?.to_string();
            (p.info.kind == ProcessKind::Normal && p.info.category == Category::App)
                .then_some((i, p.key, path))
        })
        .unwrap();
    let over = |second| {
        let mut snapshot = busy(&base, second, 1.0, 10.0);
        snapshot.processes[at].cpu = Reading::Value(95.0);
        snapshot
    };
    app.feed(0..15, over);
    assert!(app.exists(("alert-efficiency", 0usize)));
    // 停掉自動取樣，畫面上的清單就是餵進去的那一份。
    app.update(|main, _, cx| main.set_speed(UpdateSpeed::Paused, cx));
    app.feed(15..16, over);
    app.click(("alert-efficiency", 0usize));
    if app.title().is_some() {
        app.pass(SETTLED);
        app.click("dialog-ok");
    }
    assert!(matches!(
        app.actions.performed().as_slice(),
        [Action::SetEfficiency { key: k, on: true }] if *k == key
    ));
    // 結束工作照平常先問。
    app.feed(16..17, over);
    app.click(("alert-end", 0usize));
    assert!(app.title().is_some());
    app.press("escape");
    assert_eq!(app.actions.performed().len(), 1);
    // 同一個 PID 但啟動時間不同＝不是同一個程式。
    app.feed(17..18, |second| {
        let mut snapshot = over(second);
        snapshot.processes[at].key.created += 1;
        snapshot
    });
    app.click(("alert-end", 0usize));
    assert_eq!(app.title(), None);
    assert_eq!(app.actions.performed().len(), 1);

    app.click(("alert-ignore", 0usize));
    assert!(!app.exists("alert-note"));
    assert_eq!(app.saved().alerts.ignored, [path]);
    app.update(|main, _, cx| main.set_speed(UpdateSpeed::Normal, cx));
    app.feed(20..50, over);
    assert!(!app.exists("alert-note"), "忽略了還提醒");

    let past = tm_core::alert::read_past(&app.folder.join("history"), 60_000).unwrap();
    assert_eq!(past.len(), 1, "{past:?}");
    // 圖上停到記號的位置看得到是哪一則。
    // 先停掉自動取樣：電腦慢時它會在中途送來一筆「真的現在」的資料，時間比餵的早，
    // 歷史會把餵進去的點當成未來丟掉，記號就不在圖上了。
    app.update(|main, _, cx| main.set_speed(UpdateSpeed::Paused, cx));
    app.update(|main, window, cx| main.show_page(Page::Performance, window, cx));
    app.wait_for(|app| {
        // 停掉之前就送出的那一筆可能晚到：再餵一筆，讓圖的右緣回到餵的時間。
        app.feed(50..51, over);
        let chart = app
            .cx
            .update(|window, _| window.find(("chart", 0usize)).bounds());
        let latest = base.at_ms + 50_000;
        let age = (latest - past[0].at_ms) as f32 / 1000.;
        app.cx.simulate_mouse_move(
            gpui_kit::point(
                chart.right() - chart.size.width * (age / 60.),
                chart.center().y,
            ),
            None,
            Modifiers::default(),
        );
        app.settle();
        app.exists(("chart-alert", 0usize))
    });
    app.update(|main, window, cx| main.show_page(Page::Settings, window, cx));
    app.click("past-alerts");
    assert_eq!(app.title().as_deref(), Some("過去的提醒"));
    app.press("escape");
    app.click(("unignore", 0usize));
    assert!(app.saved().alerts.ignored.is_empty());
}

#[gpui_kit::test]
fn a_paused_screen_neither_judges_nor_counts_the_time(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes);
    app.alerts_after_ten_seconds();
    let base = DemoSource::new(20).snapshot(1_000_000);
    let over = |second| busy(&base, second, 99.0, 10.0);
    app.feed(0..7, over);
    app.update(|main, _, cx| main.set_speed(UpdateSpeed::Paused, cx));
    // 暫停中按 F5、AI 做完動作都還是會送快照來。
    app.feed(7..30, over);
    assert!(!app.exists("alert-note"), "暫停中跳提醒");
    app.update(|main, _, cx| main.set_speed(UpdateSpeed::Normal, cx));
    app.feed(30..36, over);
    assert!(!app.exists("alert-note"), "暫停前後的時間接起來算了");
    app.feed(36..45, over);
    assert!(app.exists("alert-note"));
}

#[gpui_kit::test]
fn a_short_pause_without_samples_is_not_counted(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Processes);
    app.alerts_after_ten_seconds();
    let base = DemoSource::new(20).snapshot(1_000_000);
    let over = |second| busy(&base, second, 99.0, 10.0);
    app.feed(0..7, over);
    app.update(|main, _, cx| {
        main.set_speed(UpdateSpeed::Paused, cx);
        main.set_speed(UpdateSpeed::Normal, cx);
    });
    app.feed(12..16, over);
    assert!(!app.exists("alert-note"));
}

#[gpui_kit::test]
fn taking_over_from_another_window_updates_the_screen(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Settings);
    let mut source = DemoSource::new(20);
    source.churn_every = 0;
    let other = Service::new(Config {
        source: Arc::new(Own::new(Box::new(move || Box::new(source)))),
        actions: Arc::new(FakeActions::new()),
        history_dir: None,
        events: Box::new(|_| {}),
    });
    let other = Server::start(Arc::new(other), Some(&app.pipe))
        .unwrap()
        .unwrap();
    app.update(|main, window, cx| main.set_ai_connection(true, window, cx));
    assert_eq!(app.read(|m| m.companion.ai_state()), AiState::OtherWindow);
    let redraws = app.redraw_requests();
    drop(other);
    app.pass(Duration::from_millis(5_500));
    app.wait_for(|app| app.read(|m| m.companion.serving_ai()));
    assert!(
        redraws.load(Ordering::SeqCst) >= 1,
        "畫面停在「另一個視窗」"
    );
}

/// 「先問我」旁寫清楚：關著時停服務、停用啟動項目會直接做。
#[test]
fn the_ask_first_note_says_what_happens_when_it_is_off() {
    use tm_core::i18n;
    let note = i18n::zh::app::ai::ask_note();
    // 只說開放給 AI 的動作，需要系統管理員權限時 Windows 仍會問。
    assert!(
        note.contains("開放給 AI 的動作") && note.contains("停止服務、停用啟動項目"),
        "{note}"
    );
    assert!(
        note.contains("需要重新取得系統管理員權限時，Windows 仍會詢問"),
        "{note}"
    );
    let note = i18n::en::app::ai::ask_note();
    assert!(
        note.contains("actions you allow AI") && note.contains("stopping services"),
        "{note}"
    );
    assert!(
        note.contains("Windows still asks when administrator rights need to be obtained again"),
        "{note}"
    );
    for text in [
        i18n::zh::app::ai::admin_warning(),
        i18n::en::app::ai::admin_warning(),
    ] {
        assert!(
            text.contains("開放給 AI 的動作") || text.contains("actions you allow AI"),
            "{text}"
        );
    }
}

/// 系統管理員身分、AI 連線開著、「先問我」關著：AI 狀態旁有提醒；只顯示，不改設定、不跳視窗。
#[gpui_kit::test]
fn an_elevated_window_that_never_asks_says_so_beside_the_ai_status(cx: &mut TestAppContext) {
    let mut app = open_as(cx, Page::Settings, true);
    let warned = |app: &mut App| {
        let side = app.exists("ai-status-warning");
        assert_eq!(side, app.exists("ai-admin-warning"));
        side
    };
    let ask = |app: &mut App, ask: bool| {
        app.update(move |main, _, cx| {
            main.settings.ai_ask_first = ask;
            main.companion.set_ask_first(ask);
            cx.notify();
        })
    };
    ask(&mut app, false);
    assert!(!warned(&mut app), "AI 連線沒開");
    app.turn_ai_on();
    assert!(warned(&mut app));
    assert!(app.title().is_none());
    assert!(!app.read(|m| m.settings.ai_ask_first));
    ask(&mut app, true);
    assert!(!warned(&mut app), "會先問");
    ask(&mut app, false);
    // 最小的視窗側欄只剩圖示，提醒的記號還在；提示文字裡狀態與提醒都在。
    app.cx.simulate_resize(size(px(640.), px(420.)));
    app.settle();
    assert!(app.exists("ai-status-warning"));
    let hint = app.read(|m| m.ai_status_tip()).unwrap();
    for part in [
        tm_core::i18n::zh::app::ai::serving(),
        tm_core::i18n::zh::app::ai::admin_warning_short(),
    ] {
        assert!(hint.contains(part), "{hint}");
    }
}

#[gpui_kit::test]
fn a_normal_window_never_shows_the_admin_reminder(cx: &mut TestAppContext) {
    let mut app = open(cx, Page::Settings);
    app.turn_ai_on();
    app.update(|main, _, cx| {
        main.settings.ai_ask_first = false;
        cx.notify();
    });
    assert!(!app.exists("ai-status-warning") && !app.exists("ai-admin-warning"));
}
