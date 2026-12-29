//! `tm-admin` 的主體：核對啟動它的程序、接管道、只做固定清單裡的指令。
//! `tm` 一結束（控制代碼有訊號或管道斷掉）就停掉沒寫完的傾印、跟著結束。
#![cfg(windows)]

pub mod startup_info;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use tm_core::action::*;
use tm_core::admin::*;
use tm_core::elevated::{ElevatedData, NetworkCounter};
use tm_core::{ProcessKey, StartupScope, StartupSource};
use tm_win::actions::dump::{DUMPER_UNOPENED, Dumper, Running};
use tm_win::actions::execute;
use tm_win::actions::platform::{Platform, WindowsPlatform};
use tm_win::actions::proc;
use tm_win::actions::proc::Handle;
use tm_win::admin::pipe;
use windows::Win32::System::Threading::*;

#[derive(Debug, PartialEq, Eq)]
pub struct Args {
    pub pipe: String,
    pub parent: u32,
    pub parent_created: u64,
}

pub fn parse_args(args: impl IntoIterator<Item = String>) -> Option<Args> {
    let mut args = args.into_iter();
    let (mut name, mut parent, mut created) = (None, None, None);
    while let Some(arg) = args.next() {
        let value = args.next()?;
        match arg.as_str() {
            "--pipe" => name = Some(value),
            "--parent" => parent = value.parse().ok(),
            "--parent-created" => created = value.parse().ok(),
            _ => return None,
        }
    }
    Some(Args {
        pipe: name.filter(|n| n.starts_with(pipe::PREFIX))?,
        parent: parent?,
        parent_created: created?,
    })
}

/// 結束代碼。
pub mod exit {
    pub const OK: i32 = 0;
    pub const BAD_ARGUMENTS: i32 = 1;
    /// 啟動它的程序對不上。
    pub const BAD_PARENT: i32 = 2;
    pub const NO_PIPE: i32 = 3;
    /// 管道另一頭不是啟動它的程序。
    pub const BAD_SERVER: i32 = 4;
}

/// 要提權才讀得到的資料從哪裡來。
pub struct Sources {
    pub boot: PathBuf,
}

impl Default for Sources {
    fn default() -> Self {
        let root =
            PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()));
        Self {
            boot: root.join(r"System32\WDI\LogFiles\StartupInfo"),
        }
    }
}

fn elevated_data(sources: &Sources, user_sid: Option<&str>) -> ElevatedData {
    let user_sid = user_sid.ok_or_else(|| UNKNOWN_USER.to_owned());
    ElevatedData {
        boot: user_sid.and_then(|sid| startup_info::read(&sources.boot, sid)),
        network: network(),
    }
}

fn network() -> Vec<NetworkCounter> {
    proc::enable_privilege(windows::Win32::Security::SE_DEBUG_NAME);
    tm_win::actions::proc::network_counters()
        .into_iter()
        .map(|(key, received, sent)| NetworkCounter {
            key,
            received,
            sent,
        })
        .collect()
}

#[derive(Default)]
struct Dumps {
    running: HashMap<u32, Running>,
    next: u32,
}

struct Server {
    platform: Arc<dyn Platform>,
    sources: Sources,
    /// 原本登入的人；查不到是 `None`，只擋需要它的功能。
    user_sid: Option<String>,
    dumper: Option<Dumper>,
    dumps: Arc<Mutex<Dumps>>,
}

fn lock(dumps: &Mutex<Dumps>) -> std::sync::MutexGuard<'_, Dumps> {
    dumps.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 停掉沒寫完的傾印。
fn cleanup(dumps: &Mutex<Dumps>) {
    for running in lock(dumps).running.values_mut() {
        running.cancel();
    }
}

