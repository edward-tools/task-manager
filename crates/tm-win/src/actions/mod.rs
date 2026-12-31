//! Windows 的動作實作（`tm_core::Actions`）。
//!
//! 先用目前的權限做；回「要提權」才啟動 `tm-admin`（跳 Windows 的確認視窗），
//! 同一個指令交給它做。按「否」回 `Cancelled`。

pub mod dump;
pub mod execute;
pub mod platform;
mod powercfg;
pub mod proc;
pub mod state;
pub mod system_ops;
mod waitchain;
mod window;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tm_core::action::*;
use tm_core::admin::*;
use tm_core::origin::{OriginFacts, OriginQuery, ServiceEvent};
use tm_core::{Priority, ProcessKey};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY};

use crate::admin::AdminClient;
use crate::eco_keeper::EcoKeeper;
use platform::{Open, Platform, WindowsPlatform};
use proc::Result;
use state::SharedState;

struct Inner {
    platform: Arc<dyn Platform>,
    /// 這一份的提權小程式。
    admin: Arc<AdminClient>,
    /// 畫面那一份另外拿著 AI 那一份的（交給 [`Actions::for_ai`]、畫面上一起看與收回）；
    /// AI 那一份是 `None`。
    ai_admin: Option<Arc<AdminClient>>,
    state: Arc<SharedState>,
    dumper: Arc<LocalDumper>,
    /// 套用效率模式前的優先順序。
    original: Arc<Mutex<HashMap<ProcessKey, Priority>>>,
    elevated: bool,
    /// 背景效率模式；清單第一次有東西才開執行緒。
    keeper: Arc<Mutex<Option<EcoKeeper>>>,
}

/// 自己啟動 `tm-dump.exe` 的方式。
enum LocalDumper {
    /// 沒提權：照路徑啟動。
    Plain(PathBuf),
    /// 自己是系統管理員：啟動時記下，之後只執行核對相符的那一個。
    Checked(Option<dump::Dumper>),
}

impl LocalDumper {
    fn new(path: PathBuf, elevated: bool, sha256: Option<[u8; 32]>) -> Self {
        if elevated {
            Self::Checked(dump::Dumper::remember(&path, sha256))
        } else {
            Self::Plain(path)
        }
    }

    fn start(&self, key: ProcessKey, path: &str) -> Result<dump::Running> {
        match self {
            Self::Plain(dumper) => dump::Running::start(dumper, key, path),
            Self::Checked(Some(dumper)) => dumper.start(key, path),
            Self::Checked(None) => Err(ActionError::failed(|| dump::dumper_unopened().to_owned())),
        }
    }
}

/// 可以隨便複製，背後是同一份。
#[derive(Clone)]
pub struct WinActions(Arc<Inner>);

fn own_folder() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default()
}

impl Default for WinActions {
    fn default() -> Self {
        Self::new()
    }
}

impl WinActions {
    pub fn new() -> Self {
        Self::installed(None, None)
    }

    /// 同 [`WinActions::new`]；提權前先核對 `tm-admin.exe` 是這個 SHA-256，自己是系統管理員時
    /// 執行 `tm-dump.exe` 前也核對（`dump_sha256`）。
    pub fn installed(admin_sha256: Option<[u8; 32]>, dump_sha256: Option<[u8; 32]>) -> Self {
        let folder = own_folder();
        Self::build(
            Arc::new(WindowsPlatform::default()),
            AdminClient::elevated(&folder, admin_sha256),
            SharedState::global(),
            folder.join("tm-dump.exe"),
            proc::self_elevated(),
            dump_sha256,
        )
    }

    /// 測試與檢查程式換掉碰電腦的部分。
    pub fn with(
        platform: Arc<dyn Platform>,
        admin: AdminClient,
        state: Arc<SharedState>,
        dumper: PathBuf,
    ) -> Self {
        Self::build(platform, admin, state, dumper, proc::self_elevated(), None)
    }

