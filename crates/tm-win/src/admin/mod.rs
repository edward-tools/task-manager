//! `tm` 這一端：按了才啟動 `tm-admin.exe`，之後重複用同一個。

pub mod pipe;

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tm_core::action::ActionError;
use tm_core::admin::*;
use tm_core::i18n::Localized;
use windows::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessId, INFINITE, PROCESS_NAME_WIN32, WaitForSingleObject,
};
use windows::Win32::UI::Shell::SEE_MASK_NOCLOSEPROCESS;
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use crate::actions::dump::{self, final_path};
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
        return Err(ActionError::failed(|| {
            tm_core::t!(win::admin::unknown_helper).to_owned()
        }));
    }
    Ok(Helper { process, pid })
}

/// 安裝的執行檔裡記的 `tm-admin.exe` SHA-256（`tm-app` 的 build.rs 寫成
/// `tm-admin-sha256=<64 個十六進位字>`）。開發時的一般編譯沒有，回 `None`。
pub fn admin_hash(mark: &str) -> Option<[u8; 32]> {
    built_hash(mark.strip_prefix("tm-admin-sha256=")?)
}

/// 同上，`tm-dump.exe` 的（`tm-app` 與 `tm-admin` 的 build.rs 寫成 `tm-dump-sha256=…`）。
pub fn dump_hash(mark: &str) -> Option<[u8; 32]> {
    built_hash(mark.strip_prefix("tm-dump-sha256=")?)
}

fn built_hash(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 || !hex.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

pub fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};

    let mut out = [0u8; 32];
    // SAFETY: 虛擬控制代碼；輸入與輸出都照切片的長度。
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) };
    status.is_ok().then_some(out)
}

fn mismatch() -> ActionError {
    ActionError::failed(|| tm_core::t!(win::admin::mismatch).to_owned())
}

/// 握住小程式、核對內容與真正位置，再叫 `start` 用那個位置啟動；握到它回來為止
/// （提權啟動是按完 Windows 的確認視窗、程序起來之後）。期間別的程式改寫、改名、
/// 刪除不了它。沒有記雜湊（開發時的編譯）就直接啟動。
pub fn checked(
    path: &Path,
    expected: Option<[u8; 32]>,
    start: impl FnOnce(&Path) -> Result<Helper>,
) -> Result<Helper> {
    let Some(expected) = expected else {
        return start(path);
    };
    match hold(path, expected) {
        Ok((_held, real)) => start(&real),
        // 升級中：舊的 `tm` 對上新裝的小程式，不是被改過。
        Err(_) if moved_by_update() => Err(ActionError::failed(|| {
            tm_core::t!(win::admin::updated).to_owned()
        })),
        Err(error) => Err(error),
    }
}

fn hold(path: &Path, expected: [u8; 32]) -> Result<(File, PathBuf)> {
    use std::os::windows::fs::OpenOptionsExt;

    // 只讓別人讀（啟動它也算讀）。
    const FILE_SHARE_READ: u32 = 1;
    let unopened = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::NotFound => mismatch(),
        _ => ActionError::failed(|| tm_core::t!(win::admin::start_failed(&e.to_string()))),
    };
    let mut held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .map_err(unopened)?;
    let real = final_path(&held).map_err(unopened)?;
    // 檔案本身是連到別處的捷徑：路徑跟「資料夾的真正位置加檔名」對不起來。
    let same = dump::is_itself(path, &real);
    let mut content = Vec::new();
    held.read_to_end(&mut content).map_err(unopened)?;
    if !same || sha256(&content) != Some(expected) {
        return Err(mismatch());
    }
    Ok((held, dump::plain_path(&real)))
}

/// 正式用：跳 Windows 的確認視窗。第二個值是小程式該有的 SHA-256。
pub struct ElevatedLauncher(pub PathBuf, pub Option<[u8; 32]>);

