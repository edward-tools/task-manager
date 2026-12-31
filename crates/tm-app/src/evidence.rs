//! 嚴重事件提醒（E2）與出事自動存證（E4）的背景工作：不碰畫面。
//!
//! 平常什麼都不做：Windows 有新的嚴重事件或程式當掉才叫一下（[`tm_core::action::EventWatch`]），
//! 這時才在背景讀那幾種事件。主視窗每次取樣叫一次 [`Evidence::tick`]；規則在
//! [`tm_core::serious`] 與 [`tm_core::incident`]。

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError};
use std::thread;
use std::time::Duration;

use tm_core::Snapshot;
use tm_core::action::{Actions, EventWatch};
use tm_core::alert::AlertSettings;
use tm_core::events::{Events, Happened};
use tm_core::history::History;
use tm_core::incident::{self, Capture, Incident, Summary, Trigger};
use tm_core::serious::{self, Found, Group, Recent, State};

/// 讀到的事件比現在舊超過這麼久：那時的用量已經沒有了，只提醒、不存證。
const STILL_FRESH_MS: u64 = incident::SPAN_MS;
/// 事件沒讀完時，隔多久接著讀。
const CONTINUE_MS: u64 = 5_000;
/// 沒有新事故也多久清一次過期的。
const SWEEP_MS: u64 = 24 * 60 * 60 * 1000;
/// 關程式時最多等寫檔的那條執行緒這麼久。
const FINISH_WAIT: Duration = Duration::from_secs(2);

/// 寫檔與清除：一條背景執行緒照順序做，畫面那條不碰硬碟。
enum Write {
    Incident(Box<Incident>, u64),
    State(State),
    Sweep(u64),
    Clear(SyncSender<(std::io::Result<()>, Vec<Summary>)>),
    List(SyncSender<std::io::Result<Vec<Summary>>>),
    Flush(SyncSender<()>),
}

/// `folder`＝設定資料夾。叫它的那一端放掉之後，排著的做完就結束。
fn writer(folder: PathBuf) -> Sender<Write> {
    let (send, jobs) = mpsc::channel();
    thread::spawn(move || {
        let kept = incident::folder_in(&folder);
        // 存不下來（磁碟滿了）就少一份，不打擾使用者。
        for job in jobs {
            match job {
                Write::Incident(incident, now_ms) => {
                    let _ = incident::save(&kept, &incident, now_ms);
                }
                Write::State(state) => {
                    let _ = state.save(&folder);
                }
                Write::Sweep(now_ms) => {
                    let _ = incident::prune(&kept, now_ms);
                }
                Write::Clear(done) => {
                    let cleared = incident::clear(&kept);
                    let _ = done.send((cleared, incident::list(&kept).unwrap_or_default()));
                }
                Write::List(done) => {
                    let _ = done.send(incident::list(&kept));
                }
                Write::Flush(done) => {
                    let _ = done.send(());
                }
            }
        }
    });
    send
}

struct Reading<T>(Receiver<T>);

impl<T: Send + 'static> Reading<T> {
    fn start(work: impl FnOnce() -> T + Send + 'static) -> Self {
        let (send, done) = mpsc::sync_channel(1);
        thread::spawn(move || {
            let _ = send.send(work());
        });
        Self(done)
    }

    /// `Ok(None)`：還沒好；`Err`：讀的執行緒沒了。
    fn take(&self) -> Result<Option<T>, ()> {
        match self.0.try_recv() {
            Ok(value) => Ok(Some(value)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(()),
        }
    }
}

pub struct Evidence {
    /// 設定資料夾；沒有（示範資料）就什麼都不做。
    folder: Option<PathBuf>,
    actions: Arc<dyn Actions>,
    watch: Option<Box<dyn EventWatch>>,
    state: Option<State>,
    /// 有新事件還沒讀。
    again: bool,
    /// 上一次沒讀完：到這個時刻接著讀。
    continue_at: Option<u64>,
    reading: Option<Reading<(State, Recent)>>,
    capture: Capture,
    /// 補齊存證要的整份事件。
    closing: Option<Reading<Events>>,
    writer: Option<Sender<Write>>,
    /// 上次清過期存證的時刻。
    swept_ms: Option<u64>,
}

