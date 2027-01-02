//! 主程式端處理 AI 的要求。資料來源與動作由外面給（測試用假的）。
//!
//! - 資料從 [`Feed`] 來：主程式裡就是畫面那套取樣結果，有要求才拿。
//! - 動作先用剛取的清單核對對象，再交給 `tm_core::Actions`（它會在同一個控制代碼上再核對一次）。
//! - 危險判斷沿用 `tm_core::action::warning`：預設按鈕是「取消」的那幾種，要使用者在畫面上確認。

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tm_core::action::{Action, ActionError, Actions, Done, Pending, ServiceOp, warning};
use tm_core::curves::{Curves, Who};
use tm_core::daylog::{self, Minute, Program};
use tm_core::events::{Category as EventKind, Happened};
use tm_core::history::History;
use tm_core::i18n::{self, Lang, Localized};
use tm_core::rate::MAX_GAP_MS;
use tm_core::redact::redact;
use tm_core::search::Query;
use tm_core::security::Book;
use tm_core::settings::AiAllow;
use tm_core::source::Readings;
use tm_core::t;
use tm_core::timeline::live_record;
use tm_core::*;

use crate::feed::{Feed, Shot, now_ms};
use crate::tools::{self, Code};

mod recent;

/// 一個要求。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ask {
    pub tool: String,
    #[serde(default)]
    pub args: Map<String, Value>,
}

/// 回覆：`{"data":…}` 或 `{"error":{"code","message"}}`。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Data(Value),
    Error { code: Code, message: String },
}

impl Answer {
    pub fn error(code: Code, message: impl Into<String>) -> Self {
        Self::Error {
            code,
            message: message.into(),
        }
    }
}

type Reply = Result<Value, Answer>;

thread_local! {
    /// 這個要求最近一次失敗的兩種語言版本：AI 拿它那一邊的語言，畫面照使用者的語言。
    static SHOWN: RefCell<Option<Localized>> = const { RefCell::new(None) };
    /// 這個要求帶的共用編號（`task`）。
    static TASK: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn current_task() -> Option<String> {
    TASK.with_borrow(Clone::clone)
}

/// 畫面也會看到的失敗（改東西的要求沒做成）。
fn refuse(code: Code, message: impl Fn() -> String) -> Answer {
    let message = Localized::new(message);
    let said = message.to_string();
    SHOWN.set(Some(message));
    fail(code, said)
}

/// 接下來組的字是給畫面看的。
fn on_screen() -> i18n::Pin {
    i18n::pin(i18n::screen())
}

fn fail(code: Code, message: impl Into<String>) -> Answer {
    Answer::error(code, message)
}

/// 主程式要知道的事。畫面照這些標「AI 要求」、跳確認框。
#[derive(Clone, Debug)]
pub enum Event {
    /// AI 要求了什麼；`refused` 是沒做的原因。
    Log {
        what: String,
        refused: Option<String>,
    },
    /// 要使用者在畫面上確認；按完呼叫 [`Service::answer`]。
    Confirm {
        job: u64,
        what: String,
        title: String,
        body: String,
        confirm: &'static str,
        /// `title` 就是「AI 要求…，要允許嗎」那一句，內文不用再放一次。
        asks: bool,
    },
    /// 一個動作做完而且成功（畫面可以馬上重讀）。
    Done(Action),
    /// AI 要求的動作現在怎麼樣了（畫面標「AI 要求」）。`job` 沒有值：根本沒開始做。
    Action {
        job: Option<u64>,
        /// `job` 沒有值時，認得「同一個要求」用的固定字串（工具與參數，不隨語言變）。
        request: String,
        what: String,
        state: ActionState,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ActionState {
    /// 還沒做完（通常在等使用者按 Windows 的確認視窗）。
    Waiting,
    Done,
    /// 沒有做，附原因。
    Failed(String),
}

pub type Factory = Box<dyn FnOnce() -> Box<dyn Source> + Send>;
pub type Events = Box<dyn Fn(Event) + Send + Sync>;

pub struct Config {
    pub source: Arc<dyn Feed>,
    pub actions: Arc<dyn Actions>,
    /// 跨日歷史的資料夾（`daylog::folder_in`）。
    pub history_dir: Option<PathBuf>,
    pub events: Events,
}

/// 兩次取樣至少隔這麼久，CPU 等用量才有意義。
const SAMPLE_MS: u64 = 1000;
/// 手上的資料在這之內就直接用（畫面「標準」速度每秒一份，不另外取）。
const REUSE_MS: u64 = 1500;
/// 資料來源最多等這麼久。
const FEED_WAIT: Duration = Duration::from_secs(10);
/// 第一次最多為了顯示卡多取幾次。
const COLD_SAMPLES: u32 = 5;
/// 動作最多等這麼久；還沒完就回工作編號。
const ACTION_WAIT: Duration = Duration::from_secs(8);
/// 背景才查得到的清單最多等這麼久。
const LIST_WAIT: Duration = Duration::from_secs(8);
const FILE_WAIT: Duration = Duration::from_secs(10);
/// 畫面上的確認框最多等這麼久。
const CONFIRM_WAIT: Duration = Duration::from_secs(300);
/// 記住幾個工作。
const JOBS: usize = 50;
/// 歷史回覆裡最多附幾則提醒。
const MAX_ALERTS: usize = 50;
/// 單一程式曲線最多給幾點。
const CURVE_POINTS: usize = 60;

struct Backend {
    /// 暖機過了（之後重新起算不用再為顯示卡多等）。
    warmed: bool,
}

fn not_ready() -> Answer {
    refuse(Code::Busy, || t!(win::ai::not_ready).to_owned())
}

/// 等待時多久看一次「AI 連線」是不是關了。
const CHECK: Duration = Duration::from_millis(20);

/// 可以被「關掉」打斷的睡眠。
fn nap(stopped: &AtomicBool, time: Duration) -> Result<(), Answer> {
    let started = Instant::now();
    loop {
        if stopped.load(Ordering::SeqCst) {
            return Err(not_ready());
        }
        let left = time.saturating_sub(started.elapsed());
        if left.is_zero() {
            return Ok(());
        }
        thread::sleep(left.min(CHECK));
    }
}

/// 可以被「關掉」打斷的等回覆；`None`：超過時間、對方不回或已經關掉。
fn receive<T>(stopped: &AtomicBool, from: &Receiver<T>, time: Duration) -> Option<T> {
    let started = Instant::now();
    while !stopped.load(Ordering::SeqCst) {
        let left = time.saturating_sub(started.elapsed());
        match from.recv_timeout(left.min(CHECK)) {
            Ok(value) => return Some(value),
            Err(RecvTimeoutError::Timeout) if !left.is_zero() => {}
            Err(_) => break,
        }
    }
    None
}

impl Backend {
    /// 夠新、而且不早於 `after`（上一個動作做完）的清單；用量要兩次取樣才算得出來。
    /// 兩次取樣要隔多久由資料來源管。
    fn snapshot(
        &mut self,
        feed: &dyn Feed,
        stopped: &AtomicBool,
        after: u64,
    ) -> Result<Arc<Snapshot>, Answer> {
        let not_before = now_ms().saturating_sub(REUSE_MS).max(after);
        let mut shot = feed.sample(not_before).ok_or_else(not_ready)?;
        // 上限只是防來源每次都說重新起算。
        for _ in 0..COLD_SAMPLES + 2 {
            if self.warm(&shot) {
                break;
            }
            nap(stopped, Duration::from_millis(SAMPLE_MS))?;
            shot = feed.sample(shot.snapshot.at_ms + 1).ok_or_else(not_ready)?;
        }
        self.warmed = true;
        Ok(in_reply_language(shot.snapshot))
    }

    /// 顯示卡是背景查的、晚一拍，所以重新起算後要取到第三次；第一次還沒查到顯示卡就多等幾次
    /// （沒有顯示卡的電腦只有第一次多等）。
    fn warm(&self, shot: &Shot) -> bool {
        shot.run >= 3
            && (self.warmed || !shot.snapshot.perf.gpus.is_empty() || shot.run >= COLD_SAMPLES + 2)
    }
}

/// 取樣是照畫面語言取的；回覆用別的語言時，TM 自己取的名稱先換過去（篩選、排序也照它）。
fn in_reply_language(snapshot: Arc<Snapshot>) -> Arc<Snapshot> {
    if i18n::screen() == i18n::lang() {
        return snapshot;
    }
    let mut out = (*snapshot).clone();
    for process in &mut out.processes {
        let name = i18n::relabel_program(&process.info.name);
        if *name != *process.info.name {
            let name: tm_core::Text = name.as_ref().into();
            Arc::make_mut(&mut process.info).name = name;
        }
    }
    for disk in &mut Arc::make_mut(&mut out.perf).disks {
        disk.name = i18n::relabel_hardware(&disk.name).as_ref().into();
        disk.kind = disk
            .kind
            .clone()
            .map(|kind| i18n::relabel_hardware(&kind).as_ref().into());
    }
    Arc::new(out)
}

/// 在資料來源上做一件事，等結果。
/// AI 當下查溫度與剩餘空間最多等多久。
const HARDWARE_WAIT: Duration = Duration::from_secs(2);

fn ask_source<T: Send + 'static>(
    feed: &dyn Feed,
    stopped: &AtomicBool,
    job: impl FnOnce(&mut dyn Source) -> T + Send + 'static,
) -> Result<T, Answer> {
    let (send, done) = mpsc::sync_channel(1);
    feed.run(Box::new(move |source| {
        let _ = send.send(job(source));
    }));
    receive(stopped, &done, FEED_WAIT).ok_or_else(not_ready)
}

enum JobState {
    /// 等使用者在畫面上確認。
    Confirm(Instant),
    Running(Pending<Done>),
    Finished(Result<Done, ActionError>),
    /// 使用者沒有開放，沒有做。
    NotAllowed(Localized),
}

struct Job {
    id: u64,
    tool: &'static str,
    what: Localized,
    action: Action,
    state: JobState,
    /// 紀錄用：`not_asked`、`allowed`、`declined`、`no_reply`、`not_answered`。
    confirmation: &'static str,
    task: Option<String>,
}

#[derive(Default)]
struct Jobs {
    next: u64,
    list: Vec<Job>,
}

pub struct Service {
    source: Arc<dyn Feed>,
    backend: Mutex<Backend>,
    actions: Arc<dyn Actions>,
    /// 主程式手上的最近 30 分鐘（點是共用的，不另存一份）。
    live: Mutex<History>,
    /// 畫面正在記的單一程式曲線（打開中與釘住的）。
    curves: Mutex<Arc<Mutex<Curves>>>,
    /// 清單要不早於這個時間（上一個動作做完之後）。
    changed_at: AtomicU64,
    history_dir: Option<PathBuf>,
    jobs: Mutex<Jobs>,
    events: Events,
    stopped: AtomicBool,
    action_wait: Duration,
    confirm_wait: Duration,
    /// 「AI 要改東西時先問我」。
    ask_first: AtomicBool,
    /// 開關的另一個來源（共用的設定檔）；每個改東西的要求當下問一次。
    ask_first_also: Mutex<Option<Box<dyn Fn() -> bool + Send>>>,
    /// 「AI 可以做哪些事」。
    allow: Mutex<AiAllow>,
    /// AI 動作紀錄寫到哪裡；`None` 不寫。
    log: Mutex<Option<PathBuf>>,
    /// 上面的另一個來源（共用的設定檔）；兩邊都開放才做。
    allow_also: Mutex<Option<Box<dyn Fn() -> AiAllow + Send>>>,
    screen: Mutex<recent::Screen>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 沒開始做就被拒絕的動作，畫面上怎麼稱呼它。
fn describe(tool: &str, args: &Map<String, Value>) -> String {
    let pid = number(args, "pid").unwrap_or_default();
    let name: String = word(args, "name")
        .unwrap_or_default()
        .chars()
        .take(80)
        .collect();
    let _screen = on_screen();
    match tool {
        "end_process" => t!(win::ai::end_pid(pid)),
        "set_priority" => t!(win::ai::priority_pid(pid)),
        "service_control" => match word(args, "op") {
            Some("start") => t!(win::ai::start_service(&name)),
            Some("stop") => t!(win::ai::stop_service(&name)),
            _ => t!(win::ai::restart_service(&name)),
        },
        _ => t!(win::ai::change_startup(&name)),
    }
}

fn emit_state(events: &Events, job: Option<u64>, what: &str, state: ActionState) {
    emit_action(events, job, String::new(), what, state);
}

fn emit_action(events: &Events, job: Option<u64>, request: String, what: &str, state: ActionState) {
    events(Event::Action {
        job,
        request,
        what: what.to_owned(),
        state,
    });
}

/// 一個物件；拿不到的欄位是 null，原因放在 `unavailable`。
#[derive(Default)]
struct Row {
    fields: Map<String, Value>,
    unavailable: Map<String, Value>,
}

impl Row {
    fn set(&mut self, name: &str, value: impl Into<Value>) -> &mut Self {
        self.fields.insert(name.to_owned(), value.into());
        self
    }

    fn read<T: Clone + Into<Value>>(&mut self, name: &str, value: &Reading<T>) -> &mut Self {
        match value {
            Reading::Value(value) => self.set(name, value.clone()),
            other => {
                let why = other.reason().unwrap_or(t!(ai::reply::unavailable));
                self.unavailable.insert(name.to_owned(), why.into());
                self.set(name, Value::Null)
            }
        }
    }

    fn text(&mut self, name: &str, value: &Reading<Text>) -> &mut Self {
        self.read(name, &value.clone().map(|t| t.to_string()))
    }

    /// 拿不到的欄位，原因自己給。
    fn missing(&mut self, name: &str, why: &str) -> &mut Self {
        self.unavailable.insert(name.to_owned(), why.into());
        self.set(name, Value::Null)
    }

    /// 百分比取一位小數。
    fn percent(&mut self, name: &str, value: Reading<f32>) -> &mut Self {
        self.read(name, &value.map(|v| (f64::from(v) * 10.0).round() / 10.0))
    }

    fn done(&mut self) -> Value {
        let mut fields = std::mem::take(&mut self.fields);
        if !self.unavailable.is_empty() {
            let unavailable = std::mem::take(&mut self.unavailable);
            fields.insert("unavailable".to_owned(), unavailable.into());
        }
        fields.into()
    }
}

fn number(args: &Map<String, Value>, name: &str) -> Option<u64> {
    args.get(name).and_then(Value::as_u64)
}

fn word<'a>(args: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    args.get(name).and_then(Value::as_str)
}

/// 紀錄給人看的本地時間。
fn local_time() -> String {
    // SAFETY: 只回傳一個結構。
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

/// Unix 毫秒的本地日期，寫法跟畫面一樣（月/日）。
fn short_date(at_ms: u64) -> String {
    local_of(at_ms).map_or_else(
        || "?".to_owned(),
        |local| format!("{}/{}", local.wMonth, local.wDay),
    )
}

fn local_of(at_ms: u64) -> Option<windows::Win32::Foundation::SYSTEMTIME> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

    let ticks = (at_ms + 11_644_473_600_000) * 10_000;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: 兩個輸出都有效。
    unsafe {
        if FileTimeToSystemTime(&file, &mut utc).is_err()
            || SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_err()
        {
            return None;
        }
    }
    Some(local)
}

/// `X:\…`。
fn on_a_drive(path: &str) -> bool {
    matches!(path.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic())
}

/// 切出一頁：`{<名稱>: […], total, offset, has_more, next_offset}`。只組要回的那幾列。
fn page<T>(
    name: &str,
    items: &[T],
    args: &Map<String, Value>,
    default: u64,
    most: u64,
    row: impl FnMut(&T) -> Value,
) -> Map<String, Value> {
    let total = items.len();
    let offset = number(args, "offset").map_or(0, |n| n as usize);
    let limit = number(args, "limit").unwrap_or(default).clamp(1, most) as usize;
    let shown: Vec<Value> = items.iter().skip(offset).take(limit).map(row).collect();
    let end = offset + shown.len();
    let mut out = Map::new();
    out.insert(name.to_owned(), shown.into());
    out.insert("total".into(), total.into());
    out.insert("offset".into(), offset.into());
    out.insert("has_more".into(), (end < total).into());
    let next = if end < total { json!(end) } else { Value::Null };
    out.insert("next_offset".into(), next);
    out
}

fn status_name(status: Status) -> &'static str {
    match status {
        Status::Running => "running",
        Status::Suspended => "suspended",
        Status::NotResponding => "not_responding",
    }
}

fn category_name(category: Category) -> &'static str {
    match category {
        Category::App => "app",
        Category::Background => "background",
        Category::Windows => "windows",
    }
}