    fn build(
        platform: Arc<dyn Platform>,
        admin: AdminClient,
        state: Arc<SharedState>,
        dumper: PathBuf,
        elevated: bool,
        dump_sha256: Option<[u8; 32]>,
    ) -> Self {
        Self(Arc::new(Inner {
            platform,
            ai_admin: Some(Arc::new(admin.separate())),
            admin: Arc::new(admin),
            state,
            dumper: Arc::new(LocalDumper::new(dumper, elevated, dump_sha256)),
            original: Arc::default(),
            keeper: Arc::default(),
            elevated,
        }))
    }

    /// 提權小程式的 PID（啟動過才有）。
    pub fn helper_pid(&self) -> Option<u32> {
        self.0.admin.helper_pid()
    }

    /// 在自己的執行緒做，回傳 [`Pending`]。
    fn spawn<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Inner, Instant) -> Result<T> + Send + 'static,
    ) -> Pending<T> {
        let (done, pending) = tm_core::action::pending();
        let inner = self.0.clone();
        let submitted = Instant::now();
        // 叫的人固定了語言（AI 要求）就帶過去。
        let lang = tm_core::i18n::pinned();
        std::thread::spawn(move || {
            let _lang = tm_core::i18n::pin_opt(lang);
            done.complete(work(&inner, submitted))
        });
        pending
    }
}

impl Inner {
    /// 先自己做，要提權才交給小程式。
    fn command(&self, command: Command, submitted: Instant) -> Result<Reply> {
        match execute::command(&self.platform, command.clone()) {
            Err(ActionError::NeedsAdmin) if !self.elevated => self.admin.call(&command, submitted),
            other => other,
        }
    }

    fn done(&self, command: Command, submitted: Instant) -> Result<Done> {
        match self.command(command, submitted)? {
            Reply::Done(done) => Ok(done),
            _ => Err(ActionError::failed(|| {
                tm_core::t!(win::action::bad_reply).to_owned()
            })),
        }
    }

    fn process(&self, key: ProcessKey, op: ProcessOp, submitted: Instant) -> Result<Done> {
        self.done(Command::Process { key, op }, submitted)
    }

    fn end_tree(&self, key: ProcessKey, submitted: Instant) -> Result<Done> {
        let outcome = proc::end_tree(key)?;
        let mut ended = outcome.ended;
        let mut left = Vec::new();
        for (member, error) in outcome.failed {
            let error = if error == ActionError::NeedsAdmin && !self.elevated {
                match self.process(member.key, ProcessOp::End, submitted) {
                    Ok(_) => {
                        ended += 1;
                        continue;
                    }
                    Err(ActionError::Gone) => continue,
                    // 按了「否」：剩下的也不用再問。
                    Err(ActionError::Cancelled) if ended == 0 => {
                        return Err(ActionError::Cancelled);
                    }
                    Err(error) => error,
                }
            } else {
                error
            };
            left.push((member.name, error));
        }
        if left.is_empty() {
            Ok(Done::TreeEnded { count: ended })
        } else {
            Err(ActionError::failed(|| {
                let left: Vec<String> = left
                    .iter()
                    .map(|(name, error): &(_, ActionError)| {
                        tm_core::t!(win::action::member(name, &error.message()))
                    })
                    .collect();
                tm_core::t!(win::action::partly_ended(ended, &left))
            }))
        }
    }

    /// 使用者（或 AI 經使用者的連線）自己改了：背景效率模式不要改回去。
    fn leave_alone(&self, key: ProcessKey) {
        if let Some(keeper) = &*self.keeper.lock().unwrap_or_else(PoisonError::into_inner) {
            keeper.leave(key);
        }
    }

    fn efficiency(&self, key: ProcessKey, on: bool, submitted: Instant) -> Result<Done> {
        let original = || self.original.lock().unwrap_or_else(PoisonError::into_inner);
        let restore = if on {
            // 開著的時候再開一次，不要把「低」當成原本的。
            if proc::efficiency_on(key).unwrap_or(false) {
                return Ok(Done::Ok);
            }
            let before = proc::priority_of(key).unwrap_or(Priority::Normal);
            original().insert(key, before);
            before
        } else {
            original().get(&key).copied().unwrap_or(Priority::Normal)
        };
        let result = self.process(key, ProcessOp::Efficiency { on, restore }, submitted);
        if on == result.is_err() {
            original().remove(&key);
        }
        result
    }

