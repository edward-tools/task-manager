//! 背景取樣，以及與取樣分開執行的檔案占用查詢。

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender, TryRecvError};
use std::time::{Duration, Instant};

use tm_ai::feed::{Feed, Job, Latest, Shot};
use tm_core::action::Action;
use tm_core::history::{History, SPAN_MS};
use tm_core::settings::UpdateSpeed;
use tm_core::source::{FileUserQuery, Readings, Watch};
use tm_core::t;
use tm_core::{FileUser, Reading, Snapshot, Source, SourceView};

use super::lists::ListData;
use super::{Page, now_ms};
use crate::DataSource;

pub(super) enum Request {
    Show(Page, u64),
    Refresh(u64),
    Speed(UpdateSpeed),
    /// 一個動作做完了：清單馬上重讀。
    Applied(Action),
    /// 畫面正在看什麼（Wi-Fi 之類只在看的時候才查）。
    View(SourceView),
    /// 「AI 留下的」裡按過「留著」的。
    Kept(Vec<tm_core::ProcessKey>),
    /// 畫面上看得到哪些硬體讀數（沒人看的不查）。
    Watch(tm_core::source::Watch),
    /// 查誰占用這個檔案。
    FileUsers(u64, String),
    CancelFileUsers,
    /// 看不到（最小化）時降低取樣頻率、不讀清單。
    Visible(bool),
    /// 小視窗開著：看不到主視窗也照畫面的速度取樣，但不讀清單。
    Mini(bool),
    /// AI 服務要資料（「AI 連線」關著時不會有）。
    Ai(Ask),
}

pub(super) enum Ask {
    Latest(SyncSender<Option<Shot>>),
    /// 要一份時間不早於這個的。
    Sample(u64, SyncSender<Option<Shot>>),
    Run(Job),
}

/// AI 那邊最多等這麼久（取樣執行緒忙著建立資料來源之類）。
const ASK_WAIT: Duration = Duration::from_secs(10);

/// 讓 AI 服務用畫面這套取樣。
struct Shared(Sender<Request>);

impl Shared {
    fn ask(&self, ask: impl FnOnce(SyncSender<Option<Shot>>) -> Ask) -> Option<Shot> {
        let (send, receive) = mpsc::sync_channel(1);
        self.0.send(Request::Ai(ask(send))).ok()?;
        receive.recv_timeout(ASK_WAIT).ok().flatten()
    }
}

impl Feed for Shared {
    fn latest(&self) -> Option<Shot> {
        self.ask(Ask::Latest)
    }

    fn sample(&self, not_before: u64) -> Option<Shot> {
        self.ask(|reply| Ask::Sample(not_before, reply))
    }

    fn run(&self, job: Job) {
        let _ = self.0.send(Request::Ai(Ask::Run(job)));
    }

    /// 跟畫面上自己做完動作走同一條路。
    fn applied(&self, action: &Action) {
        let _ = self.0.send(Request::Applied(action.clone()));
    }
}

pub(super) fn feed(requests: Sender<Request>) -> Arc<dyn Feed> {
    Arc::new(Shared(requests))
}

/// 兩次讀計數器至少隔這麼久（最快的更新速度），太近 CPU% 與速率會失真。
/// 只有這個執行緒讀計數器，所以在這裡擋就夠了：不到時間的要求先記著，到了一次給。
const MIN_GAP: Duration = Duration::from_millis(500);
/// 看不到時的取樣間隔。要比歷史的斷線門檻（10 秒）短。
const HIDDEN_MS: u64 = 4_000;
/// 不必每秒重讀的清單（服務、啟動、使用者、歷程）。
const LIST_EVERY: Duration = Duration::from_secs(5);
/// 背景查詢還沒回來的清單多久再問一次。
const LOADING_EVERY: Duration = Duration::from_secs(1);

pub(super) enum Response {
    History(History),
    Snapshot(Arc<Snapshot>),
    /// 暫停更新時查到的溫度與剩餘空間：只補畫面上那一份（照 `at_ms` 認），圖不動。
    Readings(u64, Readings),
    List(u64, ListData),
    FileUsers(u64, String, Result<Vec<FileUser>, String>),
}

type FileResult = Result<Vec<FileUser>, String>;
const FILE_TIMEOUT: Duration = Duration::from_secs(10);
const FILE_POLL: Duration = Duration::from_millis(100);

#[derive(Default)]
struct FileQueries {
    wanted: Option<(u64, String, Instant)>,
    running: Option<(u64, Receiver<(Instant, FileResult)>)>,
}

