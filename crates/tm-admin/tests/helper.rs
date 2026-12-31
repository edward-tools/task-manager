//! 走真的管道與真的程序關係，但不提權：「tm-admin」是這支測試執行檔扮的
//! （裡面跑的是 `tm_admin::run`），碰電腦的部分換成假的。
#![cfg(windows)]

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tm_core::action::*;
use tm_core::admin::*;
use tm_core::{ProcessKey, ServiceState, Source};
use tm_win::actions::WinActions;
use tm_win::actions::platform::{Hive, Open, Platform, WindowsPlatform};
use tm_win::actions::proc::Result;
use tm_win::actions::state::SharedState;
use tm_win::admin::{self, AdminClient, Helper, Launcher, pipe};

const WAIT: Duration = Duration::from_secs(20);

/// 假的電腦：服務永遠啟動成功，其他什麼都不做。
struct FakePc;

impl Platform for FakePc {
    fn service_state(&self, _: &str) -> Result<ServiceState> {
        Ok(ServiceState::Running)
    }
    fn service_start(&self, _: &str) -> Result<()> {
        Ok(())
    }
    fn service_stop(&self, _: &str) -> Result<()> {
        Ok(())
    }
    fn registry_read(&self, _: Hive, _: &str, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn registry_write(&self, _: Hive, _: &str, _: &str, _: u32, _: &[u8]) -> Result<()> {
        Err(ActionError::Unsupported)
    }
    fn session_user(&self, _: u32) -> Option<String> {
        None
    }
    fn session(&self, _: u32, _: &SessionOp) -> Result<()> {
        Err(ActionError::Unsupported)
    }
    fn open(&self, _: &Open) -> Result<()> {
        Err(ActionError::Unsupported)
    }
    fn select_in_folder(&self, _: &str) -> Result<()> {
        Err(ActionError::Unsupported)
    }
    fn properties(&self, _: &str) -> Result<()> {
        Err(ActionError::Unsupported)
    }
    fn shell_pid(&self) -> Option<u32> {
        None
    }
    fn end_shell(&self, _: ProcessKey) -> Result<()> {
        Err(ActionError::Unsupported)
    }
    fn wait_shell(&self, _: Duration) -> bool {
        false
    }
}

// ---------- 這支執行檔扮演的角色 ----------

/// 扮 `tm-admin`：`TM_HELPER` 是啟動參數。
#[test]
fn role_helper() {
    let Ok(line) = std::env::var("TM_HELPER") else {
        return;
    };
    let folder = PathBuf::from(std::env::var("TM_SOURCES").unwrap_or_default());
    let args = tm_admin::parse_args(line.split_whitespace().map(str::to_owned)).unwrap();
    let sources = tm_admin::Sources {
        boot: folder.join("boot"),
    };
    let idle = match std::env::var("TM_IDLE_MS") {
        Ok(ms) => tm_admin::Idle::new(Duration::from_millis(ms.parse().unwrap()), Instant::now),
        Err(_) => Default::default(),
    };
    let code = tm_admin::run_until_idle(&args, |_| Arc::new(FakePc), sources, idle);
    std::process::exit(code);
}

/// 扮 `tm`：啟動小程式、回報它的 PID，然後等著被結束。
#[test]
fn role_parent() {
    if std::env::var_os("TM_PARENT").is_none() {
        return;
    }
    let client = client(&std::env::temp_dir());
    client
        .call(&Command_::Ping, Instant::now())
        .expect("連上小程式");
    println!("\nTM:{}", client.helper_pid().unwrap());
    std::thread::sleep(WAIT);
}

/// 只活著（當不相干的程式）。
#[test]
fn role_sleep() {
    if std::env::var_os("TM_SLEEP").is_some() {
        std::thread::sleep(WAIT);
    }
}

use tm_core::admin::Command as Command_;

fn role(name: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args([name, "--exact", "--nocapture"]);
    command
}

struct Kill(Child);

impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn helper_command(arguments: &str, sources: &std::path::Path) -> Command {
    let mut command = role("role_helper");
    command
        .env_remove("TM_PARENT")
        .env("TM_HELPER", arguments)
        .env("TM_SOURCES", sources)
        .stdout(Stdio::null());
    command
}

struct Spawn(PathBuf);

impl Launcher for Spawn {
    fn launch(&self, arguments: &str) -> Result<Helper> {
        Helper::from_child(helper_command(arguments, &self.0).spawn().unwrap())
    }
}

fn client(sources: &std::path::Path) -> AdminClient {
    AdminClient::new(Box::new(Spawn(sources.to_path_buf())))
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("tm-helper-{name}-{}", std::process::id()));
    for part in ["boot", "sru", "temp"] {
        std::fs::create_dir_all(folder.join(part)).unwrap();
    }
    folder
}