    fn restart(&self, key: ProcessKey, submitted: Instant) -> Result<Done> {
        if self.platform.shell_pid() == Some(key.pid) {
            return system_ops::restart_shell(self.platform.as_ref(), key);
        }
        let (path, command_line) = proc::image_and_command(key)?;
        let elevated = proc::target_elevated(key).unwrap_or(false);
        self.process(key, ProcessOp::End, submitted)?;
        self.platform
            .open(&Open {
                arguments: command_line
                    .map(|c| system_ops::arguments_of(&c, &path))
                    .unwrap_or_default(),
                directory: Path::new(&path)
                    .parent()
                    .map(|p| p.to_string_lossy().into_owned()),
                file: path,
                // 原本是系統管理員的照舊用系統管理員開，其他的用一般權限。
                elevated,
                keep_rights: false,
                hidden: false,
            })
            .map_err(|e| {
                ActionError::failed(|| tm_core::t!(win::action::ended_not_restarted(&e.message())))
            })?;
        Ok(Done::Ok)
    }

    fn path_of(&self, target: Target) -> Result<String> {
        match target {
            Target::Path(path) => Ok(path),
            Target::Process(key) => Ok(proc::image_and_command(key)?.0),
        }
    }

    fn debugger(&self) -> Option<String> {
        let path = r"Software\Microsoft\Windows NT\CurrentVersion\AeDebug";
        crate::sys::Key::open(HKEY_LOCAL_MACHINE, path, KEY_WOW64_64KEY)?.string("Debugger")
    }