impl FileQueries {
    fn update(&mut self, source: &dyn Source) -> Option<Response> {
        if let Some((id, result)) = &self.running {
            let result = match result.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Disconnected) => Some((
                    Instant::now(),
                    Err(t!(perf::file_users::interrupted).into()),
                )),
                Err(TryRecvError::Empty) => None,
            };
            if let Some((done, result)) = result {
                let id = *id;
                self.running = None;
                if self
                    .wanted
                    .as_ref()
                    .is_some_and(|(wanted, _, _)| *wanted == id)
                {
                    let (_, path, start) = self.wanted.take().unwrap();
                    let result = if done.duration_since(start) < FILE_TIMEOUT {
                        result
                    } else {
                        Err(t!(perf::file_users::timed_out).into())
                    };
                    return Some(Response::FileUsers(id, path, result));
                }
            }
        }

        let (id, path, start) = self.wanted.as_ref()?;
        if start.elapsed() >= FILE_TIMEOUT {
            let (id, path, _) = self.wanted.take().unwrap();
            return Some(Response::FileUsers(
                id,
                path,
                Err(t!(perf::file_users::timed_out).into()),
            ));
        }
        if self.running.is_none() {
            let mut query: FileUserQuery = source.file_user_query();
            let path = path.clone();
            let (send, recv) = mpsc::sync_channel(1);
            std::thread::spawn(move || {
                let result = query(&path);
                let _ = send.send((Instant::now(), result));
            });
            self.running = Some((*id, recv));
        }
        None
    }
}

pub(super) fn start(
    source: DataSource,
    prefill: u64,
    page: Page,
    speed: UpdateSpeed,
    periodic: bool,
) -> (Sender<Request>, async_channel::Receiver<Response>) {
    let (sender, requests) = mpsc::channel();
    let (responses, receiver) = async_channel::bounded(4);
    std::thread::spawn(move || {
        let source: Box<dyn Source> = match source {
            DataSource::Live(source) => source,
            DataSource::Deferred(build) => build(),
            DataSource::Demo(mut source) => {
                if prefill > 0 {
                    let mut history = History::default();
                    let now = now_ms();
                    for seconds in (1..=prefill.min(SPAN_MS / 1000)).rev() {
                        history.push(&source.snapshot(now.saturating_sub(seconds * 1000)));
                    }
                    if responses.send_blocking(Response::History(history)).is_err() {
                        return;
                    }
                }
                source
            }
        };
        run(source, page, speed, periodic, requests, responses);
    });
    (sender, receiver)
}

