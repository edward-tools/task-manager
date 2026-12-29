//! `tm` 這一端：按了才啟動 `tm-admin.exe`，之後重複用同一個。

pub mod pipe;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use tm_core::action::ActionError;
use tm_core::admin::*;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessId, PROCESS_NAME_WIN32};
use windows::Win32::UI::Shell::SEE_MASK_NOCLOSEPROCESS;
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use crate::actions::platform::{Open, shell_execute};
use crate::query;
use crate::sys::Handle;
use pipe::{Accepted, PipeServer};

type Result<T> = std::result::Result<T, ActionError>;

/// 啟動小程式後等它連上來多久（Windows 的確認視窗已經按完了）。
const CONNECT_MS: u32 = 30_000;

/// 剛啟動的小程式。
pub struct Helper {
    pub process: Handle,
    pub pid: u32,
}

pub trait Launcher: Send + Sync {
    fn launch(&self, arguments: &str) -> Result<Helper>;

    /// 啟動的小程式是不是提權的（提權的靠 Administrators 連管道）。
    fn elevates(&self) -> bool {
        false
    }
}

impl Helper {
    /// 自己啟動的子程序（測試與檢查程式用）。
    pub fn from_child(child: std::process::Child) -> Result<Self> {
        use std::os::windows::io::IntoRawHandle;
        helper(Handle(windows::Win32::Foundation::HANDLE(
            child.into_raw_handle(),
        )))
    }
}

fn helper(process: Handle) -> Result<Helper> {
    // SAFETY: 剛啟動的程序控制代碼。
    let pid = unsafe { GetProcessId(process.0) };
    if pid == 0 {
        return Err(ActionError::Failed("認不出剛啟動的提權小程式".to_owned()));
    }
    Ok(Helper { process, pid })
}

/// 正式用：跳 Windows 的確認視窗。
pub struct ElevatedLauncher(pub PathBuf);

impl Launcher for ElevatedLauncher {
    fn launch(&self, arguments: &str) -> Result<Helper> {
        let open = Open {
            file: self.0.to_string_lossy().into_owned(),
            arguments: arguments.to_owned(),
            elevated: true,
            ..Open::default()
        };
        let process = shell_execute(&open, Some(SEE_MASK_NOCLOSEPROCESS))?;
        helper(Handle(process))
    }

    fn elevates(&self) -> bool {
        true
    }
}

/// 不提權啟動同一支程式（測試與檢查程式用）。
pub struct PlainLauncher(pub PathBuf);

impl Launcher for PlainLauncher {
    fn launch(&self, arguments: &str) -> Result<Helper> {
        use std::os::windows::process::CommandExt;

        let child = std::process::Command::new(&self.0)
            .raw_arg(arguments)
            .creation_flags(0x0800_0000)
            .spawn()
            .map_err(|e| ActionError::Failed(format!("無法啟動 tm-admin.exe：{e}")))?;
        Helper::from_child(child)
    }
}

/// 目前帳號的 SID。
pub fn current_user_sid() -> Result<String> {
    // SAFETY: 虛擬控制代碼，不用關。
    query::token(unsafe { GetCurrentProcess() })
        .sid
        .get()
        .cloned()
        .ok_or_else(|| ActionError::Failed("讀不到目前帳號".to_owned()))
}

/// 傳給小程式的參數。
pub fn arguments(pipe: &str) -> Result<String> {
    // SAFETY: 虛擬控制代碼。
    let created = query::creation_time(unsafe { GetCurrentProcess() })
        .ok_or_else(|| ActionError::Failed("讀不到自己的建立時間".to_owned()))?;
    Ok(format!(
        "--pipe {pipe} --parent {} --parent-created {created}",
        std::process::id()
    ))
}

struct Connection {
    pipe: PipeServer,
    helper: Helper,
    /// 小程式回報的、讀歷程用的身分。
    user_sid: String,
}

impl Connection {
    fn call(&mut self, command: &Command) -> std::io::Result<Response> {
        let data = serde_json::to_vec(command)?;
        pipe::write_frame(&mut self.pipe, &data)?;
        Ok(serde_json::from_slice(&pipe::read_frame(&mut self.pipe)?)?)
    }
}

#[derive(Default)]
struct State {
    connection: Option<Connection>,
    /// 上次按「否」的時間。
    cancelled: Option<Instant>,
}

pub struct AdminClient {
    launcher: Box<dyn Launcher>,
    state: Mutex<State>,
}

fn lost(error: impl std::fmt::Display) -> ActionError {
    ActionError::Failed(format!("提權小程式中斷了：{error}"))
}

/// 升級時開著的 `tm` 會被安裝程式移到別處：新的小程式認不得它，連不上。
fn moved_by_update() -> bool {
    // SAFETY: 虛擬控制代碼，不用關。
    let me = unsafe { GetCurrentProcess() };
    let now = query::image_path(me, PROCESS_NAME_WIN32).map(|path| path.to_string());
    let started = std::env::current_exe().ok();
    matches!(
        (now, started),
        (Some(now), Some(started)) if now.to_lowercase() != started.to_string_lossy().to_lowercase()
    )
}

const UPDATED: &str = "工作管理員已經更新，請關掉再重新開啟後再試。";

impl AdminClient {
    pub fn new(launcher: Box<dyn Launcher>) -> Self {
        Self {
            launcher,
            state: Mutex::new(State::default()),
        }
    }