    fn run(&self, action: Action, submitted: Instant) -> Result<Done> {
        let platform = self.platform.as_ref();
        match action {
            Action::EndProcess { key } => self.process(key, ProcessOp::End, submitted),
            Action::EndTree { key } => self.end_tree(key, submitted),
            Action::Restart { key } => self.restart(key, submitted),
            Action::Window { key, op } => self.process(key, ProcessOp::Window(op), submitted),
            Action::SetPriority { key, priority } => {
                self.leave_alone(key);
                let done = self.process(key, ProcessOp::Priority(priority), submitted)?;
                // 手動改過優先順序，之後關效率模式不要蓋掉它。
                self.original
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(&key);
                Ok(done)
            }
            Action::SetAffinity { key, affinity } => {
                self.process(key, ProcessOp::Affinity(affinity), submitted)
            }
            Action::SetEfficiency { key, on } => {
                self.leave_alone(key);
                self.efficiency(key, on, submitted)
            }
            Action::SetUacVirtualization { key, on } => {
                self.process(key, ProcessOp::UacVirtualization(on), submitted)
            }
            Action::Debug { key } => {
                let _held = proc::open_checked(key, Default::default())?;
                let (file, arguments) = self
                    .debugger()
                    .and_then(|t| system_ops::debugger_command(&t, key.pid))
                    .ok_or_else(|| {
                        ActionError::failed(|| tm_core::t!(win::action::no_debugger).to_owned())
                    })?;
                // 偵錯工具要跟 TM 同權限，才接得上系統管理員開的程式。
                platform.open(&Open {
                    file,
                    arguments,
                    keep_rights: true,
                    ..Open::default()
                })?;
                Ok(Done::Ok)
            }
            Action::Run { command, elevated } => {
                system_ops::run(platform, &command, elevated, false)
            }
            Action::OpenFileLocation(target) => {
                platform.select_in_folder(&self.path_of(target)?)?;
                Ok(Done::Ok)
            }
            Action::OpenInFileManager { manager, target } => {
                let path = self.path_of(target)?;
                // 找到之後可能被換掉或降版：開之前再核對一次，不合就當沒有。
                if crate::peer::usable_file_manager([PathBuf::from(&manager)]).is_none() {
                    return Err(ActionError::failed(|| {
                        tm_core::t!(app::actions::file_manager_missing).to_owned()
                    }));
                }
                // 系統管理員身分的 TM 不要連 FM 也一起提權：經過檔案總管開。
                if proc::self_elevated() {
                    platform.open(&Open {
                        file: manager,
                        arguments: crate::peer::file_manager_arguments(&path),
                        ..Open::default()
                    })?;
                } else {
                    crate::peer::select_in_file_manager(&manager, &path).map_err(|e| {
                        let why = e.to_string();
                        ActionError::failed(move || why.clone())
                    })?;
                }
                Ok(Done::Ok)
            }
            Action::Properties(target) => {
                platform.properties(&self.path_of(target)?)?;
                Ok(Done::Ok)
            }
            Action::SearchOnline { query } => {
                platform.open(&Open {
                    file: system_ops::search_url(&query),
                    ..Open::default()
                })?;
                Ok(Done::Ok)
            }
            Action::OpenApp { attribution_id } => {
                let file = if attribution_id.starts_with('\\') {
                    crate::query::Devices::load()
                        .to_drive(&attribution_id)
                        .ok_or_else(|| {
                            ActionError::failed(|| {
                                tm_core::t!(win::action::app_not_found).to_owned()
                            })
                        })?
                } else if attribution_id.contains('!') && !attribution_id.contains(['\\', '/']) {
                    format!(r"shell:AppsFolder\{attribution_id}")
                } else {
                    // 只有套件名稱（系列名稱或完整名稱）的：查它可以啟動的應用程式。
                    let aumid = (attribution_id.contains('_')
                        && !attribution_id.contains(['\\', '/']))
                    .then(|| tm_core::elevated::app_key(&attribution_id))
                    .and_then(|family| platform.package_app(&family))
                    .ok_or_else(|| {
                        ActionError::failed(|| tm_core::t!(win::action::nothing_to_open).to_owned())
                    })?;
                    format!(r"shell:AppsFolder\{aumid}")
                };
                platform.open(&Open {
                    file,
                    ..Open::default()
                })?;
                Ok(Done::Ok)
            }
            Action::Open(tool) => system_ops::tool(platform, tool),
            Action::RelaunchElevated => {
                let me = std::env::current_exe().map_err(|e| {
                    ActionError::failed(|| {
                        tm_core::t!(win::action::own_path_missing(&e.to_string()))
                    })
                })?;
                platform.open(&Open {
                    file: me.to_string_lossy().into_owned(),
                    elevated: true,
                    ..Open::default()
                })?;
                Ok(Done::Ok)
            }
            Action::Service { name, op } => {
                let name = match platform.service_state(&name) {
                    Ok(_) => name,
                    Err(_) => platform.service_key_name(&name).unwrap_or(name),
                };
                self.done(Command::Service { name, op }, submitted)
            }
            Action::Startup { source, enable } => {
                self.done(Command::Startup { source, enable }, submitted)
            }
            Action::Session { session, user, op } => {
                self.done(Command::Session { session, user, op }, submitted)
            }
            Action::LoadElevatedData => {
                match self.admin.call(&Command::ElevatedData, submitted)? {
                    Reply::ElevatedData(data) => {
                        self.state.set_data(*data);
                        Ok(Done::ElevatedDataLoaded)
                    }
                    _ => Err(ActionError::failed(|| {
                        tm_core::t!(win::action::bad_reply).to_owned()
                    })),
                }
            }
            Action::DeleteAppHistory => {
                // Windows 沒有公開的刪除方法：記下起點，之後只算這之後的。
                let since = crate::sys::now_filetime();
                self.state.set_history_since(since).map_err(|e| {
                    ActionError::failed(|| {
                        tm_core::t!(win::action::config_unwritable(&e.to_string()))
                    })
                })?;
                Ok(Done::HistoryCleared { since })
            }
            Action::ExportCsv { path, header, rows } => export(path, &header, &rows),
        }
    }