impl Server {
    fn handle(&mut self, command: Command) -> Response {
        match command {
            Command::Ping => Ok(Reply::Pong {
                elevated: proc::self_elevated(),
                user_sid: self.user_sid.clone().unwrap_or_default(),
            }),
            Command::DumpStart { key, path } => {
                proc::enable_privilege(windows::Win32::Security::SE_DEBUG_NAME);
                let dumper = self
                    .dumper
                    .as_ref()
                    .ok_or_else(|| ActionError::Failed(DUMPER_UNOPENED.to_owned()))?;
                let running = dumper.start(key, &path)?;
                let mut dumps = lock(&self.dumps);
                dumps.next += 1;
                let job = dumps.next;
                dumps.running.insert(job, running);
                Ok(Reply::Dump { job })
            }
            Command::DumpPoll { job } => {
                let mut dumps = lock(&self.dumps);
                let running = dumps
                    .running
                    .get_mut(&job)
                    .ok_or_else(|| ActionError::Failed("沒有這個傾印工作".to_owned()))?;
                let result = running.poll();
                let written = running.written();
                if result.is_some() {
                    dumps.running.remove(&job);
                }
                Ok(Reply::DumpState { written, result })
            }
            Command::DumpCancel { job } => {
                if let Some(mut running) = lock(&self.dumps).running.remove(&job) {
                    running.cancel();
                }
                Ok(Reply::Done(Done::Ok))
            }
            Command::ElevatedData => Ok(Reply::ElevatedData(Box::new(elevated_data(
                &self.sources,
                self.user_sid.as_deref(),
            )))),
            Command::Startup { ref source, .. }
                if self.user_sid.is_none() && current_users(source) =>
            {
                Err(ActionError::Failed(format!(
                    "{UNKNOWN_USER}，沒有改他的啟動項目"
                )))
            }
            other => execute::command(&self.platform, other),
        }
    }
}

/// 一則請求的回應。看不懂的一律拒絕，不做任何事。
fn answer(server: &mut Server, request: &[u8]) -> Vec<u8> {
    let response = match serde_json::from_slice::<Command>(request) {
        Ok(command) => server.handle(command),
        Err(_) => Err(ActionError::Failed("不認得的指令".to_owned())),
    };
    serde_json::to_vec(&response).unwrap_or_default()
}

fn same_folder(a: &Path, b: &Path) -> bool {
    let folder = |p: &Path| p.parent().map(|p| p.to_string_lossy().to_lowercase());
    folder(a).is_some() && folder(a) == folder(b)
}

/// 開啟動自己的那個程序，之後要拿它等它結束。
fn open_parent(key: ProcessKey) -> Option<Handle> {
    // 指定要能等：拿不到就算打不開，不退回只能查詢的控制代碼。
    proc::open_checked(key, PROCESS_SYNCHRONIZE).ok()
}

/// 原本登入者的身分。提權用別的帳號時開不了他的權杖，改查工作階段的程序清單。
fn parent_sid(parent: &Handle, pid: u32) -> Option<String> {
    proc::user_sid(parent).or_else(|| proc::listed_user_sid(pid))
}

/// 認不出原本登入的人時，跟「目前使用者」有關的事不能做。
const UNKNOWN_USER: &str = "認不出原本登入的使用者";

fn current_users(source: &StartupSource) -> bool {
    match source {
        StartupSource::Registry { scope, .. } | StartupSource::Folder { scope, .. } => {
            *scope == StartupScope::CurrentUser
        }
        StartupSource::Packaged { .. } => true,
    }
}

