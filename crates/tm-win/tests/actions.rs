//! 動作的測試。對真的程序動手的，只動這支測試自己開的假程式（用它的 PID 與建立時間），
//! 效果用 Windows 自己的 `Get-Process` 核對。服務、啟動項目、工作階段、外殼一律用假的。

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tm_core::action::*;
use tm_core::{Priority, ProcessKey, ServiceState, StartupScope, StartupSource};
use tm_win::actions::WinActions;
use tm_win::actions::platform::{Hive, Open, Platform};
use tm_win::actions::proc::{self, Efficiency, Result};
use tm_win::actions::state::SharedState;
use tm_win::actions::system_ops;
use tm_win::admin::{AdminClient, Helper, Launcher};

const WAIT: Duration = Duration::from_secs(20);

// ---------- 假程式 ----------

/// 只有帶 `TM_ROLE` 時才做事：當假程式。最長 60 秒自己結束。
#[test]
fn child_role() {
    let Ok(role) = std::env::var("TM_ROLE") else {
        return;
    };
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(60));
        std::process::exit(0);
    });
    match role.as_str() {
        "tree" => {
            let depth: u32 = std::env::var("TM_DEPTH").unwrap().parse().unwrap();
            if depth > 0 {
                let mut child = Command::new(std::env::current_exe().unwrap())
                    .args(["child_role", "--exact", "--nocapture"])
                    .env("TM_DEPTH", (depth - 1).to_string())
                    .spawn()
                    .unwrap();
                let _ = child.wait();
            }
        }
        "deadlock" => deadlock(),
        "window" => window_loop(),
        _ => {}
    }
    println!("\nTM:ready");
    std::thread::sleep(Duration::from_secs(60));
}

/// 兩個執行緒互等兩個 mutex。
fn deadlock() {
    use windows::Win32::System::Threading::*;
    // SAFETY: 不命名的 mutex，程序結束時系統回收。
    unsafe {
        let a = CreateMutexW(None, false, None).unwrap().0 as usize;
        let b = CreateMutexW(None, false, None).unwrap().0 as usize;
        let barrier = Arc::new(std::sync::Barrier::new(2));
        for (first, second) in [(a, b), (b, a)] {
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let handle = |h: usize| windows::Win32::Foundation::HANDLE(h as *mut _);
                WaitForSingleObject(handle(first), INFINITE);
                barrier.wait();
                WaitForSingleObject(handle(second), INFINITE);
            });
        }
    }
}

/// 一個完全透明、不搶焦點、不在工作列的視窗。
fn window_loop() {
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;
    // SAFETY: 用系統內建的 STATIC 類別，訊息迴圈在同一個執行緒。
    unsafe {
        let window = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            w!("STATIC"),
            w!("tm-test"),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            200,
            100,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        SetLayeredWindowAttributes(window, Default::default(), 0, LWA_ALPHA).unwrap();
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        println!("\nTM:{}", window.0 as usize);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    }
}

struct Fake {
    child: Child,
    key: ProcessKey,
    said: String,
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn created(pid: u32) -> u64 {
    let mut source = tm_win::WinSource::new();
    let snapshot = tm_core::Source::snapshot(&mut source, 0);
    snapshot
        .processes
        .iter()
        .find(|p| p.key.pid == pid)
        .map(|p| p.key.created)
        .expect("假程式不在清單裡")
}

fn spawn_with(role: &str, depth: u32) -> Fake {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["child_role", "--exact", "--nocapture"])
        .env("TM_ROLE", role)
        .env("TM_DEPTH", depth.to_string())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // 樹狀的也要等最底層回話：剛開的程式還在初始化時把它的上層結束掉，它會自己退出，
    // 測試就少算一個。管道留在 `child` 裡不關，之後假程式寫字才不會出錯。
    let said = BufReader::new(child.stdout.as_mut().unwrap())
        .lines()
        .map_while(std::result::Result::ok)
        .find_map(|l| l.strip_prefix("TM:").map(str::to_owned))
        .expect("假程式沒回話");
    let key = ProcessKey {
        pid: child.id(),
        created: created(child.id()),
    };
    Fake { child, key, said }
}

fn spawn() -> Fake {
    spawn_with("sleep", 0)
}