impl Launcher for ElevatedLauncher {
    fn launch(&self, arguments: &str) -> Result<Helper> {
        checked(&self.0, self.1, |path| {
            let open = Open {
                file: path.to_string_lossy().into_owned(),
                arguments: arguments.to_owned(),
                elevated: true,
                ..Open::default()
            };
            let process = shell_execute(&open, Some(SEE_MASK_NOCLOSEPROCESS))?;
            helper(Handle(process))
        })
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
            .map_err(|e| {
                ActionError::failed(|| tm_core::t!(win::admin::start_failed(&e.to_string())))
            })?;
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
        .ok_or_else(|| ActionError::failed(|| tm_core::t!(win::admin::no_account).to_owned()))
}

/// 傳給小程式的參數。
pub fn arguments(pipe: &str) -> Result<String> {
    // SAFETY: 虛擬控制代碼。
    let created = query::creation_time(unsafe { GetCurrentProcess() })
        .ok_or_else(|| ActionError::failed(|| tm_core::t!(win::admin::no_own_time).to_owned()))?;
    Ok(format!(
        "--pipe {pipe} --parent {} --parent-created {created}",
        std::process::id()
    ))
}

/// 小程式閒置滿 [`IDLE`] 就自己結束；快到的時候直接換一個新的，不把指令送給正要結束的那個。
const MARGIN: Duration = Duration::from_secs(10);

/// 上次做完指令是這麼久以前：不再用那個小程式。
fn expiring(last: Instant, now: Instant) -> bool {
    now.saturating_duration_since(last) >= IDLE - MARGIN
}

struct Connection {
    pipe: PipeServer,
    helper: Helper,
    /// 最後一次指令做完的時間。
    last: Instant,
    /// 小程式回報的、讀歷程用的身分。
    user_sid: String,
    /// 什麼時候啟動的：早於收回時刻的不再用。
    born: Instant,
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
    /// 使用者收回時還在寫傾印的小程式：寫完就放掉。
    retiring: Vec<Connection>,
    /// (小程式 PID, 它手上幾個傾印)。
    dumps: HashMap<u32, usize>,
    /// 上次按「否」的時間。
    cancelled: Option<Instant>,
}

pub struct AdminClient {
    launcher: Arc<dyn Launcher>,
    state: Arc<Mutex<State>>,
    clock: Arc<dyn Fn() -> Instant + Send + Sync>,
    /// 手上有沒有能用的小程式。畫面每次畫都問，不能去等上面那把鎖
    /// （按 Windows 確認視窗的時候一直鎖著）。
    active: Arc<AtomicBool>,
    /// 上次整個收回的時刻：在那之前送出的指令不做了。
    revoked: Arc<Mutex<Option<Instant>>>,
}

/// 交給小程式寫的一個傾印；丟掉表示不再問它了。
pub struct HelperDump<'a> {
    client: &'a AdminClient,
    pid: u32,
    pub job: u32,
}

impl HelperDump<'_> {
    /// 送給寫這個傾印的那個小程式（收回之後也還是它），不另外啟動。
    pub fn call(&self, command: &Command) -> Result<Reply> {
        self.client.call_on(self.pid, command)
    }
}

impl Drop for HelperDump<'_> {
    fn drop(&mut self) {
        let mut state = self.client.lock();
        if let Some(count) = state.dumps.get_mut(&self.pid) {
            *count -= 1;
            if *count == 0 {
                state.dumps.remove(&self.pid);
                state.retiring.retain(|c| c.helper.pid != self.pid);
            }
        }
    }
}

/// 小程式一結束就把連線丟掉：閒置自己結束的時候沒有人會來呼叫。
fn watch(state: &Arc<Mutex<State>>, active: &Arc<AtomicBool>, helper: &Helper) {
    let (process, pid) = (helper.process.0, helper.pid);
    let mut copy = HANDLE::default();
    // SAFETY: 複製一份自己的控制代碼，交給監看執行緒關。
    let copied = unsafe {
        let me = GetCurrentProcess();
        DuplicateHandle(me, process, me, &mut copy, 0, false, DUPLICATE_SAME_ACCESS)
    };
    if copied.is_err() {
        return;
    }
    let copy = Handle(copy);
    let state = Arc::downgrade(state);
    let active = active.clone();
    std::thread::spawn(move || {
        let copy = copy;
        // SAFETY: 控制代碼由這個執行緒擁有。
        unsafe { WaitForSingleObject(copy.0, INFINITE) };
        let Some(state) = state.upgrade() else {
            return;
        };
        let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
        state.retiring.retain(|c| c.helper.pid != pid);
        // 已經換過新的就不動。
        if state
            .connection
            .as_ref()
            .is_some_and(|c| c.helper.pid == pid)
        {
            state.connection = None;
            active.store(false, Ordering::SeqCst);
        }
    });
}

fn lost(error: impl std::fmt::Display) -> ActionError {
    ActionError::failed(|| tm_core::t!(win::admin::interrupted(&error.to_string())))
}