fn key_of(pid: u32) -> ProcessKey {
    tm_win::WinSource::new()
        .snapshot(0)
        .processes
        .iter()
        .find(|p| p.key.pid == pid)
        .map(|p| p.key)
        .unwrap()
}

fn sleeper() -> (Kill, ProcessKey) {
    let child = role("role_sleep")
        .env("TM_SLEEP", "1")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let key = key_of(child.id());
    (Kill(child), key)
}

fn exit_code(child: &mut Child) -> i32 {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status.code().unwrap_or(-1);
        }
        assert!(started.elapsed() < WAIT, "小程式沒有自己結束");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn does_the_listed_commands_and_rechecks_identity() {
    let folder = std::env::temp_dir();
    let client = client(&folder);
    let call = |command| client.call(&command, Instant::now());
    let start = Command_::Service {
        name: "Demo".to_owned(),
        op: ServiceOp::Start,
    };
    assert_eq!(call(start), Ok(Reply::Done(Done::Ok)));
    let sid = client.user_sid().unwrap();
    assert_eq!(sid, admin::current_user_sid().unwrap());

    let (_victim, key) = sleeper();
    let stale = ProcessKey {
        created: key.created + 1,
        ..key
    };
    let end = |key| Command_::Process {
        key,
        op: ProcessOp::End,
    };
    assert_eq!(call(end(stale)), Err(ActionError::Replaced));
    assert_eq!(call(end(key)), Ok(Reply::Done(Done::Ok)));
    assert_eq!(call(end(key)), Err(ActionError::Gone));
}

#[test]
fn loads_elevated_data_into_the_shared_state() {
    let folder = folder("data");
    let sid = admin::current_user_sid().unwrap();
    let xml = r#"<StartupData><Process Name="C:\a.exe" PID="1"><DiskUsage Units="bytes">10</DiskUsage><CpuUsage Units="us">20</CpuUsage></Process></StartupData>"#;
    std::fs::write(
        folder.join("boot").join(format!("{sid}_StartupInfo1.xml")),
        xml,
    )
    .unwrap();
    let state = SharedState::new(None);
    let actions = WinActions::with(
        Arc::new(WindowsPlatform::default()),
        client(&folder),
        state.clone(),
        folder.join("none.exe"),
    );
    assert!(!actions.elevated_status().loaded);
    assert_eq!(
        actions.perform(Action::LoadElevatedData).wait(),
        Ok(Done::ElevatedDataLoaded)
    );
    let status = actions.elevated_status();
    assert!(status.loaded);
    assert!(status.startup_date.is_some());
    assert_eq!(status.startup_error, None);
    assert!(state.data().unwrap().network.len() > 1);
    std::fs::remove_dir_all(folder).unwrap();
}

/// 數啟動了幾次小程式（正式版一次就是 Windows 問一次）。
struct Counted(Spawn, Arc<std::sync::atomic::AtomicUsize>);

impl Launcher for Counted {
    fn launch(&self, arguments: &str) -> Result<Helper> {
        self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.0.launch(arguments)
    }
}