/// `platform` 由呼叫端給（正式＝真的，測試＝假的）；參數是原本登入者的 SID。
pub fn run(args: &Args, platform: impl FnOnce(&str) -> Arc<dyn Platform>, sources: Sources) -> i32 {
    let key = ProcessKey {
        pid: args.parent,
        created: args.parent_created,
    };
    // 提權用的是別的帳號時，沒有這個權限打不開原本使用者的程序。
    proc::enable_privilege(windows::Win32::Security::SE_DEBUG_NAME);
    // 父程式要是還活著的那一個，而且跟自己放在同一個資料夾。
    let Some(parent) = open_parent(key) else {
        return exit::BAD_PARENT;
    };
    let me = std::env::current_exe().unwrap_or_default();
    // 一啟動就記下內容：之後提權執行的只能是這一個。
    let dumper = Dumper::remember(&me.with_file_name("tm-dump.exe"));
    let parent_image = proc::image_of(&parent).map(PathBuf::from);
    if !parent_image.is_some_and(|image| same_folder(&image, &me)) {
        return exit::BAD_PARENT;
    }
    // 身分取自父程式（提權用別的帳號時，這才是原本登入的人）。
    let user_sid = parent_sid(&parent, args.parent);

    let Ok((mut connection, server_pid)) = pipe::connect(&args.pipe) else {
        return exit::NO_PIPE;
    };
    if server_pid != args.parent {
        return exit::BAD_SERVER;
    }

    let dumps = Arc::new(Mutex::new(Dumps::default()));
    let watched = dumps.clone();
    // 控制代碼整個交給監看執行緒，主執行緒結束時不會在它還在等的時候關掉。
    std::thread::spawn(move || {
        let parent = parent;
        // SAFETY: 控制代碼由這個執行緒擁有。
        unsafe { WaitForSingleObject(parent.0, INFINITE) };
        cleanup(&watched);
        std::process::exit(exit::OK);
    });

    let mut server = Server {
        platform: platform(user_sid.as_deref().unwrap_or_default()),
        sources,
        user_sid,
        dumper,
        dumps: dumps.clone(),
    };
    while let Ok(request) = pipe::read_frame(&mut connection) {
        let response = answer(&mut server, &request);
        if pipe::write_frame(&mut connection, &response).is_err() {
            break;
        }
    }
    cleanup(&dumps);
    exit::OK
}

/// 提權用的是別的管理員帳號時，「目前使用者」要指原本登入的人。
fn other_user(user_sid: &str, me: Option<&str>) -> Option<String> {
    me.is_some_and(|me| me != user_sid)
        .then(|| user_sid.to_owned())
}