impl Evidence {
    pub fn new(folder: Option<PathBuf>, actions: Arc<dyn Actions>) -> Self {
        Self {
            writer: folder.clone().map(writer),
            swept_ms: None,
            folder,
            actions,
            watch: None,
            state: None,
            again: false,
            continue_at: None,
            reading: None,
            capture: Capture::default(),
            closing: None,
        }
    }

    /// `triggers`：這次取樣跳出來的提醒。回要提醒的嚴重事件（`alerts.serious_events`
    /// 關著就是空的）。只有記錄歷史的那個視窗該叫它。
    pub fn tick(
        &mut self,
        now_ms: u64,
        snapshot: &Snapshot,
        history: &History,
        alerts: &AlertSettings,
        mut triggers: Vec<Trigger>,
    ) -> Vec<Found> {
        if self.folder.is_none() {
            return Vec::new();
        }
        if self.state.is_none() {
            self.start(now_ms);
        }
        if self
            .swept_ms
            .is_none_or(|at| now_ms.saturating_sub(at) >= SWEEP_MS)
        {
            self.swept_ms = Some(now_ms);
            self.send(Write::Sweep(now_ms));
        }
        if self.watch.as_ref().is_some_and(|w| w.take()) {
            self.again = true;
        }
        if self.continue_at.is_some_and(|at| now_ms >= at) {
            self.continue_at = None;
            self.again = true;
        }
        let mut found = Vec::new();
        if let Some(reading) = &self.reading {
            match reading.take() {
                Ok(None) => {}
                Ok(Some((state, recent))) => {
                    self.reading = None;
                    // 隔一下再接著讀，不一直讀。
                    self.continue_at = recent.unfinished.then(|| now_ms + CONTINUE_MS);
                    found = self.judge(state, &recent, now_ms, alerts, &mut triggers);
                }
                Err(()) => self.reading = None,
            }
        }
        if self.again && self.reading.is_none() {
            self.again = false;
            self.read(now_ms);
        }
        for one in &found {
            // 補的舊事不存證。
            if now_ms.saturating_sub(one.at_ms) <= STILL_FRESH_MS {
                triggers.push(Trigger::Alert(one.alert().record));
            }
        }
        if let Some(incident) = self.capture.trigger(triggers, now_ms, history, snapshot) {
            self.write(incident, now_ms);
        }
        self.close(now_ms, history);
        found
    }

    /// 第一次：讀上次看到哪裡，訂閱新事件，把沒開著的時候發生的讀進來。
    fn start(&mut self, now_ms: u64) {
        let folder = self.folder.as_ref().expect("tick checked");
        let state = State::load(folder).unwrap_or_else(|| {
            let state = State::starting(now_ms);
            self.send(Write::State(state.clone()));
            state
        });
        // 先訂閱再讀，中間發生的不漏。
        self.watch = self.actions.watch_events();
        self.state = Some(state);
        self.again = true;
    }

    fn read(&mut self, now_ms: u64) {
        let (Some(state), Some(folder)) = (&self.state, &self.folder) else {
            return;
        };
        let (mut state, folder) = (state.clone(), folder.clone());
        let actions = self.actions.clone();
        self.reading = Some(Reading::start(move || {
            // 另一個視窗記錄過的先併進來：接手時不重報。
            if let Some(theirs) = State::load(&folder) {
                state.merge(&theirs);
            }
            let recent = actions.recent_events(&state, now_ms);
            (state, recent)
        }));
    }

    fn judge(
        &mut self,
        mut state: State,
        recent: &Recent,
        now_ms: u64,
        alerts: &AlertSettings,
        triggers: &mut Vec<Trigger>,
    ) -> Vec<Found> {
        // 剛發生的當掉、藍屏、磁碟與硬體錯誤：不管提醒開不開都存證。
        triggers.extend(
            recent
                .new
                .iter()
                .filter(|e| now_ms.saturating_sub(e.at_ms) <= STILL_FRESH_MS)
                .filter(|e| {
                    matches!(
                        e.what,
                        Happened::Crash { .. }
                            | Happened::Disk { .. }
                            | Happened::Hardware
                            | Happened::ProgramCrash(_)
                            | Happened::ProgramHang(_)
                    )
                })
                .map(|e| Trigger::Event(e.what.clone())),
        );
        let before = state.clone();
        let found = serious::judge(&mut state, recent, now_ms, |group, path| {
            !alerts.serious_events
                || alerts.serious_ignored.contains(&group.key())
                || matches!(group, Group::Program(_))
                    && path.is_some_and(|path| alerts.is_ignored(path))
        });
        if state != before || self.state.as_ref() != Some(&state) {
            self.send(Write::State(state.clone()));
        }
        self.state = Some(state);
        found
    }