/// 畫面提權過之後，AI 的動作另外問一次；之後兩邊各用各的，收回時兩個都結束。
#[test]
fn what_the_ai_asks_for_does_not_borrow_the_screens_elevation() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let folder = folder("ai");
    let launches = Arc::new(AtomicUsize::new(0));
    let actions = WinActions::with(
        Arc::new(WindowsPlatform::default()),
        AdminClient::new(Box::new(Counted(Spawn(folder.clone()), launches.clone()))),
        SharedState::new(None),
        folder.join("none.exe"),
    );
    let ai = actions.for_ai().unwrap();
    let load = |actions: &dyn Actions| actions.perform(Action::LoadElevatedData).wait();

    assert_eq!(load(&actions), Ok(Done::ElevatedDataLoaded));
    assert_eq!(launches.load(Ordering::SeqCst), 1);
    // 看小程式，不看 `holds_admin`：測試本身以系統管理員執行時那個一直是真的。
    assert!(!ai.helper_active(), "AI 不借用畫面的提權");
    assert_eq!(load(ai.as_ref()), Ok(Done::ElevatedDataLoaded));
    assert_eq!(launches.load(Ordering::SeqCst), 2, "AI 另外問一次");
    // 各自沿用自己的。
    assert_eq!(load(ai.as_ref()), Ok(Done::ElevatedDataLoaded));
    assert_eq!(load(&actions), Ok(Done::ElevatedDataLoaded));
    assert_eq!(launches.load(Ordering::SeqCst), 2);

    // 只有 AI 那邊有提權時，畫面上也看得到、收得回。
    actions.release_helper();
    let deadline = Instant::now() + WAIT;
    while actions.helper_active() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!ai.helper_active());
    assert_eq!(load(ai.as_ref()), Ok(Done::ElevatedDataLoaded));
    assert_eq!(launches.load(Ordering::SeqCst), 3);
    assert!(actions.helper_active());
    assert_eq!(actions.helper_pid(), None);
    drop((actions, ai));
    std::fs::remove_dir_all(folder).unwrap();
}

/// 自己當管道那一端，直接送原始位元組。
struct Raw {
    server: pipe::PipeServer,
    helper: Kill,
}

impl Raw {
    fn start() -> Self {
        let name = pipe::random_name().unwrap();
        let server =
            pipe::PipeServer::create(&name, Some(&admin::current_user_sid().unwrap())).unwrap();
        let arguments = admin::arguments(&name).unwrap();
        let child = helper_command(&arguments, &std::env::temp_dir())
            .spawn()
            .unwrap();
        use std::os::windows::io::AsRawHandle;
        let handle = windows::Win32::Foundation::HANDLE(child.as_raw_handle());
        assert_eq!(
            server.accept(handle, 20_000).unwrap(),
            pipe::Accepted::Connected
        );
        assert_eq!(server.client_pid(), Some(child.id()));
        Self {
            server,
            helper: Kill(child),
        }
    }

    fn send(&mut self, request: &[u8]) -> Response {
        pipe::write_frame(&mut self.server, request).unwrap();
        serde_json::from_slice(&pipe::read_frame(&mut self.server).unwrap()).unwrap()
    }
}

