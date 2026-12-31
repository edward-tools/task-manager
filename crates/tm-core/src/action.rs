//! 動作的接口。全部非同步：呼叫立刻回 [`Pending`]，結果之後再拿。
//!
//! - 畫面執行緒：`pending.try_take()` 輪詢，或在背景工作裡 `.await`／`wait()`。
//! - `Err(ActionError::Cancelled)`＝使用者在 Windows 的確認視窗按了「否」，當沒按過，不要顯示錯誤。
//! - 每個程序動作帶 [`ProcessKey`]（PID＋建立時間），實作一定核對。

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::i18n::Localized;
use crate::model::{Priority, ProcessInfo, ProcessKey, StartupSource};
use crate::origin::{OriginFacts, OriginQuery, ServiceEvent};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActionError {
    /// 程式已經結束。
    Gone,
    /// 同一個 PID 現在是別的程式，沒有動它。
    Replaced,
    /// 要系統管理員權限（而且這次沒有提權可用）。
    NeedsAdmin,
    /// 使用者在確認視窗按了「否」。
    Cancelled,
    /// 提了權也不行：受保護的程式、系統自己擋的。
    Denied,
    Unsupported,
    /// 兩種語言都帶著：AI 的回覆要中文、畫面照使用者的語言。
    Failed(Localized),
}

impl ActionError {
    /// 兩種語言各組一次（`text` 裡用 `t!`）。
    pub fn failed(text: impl Fn() -> String) -> Self {
        Self::Failed(Localized::new(text))
    }

    /// 照目前語言。
    pub fn message(&self) -> String {
        match self {
            Self::Gone => crate::t!(core::action::gone).to_owned(),
            Self::Replaced => crate::t!(core::action::replaced).to_owned(),
            Self::NeedsAdmin => crate::t!(core::action::needs_admin).to_owned(),
            Self::Cancelled => crate::t!(core::action::cancelled).to_owned(),
            Self::Denied => crate::t!(core::action::denied).to_owned(),
            Self::Unsupported => crate::t!(core::action::unsupported).to_owned(),
            Self::Failed(why) => why.to_string(),
        }
    }
}

/// 成功時做了什麼。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Done {
    Ok,
    /// 實際結束了幾個程序。
    TreeEnded {
        count: u32,
    },
    /// 核心實際採用的優先順序。
    Priority(Priority),
    /// 傾印檔寫好了。
    Dumped {
        path: String,
        bytes: u64,
    },
    /// 改不了，改成打開 Windows 的設定頁給使用者改。
    OpenedSettings,
    /// 從這一刻（FILETIME）起算歷程。
    HistoryCleared {
        since: u64,
    },
    Exported {
        path: String,
        rows: usize,
    },
    /// 提權資料讀到了（下一次讀啟動、歷程就帶上）。
    ElevatedDataLoaded,
}

struct Slot<T> {
    value: Option<Result<T, ActionError>>,
    waker: Option<Waker>,
    taken: bool,
}

struct Shared<T> {
    slot: Mutex<Slot<T>>,
    ready: Condvar,
}

/// 還沒完成的結果。
pub struct Pending<T>(Arc<Shared<T>>);

/// 完成 [`Pending`] 的那一端。沒完成就丟掉時，對方拿到錯誤而不是永遠等。
pub struct Completer<T>(Option<Arc<Shared<T>>>);

pub fn pending<T>() -> (Completer<T>, Pending<T>) {
    let shared = Arc::new(Shared {
        slot: Mutex::new(Slot {
            value: None,
            waker: None,
            taken: false,
        }),
        ready: Condvar::new(),
    });
    (Completer(Some(shared.clone())), Pending(shared))
}

fn finish<T>(shared: &Shared<T>, value: Result<T, ActionError>) {
    let waker = {
        let mut slot = shared.slot.lock().unwrap_or_else(PoisonError::into_inner);
        slot.value = Some(value);
        slot.waker.take()
    };
    shared.ready.notify_all();
    if let Some(waker) = waker {
        waker.wake();
    }
}

fn interrupted() -> ActionError {
    ActionError::failed(|| crate::t!(core::action::interrupted).to_owned())
}

impl<T> Completer<T> {
    pub fn complete(mut self, value: Result<T, ActionError>) {
        if let Some(shared) = self.0.take() {
            finish(&shared, value);
        }
    }
}

impl<T> Drop for Completer<T> {
    fn drop(&mut self) {
        if let Some(shared) = self.0.take() {
            finish(&shared, Err(interrupted()));
        }
    }
}