    /// 寫傾印：自己寫得了就自己啟動 `tm-dump`，要提權就讓小程式啟動。
    fn dump(
        &self,
        key: ProcessKey,
        path: &str,
        written: &AtomicU64,
        cancel: &Arc<AtomicBool>,
        submitted: Instant,
    ) -> Result<Done> {
        // 身分與權限先在這裡確認，省一次失敗的啟動。
        let access = windows::Win32::System::Threading::PROCESS_QUERY_INFORMATION
            | windows::Win32::System::Threading::PROCESS_VM_READ;
        let local = match proc::open_checked(key, access) {
            Ok(held) => {
                let result = self
                    .dumper
                    .start(key, path)
                    .and_then(|running| dump::watch(running, written, cancel));
                drop(held);
                result
            }
            Err(error) => Err(error),
        };
        match local {
            Err(ActionError::NeedsAdmin) if !self.elevated => {}
            other => return other,
        }
        let start = Command::DumpStart {
            key,
            path: path.to_owned(),
        };
        let dump = self.admin.start_dump(&start, submitted)?;
        let job = dump.job;
        loop {
            if cancel.load(Ordering::Relaxed) {
                dump.call(&Command::DumpCancel { job })?;
                return Err(ActionError::Cancelled);
            }
            let poll = dump.call(&Command::DumpPoll { job })?;
            let Reply::DumpState {
                written: bytes,
                result,
            } = poll
            else {
                return Err(ActionError::failed(|| {
                    tm_core::t!(win::action::bad_reply).to_owned()
                }));
            };
            written.store(bytes, Ordering::Relaxed);
            if let Some(result) = result {
                return result;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

/// 先寫暫存檔再改名，寫一半失敗不會留下壞檔。
fn export(path: String, header: &[String], rows: &[Vec<String>]) -> Result<Done> {
    let target = Path::new(&path);
    let temp = target.with_extension(format!("tm{}.tmp", std::process::id()));
    std::fs::write(&temp, tm_core::export::csv(header, rows))
        .and_then(|()| std::fs::rename(&temp, target))
        .map_err(|e| {
            let _ = std::fs::remove_file(&temp);
            ActionError::failed(|| tm_core::t!(win::action::export_failed(&e.to_string())))
        })?;
    Ok(Done::Exported {
        path,
        rows: rows.len(),
    })
}

impl Actions for WinActions {
    fn helper_active(&self) -> bool {
        self.0.admin.active() || self.0.ai_admin.as_ref().is_some_and(|a| a.active())
    }

    fn holds_admin(&self) -> bool {
        self.0.elevated || self.helper_active()
    }

    fn for_ai(&self) -> Option<Arc<dyn Actions>> {
        let inner = &self.0;
        Some(Arc::new(Self(Arc::new(Inner {
            platform: inner.platform.clone(),
            admin: inner.ai_admin.clone()?,
            ai_admin: None,
            state: inner.state.clone(),
            dumper: inner.dumper.clone(),
            original: inner.original.clone(),
            keeper: inner.keeper.clone(),
            elevated: inner.elevated,
        }))))
    }

    fn event_log(&self, ai_log: Option<&std::path::Path>, now_ms: u64) -> tm_core::events::Events {
        crate::events::read(ai_log, now_ms)
    }

    fn recent_events(
        &self,
        state: &tm_core::serious::State,
        now_ms: u64,
    ) -> tm_core::serious::Recent {
        crate::events::recent(state, now_ms)
    }

    fn watch_events(&self) -> Option<Box<dyn tm_core::action::EventWatch>> {
        crate::events::watch().map(|watch| Box::new(watch) as _)
    }

    fn release_helper(&self) {
        // 小程式正在做別的事時要等它做完：不在畫面那條執行緒等。兩邊各等各的。
        for admin in [Some(&self.0.admin), self.0.ai_admin.as_ref()]
            .into_iter()
            .flatten()
        {
            let admin = admin.clone();
            std::thread::spawn(move || admin.release());
        }
    }

    fn revoke_ai_helper(&self) {
        if let Some(admin) = &self.0.ai_admin {
            // 先記下收回的時刻（不用等鎖），關管道另外做。
            admin.revoke();
            let admin = admin.clone();
            std::thread::spawn(move || admin.release());
        }
    }

    fn perform(&self, action: Action) -> Pending<Done> {
        self.spawn(move |inner, submitted| inner.run(action, submitted))
    }

    fn dump(&self, key: ProcessKey, path: String) -> DumpJob {
        let written = Arc::new(AtomicU64::new(0));
        let estimate = Arc::new(AtomicU64::new(1));
        let cancel = Arc::new(AtomicBool::new(false));
        let (w, e, c) = (written.clone(), estimate.clone(), cancel.clone());
        let result = self.spawn(move |inner, submitted| {
            e.store(proc::dump_estimate(key), Ordering::Relaxed);
            inner.dump(key, &path, &w, &c, submitted)
        });
        DumpJob {
            result,
            written,
            estimate,
            cancel,
        }
    }

    fn tree(&self, key: ProcessKey) -> Pending<Vec<TreeMember>> {
        self.spawn(move |_, _| proc::tree(key))
    }

    fn affinity(&self, key: ProcessKey) -> Pending<AffinityInfo> {
        self.spawn(move |inner, submitted| {
            match inner.command(Command::Affinity { key }, submitted)? {
                Reply::Affinity(info) => Ok(info),
                _ => Err(ActionError::failed(|| {
                    tm_core::t!(win::action::bad_reply).to_owned()
                })),
            }
        })
    }

    fn power_requests(&self) -> Pending<String> {
        self.spawn(
            |inner, submitted| match inner.command(Command::PowerRequests, submitted)? {
                Reply::PowerRequests(text) => Ok(text),
                _ => Err(ActionError::failed(|| {
                    tm_core::t!(win::action::bad_reply).to_owned()
                })),
            },
        )
    }

    fn wait_chain(&self, key: ProcessKey) -> Pending<Vec<WaitThread>> {
        self.spawn(move |inner, submitted| {
            match inner.command(Command::WaitChain { key }, submitted)? {
                Reply::WaitChain(mut threads) => {
                    for node in threads.iter_mut().flat_map(|thread| &mut thread.nodes) {
                        node.kind = tm_core::i18n::relabel_wait(&node.kind).into_owned();
                        node.status = tm_core::i18n::relabel_wait(&node.status).into_owned();
                    }
                    Ok(threads)
                }
                _ => Err(ActionError::failed(|| {
                    tm_core::t!(win::action::bad_reply).to_owned()
                })),
            }
        })
    }

    fn origin(&self, query: OriginQuery) -> Pending<OriginFacts> {
        self.spawn(move |_, _| Ok(crate::origin::facts(&query)))
    }

    fn service_events(&self, name: &str, display: &str) -> Pending<Option<Vec<ServiceEvent>>> {
        let (name, display) = (name.to_owned(), display.to_owned());
        self.spawn(move |_, _| Ok(crate::origin::service_events(&name, &display)))
    }

    fn keep_efficient(&self, programs: &[String], battery_only: bool) {
        let mut keeper = self.0.keeper.lock().unwrap_or_else(PoisonError::into_inner);
        if keeper.is_none() && programs.is_empty() {
            return;
        }
        keeper
            .get_or_insert_with(EcoKeeper::start)
            .set(programs, battery_only);
    }

    fn release_efficient(&self) {
        // 拿出來再停：停的時候要等執行緒。
        let keeper = self
            .0
            .keeper
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        drop(keeper);
    }

    fn elevated_status(&self) -> ElevatedStatus {
        self.0.state.status()
    }

    fn debugger_available(&self) -> bool {
        self.0
            .debugger()
            .and_then(|t| system_ops::debugger_command(&t, 4))
            .is_some()
    }

    fn suggest_dump_path(&self, image: &str) -> String {
        dump_path(&std::env::temp_dir(), image)
    }
}

/// 跟內建一樣：`名稱.DMP`，有了就加 `(2)`。
pub fn dump_path(folder: &Path, image: &str) -> String {
    let name: String = image
        .chars()
        .filter(|c| !r#"\/:*?"<>|"#.contains(*c))
        .collect();
    let stem = name.strip_suffix(".exe").unwrap_or(&name);
    let stem = if stem.is_empty() { "dump" } else { stem };
    (1..)
        .map(|n| match n {
            1 => folder.join(format!("{stem}.DMP")),
            n => folder.join(format!("{stem} ({n}).DMP")),
        })
        .find(|p| !p.exists())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::os::windows::io::AsRawHandle;

    use windows::Win32::Foundation::HANDLE;

    use super::*;

    /// 自己是系統管理員時，啟動後被換掉的 `tm-dump.exe` 不執行；沒提權照舊啟動那個路徑。
    /// 平常不開著它。
    #[test]
    fn an_elevated_tm_refuses_a_replaced_dumper() {
        let folder = std::env::temp_dir().join(format!("tm-elevated-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let dumper = folder.join("tm-dump.exe");
        std::fs::write(&dumper, b"old").unwrap();
        let actions = |elevated| {
            WinActions::build(
                Arc::new(WindowsPlatform::default()),
                AdminClient::elevated(&folder, None),
                SharedState::global(),
                dumper.clone(),
                elevated,
                None,
            )
        };
        let (elevated, normal) = (actions(true), actions(false));
        // 啟動之後換掉（改得了名＝沒有被占用）。
        std::fs::rename(&dumper, folder.join("old.exe")).unwrap();
        std::fs::write(&dumper, b"new").unwrap();

        let mut child = std::process::Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let key = ProcessKey {
            pid: child.id(),
            created: crate::query::creation_time(HANDLE(child.as_raw_handle())).unwrap(),
        };
        let output = folder.join("out.dmp");
        let dump = |actions: &WinActions| {
            actions.0.dump(
                key,
                &output.to_string_lossy(),
                &AtomicU64::new(0),
                &Arc::default(),
                Instant::now(),
            )
        };
        let (refused, launched) = (dump(&elevated), dump(&normal));
        child.kill().unwrap();
        child.wait().unwrap();

        assert!(
            matches!(&refused, Err(ActionError::Failed(m)) if &**m == dump::dumper_replaced()),
            "{refused:?}"
        );
        assert!(
            matches!(&launched, Err(ActionError::Failed(m)) if m.starts_with("無法啟動 tm-dump.exe")),
            "{launched:?}"
        );
        assert!(!output.exists());

        // 啟動前就被換掉：跟出版時的雜湊不符，系統管理員身分的不執行；相符的照常啟動。
        let built = |expected: &[u8]| {
            let actions = WinActions::build(
                Arc::new(WindowsPlatform::default()),
                AdminClient::elevated(&folder, None),
                SharedState::global(),
                dumper.clone(),
                true,
                crate::admin::sha256(expected),
            );
            let mut child = std::process::Command::new("ping")
                .args(["-n", "30", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let key = ProcessKey {
                pid: child.id(),
                created: crate::query::creation_time(HANDLE(child.as_raw_handle())).unwrap(),
            };
            let result = actions.0.dump(
                key,
                &output.to_string_lossy(),
                &AtomicU64::new(0),
                &Arc::default(),
                Instant::now(),
            );
            child.kill().unwrap();
            child.wait().unwrap();
            result
        };
        let (refused, launched) = (built(b"old"), built(b"new"));
        assert!(
            matches!(&refused, Err(ActionError::Failed(m)) if &**m == dump::dumper_mismatch()),
            "{refused:?}"
        );
        assert!(
            matches!(&launched, Err(ActionError::Failed(m)) if m.starts_with("無法啟動 tm-dump.exe")),
            "{launched:?}"
        );
        assert!(!output.exists());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