fn powershell(script: &str) -> String {
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn get_process(pid: u32, property: &str) -> String {
    powershell(&format!(
        "(Get-Process -Id {pid} -ErrorAction SilentlyContinue).{property}"
    ))
}

fn exists(pid: u32) -> bool {
    get_process(pid, "Id") == pid.to_string()
}

fn gone_within(pid: u32) -> bool {
    let started = Instant::now();
    while exists(pid) {
        if started.elapsed() > WAIT {
            return false;
        }
    }
    true
}

// ---------- 假的電腦 ----------

#[derive(Default)]
struct FakePc {
    service: Mutex<Option<ServiceState>>,
    registry: Mutex<HashMap<(Hive, String, String), Vec<u8>>>,
    /// 寫了也不生效（模擬寫不進去）。
    stuck: bool,
    log: Mutex<Vec<String>>,
    opened: Mutex<Vec<Open>>,
    /// 外殼結束後 Windows 會不會自己開回來。
    shell_returns: bool,
}

impl FakePc {
    fn note(&self, line: impl Into<String>) {
        self.log.lock().unwrap().push(line.into());
    }

    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

impl Platform for FakePc {
    fn service_state(&self, _: &str) -> Result<ServiceState> {
        self.service
            .lock()
            .unwrap()
            .ok_or_else(|| ActionError::Failed("沒有這個服務".into()))
    }
    fn service_start(&self, name: &str) -> Result<()> {
        self.note(format!("start {name}"));
        if !self.stuck {
            *self.service.lock().unwrap() = Some(ServiceState::Running);
        }
        Ok(())
    }
    fn service_stop(&self, name: &str) -> Result<()> {
        self.note(format!("stop {name}"));
        *self.service.lock().unwrap() = Some(ServiceState::Stopped);
        Ok(())
    }
    fn pause(&self) {
        std::thread::sleep(Duration::from_millis(20));
    }
    fn registry_read(&self, hive: Hive, path: &str, value: &str) -> Option<Vec<u8>> {
        let key = (hive, path.to_owned(), value.to_owned());
        self.registry.lock().unwrap().get(&key).cloned()
    }
    fn registry_write(
        &self,
        hive: Hive,
        path: &str,
        value: &str,
        _: u32,
        data: &[u8],
    ) -> Result<()> {
        self.note(format!("write {hive:?} {path} {value}"));
        if !self.stuck {
            let key = (hive, path.to_owned(), value.to_owned());
            self.registry.lock().unwrap().insert(key, data.to_vec());
        }
        Ok(())
    }
    fn session_user(&self, session: u32) -> Option<String> {
        (session == 3).then(|| "Amy".to_owned())
    }
    fn session(&self, session: u32, op: &SessionOp) -> Result<()> {
        self.note(format!("session {session} {op:?}"));
        Ok(())
    }
    fn package_app(&self, family: &str) -> Option<String> {
        (family == "vendor.tool_abc").then(|| "Vendor.Tool_abc!Main".to_owned())
    }
    fn open(&self, open: &Open) -> Result<()> {
        self.note(format!("open {}", open.file));
        self.opened.lock().unwrap().push(open.clone());
        Ok(())
    }
    fn select_in_folder(&self, path: &str) -> Result<()> {
        self.note(format!("select {path}"));
        Ok(())
    }
    fn properties(&self, path: &str) -> Result<()> {
        self.note(format!("properties {path}"));
        Ok(())
    }
    fn shell_pid(&self) -> Option<u32> {
        Some(777_777)
    }
    fn end_shell(&self, key: ProcessKey) -> Result<()> {
        self.note(format!("end shell {}", key.pid));
        Ok(())
    }
    fn wait_shell(&self, _: Duration) -> bool {
        self.shell_returns || self.log().iter().any(|l| l.ends_with("explorer.exe"))
    }
}

/// 提權視窗按「否」。
struct SaysNo(Arc<AtomicUsize>);

impl Launcher for SaysNo {
    fn launch(&self, _: &str) -> Result<Helper> {
        self.0.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(500));
        Err(ActionError::Cancelled)
    }
}

fn actions_on(pc: Arc<FakePc>) -> (WinActions, Arc<AtomicUsize>) {
    let asked = Arc::new(AtomicUsize::new(0));
    let actions = WinActions::with(
        pc,
        AdminClient::new(Box::new(SaysNo(asked.clone()))),
        SharedState::new(None),
        std::path::PathBuf::from("不存在.exe"),
    );
    (actions, asked)
}

fn actions() -> (WinActions, Arc<AtomicUsize>) {
    actions_on(Arc::default())
}

fn perform(actions: &WinActions, action: Action) -> Result<Done> {
    actions.perform(action).wait()
}

// ---------- 程序 ----------

#[test]
fn ends_only_the_process_it_was_told_to() {
    let (actions, _) = actions();
    let victim = spawn();
    let bystander = spawn();
    // PID 對、建立時間不對＝換人了：什麼都不做。
    let stale = ProcessKey {
        created: bystander.key.created - 1,
        ..bystander.key
    };
    assert_eq!(
        perform(&actions, Action::EndProcess { key: stale }),
        Err(ActionError::Replaced)
    );
    assert_eq!(
        perform(&actions, Action::EndTree { key: stale }),
        Err(ActionError::Replaced)
    );
    assert!(exists(bystander.key.pid));

    let key = victim.key;
    assert_eq!(perform(&actions, Action::EndProcess { key }), Ok(Done::Ok));
    assert!(gone_within(key.pid));
    assert!(exists(bystander.key.pid));
    assert_eq!(
        perform(&actions, Action::EndProcess { key }),
        Err(ActionError::Gone)
    );
}

#[test]
fn system_processes_are_refused_without_claiming_success() {
    let (actions, asked) = actions();
    let key = ProcessKey { pid: 4, created: 0 };
    assert_eq!(
        perform(&actions, Action::EndProcess { key }),
        Err(ActionError::Denied)
    );
    assert_eq!(asked.load(Ordering::SeqCst), 0);
}

/// 正在結束中（還沒結束完）的程式，Windows 會回「拒絕存取」。那是它快沒了，
/// 不是權限不夠：不可以回「需要系統管理員」而去跳確認視窗。
#[test]
fn a_process_already_on_its_way_out_is_gone_not_denied() {
    for _ in 0..30 {
        let mut fake = spawn();
        fake.child.kill().unwrap();
        let outcome = proc::end(fake.key);
        assert!(
            matches!(outcome, Ok(_) | Err(ActionError::Gone)),
            "{outcome:?}"
        );
    }
}

#[test]
fn ends_a_whole_tree_after_listing_it() {
    let (actions, _) = actions();
    let root = spawn_with("tree", 2);
    let started = Instant::now();
    let members = loop {
        let members = actions.tree(root.key).wait().unwrap();
        // 主控台程式可能多一個 conhost，只數我們的假程式。
        let ours = members
            .iter()
            .filter(|m| m.name.starts_with("actions"))
            .count();
        if ours == 3 {
            break members;
        }
        assert!(started.elapsed() < WAIT, "{members:?}");
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(members[0].key, root.key);
    assert_eq!(members[0].depth, 0);
    let done = perform(&actions, Action::EndTree { key: root.key }).unwrap();
    assert!(
        matches!(done, Done::TreeEnded { count } if count >= 3),
        "{done:?}"
    );
    for member in members {
        assert!(gone_within(member.key.pid), "{member:?}");
    }
}

#[test]
fn a_reused_parent_pid_does_not_adopt_older_processes() {
    let key = |pid, created| ProcessKey { pid, created };
    let list = [
        (key(10, 100), 1),
        (key(11, 150), 10),
        (key(12, 50), 10), // 比「父」早：父 PID 是重用的
        (key(13, 200), 11),
    ];
    let found: Vec<u32> = proc::descendants(&list, key(10, 100))
        .iter()
        .map(|(k, _)| k.pid)
        .collect();
    assert_eq!(found, [10, 11, 13]);
    assert!(proc::descendants(&list, key(10, 101)).is_empty());
}

#[test]
fn priority_affinity_and_efficiency_are_visible_to_windows() {
    let (actions, asked) = actions();
    let fake = spawn();
    let (key, pid) = (fake.key, fake.key.pid);
    let priority = |p| perform(&actions, Action::SetPriority { key, priority: p });

    assert!(priority(Priority::BelowNormal).is_ok());
    assert_eq!(get_process(pid, "PriorityClass"), "BelowNormal");

    let efficiency = |on| perform(&actions, Action::SetEfficiency { key, on });
    assert_eq!(efficiency(true), Ok(Done::Ok));
    assert_eq!(get_process(pid, "PriorityClass"), "Idle");
    assert_eq!(proc::efficiency_on(key), Ok(true));
    // 再開一次不可以把「低」記成原本的。
    assert_eq!(efficiency(true), Ok(Done::Ok));
    assert_eq!(efficiency(false), Ok(Done::Ok));
    assert_eq!(get_process(pid, "PriorityClass"), "BelowNormal");
    assert_eq!(proc::efficiency_on(key), Ok(false));

    let info = actions.affinity(key).wait().unwrap();
    assert!(!info.groups.is_empty());
    let affinity = Affinity {
        group: info.current.group,
        mask: 1,
    };
    assert_eq!(
        perform(&actions, Action::SetAffinity { key, affinity }),
        Ok(Done::Ok)
    );
    assert_eq!(get_process(pid, "ProcessorAffinity"), "1");
    let none = Affinity {
        mask: 0,
        ..affinity
    };
    assert!(matches!(
        perform(
            &actions,
            Action::SetAffinity {
                key,
                affinity: none
            }
        ),
        Err(ActionError::Failed(_))
    ));
    assert_eq!(asked.load(Ordering::SeqCst), 0);
}

#[test]
fn saying_no_to_elevation_changes_nothing_and_does_not_ask_twice() {
    if proc::self_elevated() {
        return;
    }
    let (actions, asked) = actions();
    let fake = spawn();
    let key = fake.key;
    let realtime = Action::SetPriority {
        key,
        priority: Priority::Realtime,
    };
    // 一般帳號沒有設即時的權限：要提權；按「否」。
    let first = actions.perform(realtime.clone());
    let second = actions.perform(realtime.clone());
    assert_eq!(first.wait(), Err(ActionError::Cancelled));
    assert_eq!(second.wait(), Err(ActionError::Cancelled));
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    assert_eq!(get_process(key.pid, "PriorityClass"), "Normal");
    // 之後再按一次才會再問。
    assert_eq!(perform(&actions, realtime), Err(ActionError::Cancelled));
    assert_eq!(asked.load(Ordering::SeqCst), 2);
}

#[test]
fn many_refused_realtime_requests_at_once_leave_the_priority_alone() {
    if proc::self_elevated() {
        return;
    }
    let fake = spawn();
    let key = fake.key;
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(move || {
                for _ in 0..500 {
                    assert_eq!(
                        proc::set_priority(key, Priority::Realtime),
                        Err(ActionError::NeedsAdmin)
                    );
                }
            });
        }
    });
    assert_eq!(get_process(key.pid, "PriorityClass"), "Normal");
}