    /// 後面 2 分鐘到了：背景讀一次事件，讀好就補齊。
    fn close(&mut self, now_ms: u64, history: &History) {
        if let Some(reading) = &self.closing {
            let events = match reading.take() {
                Ok(None) => return,
                Ok(Some(events)) => events,
                Err(()) => Events::default(),
            };
            self.closing = None;
            if let Some(done) = self.capture.finish(history, &events) {
                self.write(done, now_ms);
            }
        } else if self.capture.due_at().is_some_and(|at| now_ms >= at) {
            let actions = self.actions.clone();
            let log = self
                .folder
                .as_ref()
                .map(|dir| dir.join(tm_core::ailog::FILE_NAME));
            self.closing = Some(Reading::start(move || {
                actions.event_log(log.as_deref(), now_ms)
            }));
        }
    }

    fn send(&self, job: Write) {
        if let Some(writer) = &self.writer {
            let _ = writer.send(job);
        }
    }

    fn write(&self, incident: Incident, now_ms: u64) {
        self.send(Write::Incident(Box::new(incident), now_ms));
    }

    /// 排在前面的都寫完之後的清單。不記錄的視窗（示範資料）是 `None`。
    pub fn list(&self) -> Option<Receiver<std::io::Result<Vec<Summary>>>> {
        let (done, listed) = mpsc::sync_channel(1);
        self.writer.as_ref()?.send(Write::List(done)).ok()?;
        Some(listed)
    }

    /// 全部清掉：正在收的那一份一起丟掉。回清的結果與剩下的清單。
    pub fn clear(&mut self) -> Option<Receiver<(std::io::Result<()>, Vec<Summary>)>> {
        self.capture = Capture::default();
        self.closing = None;
        let (done, cleared) = mpsc::sync_channel(1);
        self.writer.as_ref()?.send(Write::Clear(done)).ok()?;
        Some(cleared)
    }