fn run(
    mut source: Box<dyn Source>,
    mut page: Page,
    mut speed: UpdateSpeed,
    periodic: bool,
    requests: Receiver<Request>,
    responses: async_channel::Sender<Response>,
) {
    let mut sample = true;
    let mut list = true;
    let mut pending = None;

    let mut visible = true;
    let mut mini = false;
    let mut listed = Instant::now();
    let mut sampled = Instant::now();
    let mut waiting = false;
    let mut list_revision = 0;
    let mut files = FileQueries::default();
    // 服務、啟動這類背景查的清單，動作後過一下再讀一次才看得到新狀態。
    let mut follow_up: Option<Instant> = None;
    let mut skipped_sample = false;
    // 暫停中的補查：要不要查、目前看得到什麼、畫面上那一份的時間。
    let mut readings = false;
    let mut watch = Watch::default();
    let mut shown_at = 0;
    // 跟畫面共用的那一份，不另外複製。
    let mut latest = Latest::default();
    // 上一次真的讀計數器的時間（不管有沒有送到畫面）。
    let mut read: Option<Instant> = None;
    // AI 要的資料比手上的新，等下一次讀。
    let mut asking: Vec<(u64, SyncSender<Option<Shot>>)> = Vec::new();
    // 哪一頁、哪一版的清單送過內容：重查中或逾時不用空的蓋掉它。
    let mut shown: Option<(Page, u64)> = None;
    loop {
        // 合併同一次取樣期間連按的切頁與手動更新。
        loop {
            match pending.take().map_or_else(|| requests.try_recv(), Ok) {
                Ok(Request::Show(next, revision)) => {
                    list_revision = revision;
                    if next != page {
                        source.cancel_startup();
                        waiting = false;
                        // 換頁進來的第一次照實顯示「讀取中」。
                        shown = None;
                    }
                    page = next;
                    list = true;
                }
                Ok(Request::Refresh(revision)) => {
                    list_revision = revision;
                    source.cancel_startup();
                    source.refresh();
                    sample = true;
                    list = true;
                }
                Ok(Request::Speed(next)) => speed = next,
                Ok(Request::Watch(next)) => {
                    watch = next;
                    readings = true;
                    source.set_watch(watch.clone());
                }
                Ok(Request::Kept(kept)) => {
                    source.set_ai_kept(kept);
                }
                Ok(Request::View(view)) => {
                    source.set_view(view);
                    sample = true;
                }
                Ok(Request::FileUsers(id, path)) => files.wanted = Some((id, path, Instant::now())),
                Ok(Request::CancelFileUsers) => files.wanted = None,
                Ok(Request::Visible(next)) => {
                    visible = next;
                    if visible {
                        sample = true;
                        list = true;
                    } else {
                        source.cancel_startup();
                    }
                }
                Ok(Request::Mini(open)) => {
                    mini = open;
                    sample |= open;
                }
                Ok(Request::Applied(action)) => {
                    source.applied(&action);
                    source.cancel_startup();
                    sample = true;
                    list = true;
                    follow_up = Some(Instant::now() + LOADING_EVERY);
                }
                Ok(Request::Ai(Ask::Latest(reply))) => {
                    let _ = reply.send(latest.get());
                }
                Ok(Request::Ai(Ask::Run(job))) => job(&mut *source),
                Ok(Request::Ai(Ask::Sample(not_before, reply))) => {
                    match latest.at_least(not_before) {
                        Some(shot) => {
                            let _ = reply.send(Some(shot));
                        }
                        None => asking.push((not_before, reply)),
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        // 畫面忙不過來時不塞在這裡，AI 的要求還要接。
        if !responses.is_full()
            && let Some(response) = files.update(&*source)
            && responses.send_blocking(response).is_err()
        {
            return;
        }
        // 下一次取樣照上次取樣算，不因為中間的切頁、點選而往後延。
        if !sample
            && periodic
            && interval(speed, visible || mini).is_some_and(|every| sampled.elapsed() >= every)
        {
            sample = true;
            // 連線每次都重讀，其他清單隔一陣子。
            list |=
                visible && (waiting || page == Page::Connections || listed.elapsed() >= LIST_EVERY);
        }
        if follow_up.is_some_and(|at| Instant::now() >= at) {
            follow_up = None;
            list = true;
        }
        // 還在讀的清單，暫停中也要接著問。
        list |= waiting && visible && listed.elapsed() >= LOADING_EVERY;
        list &= visible;
        // 螢幕關著就不取（下一個時間點再看）。
        let connections = list && page == Page::Connections;
        if (sample || list) && source.display_off() {
            skipped_sample |= sample || connections;
            if sample {
                sampled = Instant::now();
            }
            if list {
                listed = Instant::now();
                source.cancel_startup();
            }
            sample = false;
            list = false;
        }
        let ready = read.is_none_or(|at| at.elapsed() >= MIN_GAP);
        // 手動更新、動作之後的清單要跟那次取樣一起讀，不能先用舊的讀掉。
        let hold = sample && !ready;
        let connections = list && !hold && page == Page::Connections;
        if ready && (sample || connections) && std::mem::take(&mut skipped_sample) {
            source.restart_sampling();
            sample = true;
        }
        // 唯一讀計數器的地方。
        let taken = (ready && (sample || connections || !asking.is_empty())).then(|| {
            let shot = latest.push(Arc::new(source.snapshot(now_ms())));
            read = Some(Instant::now());
            shot
        });
        if let Some(shot) = &taken {
            // 只有 AI 要的：畫面有在更新就一起給它；暫停中不給。
            let screen = sample
                || (!asking.is_empty()
                    && periodic
                    && interval(speed, visible || mini).is_some()
                    && !source.display_off());
            // 畫面還有好幾份沒收就丟掉這份：等在這裡的話 AI 也跟著卡住。
            if screen {
                match responses.try_send(Response::Snapshot(shot.snapshot.clone())) {
                    Err(async_channel::TrySendError::Closed(_)) => return,
                    Ok(()) => {
                        sampled = Instant::now();
                        shown_at = shot.snapshot.at_ms;
                        readings = true;
                    }
                    Err(_) if sample => sampled = Instant::now(),
                    Err(_) => {}
                }
            }
            sample = false;
            for (_, reply) in asking.drain(..) {
                let _ = reply.send(Some(shot.clone()));
            }
        }
        // 暫停中而且有人在看：剛開始看、或畫面換了一份，背景查一次補上。
        // 等這一輪的快照送出去了再查，才不會被它蓋掉。
        if !sample
            && std::mem::take(&mut readings)
            && speed == UpdateSpeed::Paused
            && (watch.disk_space || watch.disk_temperature || !watch.gpus.is_empty())
        {
            let query = source.watched_query();
            let (responses, at) = (responses.clone(), shown_at);
            std::thread::spawn(move || {
                let _ = responses.send_blocking(Response::Readings(at, query()));
            });
        }
        // 連線清單用行程清單對名稱；這次不到時間就用剛取好的那一份。
        let snapshot = taken
            .or_else(|| connections.then(|| latest.get()).flatten())
            .map(|shot| shot.snapshot);
        if !hold {
            if list && responses.is_full() {
                // 清單晚一秒再讀。
                waiting = true;
                listed = Instant::now();
            } else if list {
                waiting = false;
                listed = Instant::now();
                if let Some(data) = ListData::read(page, &mut *source, snapshot.as_deref()) {
                    waiting = data.loading();
                    // 歷程不必：查過之後重查時它自己會給上次的；刪除歷程後則要清掉舊的。
                    let (keeps, timed_out) = match &data {
                        ListData::Services(d) => (true, matches!(d, Reading::TimedOut)),
                        ListData::Startup(d) => (true, matches!(d, Reading::TimedOut)),
                        _ => (false, false),
                    };
                    // 重查中：同一頁就留著舊的。逾時：手動更新過（版本換了）就照實顯示。
                    let keep_old = keeps
                        && shown.is_some_and(|(at, revision)| {
                            at == page && (waiting || timed_out && revision == list_revision)
                        });
                    if keeps && !waiting && !timed_out {
                        shown = Some((page, list_revision));
                    } else if !keep_old {
                        // 舊清單已經被逾時蓋掉，下次重查要看得到「讀取中」。
                        shown = None;
                    }
                    // 逾時後還在查：暫停中也要等到查完，不然會一直停在舊的。
                    waiting |= timed_out;
                    if !keep_old
                        && responses
                            .send_blocking(Response::List(list_revision, data))
                            .is_err()
                    {
                        return;
                    }
                }
            }
            list = false;
        }

        // 還有沒讀到的要求：時間一到就回來讀。
        let pause = (sample || !asking.is_empty())
            .then(|| read.map(|at| at + MIN_GAP))
            .flatten();
        let due = (periodic && !sample)
            .then(|| interval(speed, visible || mini))
            .flatten()
            .map(|every| sampled + every);
        let loading = (waiting && visible && !list).then(|| listed + LOADING_EVERY);
        let file = files.wanted.is_some().then(|| Instant::now() + FILE_POLL);
        match [due, pause, loading, file, follow_up]
            .into_iter()
            .flatten()
            .min()
        {
            Some(at) => match requests.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(request) => pending = Some(request),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match requests.recv() {
                Ok(request) => pending = Some(request),
                Err(_) => return,
            },
        }
    }
}

/// 兩次取樣之間隔多久；暫停是 `None`。
fn interval(speed: UpdateSpeed, visible: bool) -> Option<Duration> {
    let ms = speed.interval_ms()?;
    let ms = if visible { ms } else { ms.max(HIDDEN_MS) };
    Some(Duration::from_millis(ms))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tm_core::*;

    use super::*;

    #[derive(Default)]
    struct Counts {
        snapshots: AtomicUsize,
        connections: AtomicUsize,
        display_off: std::sync::atomic::AtomicBool,
        restarted: std::sync::atomic::AtomicBool,
        /// 每次讀計數器的時間。
        reads: std::sync::Mutex<Vec<Instant>>,
        /// 做過動作了：服務清單要重查（先回「讀取中」一次）。
        requery: std::sync::atomic::AtomicBool,
        /// 啟動清單下一次回這個（重查中或逾時），之後恢復正常。
        startup_next: std::sync::Mutex<std::collections::VecDeque<Reading<()>>>,
        /// 歷程問過幾次；前兩次還有一邊沒好。
        histories: AtomicUsize,
    }

    struct Counting(Arc<Counts>);

    impl Source for Counting {
        fn snapshot(&mut self, now_ms: u64) -> Snapshot {
            self.0.snapshots.fetch_add(1, Ordering::SeqCst);
            self.0.reads.lock().unwrap().push(Instant::now());
            Snapshot {
                at_ms: now_ms,
                ..Snapshot::default()
            }
        }
        fn display_off(&self) -> bool {
            self.0.display_off.load(Ordering::SeqCst)
        }
        fn restart_sampling(&mut self) {
            self.0.restarted.store(true, Ordering::SeqCst);
        }
        fn file_user_query(&self) -> FileUserQuery {
            Box::new(|_| {
                std::thread::sleep(Duration::from_secs(2));
                Ok(Vec::new())
            })
        }
        fn services(&mut self) -> Reading<Vec<Service>> {
            if self.0.requery.swap(false, Ordering::SeqCst) {
                Reading::Loading
            } else {
                Reading::Value(Vec::new())
            }
        }
        fn applied(&mut self, _: &Action) {
            self.0.requery.store(true, Ordering::SeqCst);
        }
        fn refresh(&mut self) {
            self.0.requery.store(true, Ordering::SeqCst);
        }
        fn startup(&mut self) -> Reading<Vec<StartupItem>> {
            match self.0.startup_next.lock().unwrap().pop_front() {
                Some(why) => why.map(|()| Vec::new()),
                None => Reading::Value(Vec::new()),
            }
        }
        fn users(&mut self) -> Reading<Vec<User>> {
            Reading::Unsupported
        }
        fn connections(&mut self) -> Reading<Vec<Connection>> {
            self.0.connections.fetch_add(1, Ordering::SeqCst);
            Reading::Value(Vec::new())
        }
        fn app_history(&mut self) -> Reading<Vec<AppHistory>> {
            Reading::Unsupported
        }
        fn app_history_sample(&mut self) -> Reading<tm_core::AppHistorySample> {
            Reading::Value(tm_core::AppHistorySample {
                items: Vec::new(),
                complete: true,
                started_at_unix_ms: None,
                started_date: None,
                note: None,
                cpu_since: None,
                cpu_note: None,
                querying: self.0.histories.fetch_add(1, Ordering::SeqCst) < 2,
            })
        }
    }

    fn spawn(page: Page) -> (Sender<Request>, Arc<Counts>) {
        let counts = Arc::new(Counts::default());
        let (sender, requests) = mpsc::channel();
        let (responses, receiver) = async_channel::unbounded();
        let source = Box::new(Counting(counts.clone()));
        std::thread::spawn(move || {
            let _keep = receiver;
            run(source, page, UpdateSpeed::High, true, requests, responses);
        });
        (sender, counts)
    }

    #[test]
    fn frequent_requests_do_not_postpone_sampling() {
        let (sender, counts) = spawn(Page::Processes);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(1_800) {
            sender.send(Request::Show(Page::Processes, 1)).unwrap();
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(counts.snapshots.load(Ordering::SeqCst) >= 3);
    }

    #[test]
    fn slow_file_query_does_not_stop_sampling_or_switching_pages() {
        let (sender, counts) = spawn(Page::Processes);
        sender.send(Request::FileUsers(1, "test".into())).unwrap();
        sender.send(Request::Show(Page::Connections, 1)).unwrap();
        std::thread::sleep(Duration::from_millis(800));
        assert!(counts.snapshots.load(Ordering::SeqCst) >= 2);
        assert!(counts.connections.load(Ordering::SeqCst) > 0);
    }

    #[test]
    fn replaced_and_timed_out_file_results_are_discarded() {
        let source = Counting(Arc::default());
        let (send, recv) = mpsc::sync_channel(1);
        let mut files = FileQueries {
            wanted: Some((2, "new".into(), Instant::now() - FILE_TIMEOUT)),
            running: Some((1, recv)),
        };
        assert!(matches!(
            files.update(&source),
            Some(Response::FileUsers(2, path, Err(why))) if path == "new" && why.contains("逾時")
        ));
        assert!(files.running.is_some(), "逾時不會啟動第二件工作");
        send.send((Instant::now(), Ok(Vec::new()))).unwrap();
        assert!(files.update(&source).is_none());
        assert!(files.running.is_none());
    }

    #[test]
    fn only_an_actual_display_off_skip_restarts_sampling() {
        let (sender, counts) = spawn(Page::Processes);
        std::thread::sleep(Duration::from_millis(200));
        assert!(counts.snapshots.load(Ordering::SeqCst) > 0);
        assert!(!counts.restarted.load(Ordering::SeqCst));
        counts.display_off.store(true, Ordering::SeqCst);
        sender.send(Request::Refresh(1)).unwrap();
        std::thread::sleep(Duration::from_millis(700));
        assert!(!counts.restarted.load(Ordering::SeqCst));
        counts.display_off.store(false, Ordering::SeqCst);
        sender.send(Request::Refresh(1)).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(counts.restarted.load(Ordering::SeqCst));
    }

    #[test]
    fn hidden_connections_page_stops_enumerating() {
        let (sender, counts) = spawn(Page::Connections);
        sender.send(Request::Visible(false)).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let before = counts.connections.load(Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(1_500));
        assert_eq!(counts.connections.load(Ordering::SeqCst), before);
        sender.send(Request::Visible(true)).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(counts.connections.load(Ordering::SeqCst) > before);
    }

    /// 畫面收不收回應、AI 怎麼要資料。
    fn serve(
        speed: UpdateSpeed,
        room: usize,
    ) -> (
        Arc<dyn Feed>,
        Sender<Request>,
        Arc<Counts>,
        async_channel::Receiver<Response>,
    ) {
        let counts = Arc::new(Counts::default());
        let (sender, requests) = mpsc::channel();
        let (responses, receiver) = async_channel::bounded(room);
        let source = Box::new(Counting(counts.clone()));
        std::thread::spawn(move || {
            run(source, Page::Performance, speed, true, requests, responses);
        });
        (feed(sender.clone()), sender, counts, receiver)
    }

    fn delivered(receiver: &async_channel::Receiver<Response>) -> usize {
        std::iter::from_fn(|| receiver.try_recv().ok())
            .filter(|r| matches!(r, Response::Snapshot(_)))
            .count()
    }

    #[test]
    fn a_paused_screen_still_gets_readings_when_it_starts_looking() {
        let (_feed, sender, _counts, receiver) = serve(UpdateSpeed::Paused, 64);
        let watch = tm_core::source::Watch {
            disk_space: true,
            ..Default::default()
        };
        sender.send(Request::Watch(watch)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match receiver.try_recv() {
                Ok(Response::Readings(..)) => break,
                _ => std::thread::sleep(Duration::from_millis(10)),
            }
            assert!(Instant::now() < deadline, "沒有收到");
        }
    }

    #[test]
    fn ai_reads_what_the_screen_already_sampled() {
        let (feed, _sender, counts, receiver) = serve(UpdateSpeed::Low, 64);
        std::thread::sleep(Duration::from_millis(200));
        let first = feed.latest().unwrap();
        let taken = counts.snapshots.load(Ordering::SeqCst);
        let again = feed.sample(first.snapshot.at_ms).unwrap();
        assert!(
            Arc::ptr_eq(&first.snapshot, &again.snapshot),
            "同一份，不複製"
        );
        assert_eq!(counts.snapshots.load(Ordering::SeqCst), taken);
        assert_eq!(delivered(&receiver), taken);
        // 太舊才取新的，畫面有在更新就一起收到。
        std::thread::sleep(Duration::from_millis(20));
        let newer = feed.sample(first.snapshot.at_ms + 1).unwrap();
        assert!(newer.snapshot.at_ms > first.snapshot.at_ms);
        assert_eq!(newer.run, first.run + 1);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(delivered(&receiver), 1);
    }

    #[test]
    fn a_paused_screen_does_not_move_when_ai_asks() {
        let (feed, _sender, counts, receiver) = serve(UpdateSpeed::Paused, 64);
        std::thread::sleep(Duration::from_millis(200));
        delivered(&receiver);
        let before = counts.snapshots.load(Ordering::SeqCst);
        let at = now_ms();
        let shot = feed.sample(at).unwrap();
        assert!(shot.snapshot.at_ms >= at, "時間是真的取樣時間");
        assert_eq!(counts.snapshots.load(Ordering::SeqCst), before + 1);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(delivered(&receiver), 0);
    }

    #[test]
    fn a_busy_screen_does_not_block_ai() {
        // 畫面一份都不收。
        let (feed, sender, _counts, _receiver) = serve(UpdateSpeed::High, 1);
        sender.send(Request::Show(Page::Services, 1)).unwrap();
        std::thread::sleep(Duration::from_millis(1_600));
        let start = Instant::now();
        assert!(feed.sample(now_ms()).is_some());
        let (send, done) = mpsc::sync_channel(1);
        feed.run(Box::new(move |source| {
            let _ = send.send(source.services());
        }));
        done.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    /// 相鄰兩次讀計數器最短隔多久。
    fn closest(counts: &Counts) -> Duration {
        let reads = counts.reads.lock().unwrap();
        reads
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .min()
            .expect("至少讀兩次")
    }

    /// 比「高」速（0.5 秒）再短就會失真；留一點計時誤差。
    const TOO_SOON: Duration = Duration::from_millis(480);

    #[test]
    fn refresh_right_after_an_ai_read_waits_instead_of_reading_again_at_once() {
        let (feed, sender, counts, receiver) = serve(UpdateSpeed::Paused, 64);
        std::thread::sleep(Duration::from_millis(700));
        delivered(&receiver);
        feed.sample(now_ms()).unwrap();
        sender.send(Request::Refresh(1)).unwrap();
        std::thread::sleep(Duration::from_millis(900));
        assert_eq!(delivered(&receiver), 1, "F5 還是要更新畫面");
        assert!(closest(&counts) >= TOO_SOON, "{:?}", closest(&counts));
    }

    #[test]
    fn no_mix_of_requests_reads_counters_too_close_together() {
        for (speed, room) in [
            (UpdateSpeed::High, 64),
            (UpdateSpeed::High, 1),
            (UpdateSpeed::Paused, 64),
        ] {
            let (feed, sender, counts, _receiver) = serve(speed, room);
            let start = Instant::now();
            let mut round = 0;
            while start.elapsed() < Duration::from_millis(2_200) {
                round += 1;
                // 同一輪裡 AI 要資料、手動更新、切頁、最小化又回來、解除暫停。
                let asking = {
                    let feed = feed.clone();
                    std::thread::spawn(move || feed.sample(now_ms()).unwrap())
                };
                sender.send(Request::Refresh(round)).unwrap();
                sender
                    .send(Request::Show(Page::Connections, round))
                    .unwrap();
                sender.send(Request::Visible(false)).unwrap();
                sender.send(Request::Visible(true)).unwrap();
                sender.send(Request::Speed(UpdateSpeed::Paused)).unwrap();
                sender.send(Request::Speed(speed)).unwrap();
                asking.join().unwrap();
                std::thread::sleep(Duration::from_millis(130));
            }
            assert!(
                closest(&counts) >= TOO_SOON,
                "{speed:?} {room}: {:?}",
                closest(&counts)
            );
        }
    }

    #[test]
    fn an_ai_action_refreshes_the_screen_even_when_paused() {
        let (feed, _sender, counts, receiver) = serve(UpdateSpeed::Paused, 64);
        std::thread::sleep(Duration::from_millis(700));
        delivered(&receiver);
        feed.applied(&Action::LoadElevatedData);
        std::thread::sleep(Duration::from_millis(900));
        assert!(counts.requery.load(Ordering::SeqCst), "資料來源要收到");
        assert!(delivered(&receiver) > 0, "畫面要跟著重讀");
        assert!(closest(&counts) >= TOO_SOON);
    }

    #[test]
    fn a_small_window_keeps_sampling_at_screen_speed_and_ai_still_waits_its_turn() {
        let (feed, sender, counts, receiver) = serve(UpdateSpeed::High, 64);
        sender.send(Request::Mini(true)).unwrap();
        sender.send(Request::Visible(false)).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        delivered(&receiver);
        for _ in 0..6 {
            feed.sample(now_ms()).unwrap();
            std::thread::sleep(Duration::from_millis(250));
        }
        assert!(delivered(&receiver) >= 3, "藏起來的主視窗還是照畫面速度收");
        assert!(closest(&counts) >= TOO_SOON, "{:?}", closest(&counts));
        // 暫停中：AI 拿得到，畫面與小視窗不動。
        sender.send(Request::Speed(UpdateSpeed::Paused)).unwrap();
        std::thread::sleep(Duration::from_millis(600));
        delivered(&receiver);
        feed.sample(now_ms()).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(delivered(&receiver), 0);
    }

    #[test]
    fn the_services_page_keeps_its_rows_while_reading_again_after_an_action() {
        let (sender, requests) = mpsc::channel();
        let (responses, receiver) = async_channel::unbounded();
        let source = Box::new(Counting(Arc::default()));
        std::thread::spawn(move || {
            run(
                source,
                Page::Services,
                UpdateSpeed::Paused,
                true,
                requests,
                responses,
            );
        });
        let lists = |receiver: &async_channel::Receiver<Response>| {
            std::iter::from_fn(|| receiver.try_recv().ok())
                .filter_map(|r| match r {
                    Response::List(_, data) => Some(data.loading()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(lists(&receiver), [false]);
        sender
            .send(Request::Applied(Action::LoadElevatedData))
            .unwrap();
        std::thread::sleep(Duration::from_millis(1_800));
        let after = lists(&receiver);
        assert!(
            !after.is_empty() && after.iter().all(|&loading| !loading),
            "{after:?}"
        );
    }

    #[test]
    fn the_startup_page_keeps_its_rows_while_reading_again_and_on_timeout() {
        let counts = Arc::new(Counts::default());
        let (sender, requests) = mpsc::channel();
        let (responses, receiver) = async_channel::unbounded();
        let source = Box::new(Counting(counts.clone()));
        std::thread::spawn(move || {
            run(
                source,
                Page::Startup,
                UpdateSpeed::Paused,
                true,
                requests,
                responses,
            );
        });
        let lists = |receiver: &async_channel::Receiver<Response>| {
            std::iter::from_fn(|| receiver.try_recv().ok())
                .filter_map(|r| match r {
                    Response::List(_, ListData::Startup(data)) => Some(data.get().is_some()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        std::thread::sleep(Duration::from_millis(2_000));
        assert_eq!(lists(&receiver), [true]);
        for why in [Reading::Loading, Reading::TimedOut] {
            counts.startup_next.lock().unwrap().push_back(why);
            sender
                .send(Request::Applied(Action::LoadElevatedData))
                .unwrap();
            std::thread::sleep(Duration::from_millis(1_800));
            let after = lists(&receiver);
            assert!(
                !after.is_empty() && after.iter().all(|&kept| kept),
                "{why:?}: {after:?}"
            );
        }
        // 換了版本（手動更新、重新切到這頁）就照實給。
        counts
            .startup_next
            .lock()
            .unwrap()
            .push_back(Reading::TimedOut);
        sender.send(Request::Refresh(9)).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(lists(&receiver), [false]);
        // 舊清單已經被逾時蓋掉：再按一次 F5 要看得到「讀取中」，不停在逾時。
        counts
            .startup_next
            .lock()
            .unwrap()
            .extend([Reading::Loading, Reading::Loading]);
        sender.send(Request::Refresh(10)).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(lists(&receiver), [false]);
        std::thread::sleep(Duration::from_millis(3_000));
        assert_eq!(lists(&receiver).last(), Some(&true));
    }

    #[test]
    fn f5_keeps_the_rows_and_delivers_the_new_list_even_when_paused() {
        for page in [Page::Services, Page::Startup] {
            let counts = Arc::new(Counts::default());
            let (sender, requests) = mpsc::channel();
            let (responses, receiver) = async_channel::unbounded();
            let source = Box::new(Counting(counts.clone()));
            std::thread::spawn(move || {
                run(source, page, UpdateSpeed::Paused, true, requests, responses);
            });
            let lists = |receiver: &async_channel::Receiver<Response>| {
                std::iter::from_fn(|| receiver.try_recv().ok())
                    .filter_map(|r| match r {
                        Response::List(revision, data) => Some((revision, data.loading())),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            std::thread::sleep(Duration::from_millis(2_000));
            assert_eq!(lists(&receiver), [(0, false)]);
            if page == Page::Startup {
                counts
                    .startup_next
                    .lock()
                    .unwrap()
                    .push_back(Reading::Loading);
            }
            sender.send(Request::Refresh(1)).unwrap();
            std::thread::sleep(Duration::from_millis(2_500));
            assert_eq!(lists(&receiver), [(1, false)]);
            // 換到別頁再回來：第一次照實顯示「讀取中」。
            sender.send(Request::Show(Page::Processes, 2)).unwrap();
            counts
                .startup_next
                .lock()
                .unwrap()
                .push_back(Reading::Loading);
            counts.requery.store(true, Ordering::SeqCst);
            sender.send(Request::Show(page, 3)).unwrap();
            std::thread::sleep(Duration::from_millis(2_500));
            assert_eq!(
                lists(&receiver).first(),
                Some(&(3, true)),
                "{}",
                page.label()
            );
        }
    }

    #[test]
    fn a_paused_history_page_keeps_reading_until_both_sides_answered() {
        let counts = Arc::new(Counts::default());
        let (_sender, requests) = mpsc::channel();
        let (responses, receiver) = async_channel::unbounded();
        let source = Box::new(Counting(counts.clone()));
        std::thread::spawn(move || {
            run(
                source,
                Page::AppHistory,
                UpdateSpeed::Paused,
                true,
                requests,
                responses,
            );
        });
        std::thread::sleep(Duration::from_millis(4_500));
        let lists: Vec<_> = std::iter::from_fn(|| receiver.try_recv().ok())
            .filter_map(|r| match r {
                Response::List(_, data) => Some(data.loading()),
                _ => None,
            })
            .collect();
        assert_eq!(lists, [true, true, false]);
        assert_eq!(counts.histories.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn a_paused_page_still_gets_the_list_after_a_background_timeout() {
        let counts = Arc::new(Counts::default());
        let (sender, requests) = mpsc::channel();
        let (responses, receiver) = async_channel::unbounded();
        let source = Box::new(Counting(counts.clone()));
        std::thread::spawn(move || {
            run(
                source,
                Page::Startup,
                UpdateSpeed::Paused,
                true,
                requests,
                responses,
            );
        });
        let lists = |receiver: &async_channel::Receiver<Response>| {
            std::iter::from_fn(|| receiver.try_recv().ok())
                .filter_map(|r| match r {
                    Response::List(_, ListData::Startup(data)) => Some(data.get().is_some()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        std::thread::sleep(Duration::from_millis(2_000));
        assert_eq!(lists(&receiver), [true]);
        counts.startup_next.lock().unwrap().extend([
            Reading::Loading,
            Reading::Loading,
            Reading::TimedOut,
            Reading::TimedOut,
        ]);
        sender
            .send(Request::Applied(Action::LoadElevatedData))
            .unwrap();
        std::thread::sleep(Duration::from_millis(6_000));
        assert_eq!(lists(&receiver), [true]);
    }
}