#[test]
fn uac_virtualization_is_read_back() {
    let (actions, _) = actions();
    let fake = spawn();
    let key = fake.key;
    let set = |on| perform(&actions, Action::SetUacVirtualization { key, on });
    // 成功就要讀得回來；Windows 不准就要說原因，不能假裝成功。
    match set(true) {
        Ok(Done::Ok) => assert_eq!(set(false), Ok(Done::Ok)),
        Ok(other) => panic!("{other:?}"),
        Err(error) => assert!(!error.message().is_empty()),
    }
}

#[test]
fn finds_a_deadlock_in_the_wait_chain() {
    let (actions, _) = actions();
    let fake = spawn_with("deadlock", 0);
    let started = Instant::now();
    loop {
        let threads = actions.wait_chain(fake.key).wait().unwrap();
        if threads.iter().filter(|t| t.deadlock).count() >= 2 {
            break;
        }
        assert!(started.elapsed() < WAIT, "{threads:?}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn minimizes_and_maximizes_the_processes_window() {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsZoomed};

    let (actions, _) = actions();
    let fake = spawn_with("window", 0);
    let window = HWND(fake.said.parse::<usize>().unwrap() as *mut _);
    let key = fake.key;
    let apply = |op| perform(&actions, Action::Window { key, op });
    let until = |check: &dyn Fn() -> bool| {
        let started = Instant::now();
        while !check() {
            assert!(started.elapsed() < WAIT);
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    assert_eq!(apply(WindowOp::Minimize), Ok(Done::Ok));
    // SAFETY: 唯讀查詢。
    until(&|| unsafe { IsIconic(window) }.as_bool());
    assert_eq!(apply(WindowOp::Maximize), Ok(Done::Ok));
    // SAFETY: 唯讀查詢。
    until(&|| unsafe { IsZoomed(window) }.as_bool());

    let windowless = spawn();
    let none = perform(
        &actions,
        Action::Window {
            key: windowless.key,
            op: WindowOp::Minimize,
        },
    );
    assert!(matches!(none, Err(ActionError::Failed(_))), "{none:?}");
}

#[test]
fn efficiency_mode_rolls_back_when_one_step_fails() {
    struct Half {
        priority: Priority,
        eco: bool,
        fail_eco: bool,
    }
    impl Efficiency for Half {
        fn priority(&mut self) -> Result<Priority> {
            Ok(self.priority)
        }
        fn set_priority(&mut self, priority: Priority) -> Result<()> {
            self.priority = priority;
            Ok(())
        }
        fn set_eco(&mut self, on: bool) -> Result<()> {
            if self.fail_eco {
                return Err(ActionError::Denied);
            }
            self.eco = on;
            Ok(())
        }
    }
    for on in [true, false] {
        let before = if on { Priority::High } else { Priority::Low };
        let mut target = Half {
            priority: before,
            eco: !on,
            fail_eco: true,
        };
        assert_eq!(
            proc::apply_efficiency(&mut target, on, Priority::Normal),
            Err(ActionError::Denied)
        );
        assert_eq!(target.priority, before);
        assert_eq!(target.eco, !on);
    }
}

#[test]
fn affinity_plans_cover_more_than_64_processors() {
    use proc::Plan;
    let sizes = [64, 64, 32];
    let plan = |current: &[u16], group, mask| {
        proc::affinity_plan(&sizes, current, Affinity { group, mask })
    };
    assert_eq!(plan(&[0], 0, u64::MAX), Ok(Plan::Mask));
    assert_eq!(plan(&[0], 1, 1), Ok(Plan::MoveThreads));
    assert_eq!(plan(&[0, 1], 1, 1), Ok(Plan::MoveThreads));
    assert!(plan(&[0], 2, 1 << 32).is_err());
    assert!(plan(&[0], 3, 1).is_err());
    assert!(plan(&[0], 0, 0).is_err());
}

// ---------- 假的電腦上的動作 ----------

#[test]
fn services_start_stop_restart_and_report_failure() {
    let pc = Arc::new(FakePc::default());
    *pc.service.lock().unwrap() = Some(ServiceState::Running);
    let (actions, _) = actions_on(pc.clone());
    let op = |op| {
        perform(
            &actions,
            Action::Service {
                name: "Demo".to_owned(),
                op,
            },
        )
    };
    assert_eq!(op(ServiceOp::Restart), Ok(Done::Ok));
    assert_eq!(pc.log(), ["stop Demo", "start Demo"]);
    assert_eq!(op(ServiceOp::Stop), Ok(Done::Ok));
    assert_eq!(*pc.service.lock().unwrap(), Some(ServiceState::Stopped));

    let stuck = Arc::new(FakePc {
        stuck: true,
        ..FakePc::default()
    });
    *stuck.service.lock().unwrap() = Some(ServiceState::Stopped);
    let failed = system_ops::service(stuck.as_ref(), "Demo", ServiceOp::Start);
    assert!(matches!(failed, Err(ActionError::Failed(_))), "{failed:?}");
    assert!(system_ops::service(stuck.as_ref(), r"a\b", ServiceOp::Stop).is_err());
}

#[test]
fn startup_toggle_uses_windows_marks_and_reads_back() {
    let pc = FakePc::default();
    let source = StartupSource::Registry {
        scope: StartupScope::CurrentUser,
        view_32_bit: false,
        key: r"Software\Anything\Else".into(),
        value_name: "Demo".into(),
    };
    let at = |pc: &FakePc| {
        let path = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
        pc.registry_read(Hive::User, path, "Demo").unwrap()
    };
    assert_eq!(system_ops::startup(&pc, &source, false, 99), Ok(Done::Ok));
    let off = at(&pc);
    assert_eq!((off[0], off.len()), (3, 12));
    assert_eq!(off[4..], 99u64.to_le_bytes());
    assert_eq!(system_ops::startup(&pc, &source, true, 100), Ok(Done::Ok));
    assert_eq!(at(&pc), [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);

    let folder = StartupSource::Folder {
        scope: StartupScope::AllUsers,
        path: r"C:\Startup\a.lnk".into(),
    };
    assert_eq!(system_ops::startup(&pc, &folder, false, 1), Ok(Done::Ok));
    assert!(pc.log().last().unwrap().ends_with(r"StartupFolder a.lnk"));

    let stuck = FakePc {
        stuck: true,
        ..FakePc::default()
    };
    assert!(system_ops::startup(&stuck, &source, false, 1).is_err());
}

#[test]
fn packaged_startup_falls_back_to_settings() {
    let source = StartupSource::Packaged {
        family: "Demo_abc".into(),
        task_id: "Task".into(),
    };
    let pc = FakePc::default();
    assert_eq!(system_ops::startup(&pc, &source, false, 5), Ok(Done::Ok));
    let path = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData\Demo_abc\Task".to_owned();
    assert_eq!(
        pc.registry_read(Hive::User, &path, "State"),
        Some(1u32.to_le_bytes().to_vec())
    );
    // 原則鎖住：不寫，打開設定。
    pc.registry
        .lock()
        .unwrap()
        .insert((Hive::User, path, "State".to_owned()), vec![3, 0, 0, 0]);
    pc.log.lock().unwrap().clear();
    assert_eq!(
        system_ops::startup(&pc, &source, true, 5),
        Ok(Done::OpenedSettings)
    );
    assert_eq!(pc.log(), ["open ms-settings:startupapps"]);
}

#[test]
fn sessions_are_checked_before_logging_off() {
    let pc = Arc::new(FakePc::default());
    let (actions, _) = actions_on(pc.clone());
    let session = |session, user: &str, op| {
        perform(
            &actions,
            Action::Session {
                session,
                user: user.to_owned(),
                op,
            },
        )
    };
    assert_eq!(
        session(3, "Bob", SessionOp::Logoff),
        Err(ActionError::Replaced)
    );
    assert_eq!(session(4, "Amy", SessionOp::Logoff), Err(ActionError::Gone));
    assert!(pc.log().is_empty());
    let message = SessionOp::Message {
        title: "t".to_owned(),
        body: "b".to_owned(),
    };
    for op in [SessionOp::Disconnect, SessionOp::Logoff, message] {
        assert_eq!(session(3, "amy", op), Ok(Done::Ok));
    }
    assert_eq!(pc.log().len(), 3);
    let secret = format!(
        "{:?}",
        SessionOp::Connect {
            password: "p4ss".to_owned()
        }
    );
    assert!(!secret.contains("p4ss"));
}

#[test]
fn restarting_the_shell_reopens_it_only_if_windows_does_not() {
    for shell_returns in [true, false] {
        let pc = Arc::new(FakePc {
            shell_returns,
            ..FakePc::default()
        });
        let (actions, _) = actions_on(pc.clone());
        let key = ProcessKey {
            pid: 777_777,
            created: 1,
        };
        assert_eq!(perform(&actions, Action::Restart { key }), Ok(Done::Ok));
        let log = pc.log();
        assert_eq!(log[0], "end shell 777777");
        assert_eq!(log.len(), if shell_returns { 1 } else { 2 });
    }
}

#[test]
fn restarting_a_program_ends_it_and_opens_the_same_file() {
    let pc = Arc::new(FakePc::default());
    let (actions, _) = actions_on(pc.clone());
    let fake = spawn();
    assert_eq!(
        perform(&actions, Action::Restart { key: fake.key }),
        Ok(Done::Ok)
    );
    assert!(gone_within(fake.key.pid));
    let me = std::env::current_exe().unwrap();
    assert_eq!(
        pc.log()[0].to_lowercase(),
        format!("open {}", me.display()).to_lowercase()
    );
}

#[test]
fn opens_only_what_it_says() {
    let pc = Arc::new(FakePc::default());
    let (actions, _) = actions_on(pc.clone());
    let go = |action| perform(&actions, action);
    assert!(
        go(Action::SearchOnline {
            query: "a b&c=.exe".to_owned()
        })
        .is_ok()
    );
    assert!(go(Action::Open(Tool::BuiltInTaskManager)).is_ok());
    assert!(
        go(Action::OpenApp {
            attribution_id: "Pkg_abc!App".to_owned()
        })
        .is_ok()
    );
    assert!(
        go(Action::OpenApp {
            attribution_id: "System".to_owned()
        })
        .is_err()
    );
    assert!(
        go(Action::OpenFileLocation(Target::Path(
            r"C:\a.exe".to_owned()
        )))
        .is_ok()
    );
    assert!(go(Action::Properties(Target::Path(r"C:\a.exe".to_owned()))).is_ok());
    let log = pc.log();
    assert_eq!(
        log[0],
        "open https://www.bing.com/search?q=a%20b%26c%3D.exe"
    );
    assert!(log[1].ends_with(r"\System32\Taskmgr.exe"));
    assert_eq!(log[2], r"open shell:AppsFolder\Pkg_abc!App");
    assert_eq!(log[3..], [r"select C:\a.exe", r"properties C:\a.exe"]);
}

/// 歷程裡只有套件系列名稱（系統紀錄）或完整名稱（自己記的）的項目。
#[test]
fn opens_a_package_known_only_by_its_name() {
    let pc = Arc::new(FakePc::default());
    let (actions, _) = actions_on(pc.clone());
    let go = |id: &str| {
        perform(
            &actions,
            Action::OpenApp {
                attribution_id: id.to_owned(),
            },
        )
    };
    assert_eq!(go("Vendor.Tool_abc"), Ok(Done::Ok));
    assert_eq!(go("Vendor.Tool_1.0.0.0_x64__abc"), Ok(Done::Ok));
    for id in ["Other.App_abc", "Some_service_name", "System"] {
        assert_eq!(
            go(id),
            Err(ActionError::failed(|| {
                tm_core::t!(win::action::nothing_to_open).to_owned()
            }))
        );
    }
    assert_eq!(pc.log(), [r"open shell:AppsFolder\Vendor.Tool_abc!Main"; 2]);
}

/// TM 是系統管理員時，沒標記的會交給檔案總管用一般權限開。
#[test]
fn only_admin_tools_and_the_shell_keep_the_rights_of_tm() {
    let pc = Arc::new(FakePc::default());
    let (actions, _) = actions_on(pc.clone());
    let kept = |action| {
        perform(&actions, action).unwrap();
        let open = pc.opened.lock().unwrap().pop().unwrap();
        (open.keep_rights, open.elevated)
    };
    for tool in [
        Tool::ResourceMonitor,
        Tool::ServicesConsole,
        Tool::BuiltInTaskManager,
    ] {
        assert_eq!(kept(Action::Open(tool)), (true, false), "{tool:?}");
    }
    for tool in [Tool::UserAccounts, Tool::StartupSettings, Tool::FeedbackHub] {
        assert_eq!(kept(Action::Open(tool)), (false, false), "{tool:?}");
    }
    let query = "tm".to_owned();
    assert_eq!(kept(Action::SearchOnline { query }), (false, false));
    let run = Action::Run {
        command: "notepad".to_owned(),
        elevated: false,
    };
    assert_eq!(kept(run), (false, false));
    let shell = ProcessKey {
        pid: 777_777,
        created: 1,
    };
    // 外殼沒自己回來才由我們開；那時沒有檔案總管可以代開。
    assert_eq!(kept(Action::Restart { key: shell }), (true, false));
}

#[test]
fn run_box_lines_split_like_windows() {
    let exists = |p: &str| p == r"C:\Program Files\a.exe";
    let split = |line| system_ops::split_command(line, exists);
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    assert_eq!(split(r#""C:\x y\a.exe" -v"#), pair(r"C:\x y\a.exe", "-v"));
    assert_eq!(
        split(r"C:\Program Files\a.exe -v"),
        pair(r"C:\Program Files\a.exe", "-v")
    );
    assert_eq!(split("notepad a b.txt"), pair("notepad", "a b.txt"));
    assert_eq!(split("https://a/b c"), pair("https://a/b c", ""));
    assert_eq!(
        split(r#"curl.exe "https://example.com""#),
        pair("curl.exe", r#""https://example.com""#)
    );
    assert_eq!(
        split("msedge https://example.com"),
        pair("msedge", "https://example.com")
    );
    let args = |line| system_ops::arguments_of(line, r"C:\P F\a.exe");
    assert_eq!(args(r#""C:\P F\a.exe" -x "y z""#), r#"-x "y z""#);
    assert_eq!(args(r"C:\P F\a.exe -x"), "-x");
    assert_eq!(args("a -x"), "-x");
    assert_eq!(args("a"), "");
}

#[test]
fn really_runs_a_typed_command_without_showing_a_window() {
    let marker = std::env::temp_dir().join(format!("tm-run-{}.txt", std::process::id()));
    let command = format!(r#"%ComSpec% /c echo ok> "{}""#, marker.display());
    let platform = tm_win::actions::platform::WindowsPlatform::default();
    assert_eq!(
        system_ops::run(&platform, &command, false, true),
        Ok(Done::Ok)
    );
    let started = Instant::now();
    while !marker.exists() {
        assert!(started.elapsed() < WAIT);
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(200));
    std::fs::remove_file(marker).unwrap();
}

#[test]
fn debugger_lines_and_dump_names() {
    let found = system_ops::debugger_command(r#""C:\d\dbg.exe" -p %ld -e %ld -g"#, 42);
    assert_eq!(
        found,
        Some((r"C:\d\dbg.exe".to_owned(), "-p 42 -e 0 -g".to_owned()))
    );
    assert_eq!(system_ops::debugger_command("drwtsn32 -p %ld", 1), None);
    assert_eq!(system_ops::debugger_command("", 1), None);

    let folder = std::env::temp_dir().join(format!("tm-names-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let first = tm_win::actions::dump_path(&folder, "a.exe");
    assert!(first.ends_with(r"\a.DMP"));
    std::fs::write(&first, b"x").unwrap();
    assert!(tm_win::actions::dump_path(&folder, "a.exe").ends_with(r"\a (2).DMP"));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn exports_csv_and_deleting_history_only_moves_the_start() {
    let folder = std::env::temp_dir().join(format!("tm-export-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let state = SharedState::new(Some(folder.clone()));
    let actions = WinActions::with(
        Arc::new(FakePc::default()),
        AdminClient::new(Box::new(SaysNo(Arc::default()))),
        state.clone(),
        folder.join("none.exe"),
    );
    let path = folder.join("a.csv").to_string_lossy().into_owned();
    let done = perform(
        &actions,
        Action::ExportCsv {
            path: path.clone(),
            header: vec!["名稱".to_owned()],
            rows: vec![vec!["=1+1".to_owned()]],
        },
    );
    assert_eq!(
        done,
        Ok(Done::Exported {
            path: path.clone(),
            rows: 1
        })
    );
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "\u{feff}名稱\r\n'=1+1\r\n"
    );
    let Ok(Done::HistoryCleared { since }) = perform(&actions, Action::DeleteAppHistory) else {
        panic!("沒有清掉");
    };
    assert_eq!(state.history_since(), since);
    assert_eq!(
        SharedState::new(Some(folder.clone())).history_since(),
        since
    );
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn actions_queued_before_the_ai_was_cut_off_never_ask_for_rights() {
    let asked = Arc::new(AtomicUsize::new(0));
    let admin = AdminClient::new(Box::new(SaysNo(asked.clone())));
    let before = std::time::Instant::now();
    admin.revoke();
    let command = tm_core::admin::Command::ElevatedData;
    assert_eq!(admin.call(&command, before), Err(ActionError::Cancelled));
    assert_eq!(asked.load(Ordering::SeqCst), 0);
    // 重新打開之後送的照樣問。
    std::thread::sleep(Duration::from_millis(20));
    let _ = admin.call(&command, std::time::Instant::now());
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}