/// 兩種語言各一份的原因，交給 [`lost`]。
fn said(text: fn() -> &'static str) -> Localized {
    Localized::new(|| text().to_owned())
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

impl AdminClient {
    pub fn new(launcher: Box<dyn Launcher>) -> Self {
        Self {
            launcher: launcher.into(),
            state: Arc::default(),
            clock: Arc::new(Instant::now),
            active: Arc::default(),
            revoked: Arc::default(),
        }
    }

    /// 同一支小程式的另一個用戶端：各自啟動、各自跳確認視窗，不共用提權。
    pub fn separate(&self) -> Self {
        Self {
            launcher: self.launcher.clone(),
            state: Arc::default(),
            clock: self.clock.clone(),
            active: Arc::default(),
            revoked: Arc::default(),
        }
    }

    /// 測試換掉算閒置用的時鐘。
    pub fn with_clock(mut self, clock: impl Fn() -> Instant + Send + Sync + 'static) -> Self {
        self.clock = Arc::new(clock);
        self
    }

    /// 放在 `tm.exe` 旁邊的 `tm-admin.exe`，提權啟動。
    pub fn elevated(folder: &Path, sha256: Option<[u8; 32]>) -> Self {
        Self::new(Box::new(ElevatedLauncher(
            folder.join("tm-admin.exe"),
            sha256,
        )))
    }

    fn connect(&self) -> Result<Connection> {
        let fail = |e: std::io::Error| {
            ActionError::failed(|| tm_core::t!(win::admin::no_pipe(&e.to_string())))
        };
        let name = pipe::random_name().map_err(fail)?;
        // 管道先開好才啟動小程式。
        let user = (!self.launcher.elevates())
            .then(current_user_sid)
            .transpose()?;
        let mut server = PipeServer::create(&name, user.as_deref()).map_err(fail)?;
        let born = Instant::now();
        let helper = self.launcher.launch(&arguments(&name)?)?;
        accept(&server, &helper).map_err(|error| {
            if moved_by_update() {
                ActionError::failed(|| tm_core::t!(win::admin::updated).to_owned())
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
            Reply::Pong { user_sid, .. } => {
                // 舊的小程式回「不認得的指令」：沒關係，它的訊息就只有中文。
                serde_json::to_vec(&Command::Bilingual)
                    .map_err(std::io::Error::from)
                    .and_then(|d| pipe::write_frame(&mut server, &d))
                    .and_then(|()| pipe::read_frame(&mut server))
                    .map_err(lost)?;
                Ok(Connection {
                    pipe: server,
                    helper,
                    last: (self.clock)(),
                    user_sid,
                    born,
                })
            }
            _ => Err(lost(said(|| tm_core::t!(win::action::bad_reply)))),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 送一個指令。`submitted` 是使用者按下去的時間：在那之後按過「否」，
    /// 同一批排隊的指令不再跳確認視窗。
    pub fn call(&self, command: &Command, submitted: Instant) -> Result<Reply> {
        self.call_locked(&mut self.lock(), command, submitted)
    }

    /// 開始一個傾印，之後的詢問與取消都找接下它的那個小程式。
    pub fn start_dump(&self, command: &Command, submitted: Instant) -> Result<HelperDump<'_>> {
        let mut state = self.lock();
        let reply = self.call_locked(&mut state, command, submitted)?;
        let (Reply::Dump { job }, Some(pid)) =
            (reply, state.connection.as_ref().map(|c| c.helper.pid))
        else {
            return Err(lost(said(|| tm_core::t!(win::action::bad_reply))));
        };
        *state.dumps.entry(pid).or_default() += 1;
        Ok(HelperDump {
            client: self,
            pid,
            job,
        })
    }

    /// 使用者收回系統管理員權限：關掉管道，小程式馬上結束。正在寫傾印的讓它寫完，
    /// 之後要權限的事另外啟動一個（再問一次）。
    pub fn release(&self) {
        self.active.store(false, Ordering::SeqCst);
        let mut state = self.lock();
        if let Some(connection) = state.connection.take()
            && state.dumps.contains_key(&connection.helper.pid)
        {
            state.retiring.push(connection);
        }
        self.active.store(false, Ordering::SeqCst);
    }

    /// 已經送出、還沒做的指令作廢（正在按 Windows 確認視窗的也一樣）。不等鎖。
    pub fn revoke(&self) {
        *self.revoked.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    }

    fn revoked_since(&self, submitted: Instant) -> bool {
        self.revoked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some_and(|at| at >= submitted)
    }

    /// 有沒有還能接指令的小程式。不等鎖。
    pub fn active(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }

    fn call_locked(
        &self,
        state: &mut State,
        command: &Command,
        submitted: Instant,
    ) -> Result<Reply> {
        if self.revoked_since(submitted) {
            return Err(ActionError::Cancelled);
        }
        // 收回之前啟動的那個：丟掉重開（正在寫傾印的讓它寫完）。
        if let Some(old) = state.connection.take_if(|c| self.revoked_since(c.born)) {
            self.active.store(false, Ordering::SeqCst);
            if state.dumps.contains_key(&old.helper.pid) {
                state.retiring.push(old);
            }
        }
        let now = (self.clock)();
        if state
            .connection
            .as_ref()
            .is_some_and(|c| expiring(c.last, now))
        {
            // 關掉管道，舊的小程式跟著結束。
            state.connection = None;
            self.active.store(false, Ordering::SeqCst);
        }
        if state.connection.is_none() {
            if state.cancelled.is_some_and(|at| at >= submitted) {
                return Err(ActionError::Cancelled);
            }
            match self.connect() {
                // 等使用者按確認的時候被收回了：剛啟動的直接關掉。
                Ok(_) if self.revoked_since(submitted) => return Err(ActionError::Cancelled),
                Ok(connection) => {
                    watch(&self.state, &self.active, &connection.helper);
                    state.connection = Some(connection);
                    self.active.store(true, Ordering::SeqCst);
                }
                Err(error) => {
                    if error == ActionError::Cancelled {
                        state.cancelled = Some(Instant::now());
                    }
                    return Err(error);
                }
            }
        }
        let Some(connection) = state.connection.as_mut() else {
            return Err(lost(said(|| tm_core::t!(win::admin::not_connected))));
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
            Ok(response) => {
                connection.last = (self.clock)();
                response
            }
            Err(error) => {
                state.connection = None;
                self.active.store(false, Ordering::SeqCst);
                Err(lost(error))
            }
        }
    }

    fn call_on(&self, pid: u32, command: &Command) -> Result<Reply> {
        let mut state = self.lock();
        let now = (self.clock)();
        let state = &mut *state;
        let Some(connection) = state
            .connection
            .iter_mut()
            .chain(&mut state.retiring)
            .find(|c| c.helper.pid == pid)
        else {
            return Err(lost(said(|| tm_core::t!(win::admin::not_connected))));
        };
        match connection.call(command) {
            Ok(response) => {
                connection.last = now;
                response
            }
            Err(error) => {
                state.retiring.retain(|c| c.helper.pid != pid);
                if state
                    .connection
                    .as_ref()
                    .is_some_and(|c| c.helper.pid == pid)
                {
                    state.connection = None;
                    self.active.store(false, Ordering::SeqCst);
                }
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
            Accepted::ClientExited => {
                return Err(lost(said(|| tm_core::t!(win::admin::left_early))));
            }
            Accepted::TimedOut => {
                return Err(lost(said(|| tm_core::t!(win::admin::connect_timeout))));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Sender, channel};

    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    };

    use super::*;

    /// 扮啟動器：核對過了才用不提權的方式啟動，記下叫了幾次。
    struct Checked(PathBuf, [u8; 32], Arc<Mutex<u32>>);

    impl Launcher for Checked {
        fn launch(&self, arguments: &str) -> Result<Helper> {
            checked(&self.0, Some(self.1), |path| {
                *self.2.lock().unwrap() += 1;
                // 啟動的當下換不掉。
                assert!(std::fs::write(path, b"x").is_err());
                assert!(std::fs::remove_file(path).is_err());
                PlainLauncher(path.to_path_buf()).launch(arguments)
            })
        }
    }

    #[test]
    fn a_replaced_helper_is_not_started() {
        let folder = std::env::temp_dir().join(format!("tm-checked-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("tm-admin.exe");
        // 扮小程式的是系統的 whoami：不認得參數，馬上結束。
        let system = std::env::var_os("SystemRoot").unwrap();
        std::fs::copy(Path::new(&system).join(r"System32\whoami.exe"), &path).unwrap();
        let good = sha256(&std::fs::read(&path).unwrap()).unwrap();
        let started = Arc::new(Mutex::new(0));
        let call = || {
            AdminClient::new(Box::new(Checked(path.clone(), good, started.clone())))
                .call(&Command::Ping, Instant::now())
        };
        let refused = |answer: Result<Reply>| matches!(answer, Err(ActionError::Failed(m)) if m.zh == tm_core::i18n::zh::win::admin::mismatch());

        // 原本那一個：啟動得了（假的小程式連不上，是另一種錯）。
        assert!(!refused(call()));
        assert_eq!(*started.lock().unwrap(), 1);

        let mut other = std::fs::read(&path).unwrap();
        other.push(0);
        std::fs::write(&path, other).unwrap();
        assert!(refused(call()), "內容換過");
        std::fs::remove_file(&path).unwrap();
        assert!(refused(call()), "檔案不見");
        assert_eq!(*started.lock().unwrap(), 1, "不符的不啟動");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_recorded_hash_is_read_from_its_mark() {
        assert_eq!(admin_hash("tm-admin-sha256="), None);
        let hex = "0f".repeat(32);
        assert_eq!(
            admin_hash(&format!("tm-admin-sha256={hex}")),
            Some([15; 32])
        );
    }

    /// 扮小程式的執行緒：回固定的東西，管道一關就回報。
    struct Obedient(Sender<()>);

    impl Launcher for Obedient {
        fn launch(&self, arguments: &str) -> Result<Helper> {
            let name = pipe_name(arguments);
            let closed = self.0.clone();
            std::thread::spawn(move || {
                let (mut connection, _) = pipe::connect(&name).unwrap();
                while let Ok(request) = pipe::read_frame(&mut connection) {
                    let response: Response = Ok(match serde_json::from_slice(&request).unwrap() {
                        Command::Ping => Reply::Pong {
                            elevated: false,
                            user_sid: String::new(),
                        },
                        Command::DumpStart { .. } => Reply::Dump { job: 1 },
                        _ => Reply::Done(tm_core::action::Done::Ok),
                    });
                    let data = serde_json::to_vec(&response).unwrap();
                    if pipe::write_frame(&mut connection, &data).is_err() {
                        break;
                    }
                }
                closed.send(()).unwrap();
            });
            // 扮小程式的就是自己：開一個自己的控制代碼（虛擬的那個不能拿來等）。
            let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
            // SAFETY: 回傳的控制代碼交給 Handle 關閉。
            let me = unsafe { OpenProcess(access, false, std::process::id()) }.unwrap();
            helper(Handle(me))
        }
    }

    #[test]
    fn releasing_closes_the_helper_but_lets_a_dump_finish() {
        let wait = Duration::from_secs(10);
        let short = Duration::from_millis(200);
        let (closed, gone) = channel();
        let client = AdminClient::new(Box::new(Obedient(closed)));
        assert!(!client.active());

        // 沒在寫東西：馬上結束。
        client.call(&Command::Ping, Instant::now()).unwrap();
        assert!(client.active());
        client.release();
        assert!(!client.active());
        gone.recv_timeout(wait).unwrap();

        // 傾印中收回：畫面上收了，寫完才放掉。
        let start = Command::DumpStart {
            key: tm_core::ProcessKey { pid: 1, created: 1 },
            path: "x".into(),
        };
        let dump = client.start_dump(&start, Instant::now()).unwrap();
        client.release();
        assert!(!client.active() && !client.connected());
        assert!(dump.call(&Command::DumpPoll { job: dump.job }).is_ok());
        assert!(gone.recv_timeout(short).is_err());
        drop(dump);
        gone.recv_timeout(wait).unwrap();
    }

    #[test]
    fn a_helper_is_replaced_from_290_seconds_without_work() {
        let last = Instant::now();
        let after = |ms| expiring(last, last + Duration::from_millis(ms));
        assert!(!after(289_999));
        assert!(after(290_000));
    }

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

    #[test]
    fn a_helper_started_before_the_ai_was_cut_off_is_not_reused() {
        let (closed, gone) = channel();
        let admin = AdminClient::new(Box::new(Obedient(closed)));
        let call = || admin.call(&Command::Ping, Instant::now());
        call().unwrap();
        call().unwrap();
        assert!(gone.try_recv().is_err(), "一直用同一個");
        std::thread::sleep(Duration::from_millis(20));
        admin.revoke();
        std::thread::sleep(Duration::from_millis(20));
        // 還沒來得及關管道就有新動作：舊的丟掉、另外啟動。
        call().unwrap();
        gone.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(gone.try_recv().is_err(), "新的那個留著");
    }
}
