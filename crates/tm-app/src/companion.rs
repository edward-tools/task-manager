//! 不碰畫面的兩件背景事：跨日歷史，與「AI 連線」的管道服務。
//!
//! 主視窗每次取樣叫一次 [`Companion::publish`]。之後要接的地方：
//! - 記錄者角色：`publish` 的 `recording`（現在固定給 `true`）改給「這個視窗是不是記錄者」。
//! - 「AI 連線」開關：改 `settings.ai_connection` 之後呼叫 [`Companion::set_ai`]。
//! - 「AI 要求」標示與確認框：取 [`Companion::take_events`]，按完呼叫 [`Companion::answer`]。

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use tm_ai::feed::Feed;
use tm_ai::server::Server;
use tm_ai::service::{Config, Event, Service};
use tm_core::Snapshot;
use tm_core::action::Actions;
use tm_core::alert::Record;
use tm_core::curves::Curves;
use tm_core::daylog::{self, Recorder};
use tm_core::history::History;
use tm_core::i18n::Localized;
use tm_core::settings::AiAllow;

/// 還沒被畫面拿走的事最多留幾件。
const EVENTS: usize = 200;
/// 開不起來（另一個視窗正在服務）多久再試一次。
const RETRY: Duration = Duration::from_secs(5);
/// 測試用：管道改叫這個名稱（示範資料或偵錯版才看）。示範資料配的是假動作。
const PIPE_VARIABLE: &str = "TM_AI_PIPE";

/// 「AI 連線」打開之後，這個視窗的狀況。
#[derive(Clone, Debug, PartialEq)]
pub enum AiState {
    /// 由這個視窗服務 AI 工具。
    Serving,
    /// 剛關掉又打開：舊的管道還在收，收完就接回來。
    Restarting,
    /// 另一個工作管理員視窗正在服務。
    OtherWindow,
    /// 管道開不起來。
    Failed(String),
    /// 示範資料或不存設定：不開管道。
    Unavailable,
}

pub struct Companion {
    /// 示範資料或不存設定時是 `None`：什麼都不記、也不開管道。
    history_dir: Option<PathBuf>,
    config_dir: Option<PathBuf>,
    recorder: Option<Recorder>,
    actions: Arc<dyn Actions>,
    /// 畫面那套取樣；接上之前不開管道。
    feed: Option<Arc<dyn Feed>>,
    server: Option<Server>,
    /// 關掉的管道還在背景收尾（名稱的記號還沒放掉）。
    closing: Arc<AtomicBool>,
    next_try: Option<Instant>,
    events: Arc<Mutex<VecDeque<Event>>>,
    /// 有新的事就叫醒畫面（暫停更新時沒有取樣可以搭便車）。
    wake: (async_channel::Sender<()>, async_channel::Receiver<()>),
    /// 測試改用別的管道名稱。
    pipe: Option<String>,
    problem: Option<String>,
    /// 單一程式的曲線。畫面記、AI 服務讀，同一份。
    pub curves: Arc<Mutex<Curves>>,
    ask_first: bool,
    allow: AiAllow,
    /// 畫面上的「為什麼慢」那一行與還列著的提醒。
    screen: (Option<Localized>, Vec<Record>),
}

impl Companion {
    pub fn new(config_dir: Option<&Path>, demo: bool, actions: Arc<dyn Actions>) -> Self {
        let pipe = std::env::var(PIPE_VARIABLE)
            .ok()
            .filter(|_| demo || cfg!(debug_assertions));
        let history_dir = config_dir
            .filter(|_| !demo || pipe.is_some())
            .map(daylog::folder_in);
        Self {
            recorder: history_dir.clone().filter(|_| !demo).map(Recorder::new),
            history_dir,
            config_dir: config_dir.map(Path::to_path_buf),
            actions: actions.for_ai().unwrap_or(actions),
            feed: None,
            server: None,
            closing: Arc::default(),
            next_try: None,
            events: Arc::default(),
            wake: async_channel::bounded(1),
            pipe,
            problem: None,
            curves: Arc::default(),
            ask_first: false,
            allow: AiAllow::ALL,
            screen: Default::default(),
        }
    }

    /// AI 查到的就是畫面這套取樣的結果。
    pub fn use_feed(&mut self, feed: Arc<dyn Feed>) {
        self.feed = Some(feed);
    }

    #[doc(hidden)]
    pub fn use_pipe(&mut self, name: String) {
        self.pipe = Some(name);
    }

    /// 「AI 連線」的唯一開關。重複叫沒關係。打開時把手上最近 30 分鐘的紀錄一起給它。
    pub fn set_ai(&mut self, on: bool, history: &History) {
        if !on {
            self.stop_ai();
            return;
        }
        let (Some(history_dir), Some(feed)) = (self.history_dir.clone(), self.feed.clone()) else {
            return;
        };
        // 收尾中去開會被自己的舊管道擋住，誤以為是別的視窗。
        if self.closing.load(Ordering::SeqCst) {
            return;
        }
        if self.server.is_some() || self.next_try.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let events = self.events.clone();
        let wake = self.wake.0.clone();
        let service = Service::new(Config {
            source: feed,
            actions: self.actions.clone(),
            history_dir: Some(history_dir),
            events: Box::new(move |event| {
                let mut events = events.lock().unwrap_or_else(PoisonError::into_inner);
                if events.len() == EVENTS {
                    events.pop_front();
                }
                events.push_back(event);
                let _ = wake.try_send(());
            }),
        });
        service.publish(history);
        service.share_curves(self.curves.clone());
        if let Some(dir) = &self.config_dir {
            service.log_to(dir.join(tm_core::ailog::FILE_NAME));
        }
        service.set_ask_first(self.ask_first);
        service.set_allow(self.allow);
        service.set_screen(self.screen.0.clone(), self.screen.1.clone());
        if let Some(dir) = &self.config_dir {
            let store = tm_core::settings::Store::new(dir);
            service.also_ask_first(move || store.asks_first());
            let store = tm_core::settings::Store::new(dir);
            service.also_allow(move || store.ai_allow());
        }
        match Server::start(Arc::new(service), self.pipe.as_deref()) {
            Ok(Some(server)) => {
                self.server = Some(server);
                self.next_try = None;
                self.problem = None;
            }
            // 另一個視窗在服務，或暫時開不起來：之後再試。
            other => {
                self.problem = other.err();
                self.next_try = Some(Instant::now() + RETRY);
            }
        }
    }