fn priority_name(priority: Priority) -> &'static str {
    tools::PRIORITIES[priority as usize]
}

fn priority_from(name: &str) -> Option<Priority> {
    [
        Priority::Low,
        Priority::BelowNormal,
        Priority::Normal,
        Priority::AboveNormal,
        Priority::High,
        Priority::Realtime,
    ]
    .into_iter()
    .find(|p| priority_name(*p) == name)
}

fn process_row(p: &Process) -> Row {
    let mut row = Row::default();
    row.set("pid", p.key.pid)
        .set("created_filetime", p.key.created.to_string())
        .set("name", p.info.display_name().into_owned())
        .set("image", p.info.image.to_string())
        .set("category", category_name(p.info.category))
        .set("status", status_name(p.status))
        .percent("cpu_percent", p.cpu)
        .read("memory_bytes", &p.memory)
        .read("disk_bytes_per_second", &p.disk)
        .read("network_bits_per_second", &p.network)
        .percent("gpu_percent", p.gpu)
        .percent("npu_percent", p.npu)
        .set("ports", p.ports.to_vec());
    row
}

/// 「AI 留下的」一串的說明：誰開的、為什麼列出來、整串有哪些。
fn left_value(snapshot: &Snapshot, row: &tm_core::ai_left::AiLeft) -> Value {
    let members: Vec<Value> = row
        .members
        .iter()
        .filter_map(|key| snapshot.processes.iter().find(|p| p.key == *key))
        .map(|p| {
            json!({
                "pid": p.key.pid,
                "created_filetime": p.key.created.to_string(),
                "name": p.info.display_name(),
            })
        })
        .collect();
    json!({
        "started_by": row.tool.name(),
        "started_by_is_a_guess": row.guessed,
        "reason": if row.ended { "main_program_ended" } else { "idle_for_hours" },
        "accepting_connections": row.listening,
        "in_terminal_tab": row.terminal,
        "recently_active": !row.quiet,
        "running_seconds": row.age_ms / 1000,
        "total_memory_bytes": row.memory,
        "members": members,
    })
}

fn signature_name(signature: tm_core::Signature) -> String {
    match signature {
        tm_core::Signature::Verified => "verified",
        tm_core::Signature::Unsigned => "unsigned",
        tm_core::Signature::Invalid => "invalid",
        tm_core::Signature::Unreadable => "unreadable",
        tm_core::Signature::NotCheckedNetwork => "not_checked_network_location",
    }
    .to_owned()
}

