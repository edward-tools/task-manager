//! 假的動作實作：畫面測試與示範模式用。不碰任何東西，只記下被叫了什麼。

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::action::*;
use crate::i18n::{self, Lang};
use crate::model::ProcessKey;
use crate::origin::{OriginFacts, OriginQuery, ServiceEvent};

/// 示範畫面看得到的字跟畫面語言走。
fn pick(zh: &'static str, en: &'static str) -> &'static str {
    match i18n::screen() {
        Lang::Zh => zh,
        Lang::En => en,
    }
}

type Answer = Box<dyn Fn(&Action) -> Result<Done, ActionError> + Send>;

#[derive(Default)]
pub struct FakeActions {
    log: Mutex<Vec<Action>>,
    answer: Mutex<Option<Answer>>,
    /// 做過「讀取需要權限的資料」。
    loaded: AtomicBool,
    /// 系統管理員確認按了「否」。
    refused: AtomicBool,
    /// 扮提權小程式還在。
    helper: AtomicBool,
    /// 收回過幾次 AI 的提權。
    ai_revoked: std::sync::atomic::AtomicUsize,
    /// 扮事件記錄。
    events: Mutex<crate::events::Events>,
    /// 扮「有新事件」的通知。
    arrived: Arc<AtomicBool>,
    /// 嚴重事件一次讀幾筆（0：全部）。
    batch: std::sync::atomic::AtomicUsize,
}

struct FakeWatch(Arc<AtomicBool>);

impl crate::action::EventWatch for FakeWatch {
    fn take(&self) -> bool {
        self.0.swap(false, Ordering::SeqCst)
    }
}

impl FakeActions {
    pub fn new() -> Self {
        Self::default()
    }

    /// 每個動作的結果由這個函式決定（預設全部成功）。
    pub fn answer_with(
        &self,
        answer: impl Fn(&Action) -> Result<Done, ActionError> + Send + 'static,
    ) {
        *self.answer.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(answer));
    }

    /// 之後要系統管理員的查詢都當作按了「否」。
    pub fn refuse_power_requests(&self) {
        self.refused.store(true, Ordering::Relaxed);
    }

    pub fn ai_revoked(&self) -> usize {
        self.ai_revoked.load(Ordering::SeqCst)
    }

    /// 扮提權小程式在（或不在）。
    pub fn set_helper(&self, active: bool) {
        self.helper.store(active, Ordering::SeqCst);
    }

    /// 扮讀事件逾時：嚴重事件一次只讀到這麼多筆。
    pub fn read_in_batches(&self, batch: usize) {
        self.batch.store(batch, Ordering::SeqCst);
    }

    /// 之後讀事件記錄會拿到這些。
    pub fn set_events(&self, events: crate::events::Events) {
        *self.events.lock().unwrap_or_else(PoisonError::into_inner) = events;
        self.arrived.store(true, Ordering::SeqCst);
    }

    /// 收到過的動作。
    pub fn performed(&self) -> Vec<Action> {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn run(&self, action: Action) -> Result<Done, ActionError> {
        let result = match &*self.answer.lock().unwrap_or_else(PoisonError::into_inner) {
            Some(answer) => answer(&action),
            None => Ok(match &action {
                Action::SetPriority { priority, .. } => Done::Priority(*priority),
                Action::EndTree { .. } => Done::TreeEnded { count: 3 },
                Action::DeleteAppHistory => Done::HistoryCleared { since: 0 },
                Action::LoadElevatedData => Done::ElevatedDataLoaded,
                Action::ExportCsv { path, rows, .. } => Done::Exported {
                    path: path.clone(),
                    rows: rows.len(),
                },
                _ => Done::Ok,
            }),
        };
        if result == Ok(Done::ElevatedDataLoaded) {
            self.loaded.store(true, Ordering::SeqCst);
        }
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(action);
        result
    }
}

impl Actions for FakeActions {
    /// 假的記錄編號就是事件的時刻。
    fn recent_events(&self, state: &crate::serious::State, _now_ms: u64) -> crate::serious::Recent {
        let all = self
            .events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .events
            .clone();
        let cursor = state.cursors.system.unwrap_or(state.seen_ms);
        let mut new: Vec<_> = all.iter().filter(|e| e.at_ms > cursor).cloned().collect();
        new.sort_by_key(|e| e.at_ms);
        let batch = self.batch.load(Ordering::SeqCst);
        let unfinished = batch > 0 && new.len() > batch;
        if unfinished {
            new.truncate(batch);
        }
        let newest = match new.last() {
            Some(last) if unfinished => last.at_ms,
            _ => all.iter().map(|e| e.at_ms).max().unwrap_or(0).max(cursor),
        };
        crate::serious::Recent {
            new,
            all,
            unfinished,
            cursors: crate::serious::Cursors {
                system: Some(newest),
                application: Some(newest),
            },
        }
    }

    fn watch_events(&self) -> Option<Box<dyn crate::action::EventWatch>> {
        Some(Box::new(FakeWatch(self.arrived.clone())))
    }