    /// 程式要關了：還在等的那一份有多少存多少，寫完（最多等一下）再走。
    pub fn finish(&mut self, now_ms: u64, history: &History) {
        // 事件已經讀完、還沒寫進去的，一起寫。
        let read = self.closing.take().and_then(|r| r.take().ok().flatten());
        let complete = read.is_some();
        if let Some(mut done) = self.capture.finish(history, &read.unwrap_or_default()) {
            done.complete = complete;
            self.write(done, now_ms);
        }
        let (send, flushed) = mpsc::sync_channel(1);
        self.send(Write::Flush(send));
        if self.writer.is_some() {
            let _ = flushed.recv_timeout(FINISH_WAIT);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use tm_core::events::{Event, Log};
    use tm_core::fake::FakeActions;

    use super::*;

    fn event(at_ms: u64, what: Happened) -> Event {
        Event {
            at_ms,
            what,
            sources: Vec::new(),
            path: None,
        }
    }

    /// 假事件走完一輪：提醒一次、存一份、2 分鐘後補齊。
    #[test]
    fn a_new_event_alerts_once_and_leaves_one_snapshot() {
        let folder = std::env::temp_dir().join(format!("tm-evidence-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let actions = Arc::new(FakeActions::new());
        let mut evidence = Evidence::new(Some(folder.clone()), actions.clone());
        let settings = AlertSettings::default();
        let (history, snapshot) = (History::default(), Snapshot::default());
        let now = 10 * 24 * 60 * 60 * 1000;
        let mut tick = |at, found: &mut Vec<Found>| {
            found.extend(evidence.tick(at, &snapshot, &history, &settings, Vec::new()));
        };
        let settle = |tick: &mut dyn FnMut(u64, &mut Vec<Found>), at, found: &mut Vec<Found>| {
            let started = Instant::now();
            while started.elapsed() < Duration::from_millis(300) {
                tick(at, found);
                thread::sleep(Duration::from_millis(10));
            }
        };
        let mut found = Vec::new();
        settle(&mut tick, now, &mut found);
        assert!(found.is_empty());
        let crash = event(now + 1000, Happened::Hardware);
        actions.set_events(Events::new(vec![crash], Log::default(), Log::default()));
        settle(&mut tick, now + 2000, &mut found);
        assert_eq!(found.len(), 1);
        let kept = incident::folder_in(&folder);
        assert_eq!(incident::list(&kept).unwrap().len(), 1);
        settle(&mut tick, now + 3 * 60_000, &mut found);
        assert_eq!(found.len(), 1, "不重複提醒");
        // 另一個視窗接手：讀得到提醒過的，不再報。
        let mut other = Evidence::new(Some(folder.clone()), actions.clone());
        let mut again = Vec::new();
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(300) {
            again.extend(other.tick(now + 3 * 60_000, &snapshot, &history, &settings, Vec::new()));
            thread::sleep(Duration::from_millis(10));
        }
        assert!(again.is_empty());
        other.finish(now + 3 * 60_000, &history);
        let list = incident::list(&kept).unwrap();
        assert_eq!(list.len(), 1);
        let one = incident::load(&kept, list[0].id).unwrap().unwrap();
        assert!(one.complete);
        assert_eq!(one.events.len(), 1);
        // 清除排在寫入後面：清完就是空的。
        let (cleared, left) = evidence.clear().unwrap().recv().unwrap();
        assert!(cleared.is_ok() && left.is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// 一次沒讀完：沒有新事件的通知也會自己接著讀到完，中間隔一下。
    #[test]
    fn a_read_that_did_not_finish_is_continued() {
        let folder = std::env::temp_dir().join(format!("tm-evidence-more-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let actions = Arc::new(FakeActions::new());
        actions.read_in_batches(1);
        let mut evidence = Evidence::new(Some(folder.clone()), actions.clone());
        let settings = AlertSettings::default();
        let (history, snapshot) = (History::default(), Snapshot::default());
        let now = 10 * 24 * 60 * 60 * 1000;
        let mut settle = |at| {
            let mut found = Vec::new();
            let started = Instant::now();
            while started.elapsed() < Duration::from_millis(300) {
                found.extend(evidence.tick(at, &snapshot, &history, &settings, Vec::new()));
                thread::sleep(Duration::from_millis(10));
            }
            found.len()
        };
        assert_eq!(settle(now), 0);
        actions.set_events(Events::new(
            vec![
                event(now + 1000, Happened::Hardware),
                event(now + 1500, Happened::Crash { code: None }),
            ],
            Log::default(),
            Log::default(),
        ));
        assert_eq!(settle(now + 2000), 1);
        assert_eq!(settle(now + 2000 + CONTINUE_MS - 1), 0, "還沒到時間不讀");
        assert_eq!(settle(now + 2000 + CONTINUE_MS), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn events_already_read_are_written_when_closing() {
        let folder = std::env::temp_dir().join(format!("tm-evidence-quit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let actions = Arc::new(FakeActions::new());
        let now = 10 * 24 * 60 * 60 * 1000;
        actions.set_events(Events::new(
            vec![event(now, Happened::Hardware)],
            Log::default(),
            Log::default(),
        ));
        let mut evidence = Evidence::new(Some(folder.clone()), actions);
        let settings = AlertSettings::default();
        let (history, snapshot) = (History::default(), Snapshot::default());
        let trigger = Trigger::Event(Happened::Display);
        evidence.tick(now, &snapshot, &history, &settings, vec![trigger]);
        // 2 分鐘到了：開始讀事件；讀完之後、下一次取樣之前就關程式。
        evidence.tick(
            now + incident::SPAN_MS,
            &snapshot,
            &history,
            &settings,
            Vec::new(),
        );
        thread::sleep(Duration::from_millis(300));
        evidence.finish(now + incident::SPAN_MS, &history);
        let kept = incident::folder_in(&folder);
        let id = incident::list(&kept).unwrap()[0].id;
        let one = incident::load(&kept, id).unwrap().unwrap();
        assert!(one.complete);
        assert_eq!(one.events.len(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