impl<T> Pending<T> {
    pub fn ready(value: Result<T, ActionError>) -> Self {
        let (done, pending) = pending();
        done.complete(value);
        pending
    }

    /// 好了就拿走；還沒好（或已經拿過）是 `None`。
    pub fn try_take(&mut self) -> Option<Result<T, ActionError>> {
        let mut slot = self.0.slot.lock().unwrap_or_else(PoisonError::into_inner);
        let value = slot.value.take();
        slot.taken |= value.is_some();
        value
    }

    /// 最多等這麼久。
    pub fn wait_timeout(&mut self, limit: Duration) -> Option<Result<T, ActionError>> {
        let slot = self.0.slot.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut slot, _) = self
            .0
            .ready
            .wait_timeout_while(slot, limit, |s| s.value.is_none() && !s.taken)
            .unwrap_or_else(PoisonError::into_inner);
        let value = slot.value.take();
        slot.taken |= value.is_some();
        value
    }

    /// 擋住目前的執行緒直到完成（不要在畫面執行緒叫）。
    pub fn wait(self) -> Result<T, ActionError> {
        let slot = self.0.slot.lock().unwrap_or_else(PoisonError::into_inner);
        let mut slot = self
            .0
            .ready
            .wait_while(slot, |s| s.value.is_none() && !s.taken)
            .unwrap_or_else(PoisonError::into_inner);
        slot.value.take().unwrap_or_else(|| Err(interrupted()))
    }
}