#[test]
fn refuses_anything_outside_the_fixed_list_and_exits_when_the_pipe_closes() {
    let mut raw = Raw::start();
    for request in [
        &br#"{"Run":{"command":"cmd","elevated":true}}"#[..],
        br#"{"Process":{"key":{"pid":1,"created":1},"op":{"Execute":"x"}}}"#,
        br#"{"Service":{"name":"a","op":"Delete"}}"#,
        br#"{"Service":{"name":"a","op":"Start","path":"c:\\x.exe"}}"#,
        br#"{"#,
        b"",
    ] {
        let response = raw.send(request);
        assert!(
            matches!(response, Err(ActionError::Failed(_))),
            "{response:?}"
        );
    }
    // 還活著、照常回答。
    assert!(matches!(raw.send(br#""Ping""#), Ok(Reply::Pong { .. })));
    // 超大的框架：斷線。
    use std::io::Write;
    raw.server.write_all(&u32::MAX.to_le_bytes()).unwrap();
    assert_eq!(exit_code(&mut raw.helper.0), tm_admin::exit::OK);
}

#[test]
fn another_program_connecting_first_is_cut_off() {
    let name = pipe::random_name().unwrap();
    let server =
        pipe::PipeServer::create(&name, Some(&admin::current_user_sid().unwrap())).unwrap();
    // 搶先連上的是「別人」（這個程序本身不是要啟動的小程式）。
    let intruder = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&name)
        .unwrap();
    // 同名管道也建不出第二個。
    assert!(pipe::PipeServer::create(&name, Some(&admin::current_user_sid().unwrap())).is_err());
    let child = helper_command(&admin::arguments(&name).unwrap(), &std::env::temp_dir())
        .spawn()
        .unwrap();
    let pid = child.id();
    let helper = Helper::from_child(child).unwrap();
    admin::accept(&server, &helper).unwrap();
    assert_eq!(server.client_pid(), Some(pid));
    drop(intruder);
}

#[test]
fn refuses_a_parent_or_pipe_owner_that_is_not_the_one_that_started_it() {
    let name = pipe::random_name().unwrap();
    let _server =
        pipe::PipeServer::create(&name, Some(&admin::current_user_sid().unwrap())).unwrap();
    let folder = std::env::temp_dir();
    let run = |arguments: String| {
        let mut child = helper_command(&arguments, &folder).spawn().unwrap();
        exit_code(&mut child)
    };
    let me = key_of(std::process::id());
    let wrong_time = format!(
        "--pipe {name} --parent {} --parent-created {}",
        me.pid,
        me.created + 1
    );
    assert_eq!(run(wrong_time), tm_admin::exit::BAD_PARENT);
    // 父程式寫別人（活著、同一支執行檔），管道卻是我開的。
    let (_other, key) = sleeper();
    let wrong_server = format!(
        "--pipe {name} --parent {} --parent-created {}",
        key.pid, key.created
    );
    assert_eq!(run(wrong_server), tm_admin::exit::BAD_SERVER);
}

#[test]
fn exits_when_the_program_that_started_it_is_killed() {
    let mut parent = Kill(
        role("role_parent")
            .env("TM_PARENT", "1")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let helper: u32 = BufReader::new(parent.0.stdout.take().unwrap())
        .lines()
        .map_while(std::result::Result::ok)
        .find_map(|l| l.strip_prefix("TM:").and_then(|p| p.parse().ok()))
        .expect("假 tm 沒回話");
    let key = key_of(helper);
    let alive = || tm_win::actions::proc::open_checked(key, Default::default()).is_ok();
    assert!(alive());
    parent.0.kill().unwrap();
    let started = Instant::now();
    while alive() {
        assert!(started.elapsed() < WAIT, "小程式還活著");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// 閒置很快就到期的小程式。
struct Impatient(PathBuf);

impl Launcher for Impatient {
    fn launch(&self, arguments: &str) -> Result<Helper> {
        let mut command = helper_command(arguments, &self.0);
        command.env("TM_IDLE_MS", "400");
        Helper::from_child(command.spawn().unwrap())
    }
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < WAIT, "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn an_idle_helper_leaves_and_what_it_read_stays() {
    let folder = folder("idle");
    let state = SharedState::new(None);
    let actions = WinActions::with(
        Arc::new(WindowsPlatform::default()),
        AdminClient::new(Box::new(Impatient(folder.clone()))),
        state.clone(),
        folder.join("none.exe"),
    );
    let load = || actions.perform(Action::LoadElevatedData).wait();
    assert_eq!(load(), Ok(Done::ElevatedDataLoaded));
    let first = actions.helper_pid().unwrap();
    until("小程式沒有自己結束", || {
        actions.helper_pid().is_none()
    });
    // 開機紀錄是這次開機的固定資料：留著，不用為了同樣的數字再按一次。
    assert!(actions.elevated_status().loaded);
    // 下次要用時照原本的流程再啟動一個。
    assert_eq!(load(), Ok(Done::ElevatedDataLoaded));
    assert_ne!(actions.helper_pid(), Some(first));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_helper_about_to_expire_is_replaced_instead_of_asked() {
    let ahead = Arc::new(std::sync::Mutex::new(Duration::ZERO));
    let clock = ahead.clone();
    let client =
        client(&std::env::temp_dir()).with_clock(move || Instant::now() + *clock.lock().unwrap());
    let ping = || client.call(&Command_::Ping, Instant::now()).unwrap();
    ping();
    let first = client.helper_pid().unwrap();
    ping();
    assert_eq!(client.helper_pid(), Some(first));
    *ahead.lock().unwrap() = Duration::from_secs(280);
    ping();
    assert_eq!(client.helper_pid(), Some(first));
    *ahead.lock().unwrap() = Duration::from_secs(280) + Duration::from_secs(290);
    ping();
    assert_ne!(client.helper_pid(), Some(first));
}