/// 回覆的 `status`：使用者沒有開放這一類。
const NOT_ALLOWED: &str = "not_allowed";
/// 命令列給 AI 之前遮掉看得出是密碼的值。
fn redacted(command: &Reading<tm_core::Text>) -> Reading<tm_core::Text> {
    command.clone().map(|c| redact(&c).into())
}

/// 排序：拿不到的排最後。
fn sort(list: &mut [&Process], by: &str) {
    let value = |p: &Process| -> Option<f64> {
        match by {
            "memory" => p.memory.get().map(|v| *v as f64),
            "disk" => p.disk.get().map(|v| *v as f64),
            "network" => p.network.get().map(|v| *v as f64),
            "gpu" => p.gpu.get().map(|v| f64::from(*v)),
            "npu" => p.npu.get().map(|v| f64::from(*v)),
            _ => p.cpu.get().map(|v| f64::from(*v)),
        }
    };
    match by {
        "name" => list.sort_by_cached_key(|p| (p.info.display_name().to_lowercase(), p.key.pid)),
        "pid" => list.sort_by_key(|p| p.key.pid),
        _ => list.sort_by(|a, b| {
            let rank = |p| value(p).unwrap_or(f64::NEG_INFINITY);
            rank(b).total_cmp(&rank(a)).then(a.key.pid.cmp(&b.key.pid))
        }),
    }
}

fn real(p: &Process) -> bool {
    p.info.kind == ProcessKind::Normal
}

/// 清單裡找那一個程式；`created` 給了就要一樣。
fn find_process<'a>(
    snapshot: &'a Snapshot,
    pid: u64,
    created: Option<&str>,
) -> Result<&'a Process, Answer> {
    let found = snapshot
        .processes
        .iter()
        .find(|p| real(p) && u64::from(p.key.pid) == pid);
    let Some(process) = found else {
        return Err(refuse(Code::Gone, || t!(win::ai::gone(pid))));
    };
    if let Some(created) = created
        && created.parse() != Ok(process.key.created)
    {
        return Err(refuse(Code::Replaced, || {
            t!(win::ai::replaced(
                pid,
                &i18n::relabel_program(&process.info.display_name())
            ))
        }));
    }
    Ok(process)
}

fn action_failure(error: &ActionError) -> (Code, String) {
    let code = match error {
        ActionError::Gone => Code::Gone,
        ActionError::Replaced => Code::Replaced,
        ActionError::NeedsAdmin => Code::NeedsAdmin,
        ActionError::Cancelled => Code::UserDeclined,
        ActionError::Denied => Code::Denied,
        ActionError::Unsupported => Code::Unsupported,
        ActionError::Failed(_) => Code::Failed,
    };
    let message = match error {
        ActionError::Cancelled => t!(win::ai::declined).to_owned(),
        other => other.message(),
    };
    (code, message)
}

fn done_value(done: &Done) -> Value {
    match done {
        Done::Priority(priority) => json!({"changed": true, "priority": priority_name(*priority)}),
        Done::OpenedSettings => json!({
            "changed": false,
            "note": t!(ai::reply::opened_settings),
        }),
        _ => json!({"changed": true}),
    }
}

impl Job {
    fn value(&self) -> Value {
        let mut out = json!({"id": self.id, "tool": self.tool, "target": self.what.to_string()});
        if let Some(task) = &self.task {
            out["task"] = task.as_str().into();
        }
        let (status, message) = match &self.state {
            JobState::Confirm(_) => ("waiting_user", t!(ai::reply::waiting_confirm).to_owned()),
            JobState::Running(_) => ("waiting_user", t!(ai::reply::still_running).to_owned()),
            JobState::Finished(Ok(done)) => {
                out["result"] = done_value(done);
                ("done", t!(ai::reply::done).to_owned())
            }
            JobState::Finished(Err(error)) => {
                let (code, message) = action_failure(error);
                out["error"] = json!({"code": code, "message": message});
                ("failed", message)
            }
            JobState::NotAllowed(why) => (NOT_ALLOWED, why.to_string()),
        };
        out["status"] = status.into();
        out["message"] = message.into();
        // 還沒開始做：在等使用者在畫面上按。
        if matches!(self.state, JobState::Confirm(_)) {
            out["awaiting_confirmation"] = true.into();
        }
        json!({ "job": out })
    }

    fn unfinished(&self) -> bool {
        !matches!(self.state, JobState::Finished(_) | JobState::NotAllowed(_))
    }
}

impl Service {
    pub fn new(config: Config) -> Self {
        Self::with_waits(config, ACTION_WAIT, CONFIRM_WAIT)
    }

    /// 測試可以把等待時間縮短。
    pub fn with_waits(config: Config, action_wait: Duration, confirm_wait: Duration) -> Self {
        Self {
            source: config.source,
            backend: Mutex::new(Backend { warmed: false }),
            changed_at: AtomicU64::new(0),
            actions: config.actions,
            live: Mutex::default(),
            curves: Mutex::default(),
            history_dir: config.history_dir,
            jobs: Mutex::default(),
            events: config.events,
            stopped: AtomicBool::new(false),
            action_wait,
            confirm_wait,
            ask_first: AtomicBool::new(false),
            ask_first_also: Mutex::default(),
            allow: Mutex::new(AiAllow::ALL),
            allow_also: Mutex::default(),
            log: Mutex::default(),
            screen: Mutex::default(),
        }
    }

    /// 會改東西的要求從此一筆一筆寫進這個檔案。
    pub fn log_to(&self, file: PathBuf) {
        *lock(&self.log) = Some(file);
    }

    /// 寫一筆 AI 動作紀錄。寫不進去不影響動作本身。
    fn record(
        &self,
        tool: &str,
        target: &str,
        result: &str,
        message: Option<&str>,
        confirmation: &str,
    ) {
        let task = current_task();
        self.record_as(tool, target, result, message, confirmation, task.as_deref());
    }

    fn record_as(
        &self,
        tool: &str,
        target: &str,
        result: &str,
        message: Option<&str>,
        confirmation: &str,
        task: Option<&str>,
    ) {
        let Some(file) = lock(&self.log).clone() else {
            return;
        };
        let mut line = json!({
            "time": local_time(),
            "at_ms": now_ms(),
            "tool": tool,
            "target": target,
            "result": result,
            "message": message,
            "confirmation": confirmation,
            "administrator": self.actions.holds_admin(),
        });
        if let Some(task) = task {
            line["task"] = task.into();
        }
        let _ = tm_core::ailog::append(&file, &line.to_string());
    }

    fn record_job(&self, job: &Job, result: &str, message: Option<&str>) {
        let target = job.what.pick(i18n::screen());
        self.record_as(
            job.tool,
            target,
            result,
            message,
            job.confirmation,
            job.task.as_deref(),
        );
    }

    /// 打開後每個會改東西的要求都要使用者在視窗按確認。
    pub fn set_ask_first(&self, ask: bool) {
        self.ask_first.store(ask, Ordering::SeqCst);
    }

    /// 另一個視窗剛打開開關時，這個視窗還沒跟上：動手前直接問設定檔，任一邊開著就問。
    pub fn also_ask_first(&self, check: impl Fn() -> bool + Send + 'static) {
        *lock(&self.ask_first_also) = Some(Box::new(check));
    }

    pub fn set_allow(&self, allow: AiAllow) {
        *lock(&self.allow) = allow;
    }

    /// 改設定的不只這個視窗時，另外查哪裡。
    pub fn also_allow(&self, check: impl Fn() -> AiAllow + Send + 'static) {
        *lock(&self.allow_also) = Some(Box::new(check));
    }

    fn allowed(&self) -> AiAllow {
        let mine = *lock(&self.allow);
        lock(&self.allow_also)
            .as_ref()
            .map_or(mine, |check| mine.and(check()))
    }

    /// 這個改東西的工具現在沒開放的話，回要告訴對方的原因。
    fn blocked(&self, tool: &str) -> Option<Localized> {
        type Name = fn() -> &'static str;
        let allow = self.allowed();
        let (open, name): (bool, Name) = match tool {
            "end_process" | "set_priority" => (allow.processes, || t!(win::ai::allow_processes)),
            "service_control" => (allow.services, || t!(win::ai::allow_services)),
            "startup_set" => (allow.startup, || t!(win::ai::allow_startup)),
            _ => return None,
        };
        (!open).then(|| Localized::new(|| t!(win::ai::not_allowed(name()))))
    }

    fn asks_first(&self) -> bool {
        self.ask_first.load(Ordering::SeqCst)
            || lock(&self.ask_first_also).as_ref().is_some_and(|f| f())
    }

    /// 主程式開管道時與每次取樣叫一次：給它手上最近 30 分鐘的紀錄。
    pub fn publish(&self, history: &History) {
        lock(&self.live).clone_from(history);
    }

    /// 單一程式的曲線：跟畫面共用同一份，不另外複製。
    pub fn share_curves(&self, curves: Arc<Mutex<Curves>>) {
        *lock(&self.curves) = curves;
    }