    /// 放在 `tm.exe` 旁邊的 `tm-admin.exe`，提權啟動。
    pub fn elevated(folder: &Path) -> Self {
        Self::new(Box::new(ElevatedLauncher(folder.join("tm-admin.exe"))))
    }

    fn connect(&self) -> Result<Connection> {
        let fail = |e: std::io::Error| ActionError::Failed(format!("建不起管道：{e}"));
        let name = pipe::random_name().map_err(fail)?;
        // 管道先開好才啟動小程式。
        let user = (!self.launcher.elevates())
            .then(current_user_sid)
            .transpose()?;
        let mut server = PipeServer::create(&name, user.as_deref()).map_err(fail)?;
        let helper = self.launcher.launch(&arguments(&name)?)?;
        accept(&server, &helper).map_err(|error| {
            if moved_by_update() {
                ActionError::Failed(UPDATED.to_owned())
            } else {
                error
            }
        })?;
        let pong = serde_json::to_vec(&Command::Ping)
            .map_err(std::io::Error::from)
            .and_then(|d| pipe::write_frame(&mut server, &d))
            .and_then(|()| pipe::read_frame(&mut server))
            .map_err(lost)?;
        match serde_json::from_slice::<Response>(&pong).map_err(lost)?? {
            Reply::Pong { user_sid, .. } => Ok(Connection {
                pipe: server,
                helper,
                user_sid,
            }),
            _ => Err(lost("回應不對")),
        }
    }

    /// 送一個指令。`submitted` 是使用者按下去的時間：在那之後按過「否」，
    /// 同一批排隊的指令不再跳確認視窗。
    pub fn call(&self, command: &Command, submitted: Instant) -> Result<Reply> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.connection.is_none() {
            if state.cancelled.is_some_and(|at| at >= submitted) {
                return Err(ActionError::Cancelled);
            }
            match self.connect() {
                Ok(connection) => state.connection = Some(connection),
                Err(error) => {
                    if error == ActionError::Cancelled {
                        state.cancelled = Some(Instant::now());
                    }
                    return Err(error);
                }
            }
        }
        let Some(connection) = state.connection.as_mut() else {
            return Err(lost("沒有連線"));
        };
        // 切換視窗要讓小程式能把視窗帶到前面。
        if matches!(
            command,
            Command::Process {
                op: ProcessOp::Window(_),
                ..
            }
        ) {
            // SAFETY: 只是授權。
            unsafe {
                let _ = AllowSetForegroundWindow(connection.helper.pid);
            }
        }
        match connection.call(command) {
            Ok(response) => response,
            Err(error) => {
                state.connection = None;
                Err(lost(error))
            }
        }
    }

    pub fn helper_pid(&self) -> Option<u32> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .connection
            .as_ref()
            .map(|c| c.helper.pid)
    }

    pub fn user_sid(&self) -> Option<String> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .connection
            .as_ref()
            .map(|c| c.user_sid.clone())
    }

    /// 只有已經啟動時才送（不為了它跳確認視窗）。
    pub fn connected(&self) -> bool {
        self.helper_pid().is_some()
    }
}

/// 等剛啟動的那個程序連上來；別的程式搶先連就切掉、繼續等。
pub fn accept(server: &PipeServer, helper: &Helper) -> Result<()> {
    let deadline = Instant::now() + std::time::Duration::from_millis(CONNECT_MS.into());
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let left = u32::try_from(left.as_millis()).unwrap_or(CONNECT_MS);
        match server.accept(helper.process.0, left).map_err(lost)? {
            Accepted::Connected => {
                if server.client_pid() == Some(helper.pid) {
                    return Ok(());
                }
                server.disconnect();
            }
            Accepted::ClientExited => return Err(lost("還沒連上就結束了")),
            Accepted::TimedOut => return Err(lost("等太久沒有連上")),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Sender, channel};

    use super::*;

    fn pipe_name(arguments: &str) -> String {
        arguments.split_whitespace().nth(1).unwrap().to_owned()
    }

    /// 扮提權的啟動器：這時候跑著的是一般權限的同一個使用者，試著開管道。
    /// 回報兩次開啟的錯誤代碼（`None`＝開成功了）。
    struct Intruder(Sender<[Option<i32>; 2]>);

    impl Launcher for Intruder {
        fn launch(&self, arguments: &str) -> Result<Helper> {
            use std::os::windows::fs::OpenOptionsExt;

            let name = pipe_name(arguments);
            let connect = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&name);
            let error = connect.as_ref().err().and_then(|e| e.raw_os_error());
            drop(connect);
            // WRITE_DAC：能改權限就等於什麼都能做。
            let change = std::fs::OpenOptions::new()
                .access_mode(0x0004_0000)
                .open(&name);
            self.0
                .send([error, change.err().and_then(|e| e.raw_os_error())])
                .unwrap();
            Err(ActionError::Cancelled)
        }

        fn elevates(&self) -> bool {
            true
        }
    }

    /// 提權用的管道：一般權限的程式連不上，也改不了它的權限。
    #[test]
    fn the_elevated_pipe_is_closed_to_unelevated_programs() {
        if crate::actions::proc::self_elevated() {
            return;
        }
        let (seen, tried) = channel();
        let client = AdminClient::new(Box::new(Intruder(seen)));
        let result = client.call(&Command::Ping, Instant::now());
        assert_eq!(result, Err(ActionError::Cancelled));
        // 5＝存取被拒。
        assert_eq!(tried.recv().unwrap(), [Some(5), Some(5)], "[連線, 改權限]");
    }
}