/// 正式的入口。
pub fn real_platform(user_sid: &str) -> Arc<dyn Platform> {
    let me = tm_win::admin::current_user_sid().ok();
    Arc::new(WindowsPlatform {
        user_sid: other_user(user_sid, me.as_deref()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_admin_account_still_targets_the_original_user() {
        assert_eq!(
            other_user("S-1-5-21-1", Some("S-1-5-21-2")).as_deref(),
            Some("S-1-5-21-1")
        );
        assert_eq!(other_user("S-1-5-21-1", Some("S-1-5-21-1")), None);
    }

    /// 只讀：用 `HKU\<SID>` 讀到的跟「目前使用者」是同一份。
    #[test]
    fn the_original_users_hive_is_reached_through_hku() {
        use tm_win::actions::platform::Hive;
        let sid = tm_win::admin::current_user_sid().unwrap();
        let mine = WindowsPlatform::default();
        let by_sid = WindowsPlatform {
            user_sid: Some(sid),
        };
        let read = |p: &WindowsPlatform| p.registry_read(Hive::User, "Environment", "TEMP");
        assert_eq!(read(&mine), read(&by_sid));
        assert!(read(&mine).is_some());
    }

    /// 每個測試自己的資料夾，裡面放一支扮 `tm-dump.exe` 的檔案。
    fn dumper_folder(name: &str) -> (PathBuf, PathBuf) {
        let folder = std::env::temp_dir().join(format!("tm-admin-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("tm-dump.exe");
        std::fs::write(&path, b"old").unwrap();
        (folder, path)
    }

    const DUMPER_REPLACED: &str = tm_win::actions::dump::DUMPER_REPLACED;

    /// 傾印指令在核對不符時直接回那句話，不啟動任何東西。
    #[test]
    fn dump_start_refuses_a_replaced_dumper() {
        let (folder, path) = dumper_folder("command");
        let mut server = Server {
            platform: Arc::new(WindowsPlatform::default()),
            sources: Sources {
                boot: "none".into(),
            },
            user_sid: None,
            dumper: Dumper::remember(&path),
            dumps: Arc::default(),
        };
        std::fs::write(&path, b"new").unwrap();
        let output = folder.join("out.dmp");
        let answer = server.handle(Command::DumpStart {
            key: ProcessKey {
                pid: std::process::id(),
                created: 0,
            },
            path: output.to_string_lossy().into_owned(),
        });
        assert!(
            matches!(&answer, Err(ActionError::Failed(m)) if m == DUMPER_REPLACED),
            "{answer:?}"
        );
        assert!(!output.exists() && lock(&server.dumps).running.is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// 父程序的權限不讓等它結束時，寧可打不開，也不可以拿一個等不了的控制代碼
    /// （一等就失敗，小程式會當成父程序沒了、馬上結束）。
    #[test]
    fn the_parent_handle_can_always_be_waited_on() {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::{HANDLE, HLOCAL, LocalFree, WAIT_TIMEOUT};
        use windows::Win32::Security::Authorization::{
            ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        };
        use windows::Win32::Security::{
            DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, SetKernelObjectSecurity,
        };

        let mut child = std::process::Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let handle = HANDLE(child.as_raw_handle());
        // 只准查詢（0x1000），不准等（SYNCHRONIZE）。
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: 自己啟動的子程序；描述元用 LocalFree 釋放。
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                windows::core::w!("D:(A;;0x1000;;;WD)"),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
            .unwrap();
            SetKernelObjectSecurity(handle, DACL_SECURITY_INFORMATION, descriptor).unwrap();
            LocalFree(Some(HLOCAL(descriptor.0)));
        }
        let mut created = [Default::default(); 4];
        let [start, exit, kernel, user] = &mut created;
        // SAFETY: 四個時間都是輸出。
        unsafe { GetProcessTimes(handle, start, exit, kernel, user) }.unwrap();
        let key = ProcessKey {
            pid: child.id(),
            created: u64::from(created[0].dwHighDateTime) << 32
                | u64::from(created[0].dwLowDateTime),
        };
        let waited = open_parent(key)
            // SAFETY: 只等 0 毫秒。
            .map(|h| unsafe { WaitForSingleObject(h.0, 0) });
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(waited.is_none_or(|w| w == WAIT_TIMEOUT), "{waited:?}");
    }

    /// 打不開父程序的權杖時（提權用的是別的帳號），改從工作階段的程序清單查身分。
    #[test]
    fn the_original_user_is_found_without_the_token() {
        // 只能等、不能查詢的控制代碼：開不了權杖。
        // SAFETY: 開自己。
        let limited =
            unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, std::process::id()) }.unwrap();
        let limited = Handle(limited);
        assert_eq!(proc::user_sid(&limited), None);
        assert_eq!(
            parent_sid(&limited, std::process::id()),
            tm_win::admin::current_user_sid().ok()
        );
    }

    /// 身分查不到：小程式照樣能用，只有跟「目前使用者」有關的事不做。
    #[test]
    fn without_the_original_user_only_the_user_features_are_refused() {
        let mut server = Server {
            platform: Arc::new(WindowsPlatform::default()),
            sources: Sources {
                boot: "none".into(),
            },
            user_sid: None,
            dumper: None,
            dumps: Arc::default(),
        };
        assert!(matches!(
            server.handle(Command::Ping),
            Ok(Reply::Pong { user_sid, .. }) if user_sid.is_empty()
        ));
        // 在碰登錄檔之前就要擋下。
        let refused = server.handle(Command::Startup {
            source: StartupSource::Registry {
                scope: StartupScope::CurrentUser,
                view_32_bit: false,
                key: "Run".into(),
                value_name: "tm-test-none".into(),
            },
            enable: false,
        });
        assert!(
            matches!(&refused, Err(ActionError::Failed(m)) if m.contains(UNKNOWN_USER)),
            "{refused:?}"
        );
        let data = elevated_data(&server.sources, None);
        assert!(data.boot.is_err_and(|e| e == UNKNOWN_USER));
    }

    #[test]
    fn arguments_must_be_complete_and_point_at_our_pipe() {
        let parse = |line: &str| parse_args(line.split_whitespace().map(str::to_owned));
        let good = format!("--pipe {}1-ab --parent 5 --parent-created 9", pipe::PREFIX);
        assert!(parse(&good).is_some());
        assert_eq!(
            parse(r"--pipe \\server\pipe\x --parent 5 --parent-created 9"),
            None
        );
        assert_eq!(parse("--parent 5 --parent-created 9"), None);
        assert_eq!(parse(&format!("{good} --run cmd")), None);
    }
}