    /// 立刻不再做事；關管道、等連線執行緒結束放背景，畫面不卡。
    fn stop_ai(&mut self) {
        self.next_try = None;
        self.problem = None;
        if let Some(server) = self.server.take() {
            server.service().stop();
            self.closing.store(true, Ordering::SeqCst);
            let (closing, wake) = (self.closing.clone(), self.wake.0.clone());
            thread::spawn(move || {
                drop(server);
                closing.store(false, Ordering::SeqCst);
                // 開關又打開了的話，畫面醒來接回去。
                let _ = wake.try_send(());
            });
        }
        // 還沒拿走的要求跟著作廢（新的服務工作編號從頭算）。
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    /// 開關開著時的狀況。
    pub fn ai_state(&self) -> AiState {
        if self.server.is_some() {
            AiState::Serving
        } else if self.history_dir.is_none() || self.feed.is_none() {
            AiState::Unavailable
        } else if let Some(problem) = &self.problem {
            AiState::Failed(problem.clone())
        } else if self.next_try.is_some() {
            // 真的試過、名稱被占著才算。
            AiState::OtherWindow
        } else {
            AiState::Restarting
        }
    }

    /// 有新的事時收得到一個訊號。
    pub fn woken(&self) -> async_channel::Receiver<()> {
        self.wake.1.clone()
    }

    /// 收做完的動作、讓過期的確認過期；回傳還有沒有沒做完的。
    pub fn poll(&mut self) -> bool {
        self.server
            .as_ref()
            .is_some_and(|server| server.service().poll())
    }

    /// 這個視窗正在服務 AI。
    pub fn serving_ai(&self) -> bool {
        self.server.is_some()
    }

    /// `history`：已經放進這一筆的最近 30 分鐘；`recording`：這個視窗是不是跨日歷史的
    /// 記錄者；`ai`：「AI 連線」開著。
    /// 「AI 要改東西時先問我」；開關或管道重開後都要再給一次。
    pub fn set_ask_first(&mut self, ask: bool) {
        self.ask_first = ask;
        if let Some(server) = &self.server {
            server.service().set_ask_first(ask);
        }
    }

    /// 「AI 可以做哪些事」；跟上面一樣，管道重開後要再給一次。
    pub fn set_allow(&mut self, allow: AiAllow) {
        self.allow = allow;
        if let Some(server) = &self.server {
            server.service().set_allow(allow);
        }
    }

    /// AI 的 `overview` 要講的跟畫面一樣。
    pub fn set_screen(&mut self, slow: Option<Localized>, alerts: Vec<Record>) {
        if let Some(server) = &self.server {
            server.service().set_screen(slow.clone(), alerts.clone());
        }
        self.screen = (slow, alerts);
    }

    pub fn publish(&mut self, snapshot: &Snapshot, history: &History, recording: bool, ai: bool) {
        if let Some(recorder) = &mut self.recorder {
            recorder.push(snapshot, recording);
        }
        self.set_ai(ai, history);
        if let Some(server) = &self.server {
            server.service().publish(history);
        }
    }

    /// 跨日歷史有話要告訴使用者（壞檔改名、寫不進去）。
    pub fn take_warning(&mut self) -> Option<String> {
        self.recorder.as_mut()?.take_warning()
    }

    /// 交接記錄者（關視窗、暫停、重新開啟）：把完整的分鐘寫完。
    pub fn hand_over(&mut self) {
        if let Some(recorder) = &mut self.recorder {
            recorder.hand_over();
        }
    }

    /// 正在暫停的話，從什麼時候起。
    pub fn paused_from(&self) -> Option<u64> {
        self.recorder.as_ref()?.paused_from()
    }

    /// 使用者暫停紀錄。
    pub fn pause(&mut self, at_ms: u64) {
        if let Some(recorder) = &mut self.recorder {
            recorder.pause(at_ms);
        }
    }

    /// 暫停結束（恢復紀錄，或程式要關了）。
    pub fn resume(&mut self, at_ms: u64) {
        if let Some(recorder) = &mut self.recorder {
            recorder.resume(at_ms);
        }
    }

    pub fn take_events(&mut self) -> Vec<Event> {
        let mut events = self.events.lock().unwrap_or_else(PoisonError::into_inner);
        events.drain(..).collect()
    }

    pub fn answer(&mut self, job: u64, allow: bool) {
        if let Some(server) = &self.server {
            server.service().answer(job, allow);
        }
    }
}

/// 關視窗時不在畫面執行緒等連線收尾。
impl Drop for Companion {
    fn drop(&mut self) {
        self.stop_ai();
    }
}