impl<T> Future for Pending<T> {
    type Output = Result<T, ActionError>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let mut slot = self.0.slot.lock().unwrap_or_else(PoisonError::into_inner);
        match slot.value.take() {
            Some(value) => {
                slot.taken = true;
                Poll::Ready(value)
            }
            None => {
                slot.waker = Some(context.waker().clone());
                Poll::Pending
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowOp {
    /// 切換到：最小化的先還原，再帶到前面。
    SwitchTo,
    BringToFront,
    Minimize,
    Maximize,
}

/// 親和性：一個處理器群組和裡面的遮罩。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Affinity {
    pub group: u16,
    pub mask: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cpu {
    /// 群組內的編號（遮罩的第幾個位元）。
    pub number: u8,
    pub node: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessorGroup {
    pub group: u16,
    pub cpus: Vec<Cpu>,
}

/// 親和性對話框要的東西。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AffinityInfo {
    pub groups: Vec<ProcessorGroup>,
    /// 目前設定；程序的執行緒分在多個群組時 `mask` 是 0（對話框預設勾第一個群組全部）。
    pub current: Affinity,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeMember {
    pub key: ProcessKey,
    pub name: String,
    /// 根是 0。
    pub depth: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitNode {
    /// 「執行緒」「Mutex」「重要區段」…
    pub kind: String,
    /// 「正常執行中」「已封鎖」「鎖死」…
    pub status: String,
    /// 只有執行緒節點有。
    pub pid: Option<u32>,
    /// 那個程序本身（帶建立時間）；查不到建立時間時是 `None`，不能拿來操作。
    pub process: Option<ProcessKey>,
    pub tid: Option<u32>,
    pub name: Option<String>,
    pub wait_ms: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitThread {
    pub tid: u32,
    /// 第一個是這個執行緒本身，之後是它在等的東西、持有那東西的執行緒…
    pub nodes: Vec<WaitNode>,
    pub deadlock: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServiceOp {
    Start,
    Stop,
    Restart,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionOp {
    Disconnect,
    Logoff,
    Message {
        title: String,
        body: String,
    },
    /// 「連線」：要那個使用者的密碼。密碼不寫檔、不記錄。
    Connect {
        password: String,
    },
}

impl std::fmt::Debug for SessionOp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Disconnect => f.write_str("Disconnect"),
            Self::Logoff => f.write_str("Logoff"),
            Self::Message { title, body } => f
                .debug_struct("Message")
                .field("title", title)
                .field("body", body)
                .finish(),
            Self::Connect { .. } => f.write_str("Connect"),
        }
    }
}

/// 打開 Windows 內建的工具。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    ResourceMonitor,
    ServicesConsole,
    UserAccounts,
    StartupSettings,
    FeedbackHub,
    /// 即時核心傾印：Windows 沒有公開做法，開內建的工作管理員做。
    BuiltInTaskManager,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Process(ProcessKey),
    Path(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    EndProcess {
        key: ProcessKey,
    },
    /// 結束 `key` 與它的子孫（執行當下重新列一次）。
    EndTree {
        key: ProcessKey,
    },
    /// 「重新啟動」：結束後用原來的命令列開回來；檔案總管走專用流程。
    Restart {
        key: ProcessKey,
    },
    Window {
        key: ProcessKey,
        op: WindowOp,
    },
    SetPriority {
        key: ProcessKey,
        priority: Priority,
    },
    SetAffinity {
        key: ProcessKey,
        affinity: Affinity,
    },
    SetEfficiency {
        key: ProcessKey,
        on: bool,
    },
    SetUacVirtualization {
        key: ProcessKey,
        on: bool,
    },
    Debug {
        key: ProcessKey,
    },
    /// 執行新工作。
    Run {
        command: String,
        elevated: bool,
    },
    OpenFileLocation(Target),
    /// 用檔案總管 FM 開所在資料夾並選好（`manager` 是找到的 `fm.exe`）。
    OpenInFileManager {
        manager: String,
        target: Target,
    },
    Properties(Target),
    SearchOnline {
        query: String,
    },
    /// 歷程頁的「開啟應用程式」。
    OpenApp {
        attribution_id: String,
    },
    Open(Tool),
    /// 以系統管理員身分重新開啟自己；成功後畫面要自己關掉。
    RelaunchElevated,
    Service {
        name: String,
        op: ServiceOp,
    },
    Startup {
        source: StartupSource,
        enable: bool,
    },
    Session {
        session: u32,
        user: String,
        op: SessionOp,
    },
    /// 按了才提權：讀啟動影響與歷程的 CPU 時間。
    LoadElevatedData,
    DeleteAppHistory,
    ExportCsv {
        path: String,
        header: Vec<String>,
        rows: Vec<Vec<String>>,
    },
}

impl Action {
    /// 回報失敗也可能做了一半（重新啟動服務只停成功之類），手上的服務與啟動清單要丟掉重查。
    pub fn may_be_half_done(&self, error: &ActionError) -> bool {
        matches!(self, Self::Service { .. } | Self::Startup { .. })
            && !matches!(error, ActionError::Cancelled)
    }
}

/// 正在寫的傾印檔。
pub struct DumpJob {
    pub result: Pending<Done>,
    /// 已寫入的位元組。
    pub written: Arc<AtomicU64>,
    /// 估計大小（畫進度條用，實際可能超過）。
    pub estimate: Arc<AtomicU64>,
    pub cancel: Arc<AtomicBool>,
}

impl DumpJob {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// 0～0.99；完成看 `result`。
    pub fn progress(&self) -> f32 {
        let estimate = self.estimate.load(Ordering::Relaxed).max(1);
        (self.written.load(Ordering::Relaxed) as f32 / estimate as f32).min(0.99)
    }
}

/// 提權資料的狀態。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ElevatedStatus {
    /// 讀過了。
    pub loaded: bool,
    /// 啟動影響的量測日期（本地時間文字）。
    pub startup_date: Option<String>,
    pub startup_error: Option<String>,
}

/// 「有新事件」的通知。
pub trait EventWatch: Send {
    /// 上次問過之後有沒有新的。
    fn take(&self) -> bool;
}

/// 動作的實作：Windows 的（`tm_win::WinActions`）與假的（[`crate::fake::FakeActions`]）。
pub trait Actions: Send + Sync {
    fn perform(&self, action: Action) -> Pending<Done>;
    fn dump(&self, key: ProcessKey, path: String) -> DumpJob;
    /// 按下「結束處理程序樹狀目錄」前先列出會結束哪些。
    fn tree(&self, key: ProcessKey) -> Pending<Vec<TreeMember>>;
    fn affinity(&self, key: ProcessKey) -> Pending<AffinityInfo>;
    fn wait_chain(&self, key: ProcessKey) -> Pending<Vec<WaitThread>>;
    /// 「這是怎麼啟動的」要系統查的部分（只讀）。
    fn origin(&self, _: OriginQuery) -> Pending<OriginFacts> {
        Pending::ready(Err(ActionError::failed(|| {
            crate::t!(core::action::not_supported).to_owned()
        })))
    }
    /// 這個服務最近的停止與當掉；`None`＝事件記錄讀不到。
    fn service_events(&self, _name: &str, _display: &str) -> Pending<Option<Vec<ServiceEvent>>> {
        Pending::ready(Err(ActionError::failed(|| {
            crate::t!(core::action::not_supported).to_owned()
        })))
    }
    /// 誰讓電腦不能睡眠：`powercfg /requests` 的輸出（需要系統管理員）。
    fn power_requests(&self) -> Pending<String>;
    /// 「在背景時一律使用效率模式」的清單（執行檔完整路徑）。開著 TM 才有效。
    fn keep_efficient(&self, _programs: &[String], _battery_only: bool) {}
    /// TM 要結束了：背景效率模式自己開過的全部還原。
    fn release_efficient(&self) {}
    fn elevated_status(&self) -> ElevatedStatus;
    /// 事件時間軸要的資料（`now_ms` 往前 30 天）。會讀檔與事件記錄，要在背景叫。
    fn event_log(&self, _ai_log: Option<&std::path::Path>, _now_ms: u64) -> crate::events::Events {
        crate::events::Events::default()
    }
    /// 嚴重事件與程式當掉：`state` 讀到的位置之後的，和數當掉次數要的前幾分鐘。
    /// 要在背景叫。
    fn recent_events(&self, state: &crate::serious::State, _now_ms: u64) -> crate::serious::Recent {
        crate::serious::Recent {
            cursors: state.cursors,
            ..Default::default()
        }
    }
    /// 有新的嚴重事件或程式當掉時通知；做不到是 `None`。
    fn watch_events(&self) -> Option<Box<dyn EventWatch>> {
        None
    }
    /// 提權小程式還在：需要系統管理員權限的事不會再跳 Windows 的確認視窗。
    fn helper_active(&self) -> bool {
        false
    }
    /// 現在做事有沒有系統管理員權限（自己提權，或小程式還在）。
    fn holds_admin(&self) -> bool {
        self.helper_active()
    }
    /// 使用者收回：小程式結束（正在寫傾印的讓它寫完）。
    fn release_helper(&self) {}
    /// 只收回給 AI 用的那一份（[`Actions::for_ai`]），已經送出、還在排的也不做了。
    fn revoke_ai_helper(&self) {}
    /// 給 AI 用的那一份：需要系統管理員權限時自己啟動提權小程式、由 Windows 另外問，
    /// 不借用畫面上按過的那一次。`None`＝沒有分兩份（假的實作），就用這一份。
    fn for_ai(&self) -> Option<std::sync::Arc<dyn Actions>> {
        None
    }
    /// 有沒有登記偵錯工具（沒有就停用「偵錯」）。
    fn debugger_available(&self) -> bool;
    /// 傾印檔的預設位置（不覆蓋既有檔案）。
    fn suggest_dump_path(&self, image: &str) -> String;
}

/// 要不要先問。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    pub title: String,
    pub body: String,
    pub confirm: &'static str,
    /// 預設按鈕是「取消」。
    pub default_cancel: bool,
}

const CRITICAL: [&str; 12] = [
    "system",
    "registry",
    "secure system",
    "memory compression",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "services.exe",
    "lsass.exe",
    "svchost.exe",
    "dwm.exe",
];

/// 系統關鍵程式（結束它可能讓系統不穩或關機）。
pub fn is_system_critical(info: &ProcessInfo) -> bool {
    is_critical_image(&info.image)
}

pub fn is_critical_image(image: &str) -> bool {
    let image = image.to_ascii_lowercase();
    CRITICAL.contains(&image.as_str())
}

fn warn(title: String, body: &str, confirm: &'static str, default_cancel: bool) -> Option<Warning> {
    Some(Warning {
        title,
        body: body.to_owned(),
        confirm,
        default_cancel,
    })
}

/// 這個動作要不要先跳確認框。`target` 是被操作的程式（有的話）。
/// 「套用效率模式前先詢問我」關掉時，畫面自己略過效率模式那一個。
pub fn warning(action: &Action, target: Option<&ProcessInfo>) -> Option<Warning> {
    let name = target.map_or_else(
        || crate::t!(core::action::this_program).to_owned(),
        |i| crate::i18n::relabel_program(&i.display_name()).into_owned(),
    );
    let critical = target.is_some_and(is_system_critical);
    match action {
        Action::EndProcess { .. } | Action::Restart { .. } if critical => warn(
            crate::t!(core::action::end_critical_title(&name)),
            crate::t!(core::action::end_critical_body),
            crate::t!(core::action::end),
            true,
        ),
        Action::EndTree { .. } => warn(
            crate::t!(core::action::end_tree_title(&name)),
            crate::t!(core::action::end_tree_body),
            crate::t!(core::action::end_tree),
            true,
        ),
        Action::SetPriority {
            priority: Priority::Realtime,
            ..
        } => warn(
            crate::t!(core::action::realtime_title(&name)),
            crate::t!(core::action::realtime_body),
            crate::t!(core::action::change_priority),
            true,
        ),
        Action::SetPriority { .. } => warn(
            crate::t!(core::action::priority_title(&name)),
            crate::t!(core::action::priority_body),
            crate::t!(core::action::change_priority),
            critical,
        ),
        Action::SetEfficiency { on: true, .. } => warn(
            crate::t!(core::action::efficiency_title(&name)),
            crate::t!(core::action::efficiency_body),
            crate::t!(core::action::turn_on_efficiency),
            critical,
        ),
        Action::SetUacVirtualization { .. } => warn(
            crate::t!(core::action::uac_title(&name)),
            crate::t!(core::action::uac_body),
            crate::t!(core::action::change),
            true,
        ),
        Action::Session {
            user,
            op: SessionOp::Logoff,
            ..
        } => warn(
            crate::t!(core::action::sign_off_title(user)),
            crate::t!(core::action::sign_off_body),
            crate::t!(core::action::sign_off_user),
            true,
        ),
        Action::Session {
            user,
            op: SessionOp::Disconnect,
            ..
        } => warn(
            crate::t!(core::action::disconnect_title(user)),
            crate::t!(core::action::disconnect_body),
            crate::t!(core::action::disconnect_user),
            false,
        ),
        _ => None,
    }
}

/// 一次對好幾個對象動作時顯示哪一個警告：系統關鍵程式的優先，其次是預設取消的。
/// 所有會先問的動作都用這一個挑。`skip_efficiency`＝「套用效率模式前先詢問我」關掉了
/// （系統關鍵程式還是問）。
pub fn pick_warning<'a>(
    targets: impl IntoIterator<Item = (&'a Action, Option<&'a ProcessInfo>)>,
    skip_efficiency: bool,
) -> Option<Warning> {
    let mut best: Option<((bool, bool), Warning)> = None;
    for (action, info) in targets {
        let critical = info.is_some_and(is_system_critical);
        if skip_efficiency && !critical && matches!(action, Action::SetEfficiency { .. }) {
            continue;
        }
        let Some(found) = warning(action, info) else {
            continue;
        };
        let rank = (critical, found.default_cancel);
        if best.as_ref().is_none_or(|(kept, _)| rank > *kept) {
            best = Some((rank, found));
        }
    }
    best.map(|(_, warning)| warning)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::Reading;

    fn info(image: &str) -> ProcessInfo {
        ProcessInfo {
            kind: Default::default(),
            name: image.into(),
            image: image.into(),
            category: crate::Category::Background,
            parent_pid: None,
            publisher: Reading::Unsupported,
            signature: Reading::Unsupported,
            description: Reading::Unsupported,
            path: Reading::Unsupported,
            command_line: Reading::Unsupported,
            user: Reading::Unsupported,
            architecture: Reading::Unsupported,
            role: None,
            traits: Default::default(),
            icon: Reading::Unsupported,
        }
    }

    #[test]
    fn pending_delivers_once_and_never_hangs() {
        let (done, mut value) = pending::<u8>();
        assert!(value.try_take().is_none());
        std::thread::spawn(move || done.complete(Ok(3)));
        assert_eq!(value.wait_timeout(Duration::from_secs(5)), Some(Ok(3)));
        assert_eq!(value.try_take(), None);

        let (done, dropped) = pending::<u8>();
        drop(done);
        assert!(matches!(dropped.wait(), Err(ActionError::Failed(_))));
    }

    #[test]
    fn pending_is_a_future() {
        let (done, mut value) = pending::<u8>();
        let mut context = Context::from_waker(Waker::noop());
        assert!(Pin::new(&mut value).poll(&mut context).is_pending());
        done.complete(Err(ActionError::Cancelled));
        assert_eq!(
            Pin::new(&mut value).poll(&mut context),
            Poll::Ready(Err(ActionError::Cancelled))
        );
    }

    #[test]
    fn warnings_default_to_cancel_where_dangerous() {
        let key = ProcessKey { pid: 1, created: 1 };
        let system = info("csrss.exe");
        let user = info("notepad.exe");
        let end = Action::EndProcess { key };
        assert!(warning(&end, Some(&system)).unwrap().default_cancel);
        assert_eq!(warning(&end, Some(&user)), None);
        let realtime = Action::SetPriority {
            key,
            priority: Priority::Realtime,
        };
        assert!(warning(&realtime, Some(&user)).unwrap().default_cancel);
        let high = Action::SetPriority {
            key,
            priority: Priority::High,
        };
        assert!(!warning(&high, Some(&user)).unwrap().default_cancel);
    }

    #[test]
    fn password_is_not_printed() {
        let op = SessionOp::Connect {
            password: "secret".to_owned(),
        };
        assert_eq!(format!("{op:?}"), "Connect");
    }
}