    fn event_log(&self, _ai_log: Option<&std::path::Path>, _now_ms: u64) -> crate::events::Events {
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn helper_active(&self) -> bool {
        self.helper.load(Ordering::SeqCst)
    }

    fn release_helper(&self) {
        self.set_helper(false);
    }

    fn revoke_ai_helper(&self) {
        self.ai_revoked.fetch_add(1, Ordering::SeqCst);
    }

    fn perform(&self, action: Action) -> Pending<Done> {
        Pending::ready(self.run(action))
    }

    fn dump(&self, _key: ProcessKey, path: String) -> DumpJob {
        DumpJob {
            result: Pending::ready(Ok(Done::Dumped {
                path,
                bytes: 1 << 20,
            })),
            written: Arc::new(AtomicU64::new(1 << 20)),
            estimate: Arc::new(AtomicU64::new(1 << 20)),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    fn tree(&self, key: ProcessKey) -> Pending<Vec<TreeMember>> {
        let member = |pid, name: &str, depth| TreeMember {
            key: ProcessKey {
                pid,
                created: key.created,
            },
            name: name.to_owned(),
            depth,
        };
        Pending::ready(Ok(vec![
            member(key.pid, pick("示範程式.exe", "demo-app.exe"), 0),
            member(key.pid.wrapping_add(4), pick("子程式.exe", "child.exe"), 1),
            member(
                key.pid.wrapping_add(8),
                pick("孫程式.exe", "grandchild.exe"),
                2,
            ),
        ]))
    }

    fn affinity(&self, _key: ProcessKey) -> Pending<AffinityInfo> {
        Pending::ready(Ok(AffinityInfo {
            groups: vec![ProcessorGroup {
                group: 0,
                cpus: (0..16).map(|number| Cpu { number, node: 0 }).collect(),
            }],
            current: Affinity {
                group: 0,
                mask: 0xffff,
            },
        }))
    }

    fn power_requests(&self) -> Pending<String> {
        if self.refused.load(Ordering::Relaxed) {
            return Pending::ready(Err(ActionError::Cancelled));
        }
        Pending::ready(Ok(pick(
            "SYSTEM:\r\n[PROCESS] \\Device\\HarddiskVolume3\\示範\\player.exe\r\n正在播放影片\r\n",
            "SYSTEM:\r\n[PROCESS] \\Device\\HarddiskVolume3\\Demo\\player.exe\r\nPlaying video\r\n",
        )
        .to_owned()))
    }

    fn origin(&self, query: OriginQuery) -> Pending<OriginFacts> {
        Pending::ready(Ok(OriginFacts {
            startup: query.path.as_ref().map(|_| {
                let image = &query.image;
                vec![match i18n::screen() {
                    Lang::Zh => format!("{image}（登錄（目前使用者），已啟用）"),
                    Lang::En => format!("{image} (Registry (current user), enabled)"),
                }]
            }),
            tasks: query
                .path
                .as_ref()
                .map(|_| vec![pick("\\示範\\每日工作", "\\Demo\\Daily job").to_owned()]),
            crashes: Some(vec![
                pick(
                    "2026/12/29 21:14　當掉（例外代碼 0xc0000005）",
                    "2026/12/29 21:14  Crashed (exception code 0xc0000005)",
                )
                .to_owned(),
            ]),
            ..OriginFacts::default()
        }))
    }

    fn service_events(&self, _: &str, _: &str) -> Pending<Option<Vec<ServiceEvent>>> {
        Pending::ready(Ok(Some(vec![ServiceEvent {
            at: "2026/12/29 03:02".to_owned(),
            what: pick("非預期地終止", "Terminated unexpectedly").to_owned(),
        }])))
    }

    fn wait_chain(&self, key: ProcessKey) -> Pending<Vec<WaitThread>> {
        Pending::ready(Ok(vec![WaitThread {
            tid: key.pid.wrapping_add(1),
            nodes: vec![WaitNode {
                kind: pick("執行緒", "Thread").to_owned(),
                status: pick("正常執行中", "Running").to_owned(),
                pid: Some(key.pid),
                process: Some(key),
                tid: Some(key.pid.wrapping_add(1)),
                name: None,
                wait_ms: Some(0),
            }],
            deadlock: false,
        }]))
    }

    fn elevated_status(&self) -> ElevatedStatus {
        ElevatedStatus {
            loaded: self.loaded.load(Ordering::SeqCst),
            ..ElevatedStatus::default()
        }
    }

    fn debugger_available(&self) -> bool {
        false
    }

    fn suggest_dump_path(&self, image: &str) -> String {
        format!(r"C:\Temp\{image}.DMP")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_and_answers() {
        let fake = FakeActions::new();
        let key = ProcessKey { pid: 8, created: 1 };
        assert_eq!(
            fake.perform(Action::EndProcess { key }).wait(),
            Ok(Done::Ok)
        );
        fake.answer_with(|_| Err(ActionError::Cancelled));
        assert_eq!(
            fake.perform(Action::LoadElevatedData).wait(),
            Err(ActionError::Cancelled)
        );
        assert_eq!(
            fake.performed(),
            [Action::EndProcess { key }, Action::LoadElevatedData]
        );
    }
}