    /// 「AI 連線」關掉：之後什麼都不做，等著確認的也丟掉。
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        let mut jobs = lock(&self.jobs);
        for job in &mut jobs.list {
            // 等確認的作廢；已經開始做的收不回來，結果不知道。
            match job.state {
                JobState::Confirm(_) => {
                    job.confirmation = "not_answered";
                    self.record_job(job, "cancelled", None);
                }
                JobState::Running(_) => self.record_job(job, "unfinished", None),
                _ => {}
            }
        }
        jobs.list.clear();
    }

    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// 使用者在畫面的確認框按了確定或取消。
    pub fn answer(&self, job: u64, allow: bool) {
        let mut jobs = lock(&self.jobs);
        if self.stopped() {
            return;
        }
        self.advance(&mut jobs);
        let Some(job) = jobs.list.iter_mut().find(|j| j.id == job) else {
            return;
        };
        if !matches!(job.state, JobState::Confirm(_)) {
            return;
        }
        let _screen = on_screen();
        job.confirmation = if allow { "allowed" } else { "declined" };
        let (state, shown) = if allow {
            (
                JobState::Running(self.actions.perform(job.action.clone())),
                ActionState::Waiting,
            )
        } else {
            (
                JobState::Finished(Err(ActionError::Cancelled)),
                ActionState::Failed(t!(win::ai::declined).to_owned()),
            )
        };
        job.state = state;
        if !allow {
            self.record_job(job, "declined", None);
        }
        emit_state(
            &self.events,
            Some(job.id),
            job.what.pick(i18n::screen()),
            shown,
        );
    }

    /// 收做完的、讓過期的確認過期（畫面定時叫，不必等 AI 來問）。回傳還有沒有沒做完的。
    pub fn poll(&self) -> bool {
        let mut jobs = lock(&self.jobs);
        if self.stopped() {
            return false;
        }
        self.advance(&mut jobs);
        jobs.list.iter().any(Job::unfinished)
    }

    pub fn handle(&self, ask: &Ask) -> Answer {
        // 回覆用這條執行緒的語言（管道伺服器照 `tm-ai` 說的固定；沒固定就是畫面語言）。
        SHOWN.set(None);
        TASK.set(
            ask.args
                .get("task")
                .and_then(Value::as_str)
                .filter(|task| tm_core::ailog::valid_task(task))
                .map(str::to_owned),
        );
        let off = || refuse(Code::AiOff, || t!(win::ai::off).to_owned());
        if self.stopped() {
            return off();
        }
        let checked = tools::find(&ask.tool)
            .ok_or_else(|| t!(ai::cli::no_such_tool(&ask.tool)))
            .and_then(|tool| Ok((tool, tools::check(tool, ask.args.clone())?)));
        let (tool, args) = match checked {
            Ok(found) => found,
            Err(message) => {
                if tools::find(&ask.tool).is_some_and(|t| t.effect == tools::Effect::Act) {
                    self.record(&ask.tool, "", "refused", None, "not_asked");
                }
                return fail(Code::BadRequest, message);
            }
        };
        // 沒開放的動作連查都不查。回的是一般回覆，不是錯誤。
        let blocked = self.blocked(tool.name);
        let reply = match tool.name {
            _ if let Some(why) = &blocked => {
                Ok(json!({"status": NOT_ALLOWED, "message": why.to_string()}))
            }
            "processes" => self.processes(&args),
            "process" => self.process(&args),
            "performance" => self.performance(),
            "history" => self.history(&args),
            "events" => self.events(&args),
            "ports" => self.ports(&args),
            "security" => self.security(),
            "who_locks" => self.who_locks(&args),
            "services" => self.services(&args),
            "startup" => self.startup(&args),
            "end_process" | "set_priority" => self.process_action(tool.name, &args),
            "service_control" => self.service_control(&args),
            "startup_set" => self.startup_set(&args),
            "job" => self.job(&args),
            "overview" => self.overview(),
            "report" => self.report(&args),
            other => Err(fail(Code::BadRequest, t!(ai::reply::not_made(other)))),
        };
        if self.stopped() {
            return off();
        }
        let answer = reply.map_or_else(|error| error, Answer::Data);
        let bad_request = matches!(
            &answer,
            Answer::Error {
                code: Code::BadRequest,
                ..
            }
        );
        let not_allowed = blocked.is_some();
        let refused = match &answer {
            Answer::Error { message, .. } => Some(message.clone()),
            Answer::Data(_) => blocked.map(|why| {
                let said = why.to_string();
                SHOWN.set(Some(why));
                said
            }),
        };
        // 畫面上的原因照使用者的語言。
        let refused = refused.map(|why| {
            SHOWN
                .take()
                .filter(|shown| **shown == *why)
                .map_or(why, |shown| shown.pick(i18n::screen()).to_owned())
        });
        if let Some(why) = &refused
            && tool.effect == tools::Effect::Act
        {
            let shown = describe(tool.name, &args);
            let request = format!("{} {}", tool.name, Value::Object(args.clone()));
            let state = ActionState::Failed(why.clone());
            let result = if not_allowed {
                "not_allowed"
            } else {
                "refused"
            };
            let message = (!bad_request).then_some(why.as_str());
            self.record(tool.name, &shown, result, message, "not_asked");
            emit_action(&self.events, None, request, &shown, state);
        }
        // 等工作做完的那些重複查詢不一筆一筆列出來。
        if tool.name == "job" && number(&args, "wait_seconds") == Some(0) {
            return answer;
        }
        let what = if args.is_empty() {
            tool.name.to_owned()
        } else {
            format!("{} {}", tool.name, Value::Object(args))
        };
        (self.events)(Event::Log {
            what: what.chars().take(200).collect(),
            refused,
        });
        answer
    }

    /// 鎖住資料端，取一份清單。
    fn backend(&self) -> Result<(MutexGuard<'_, Backend>, Arc<Snapshot>), Answer> {
        // 先收做完但還沒人問過的動作，清單才不會比它舊。
        self.advance(&mut lock(&self.jobs));
        let mut backend = lock(&self.backend);
        let after = self.changed_at.load(Ordering::SeqCst);
        let snapshot = backend.snapshot(&*self.source, &self.stopped, after)?;
        Ok((backend, snapshot))
    }

    fn snapshot(&self) -> Result<Arc<Snapshot>, Answer> {
        Ok(self.backend()?.1)
    }

    fn processes(&self, args: &Map<String, Value>) -> Reply {
        let snapshot = self.snapshot()?;
        let query = Query::new(word(args, "filter").unwrap_or(""));
        let shared = self.allowed().commands;
        // 只看「AI 留下的」：一串一列，以最上面那個代表。
        let only_left = args.get("ai_left").and_then(Value::as_bool) == Some(true);
        let left = |p: &Process| snapshot.ai_left.iter().find(|row| row.key == p.key);
        let mut list: Vec<&Process> = snapshot
            .processes
            .iter()
            .filter(|p| {
                if !real(p) || only_left && left(p).is_none() {
                    return false;
                }
                // 只有真的在找東西時才需要遮命令列。
                if query.is_empty() {
                    return true;
                }
                // 沒開放時命令列也不能拿來找：找得到等於看得到。
                let command = p
                    .info
                    .command_line
                    .get()
                    .filter(|_| shared)
                    .map(|c| redact(c));
                query.matches_with(p, command.as_deref())
            })
            .collect();
        let by = word(args, "sort").unwrap_or(if only_left { "memory" } else { "cpu" });
        sort(&mut list, by);
        // 一串一列時，記憶體照整串的排（跟畫面一致）。
        if only_left && by == "memory" {
            list.sort_by_key(|p| std::cmp::Reverse(left(p).map_or(0, |row| row.memory)));
        }
        let mut out = page("processes", &list, args, 30, 200, |p| {
            let mut row = process_row(p);
            if let Some(found) = left(p).filter(|_| only_left) {
                row.set("ai_left", left_value(&snapshot, found));
            }
            row.done()
        });
        out.insert("at_unix_ms".into(), snapshot.at_ms.into());
        Ok(out.into())
    }

    fn process(&self, args: &Map<String, Value>) -> Reply {
        let snapshot = self.snapshot()?;
        let pid = number(args, "pid").unwrap_or_default();
        let p = find_process(&snapshot, pid, word(args, "created_filetime"))?;
        let info = &p.info;
        let c = &p.counters;
        let mut row = process_row(p);
        match info.parent_pid {
            Some(parent) => row.set("parent_pid", parent),
            None => row.set("parent_pid", Value::Null),
        };
        row.read("signature", &info.signature.map(signature_name))
            .text("publisher", &info.publisher)
            .text("description", &info.description)
            .text("path", &info.path)
            .text("command_line", &redacted(&info.command_line))
            .text("user", &info.user)
            .text("architecture", &info.architecture)
            .read("elevated", &info.traits.elevated)
            .read(
                "priority",
                &c.base_priority.map(|p| priority_name(p).to_owned()),
            )
            .set("efficiency_mode", p.efficiency)
            .read("threads", &p.threads)
            .read("handles", &p.handles)
            .read("cpu_seconds", &p.cpu_seconds)
            .read("working_set_bytes", &p.working_set)
            .read("commit_bytes", &p.commit)
            .text("gpu_engine", &p.gpu_engine)
            .text("npu_engine", &p.npu_engine)
            .read(
                "power_estimate",
                &p.power.map(|level| level.label().to_owned()),
            )
            .set(
                "window_titles",
                p.windows.iter().map(|w| w.to_string()).collect::<Vec<_>>(),
            )
            .set(
                "services",
                p.services
                    .iter()
                    .map(|s| s.0.to_string())
                    .collect::<Vec<_>>(),
            );
        // 查啟動來源要等幾秒：有沒有開放等查完、送出前才看。
        let origin = self.origin(&snapshot, p);
        if !self.allowed().commands {
            row.missing("command_line", t!(win::ai::not_shared))
                .missing("window_titles", t!(win::ai::not_shared));
        }
        let mut out = json!({"process": row.done(), "at_unix_ms": snapshot.at_ms});
        out["origin"] = origin;
        let shared = lock(&self.curves).clone();
        let since = snapshot.at_ms.saturating_sub(tm_core::history::SPAN_MS);
        let curve = lock(&shared).thinned(&Who::of(p), since, CURVE_POINTS);
        if !curve.is_empty() {
            let points: Vec<Value> = curve
                .iter()
                .map(|s| {
                    let [cpu, memory, disk, network, gpu] = s.values;
                    json!({
                        "at_unix_ms": s.at_ms,
                        "processes": s.processes,
                        "cpu_percent": cpu,
                        "memory_bytes": memory,
                        "disk_bytes_per_second": disk,
                        "network_bits_per_second": network,
                        "gpu_percent": gpu,
                        "gap_before": s.gap_before,
                    })
                })
                .collect();
            out["curve"] = points.into();
        }
        Ok(out)
    }

    /// 「這是怎麼啟動的」：上層程式，和比對路徑找到的啟動項目、排程工作、當掉紀錄。
    fn origin(&self, snapshot: &Snapshot, p: &Process) -> Value {
        let mut pending = self.actions.origin(tm_core::origin::OriginQuery {
            image: p.info.image.to_string(),
            path: p.info.path.get().map(ToString::to_string),
            // 留一點時間讓結果回得來。
            limit: Some(HARDWARE_WAIT * 3 / 4),
        });
        let facts = pending
            .wait_timeout(HARDWARE_WAIT)
            .and_then(Result::ok)
            .unwrap_or_default();
        json!({
            "parents": tm_core::origin::parents(&snapshot.processes, p.key),
            "startup_matched_by_path": facts.startup,
            "scheduled_tasks_matched_by_path": facts.tasks,
            "crashes_last_30_days": facts.crashes,
            "may_be_incomplete_no_permission": facts.partial,
            "not_finished_in_time": facts
                .late
                .iter()
                .map(|source| tm_core::origin::source_name(source))
                .collect::<Vec<_>>(),
        })
    }

    fn battery(battery: &tm_core::battery::BatterySample) -> Value {
        let mut row = Row::default();
        row.read("percent", &battery.percent)
            .read("plugged_in", &battery.plugged)
            .set("charging", battery.charging)
            .read("watts", &battery.watts)
            .read("remaining_seconds", &battery.remaining_seconds)
            .read("designed_capacity_mwh", &battery.designed_mwh)
            .read("full_charge_capacity_mwh", &battery.full_mwh)
            .read("cycle_count", &battery.cycles);
        row.done()
    }

    fn performance(&self) -> Reply {
        let snapshot = self.snapshot()?;
        let perf = &snapshot.perf;
        let hardware = &snapshot.hardware;
        // 沒人看畫面時不查溫度與剩餘空間；AI 開口要就當下查一次（鎖已放掉，也不占取樣
        // 執行緒）。驅動程式卡住時不拖住整個回應。
        let query = ask_source(&*self.source, &self.stopped, |s| s.hardware_query())?;
        let (send, done) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let _ = send.send(query());
        });
        let found = done.recv_timeout(HARDWARE_WAIT);
        let late = found.is_err();
        let found: Readings = found.unwrap_or_default();
        let cpu = {
            let c = &perf.cpu;
            let mut row = Row::default();
            row.set("name", hardware.cpu_name.to_string())
                .set("logical_processors", hardware.logical)
                .percent("total_percent", c.total)
                .percent("kernel_percent", c.kernel)
                .read("speed_ghz", &c.speed_ghz.map(f64::from))
                .set(
                    "logical_processors_ghz",
                    c.core_ghz
                        .iter()
                        .map(|ghz| {
                            ghz.filter(|g| *g > 0.0)
                                .map(|g| (f64::from(g) * 100.0).round() / 100.0)
                        })
                        .collect::<Vec<_>>(),
                )
                .read("package_watts", &c.package_watts.map(f64::from))
                .read(
                    "performance_limit_percent",
                    &c.performance_limit.map(f64::from),
                )
                .read("processes", &c.processes)
                .read("threads", &c.threads)
                .read("handles", &c.handles)
                .read("uptime_seconds", &c.uptime_seconds);
            row.done()
        };
        let memory = {
            let m = &perf.memory;
            let mut row = Row::default();
            row.set("total_bytes", hardware.memory_total)
                .read("in_use_bytes", &m.in_use)
                .read("available_bytes", &m.available)
                .read("committed_bytes", &m.committed)
                .read("commit_limit_bytes", &m.commit_limit)
                .read("cached_bytes", &m.cached)
                .read("compressed_bytes", &m.compressed)
                .read("paged_pool_bytes", &m.paged_pool)
                .read("nonpaged_pool_bytes", &m.nonpaged_pool);
            row.done()
        };
        let disks: Vec<Value> = perf
            .disks
            .iter()
            .map(|d| {
                let mut row = Row::default();
                row.set("number", d.disk_number)
                    .set("name", d.name.to_string())
                    .set("model", d.model.to_string())
                    .text("kind", &d.kind)
                    .read("capacity_bytes", &d.capacity)
                    .percent("active_percent", d.active)
                    .read("read_bytes_per_second", &d.read)
                    .read("write_bytes_per_second", &d.write)
                    .read("response_ms", &d.response_ms.map(f64::from));
                let now = found.disks.get(&d.disk_number);
                let temperature = now.map_or(d.temperature_c, |n| n.temperature_c);
                let volumes = now.map_or(&d.volumes, |n| &n.volumes);
                row.read("temperature_celsius", &temperature.map(f64::from))
                    .set("sleeping", now.map_or(d.asleep, |n| n.asleep));
                if late && temperature.get().is_none() {
                    row.missing("temperature_celsius", t!(ai::reply::late));
                }
                if late && volumes.is_empty() {
                    row.missing("volumes", t!(ai::reply::late));
                } else {
                    row.set(
                        "volumes",
                        volumes
                            .iter()
                            .map(|v| {
                                json!({
                                    "letter": v.letter.to_string(),
                                    "free_bytes": v.free,
                                    "total_bytes": v.total,
                                    "bitlocker_locked": v.locked,
                                })
                            })
                            .collect::<Vec<_>>(),
                    );
                }
                row.done()
            })
            .collect();
        let networks: Vec<Value> = perf
            .networks
            .iter()
            .map(|n| {
                let mut row = Row::default();
                row.set("name", n.name.to_string())
                    .set("adapter", n.adapter.to_string())
                    .set("connected", n.connected)
                    .read("send_bits_per_second", &n.send_bps)
                    .read("receive_bits_per_second", &n.receive_bps)
                    .text("ipv4", &n.ipv4)
                    .text("ipv6", &n.ipv6)
                    .text("ssid", &n.ssid);
                row.done()
            })
            .collect();
        let accelerator = |a: &AcceleratorSample| {
            let mut row = Row::default();
            row.set("name", a.name.to_string())
                .set("model", a.model.to_string())
                .percent("utilization_percent", a.utilization)
                .read("dedicated_used_bytes", &a.dedicated_used)
                .read("dedicated_total_bytes", &a.dedicated_total)
                .read("shared_used_bytes", &a.shared_used)
                .read("shared_total_bytes", &a.shared_total)
                .text("driver_version", &a.driver_version);
            let now = found.gpus.get(&a.adapter_id);
            let temperature = now.map_or(a.temperature_c, |n| n.temperature_c);
            let asleep = now.map_or(a.asleep, |n| n.asleep);
            row.read("temperature_celsius", &temperature.map(f64::from))
                .set("sleeping", asleep);
            if asleep && temperature.get().is_some() {
                // 不是現在的溫度。
                row.set("temperature_is_old", true)
                    .set("temperature_note", t!(ai::reply::card_old_temperature));
            }
            if temperature.get().is_none() {
                if asleep {
                    row.missing("temperature_celsius", t!(ai::reply::card_asleep));
                } else if late {
                    row.missing("temperature_celsius", t!(ai::reply::late));
                }
            }
            row.done()
        };
        Ok(json!({
            "at_unix_ms": snapshot.at_ms,
            "cpu": cpu,
            "memory": memory,
            "disks": disks,
            "networks": networks,
            "gpus": perf.gpus.iter().map(accelerator).collect::<Vec<_>>(),
            "npus": perf.npus.iter().map(accelerator).collect::<Vec<_>>(),
            "battery": perf.battery.as_ref().map(Self::battery),
        }))
    }

    /// 事件時間軸，跟畫面同一份（合併過的列，新的在前）。
    fn events(&self, args: &Map<String, Value>) -> Reply {
        if let Some(id) = number(args, "snapshot") {
            return self.snapshot_content(id);
        }
        let now = now_ms();
        let to = number(args, "to_unix_ms").unwrap_or(now);
        let keep = tm_core::events::KEEP_MS / daylog::MINUTE_MS;
        let minutes = number(args, "minutes").unwrap_or(keep).clamp(1, keep);
        let from = number(args, "from_unix_ms")
            .unwrap_or_else(|| to.saturating_sub(minutes * daylog::MINUTE_MS));
        if from >= to {
            return Err(fail(Code::BadRequest, t!(ai::reply::bad_range)));
        }
        let category = word(args, "category")
            .and_then(|code| EventKind::ALL.into_iter().find(|c| c.code() == code));
        let file = lock(&self.log).clone();
        let events = self.event_data(now);
        // 安全類要靠資安提醒那份紀錄：它缺什麼要講。
        let security_notes = category
            .is_none_or(|c| c == EventKind::Security)
            .then(|| security_book(file.as_deref()).timeline_notes());
        let rows = events.rows(from, to, category);
        let mut out = page("events", &rows, args, 50, 200, |row| {
            let sources: Vec<Value> = row
                .sources
                .iter()
                .map(|s| json!({"provider": s.provider, "event_id": s.id, "message": s.message}))
                .collect();
            let mut item = json!({
                "first_unix_ms": row.first_ms,
                "last_unix_ms": row.last_ms,
                "category": row.what.category().code(),
                "text": row.what.text(),
                "count": row.count,
                "sources": sources,
            });
            if let Happened::Ai(action) = &row.what {
                item["ai"] = json!({
                    "tool": action.tool,
                    "target": action.target,
                    "result": action.result,
                    "confirmation": action.confirmation,
                    "app": action.app.code(),
                });
                if let Some(task) = &action.task {
                    item["ai"]["task"] = task.as_str().into();
                }
            }
            item
        });
        out.insert("from_unix_ms".into(), from.into());
        out.insert("to_unix_ms".into(), to.into());
        if category.is_none() {
            out.insert("snapshots".into(), self.snapshots_between(from, to).into());
        }
        // 紀錄只剩一部分或讀不到：空清單不代表沒有問題。
        let mut notes = events.notes(from, category, short_date);
        // 要的範圍超過 30 天前：講明沒有查那一段。
        // 沒夾上限的起點：只給 to、或 minutes 超過 30 天也看得出來。
        let asked = number(args, "from_unix_ms").unwrap_or_else(|| {
            let minutes = number(args, "minutes").unwrap_or(keep);
            to.saturating_sub(minutes.saturating_mul(daylog::MINUTE_MS))
        });
        let kept = now.saturating_sub(tm_core::events::KEEP_MS + daylog::MINUTE_MS);
        if asked < kept {
            notes.push(t!(events::note::only_30_days).to_owned());
        }
        notes.extend(security_notes.into_iter().flatten());
        out.insert("complete".into(), notes.is_empty().into());
        if !notes.is_empty() {
            out.insert("notes".into(), notes.into());
        }
        Ok(Value::Object(out))
    }

    /// 畫面上「有 N 件要看」的同一份清單（畫面那邊寫在設定資料夾）。沒有命令列內容。
    fn security(&self) -> Reply {
        let book = security_book(lock(&self.log).as_deref());
        let notes = book.notes();
        let findings: Vec<Value> = book
            .current
            .iter()
            .filter(|f| !book.off && !book.is_ignored(&f.key()))
            .map(|f| {
                json!({
                    "kind": f.kind.code(),
                    "title": f.kind.title(),
                    "fact": f.fact(),
                    "why": f.kind.why(),
                    "advice": f.kind.advice(),
                    "name": f.subject,
                    "path": f.path,
                    "first_seen_unix_ms": f.first_seen_ms,
                })
            })
            .collect();
        let mut out = json!({
            "enabled": !book.off,
            "findings": findings,
            "dismissed": book.ignored.len(),
            "complete": notes.is_empty(),
        });
        if !notes.is_empty() {
            out["notes"] = notes.into();
        }
        Ok(out)
    }

    fn history(&self, args: &Map<String, Value>) -> Reply {
        let folder = self.history_dir.as_deref();
        if let Some(at) = number(args, "at_unix_ms") {
            // 先放掉鎖再讀硬碟。
            let near = lock(&self.live)
                .at(at)
                .filter(|p| p.at_ms.abs_diff(at) <= MAX_GAP_MS)
                .map(live_record);
            return history_at(near, folder, at);
        }
        let now = now_ms();
        let to = number(args, "to_unix_ms").unwrap_or(now);
        let minutes = number(args, "minutes")
            .unwrap_or(30)
            .clamp(1, daylog::KEEP_DAYS * 24 * 60);
        let from = number(args, "from_unix_ms")
            .unwrap_or_else(|| to.saturating_sub(minutes * daylog::MINUTE_MS));
        if from >= to {
            return Err(fail(Code::BadRequest, t!(ai::reply::bad_range)));
        }
        let limit = number(args, "limit").unwrap_or(60).clamp(1, 500);
        let live = lock(&self.live).clone();
        let recorded = tm_core::timeline::recorded(folder, &live, from, to).map_err(read_failed)?;
        let (records, older, end, warning) = (
            recorded.records,
            recorded.stored,
            recorded.end_ms,
            recorded.warning,
        );
        let total = records.len();
        // 照實際有紀錄的那段分，不是照要求的範圍：只有後面幾分鐘有資料時才不會併得太粗。
        let span = match (records.first(), end) {
            (Some(first), Some(end)) => end - first.at_ms,
            _ => 1,
        };
        let bucket = span.div_ceil(limit);
        let records = daylog::downsample(records, bucket, limit as usize);
        let points: Vec<Value> = records.iter().map(point_value).collect();
        let merged = points.len() < total;
        let mut out = json!({
            "interval_ms": merged.then_some(bucket),
            "from_unix_ms": from,
            "to_unix_ms": to,
            "points": points,
            "records": total,
            "merged": merged,
            "includes_minute_records": older,
        });
        if total == 0 {
            out["reason"] = t!(ai::reply::no_records).into();
        }
        // 這段時間提醒過的事；太多只給最新的。
        if let Some(folder) = folder {
            match tm_core::alert::read_past(folder, now_ms()) {
                Ok(mut past) => {
                    past.retain(|p| (from..=to).contains(&p.at_ms));
                    let total = past.len();
                    past.drain(..total.saturating_sub(MAX_ALERTS));
                    out["alerts"] = past
                        .iter()
                        .map(|p| json!({"at_unix_ms": p.at_ms, "text": alert_text(p)}))
                        .collect();
                    out["alerts_total"] = total.into();
                }
                Err(error) => {
                    out["alerts"] = Value::Null;
                    let why = t!(ai::reply::alerts_unreadable(&error.to_string()));
                    out["unavailable"]["alerts"] = why.into();
                }
            }
        }
        if let Some(warning) = warning {
            out["warning"] = warning.into();
        }
        Ok(out)
    }

    fn connections(&self) -> Result<(Arc<Snapshot>, ConnectionSample), Answer> {
        let (_backend, snapshot) = self.backend()?;
        match ask_source(&*self.source, &self.stopped, |s| s.connections_sample())? {
            Reading::Value(sample) => match sample.table_error {
                Some(code) => Err(fail(Code::Failed, t!(ai::reply::connections_error(code)))),
                None => Ok((snapshot, sample)),
            },
            other => Err(fail(
                Code::Failed,
                t!(ai::reply::connections_unreadable(
                    other.reason().unwrap_or(t!(ai::reply::unavailable))
                )),
            )),
        }
    }

    fn ports(&self, args: &Map<String, Value>) -> Reply {
        let (snapshot, mut sample) = self.connections()?;
        // Docker 容器名稱：在這條（AI 的）執行緒上等，不卡取樣。
        ask_source(&*self.source, &self.stopped, |s| s.container_query())?(&mut sample.items);
        let port = number(args, "port");
        let pid = number(args, "pid");
        let listening = args.get("listening").and_then(Value::as_bool) == Some(true);
        let mut items: Vec<&Connection> = sample
            .items
            .iter()
            .filter(|c| port.is_none_or(|p| u64::from(c.local_port) == p))
            .filter(|c| pid.is_none_or(|p| u64::from(c.pid) == p))
            .filter(|c| !listening || c.remote.is_none())
            .collect();
        items.sort_by_key(|c| (c.local_port, c.pid));
        let mut out = page("connections", &items, args, 50, 500, |c| {
            let owner = c
                .process_key
                .and_then(|key| snapshot.processes.iter().find(|p| p.key == key));
            let mut row = Row::default();
            row.set("protocol", c.protocol.to_string())
                .set("local_address", c.local_address.to_string())
                .set("local_port", c.local_port)
                .set("state", i18n::relabel_port_state(&c.state).into_owned())
                .set("pid", c.pid);
            if let Some(container) = &c.container {
                row.set("container", container.to_string());
            }
            match &c.remote {
                Some((address, port)) => row
                    .set("remote_address", address.to_string())
                    .set("remote_port", *port),
                None => row
                    .set("remote_address", Value::Null)
                    .set("remote_port", Value::Null),
            };
            match owner {
                Some(p) => row
                    .set("created_filetime", p.key.created.to_string())
                    .set("name", p.info.display_name().into_owned()),
                None => {
                    let why = Value::from(t!(ai::reply::owner_gone));
                    row.unavailable.insert("name".into(), why.clone());
                    row.unavailable.insert("created_filetime".into(), why);
                    row.set("created_filetime", Value::Null)
                        .set("name", Value::Null)
                }
            };
            row.done()
        });
        out.insert("complete".into(), sample.complete.into());
        Ok(out.into())
    }

    fn who_locks(&self, args: &Map<String, Value>) -> Reply {
        let given = word(args, "path").unwrap_or_default().to_owned();
        // 只收本機與已對應的磁碟：網路路徑一開就會連到那台伺服器，所以碰之前先擋。
        let path = given.replace('/', r"\");
        if !on_a_drive(path.strip_prefix(r"\\?\").unwrap_or(&path)) {
            if path.starts_with(r"\\") {
                return Err(fail(Code::BadRequest, t!(ai::reply::path_not_local)));
            }
            return Err(fail(Code::BadRequest, t!(ai::reply::path_not_full)));
        }
        let (mut query, snapshot) = {
            let (_backend, snapshot) = self.backend()?;
            let query = ask_source(&*self.source, &self.stopped, |s| s.file_user_query())?;
            (query, snapshot)
        };
        let (send, done) = mpsc::sync_channel(1);
        let asked = path.clone();
        let lang = i18n::lang();
        // 檔案在不在也在這條執行緒看：磁碟沒回應時不拖住回覆。
        thread::spawn(move || {
            let _lang = i18n::pin(lang);
            let found = Path::new(&asked).exists().then(|| query(&asked));
            let _ = send.send(found);
        });
        let users = match receive(&self.stopped, &done, FILE_WAIT) {
            Some(Some(Ok(users))) => users,
            Some(None) => return Err(fail(Code::NotFound, t!(ai::reply::no_file))),
            Some(Some(Err(why))) => {
                return Err(fail(Code::Failed, t!(ai::reply::lookup_failed(&why))));
            }
            None => return Err(fail(Code::Busy, t!(ai::reply::lookup_timed_out))),
        };
        let rows: Vec<Value> = users
            .iter()
            .map(|u| {
                let name = snapshot
                    .processes
                    .iter()
                    .find(|p| p.key == u.key)
                    .map_or_else(
                        || u.name.to_string(),
                        |p| p.info.display_name().into_owned(),
                    );
                json!({
                    "pid": u.key.pid,
                    "created_filetime": u.key.created.to_string(),
                    "name": name,
                    "status": match u.status {
                        FileUserStatus::Active => "active",
                        FileUserStatus::Ended => "ended",
                        FileUserStatus::Unverified => "unverified",
                    },
                })
            })
            .collect();
        Ok(json!({"path": given, "processes": rows}))
    }

    /// 背景才查得到的清單：還在讀就等一下。
    fn wait_list<T: Send + 'static>(
        &self,
        what: fn() -> &'static str,
        read: fn(&mut dyn Source) -> Reading<T>,
    ) -> Result<T, Answer> {
        // 服務與啟動項目的「執行中」要先有程序清單。
        let (_backend, _) = self.backend()?;
        let started = Instant::now();
        loop {
            match ask_source(&*self.source, &self.stopped, read)? {
                Reading::Value(value) => return Ok(value),
                Reading::Loading if started.elapsed() < LIST_WAIT => {
                    nap(&self.stopped, Duration::from_millis(100))?;
                }
                Reading::Loading => {
                    return Err(refuse(Code::Busy, || t!(win::ai::still_reading(what()))));
                }
                other => {
                    return Err(refuse(Code::Failed, || {
                        let why = other.reason().unwrap_or(t!(win::ai::unavailable));
                        t!(win::ai::cant_read(what(), why))
                    }));
                }
            }
        }
    }

    fn services(&self, args: &Map<String, Value>) -> Reply {
        let list = self.wait_list(|| t!(win::ai::service_list), |s| s.services())?;
        let query = Query::new(word(args, "filter").unwrap_or(""));
        let state = word(args, "state");
        let found: Vec<_> = list
            .iter()
            .filter(|s| query.matches_texts(&[&s.name, &s.description, &s.group]))
            .filter(|s| match state {
                Some("running") => s.state == ServiceState::Running,
                Some("stopped") => s.state == ServiceState::Stopped,
                _ => true,
            })
            .collect();
        // 只找到一個時附上它最近的停止與當掉。
        let events = match found[..] {
            [only] => self
                .actions
                .service_events(&only.name, &only.description)
                .wait_timeout(HARDWARE_WAIT)
                .and_then(Result::ok)
                .flatten(),
            _ => None,
        };
        let mut out: Value = page("services", &found, args, 50, 500, |s| service_value(s)).into();
        if let Some(events) = events {
            out["events_last_30_days"] = events
                .iter()
                .map(|e| json!({"at": e.at, "what": e.what}))
                .collect::<Vec<_>>()
                .into();
        }
        Ok(out)
    }

    fn startup_items(&self) -> Result<Vec<StartupItem>, Answer> {
        let sample = self.wait_list(|| t!(win::ai::startup_list), |s| s.startup_sample())?;
        Ok(sample.items)
    }

    fn startup(&self, args: &Map<String, Value>) -> Reply {
        let items = self.startup_items()?;
        let query = Query::new(word(args, "filter").unwrap_or(""));
        let shared = self.allowed().commands;
        let found: Vec<_> = items
            .iter()
            .filter(|item| {
                let publisher = item.publisher.get().map_or("", |p| p);
                let command = item
                    .command_line
                    .get()
                    .filter(|_| shared)
                    .map_or_else(String::new, |c| redact(c));
                let entry = item.source.entry_name();
                query.matches_texts(&[&item.name, publisher, &command, entry])
            })
            .collect();
        Ok(page("items", &found, args, 50, 500, |item| {
            let mut row = Row::default();
            row.set("source", item.source.key().to_string())
                .set("name", item.name.to_string())
                .set("enabled", item.enabled)
                .set("kind", i18n::relabel_startup_kind(&item.kind).into_owned())
                .set("running", item.running)
                .read("signature", &item.signature.map(signature_name))
                .text("publisher", &item.publisher);
            if shared {
                row.text("command_line", &redacted(&item.command_line));
            } else {
                row.missing("command_line", t!(win::ai::not_shared));
            }
            row.read(
                "impact",
                &item.impact.map(|i| {
                    match i {
                        StartupImpact::None => "none",
                        StartupImpact::NotMeasured => "not_measured",
                        StartupImpact::Low => "low",
                        StartupImpact::Medium => "medium",
                        StartupImpact::High => "high",
                    }
                    .to_owned()
                }),
            )
            .read("startup_disk_bytes", &item.disk_bytes)
            .read("startup_cpu_ms", &item.cpu_ms);
            // 有權限也要使用者按了才會讀。
            for (name, unread) in [
                ("impact", matches!(item.impact, Reading::NeedsAdmin)),
                (
                    "startup_disk_bytes",
                    matches!(item.disk_bytes, Reading::NeedsAdmin),
                ),
                ("startup_cpu_ms", matches!(item.cpu_ms, Reading::NeedsAdmin)),
            ] {
                if unread {
                    let why = t!(ai::reply::impact_not_read);
                    row.unavailable.insert(name.into(), why.into());
                }
            }
            row.done()
        })
        .into())
    }

    fn process_action(&self, tool: &'static str, args: &Map<String, Value>) -> Reply {
        let snapshot = self.snapshot()?;
        let pid = number(args, "pid").unwrap_or_default();
        let created = word(args, "created_filetime").unwrap_or_default();
        let process = find_process(&snapshot, pid, Some(created))?;
        let key = process.key;
        // 角色名稱照「組這句話當下」的語言，不能先在這裡（中文）組好。
        let name = || i18n::relabel_program(&process.info.display_name()).into_owned();
        let (action, what) = if tool == "end_process" {
            (
                Action::EndProcess { key },
                Localized::new(|| t!(win::ai::end(&name(), pid))),
            )
        } else {
            let wanted = word(args, "priority").unwrap_or_default();
            let priority = priority_from(wanted)
                .ok_or_else(|| refuse(Code::BadRequest, || t!(win::ai::bad_priority).to_owned()))?;
            (
                Action::SetPriority { key, priority },
                Localized::new(|| t!(win::ai::priority(&name(), pid, priority.label()))),
            )
        };
        // 確認窗是給使用者看的。
        let needs_user = {
            let _screen = on_screen();
            warning(&action, Some(&process.info)).filter(|w| w.default_cancel)
        };
        Ok(self.run(tool, what, action, needs_user))
    }

    fn service_control(&self, args: &Map<String, Value>) -> Reply {
        let wanted = word(args, "name").unwrap_or_default();
        let list = self.wait_list(|| t!(win::ai::service_list), |s| s.services())?;
        let Some(service) = list.iter().find(|s| s.name.eq_ignore_ascii_case(wanted)) else {
            return Err(refuse(Code::NotFound, || t!(win::ai::no_service(wanted))));
        };
        let op = match word(args, "op") {
            Some("start") => ServiceOp::Start,
            Some("stop") => ServiceOp::Stop,
            _ => ServiceOp::Restart,
        };
        let name = service.name.to_string();
        let what = Localized::new(|| match op {
            ServiceOp::Start => t!(win::ai::start_service(&name)),
            ServiceOp::Stop => t!(win::ai::stop_service(&name)),
            ServiceOp::Restart => t!(win::ai::restart_service(&name)),
        });
        Ok(self.run("service_control", what, Action::Service { name, op }, None))
    }

    fn startup_set(&self, args: &Map<String, Value>) -> Reply {
        let source = word(args, "source").unwrap_or_default();
        let name = word(args, "name").unwrap_or_default();
        let enable = args.get("enabled").and_then(Value::as_bool) == Some(true);
        let items = self.startup_items()?;
        let found = items.iter().find(|i| &*i.source.key() == source);
        let Some(item) = found.filter(|i| &*i.name == name) else {
            return Err(refuse(Code::NotFound, || {
                t!(win::ai::no_startup_item).to_owned()
            }));
        };
        let what = Localized::new(|| {
            if enable {
                t!(win::ai::enable_startup(name))
            } else {
                t!(win::ai::disable_startup(name))
            }
        });
        let action = Action::Startup {
            source: item.source.clone(),
            enable,
        };
        Ok(self.run("startup_set", what, action, None))
    }

    /// 開始一個動作（或等使用者確認），回工作的狀態。
    fn run(
        &self,
        tool: &'static str,
        what: Localized,
        action: Action,
        confirm: Option<tm_core::action::Warning>,
    ) -> Value {
        let mut jobs = lock(&self.jobs);
        self.advance(&mut jobs);
        // 同一件事還沒做完：回同一個工作，不重複跳視窗。
        if let Some(job) = jobs
            .list
            .iter()
            .find(|j| j.action == action && j.unfinished())
        {
            return job.value();
        }
        if self.stopped() {
            return Value::Null;
        }
        jobs.next += 1;
        let id = jobs.next;
        // 查清單可能花了幾秒：動手前再看一次有沒有被關掉。
        if let Some(why) = self.blocked(tool) {
            let shown = what.pick(i18n::screen());
            let message = why.pick(i18n::screen());
            self.record(tool, shown, "not_allowed", Some(message), "not_asked");
            return json!({"status": NOT_ALLOWED, "message": why.to_string()});
        }
        // 本來就要確認的照原本的問法，不問第二次。
        let shown = what.pick(i18n::screen()).to_owned();
        let asks = confirm.is_none();
        let confirm = confirm.or_else(|| {
            self.asks_first().then(|| {
                let _screen = on_screen();
                tm_core::action::Warning {
                    title: t!(win::ai::request_title(&shown)),
                    body: t!(win::ai::ask_body).into(),
                    confirm: t!(win::ai::allow),
                    default_cancel: true,
                }
            })
        });
        let state = match &confirm {
            Some(_) => JobState::Confirm(Instant::now()),
            None => JobState::Running(self.actions.perform(action.clone())),
        };
        jobs.list.push(Job {
            id,
            tool,
            what,
            action,
            state,
            confirmation: "not_asked",
            task: current_task(),
        });
        if jobs.list.len() > JOBS
            && let Some(at) = jobs.list.iter().position(|j| !j.unfinished())
        {
            jobs.list.remove(at);
        }
        drop(jobs);
        if let Some(warning) = confirm {
            (self.events)(Event::Confirm {
                job: id,
                what: shown,
                title: warning.title,
                body: warning.body,
                confirm: warning.confirm,
                asks,
            });
            return self.wait_job(id);
        }
        let value = self.wait_job(id);
        let jobs = lock(&self.jobs);
        if let Some(job) = jobs.list.iter().find(|j| j.id == id)
            && matches!(job.state, JobState::Running(_))
        {
            emit_state(
                &self.events,
                Some(id),
                job.what.pick(i18n::screen()),
                ActionState::Waiting,
            );
        }
        value
    }

    /// 做得快的直接回結果。等的時候不佔著鎖，畫面那邊不會跟著卡住。
    fn wait_job(&self, id: u64) -> Value {
        let started = Instant::now();
        loop {
            let mut jobs = lock(&self.jobs);
            self.advance(&mut jobs);
            let Some(job) = jobs.list.iter().find(|j| j.id == id) else {
                return Value::Null;
            };
            if !matches!(job.state, JobState::Running(_)) || started.elapsed() >= self.action_wait {
                return job.value();
            }
            drop(jobs);
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn finish(
        &self,
        id: u64,
        tool: &str,
        confirmation: &str,
        task: Option<&str>,
        what: &Localized,
        action: &Action,
        result: Result<Done, ActionError>,
    ) -> JobState {
        // 做過動作後清單舊了；同一毫秒取的也不算。
        self.changed_at.fetch_max(now_ms() + 1, Ordering::SeqCst);
        let _screen = on_screen();
        let shown = match &result {
            Ok(_) => {
                self.source.applied(action);
                (self.events)(Event::Done(action.clone()));
                ActionState::Done
            }
            Err(error) => {
                if action.may_be_half_done(error) {
                    self.source.applied(action);
                }
                ActionState::Failed(action_failure(error).1)
            }
        };
        let (outcome, message) = match &result {
            Ok(_) => ("done", None),
            Err(error @ ActionError::Cancelled) => ("cancelled", Some(action_failure(error).1)),
            Err(error) => ("failed", Some(action_failure(error).1)),
        };
        let target = what.pick(i18n::screen());
        self.record_as(
            tool,
            target,
            outcome,
            message.as_deref(),
            confirmation,
            task,
        );
        emit_state(&self.events, Some(id), target, shown);
        JobState::Finished(result)
    }

    /// 收做完的、讓等太久的確認過期。
    fn advance(&self, jobs: &mut Jobs) {
        for job in &mut jobs.list {
            // 等確認的時候使用者把這一類關掉了：不用等他按，直接收掉。
            if matches!(job.state, JobState::Confirm(_))
                && let Some(why) = self.blocked(job.tool)
            {
                let _screen = on_screen();
                let message = why.pick(i18n::screen()).to_owned();
                self.record_job(job, "not_allowed", Some(&message));
                let shown = ActionState::Failed(message);
                job.state = JobState::NotAllowed(why);
                emit_state(
                    &self.events,
                    Some(job.id),
                    job.what.pick(i18n::screen()),
                    shown,
                );
                continue;
            }
            match &mut job.state {
                JobState::Confirm(since) if since.elapsed() >= self.confirm_wait => {
                    job.state = JobState::Finished(Err(ActionError::Cancelled));
                    let _screen = on_screen();
                    let why = t!(win::ai::no_reply).to_owned();
                    job.confirmation = "no_reply";
                    self.record_job(job, "timeout", Some(&why));
                    emit_state(
                        &self.events,
                        Some(job.id),
                        job.what.pick(i18n::screen()),
                        ActionState::Failed(why),
                    );
                }
                JobState::Running(pending) => {
                    if let Some(result) = pending.try_take() {
                        job.state = self.finish(
                            job.id,
                            job.tool,
                            job.confirmation,
                            job.task.as_deref(),
                            &job.what,
                            &job.action,
                            result,
                        );
                    }
                }
                _ => {}
            }
        }
    }

    fn job(&self, args: &Map<String, Value>) -> Reply {
        let id = number(args, "id").unwrap_or_default();
        let mut jobs = lock(&self.jobs);
        self.advance(&mut jobs);
        jobs.list
            .iter()
            .find(|j| j.id == id)
            .map(Job::value)
            .ok_or_else(|| fail(Code::NotFound, t!(ai::reply::no_job(id))))
    }
}

/// 中文照紀錄裡寫下的句子；其他語言照紀錄的種類與數值重組（舊版寫的只有中文句子）。
fn alert_text(past: &tm_core::alert::Past) -> String {
    match i18n::lang() {
        Lang::Zh => past.text.clone(),
        Lang::En => past.line(),
    }
}

fn service_value(s: &tm_core::Service) -> Value {
    let state = match s.state {
        ServiceState::Running => "running",
        ServiceState::Stopped => "stopped",
        ServiceState::Starting => "starting",
        ServiceState::Stopping => "stopping",
        ServiceState::Continuing => "continuing",
        ServiceState::Pausing => "pausing",
        ServiceState::Paused => "paused",
    };
    let mut row = Row::default();
    row.set("name", s.name.to_string())
        .set("description", s.description.to_string())
        .set("group", s.group.to_string())
        .set("state", state);
    // 沒有在跑的服務就是沒有 PID，不是查不到。
    row.set("pid", s.pid.map_or(Value::Null, Value::from)).set(
        "created_filetime",
        s.process_key
            .map_or(Value::Null, |k| k.created.to_string().into()),
    );
    row.done()
}

fn read_failed(error: std::io::Error) -> Answer {
    fail(
        Code::Failed,
        t!(ai::reply::history_unreadable(&error.to_string())),
    )
}

/// 秒級的一點轉成跟每分鐘紀錄一樣的形狀。
fn point_value(record: &Minute) -> Value {
    let mut row = Row::default();
    row.set("at_unix_ms", record.at_ms)
        .set("samples", record.samples);
    let values = [
        ("cpu_percent", record.cpu_percent),
        ("memory_in_use_bytes", record.memory_in_use_bytes),
        (
            "disk_read_bytes_per_second",
            record.disk_read_bytes_per_second,
        ),
        (
            "disk_write_bytes_per_second",
            record.disk_write_bytes_per_second,
        ),
        (
            "network_send_bits_per_second",
            record.network_send_bits_per_second,
        ),
        (
            "network_receive_bits_per_second",
            record.network_receive_bits_per_second,
        ),
        ("gpu_percent", record.gpu_percent),
    ];
    for (name, value) in values {
        let value = value.map(|v| (v * 10.0).round() / 10.0);
        row.read(name, &value.map_or(Reading::Unsupported, Reading::Value));
        if value.is_none() {
            row.unavailable
                .insert(name.to_owned(), t!(ai::reply::not_read_then).into());
        }
    }
    let programs = |list: &[Program], key: &str| -> Vec<Value> {
        list.iter()
            .map(|p| {
                let name = i18n::relabel_program(&p.name);
                json!({"name": name, key: (p.value * 10.0).round() / 10.0})
            })
            .collect()
    };
    row.set("top_cpu", programs(&record.top_cpu, "cpu_percent"))
        .set("top_memory", programs(&record.top_memory, "memory_bytes"));
    for (name, list, key) in [
        ("top_disk", &record.top_disk, "bytes_per_second"),
        ("top_network", &record.top_network, "bits_per_second"),
        ("top_gpu", &record.top_gpu, "gpu_percent"),
    ] {
        match list {
            Some(list) => row.set(name, programs(list, key)),
            None => row.missing(name, t!(ai::reply::not_recorded_then)),
        };
    }
    row.done()
}

fn history_at(near: Option<Minute>, folder: Option<&Path>, at: u64) -> Reply {
    let mut warning = None;
    let record = match (near, folder) {
        (Some(record), _) => Some(record),
        (None, Some(folder)) => {
            let from = at.saturating_sub(daylog::MINUTE_MS - 1);
            let (found, problem) = daylog::read(folder, from, at).map_err(read_failed)?;
            warning = problem;
            found.into_iter().last()
        }
        (None, None) => None,
    };
    let mut out = match record {
        Some(record) => json!({"point": point_value(&record)}),
        None => json!({
            "point": null,
            "reason": t!(ai::reply::no_record_then),
        }),
    };
    if let Some(warning) = warning {
        out["warning"] = warning.into();
    }
    Ok(out)
}
/// 資安提醒那份紀錄（在事件紀錄旁邊）；沒有或讀不到就是什麼都沒查過的空紀錄。
fn security_book(log: Option<&Path>) -> Book {
    log.and_then(|log| Book::read(&log.with_file_name(tm_core::security::FILE_NAME)))
        .unwrap_or_default()
}
