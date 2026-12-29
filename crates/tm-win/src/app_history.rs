//! 應用程式歷程：網路用公開的 `GetAttributedNetworkUsageAsync`（最近 30 天，每個連線設定檔）。
//! CPU 時間是另一個查詢（[`crate::cpu_history`]）。
//!
//! 這個查詢由系統的「數據使用量」服務處理，取消並不會讓它停下來（送了不等、重送，
//! 會讓服務累積上萬條執行緒）。所以：
//! - 一次只送一個，前一個真的結束才送下一個；整個程式最多一個未完成的查詢。
//! - 逾時就不再送新的、不重送、不取消，等那一個自己結束。
//! - 只有有人要看（[`History::get`]）才查；結果留 10 分鐘；查不到就退避
//!   （10 分鐘起加倍，上限 1 小時）。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tm_core::{AppHistory, AppHistorySample, HistoryKind, Reading, Text};
use windows::Foundation::DateTime;
use windows::Management::Deployment::PackageManager;
use windows::Networking::Connectivity::*;
use windows::core::HSTRING;
use windows_future::AsyncStatus;

use crate::sys::now_filetime;

const DAYS: u64 = 30;
const UNIX_EPOCH_FILETIME: u64 = 116_444_736_000_000_000;

#[derive(Clone, Copy)]
pub(crate) struct Timing {
    /// 單一查詢超過這麼久算逾時。
    pub limit: Duration,
    /// 結果至少留這麼久；也是退避的起點。
    pub ttl: Duration,
    pub max_delay: Duration,
}

pub(crate) const TIMING: Timing = Timing {
    limit: Duration::from_secs(60),
    ttl: Duration::from_secs(600),
    max_delay: Duration::from_secs(3600),
};

/// 連續第 `failures` 次查不到之後要等多久。
pub(crate) fn backoff(failures: u32, timing: Timing) -> Duration {
    timing
        .ttl
        .saturating_mul(1 << failures.saturating_sub(1).min(10))
        .min(timing.max_delay)
}

struct Usage {
    id: String,
    name: String,
    sent: u64,
    received: u64,
}

/// 查詢結束時的結果：（各應用的用量, 是否每一筆都讀得到）。
type Answer = Result<(Vec<Usage>, bool), ()>;

/// 已經送出、還沒拿到結果的查詢。故意沒有「取消」。
trait Pending {
    /// `None`：還沒結束。
    fn poll(&mut self) -> Option<Answer>;
}

trait Backend {
    /// 照查詢順序的各連線設定檔，值是「是否計量付費」。
    fn profiles(&mut self) -> Result<Vec<Option<bool>>, ()>;
    fn start(&mut self, index: usize, start: u64, end: u64) -> Result<Box<dyn Pending>, ()>;
}

type Factory = dyn Fn() -> Box<dyn Backend> + Send + Sync;

#[derive(Clone, Default)]
struct Sum {
    name: String,
    metered: u64,
    unmetered: u64,
    unknown_cost: bool,
    sent: u64,
    received: u64,
}

impl Sum {
    fn add(&mut self, name: &str, metered: Option<bool>, sent: u64, received: u64) {
        if self.name.is_empty() && !name.trim().is_empty() {
            self.name = name.trim().to_owned();
        }
        self.sent = self.sent.saturating_add(sent);
        self.received = self.received.saturating_add(received);
        let total = sent.saturating_add(received);
        if let Some(metered) = metered {
            let bytes = if metered {
                &mut self.metered
            } else {
                &mut self.unmetered
            };
            *bytes = bytes.saturating_add(total);
        } else if total > 0 {
            // 這些流量不知道算哪一邊：兩邊都不完整。
            self.unknown_cost = true;
        }
    }
}

/// 名稱：公開的應用程式名稱；沒有就用識別碼裡的檔名。
pub fn app_name(name: &str, id: &str) -> String {
    if !name.trim().is_empty() {
        return name.trim().to_owned();
    }
    let tail = id.rsplit('\\').next().unwrap_or(id);
    if tail.is_empty() {
        "系統".to_owned()
    } else {
        tail.to_owned()
    }
}

fn by_cost(bytes: u64, unknown: bool) -> Reading<u64> {
    if unknown {
        Reading::Incomplete
    } else {
        Reading::Value(bytes)
    }
}

/// 歷程的起算時間：`end` 往前 30 天；刪除過歷程（`since`）就不早於它。
pub(crate) fn window_start(since: u64, end: u64) -> u64 {
    end.saturating_sub(DAYS * 864_000_000_000).max(since)
}

fn rows(found: HashMap<String, Sum>) -> Vec<AppHistory> {
    let mut out: Vec<_> = found
        .into_iter()
        .map(|(id, sum)| AppHistory {
            name: app_name(&sum.name, &id).into(),
            attribution_id: id.into(),
            cpu_seconds: Reading::Unsupported,
            network_bytes: Reading::Value(sum.sent.saturating_add(sum.received)),
            metered_bytes: by_cost(sum.metered, sum.unknown_cost),
            non_metered_bytes: by_cost(sum.unmetered, sum.unknown_cost),
            notification_bytes: Reading::Unsupported,
            download_bytes: Reading::Value(sum.received),
            upload_bytes: Reading::Value(sum.sent),
            icon: Reading::Unsupported,
            kind: HistoryKind::Program,
            path: Text::default(),
        })
        .collect();
    out.sort_by(|a, b| {
        b.network_bytes
            .get()
            .cmp(&a.network_bytes.get())
            .then_with(|| a.attribution_id.cmp(&b.attribution_id))
    });
    out
}

/// 分出市集應用、已解除安裝、遠端、系統；套件代號換成顯示名稱。
pub(crate) fn describe(mut items: Vec<AppHistory>) -> Vec<AppHistory> {
    let devices = crate::query::Devices::load();
    let packages = PackageManager::new().ok();
    for item in &mut items {
        let id = item.attribution_id.clone();
        item.path = id.clone();
        if id.is_empty() || id.starts_with("System") {
            item.kind = HistoryKind::System;
        } else if id.starts_with('\\') {
            let path = devices.to_drive(&id);
            item.kind = match &path {
                Some(path) if path.starts_with(r"\\") => HistoryKind::Remote,
                // 只在本機磁碟查檔案在不在，網路路徑查了可能卡住。
                Some(path) if matches!(std::path::Path::new(path).try_exists(), Ok(false)) => {
                    HistoryKind::Uninstalled
                }
                _ => HistoryKind::Program,
            };
            if let Some(path) = path {
                item.path = path.into();
            }
        } else if let Some(manager) = &packages {
            let family = id.split('!').next().unwrap_or(&id);
            if family.contains('_') {
                match package_name(manager, family) {
                    Some(Some(name)) => {
                        item.kind = HistoryKind::Package;
                        if !name.is_empty() {
                            item.name = name.into();
                        }
                    }
                    Some(None) => item.kind = HistoryKind::Uninstalled,
                    // 查不到套件清單：不猜它解除安裝了。
                    None => item.kind = HistoryKind::Package,
                }
            }
        }
    }
    items
}

/// 外層 `None`：查詢失敗；內層 `None`：這個使用者沒有裝。
fn package_name(manager: &PackageManager, family: &str) -> Option<Option<String>> {
    let found = manager
        .FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from(family))
        .ok()?;
    let Some(package) = found.into_iter().next() else {
        return Some(None);
    };
    Some(Some(
        package
            .DisplayName()
            .map(|n| n.to_string_lossy().trim().to_owned())
            .unwrap_or_default(),
    ))
}

/// 一輪查詢目前的結果。
#[derive(Clone, Default)]
struct Report {
    items: Vec<AppHistory>,
    total: usize,
    answered: usize,
    failed: usize,
    partial: bool,
    timed_out: bool,
    no_profiles: bool,
}

impl Report {
    /// 這一輪算查不到：要退避。
    fn unusable(&self) -> bool {
        self.timed_out || self.no_profiles || (self.answered == 0 && self.total > 0)
    }

    fn complete(&self) -> bool {
        !self.unusable() && self.failed == 0 && !self.partial
    }
}

#[derive(Default)]
struct Slot {
    report: Option<Report>,
    finished: Option<Instant>,
}

#[derive(Default)]
struct Round {
    /// 沒人要看了：不再送新的查詢。
    closed: AtomicBool,
    slot: Mutex<Slot>,
}

impl Round {
    fn slot(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// 占住「唯一的查詢名額」，結束時歸還。
pub(crate) struct Busy(pub Arc<AtomicBool>);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// 在自己的執行緒依序查每個連線。
fn run(backend: &mut dyn Backend, round: &Round, start: u64, end: u64, limit: Duration) {
    let mut report = Report::default();
    let mut sums: HashMap<String, Sum> = HashMap::new();
    match backend.profiles() {
        Err(()) => report.no_profiles = true,
        Ok(profiles) => {
            report.total = profiles.len();
            for (index, metered) in profiles.into_iter().enumerate() {
                if round.closed.load(Ordering::SeqCst) {
                    break;
                }
                report.partial |= metered.is_none();
                let Ok(mut pending) = backend.start(index, start, end) else {
                    report.failed += 1;
                    continue;
                };
                let began = Instant::now();
                let answer = loop {
                    if let Some(answer) = pending.poll() {
                        break answer;
                    }
                    if !report.timed_out && began.elapsed() >= limit {
                        report.timed_out = true;
                        let mut now = report.clone();
                        now.items = describe(rows(sums.clone()));
                        round.slot().report = Some(now);
                    }
                    // 卡很久時少醒幾次。
                    std::thread::sleep(Duration::from_millis(
                        if began.elapsed() < Duration::from_secs(2) {
                            20
                        } else {
                            500
                        },
                    ));
                };
                match answer {
                    Ok((usage, complete)) => {
                        report.answered += 1;
                        report.partial |= !complete;
                        for entry in usage {
                            sums.entry(entry.id).or_default().add(
                                &entry.name,
                                metered,
                                entry.sent,
                                entry.received,
                            );
                        }
                    }
                    Err(()) => report.failed += 1,
                }
                if report.timed_out {
                    break;
                }
            }
        }
    }
    report.items = describe(rows(sums));
    let mut slot = round.slot();
    slot.report = Some(report);
    slot.finished = Some(Instant::now());
}

pub struct History {
    make: Arc<Factory>,
    gate: Arc<AtomicBool>,
    timing: Timing,
    /// 使用者按過「刪除使用歷程」的時間（FILETIME）。
    since: u64,
    /// 進行中的那一輪、它的起點、開始時的 `since`。
    round: Option<(Arc<Round>, u64, u64)>,
    /// 最近一次有內容的結果與它的起點。
    shown: Option<(u64, Vec<AppHistory>)>,
    /// 最近一次結束的那一輪（不含內容）。
    outcome: Option<Report>,
    next_at: Option<Instant>,
    failures: u32,
}

impl History {
    /// 建立時不查；第一次有人要看才查。
    pub fn new() -> Self {
        static GATE: LazyLock<Arc<AtomicBool>> = LazyLock::new(Arc::default);
        Self::with_backend(
            TIMING,
            GATE.clone(),
            Arc::new(|| Box::new(Windows::default())),
        )
    }

    fn with_backend(timing: Timing, gate: Arc<AtomicBool>, make: Arc<Factory>) -> Self {
        Self {
            make,
            gate,
            timing,
            since: 0,
            round: None,
            shown: None,
            outcome: None,
            next_at: None,
            failures: 0,
        }
    }

    fn start(&mut self) {
        if self
            .gate
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let busy = Busy(self.gate.clone());
        let end = now_filetime();
        let start = self.window_start(end);
        let round = Arc::new(Round::default());
        let (make, shared, limit) = (self.make.clone(), round.clone(), self.timing.limit);
        // 不保留 JoinHandle：關程式時不等它。
        let spawned = std::thread::Builder::new()
            .name("app-history".to_owned())
            .spawn(move || {
                let _busy = busy;
                run(&mut *make(), &shared, start, end, limit);
            });
        if spawned.is_ok() {
            self.round = Some((round, start, self.since));
        }
    }

    fn window_start(&self, end: u64) -> u64 {
        window_start(self.since, end)
    }

    /// `since`：使用者刪除過歷程的時間，之前的不算。
    pub fn get(&mut self, since: u64) -> Reading<AppHistorySample> {
        if since != self.since {
            // 起點變了：舊內容不能用。查不到的退避照舊。
            self.since = since;
            self.shown = None;
            if self.failures == 0 {
                self.outcome = None;
                self.next_at = None;
            }
        }
        self.get_at(Instant::now())
    }

    fn get_at(&mut self, now: Instant) -> Reading<AppHistorySample> {
        if let Some((round, start, since)) = &self.round {
            let stale = *since != self.since;
            let mut slot = round.slot();
            if let Some(finished) = slot.finished {
                let mut report = slot.report.take().unwrap_or_default();
                let unusable = report.unusable();
                self.failures = if unusable { self.failures + 1 } else { 0 };
                let delay = if unusable {
                    backoff(self.failures, self.timing)
                } else {
                    self.timing.ttl
                };
                self.next_at = Some(finished + delay);
                let items = std::mem::take(&mut report.items);
                if stale && !unusable {
                    // 刪除歷程之前送的查詢：結果丟掉，再查一次。
                    self.next_at = None;
                } else {
                    // 這次什麼都沒拿到就留著上次的。
                    if !stale && (!unusable || !items.is_empty()) {
                        self.shown = Some((*start, items));
                    }
                    self.outcome = Some(report);
                }
                drop(slot);
                self.round = None;
            }
        }
        if self.round.is_none() && self.next_at.is_none_or(|at| now >= at) {
            self.start();
        }
        self.answer(now)
    }

    fn answer(&self, now: Instant) -> Reading<AppHistorySample> {
        if let Some((round, start, since)) = &self.round {
            let slot = round.slot();
            // 刪除歷程之前送的查詢逾時了：內容不能用，但要說明，不能一直停在讀取中。
            let stale = *since != self.since;
            if (!stale || self.outcome.is_none())
                && let Some(report) = slot.report.as_ref().filter(|r| r.timed_out)
            {
                let (start, items) = if stale {
                    (self.window_start(now_filetime()), Vec::new())
                } else if report.items.is_empty()
                    && let Some((start, items)) = &self.shown
                {
                    (*start, items.clone())
                } else {
                    (*start, report.items.clone())
                };
                return sample(
                    start,
                    items,
                    false,
                    Some(
                        "查詢逾時：Windows 的數據使用量服務還沒回應。不會重送，要等這一次結束才再查。"
                            .to_owned(),
                    ),
                );
            }
        }
        let Some(outcome) = &self.outcome else {
            return Reading::Loading;
        };
        let minutes = self.next_at.map_or(1, |at| {
            at.saturating_duration_since(now)
                .as_secs()
                .div_ceil(60)
                .max(1)
        });
        let retry = format!("約 {minutes} 分鐘後再試。");
        let mut note = if outcome.no_profiles {
            Some(format!("查不到：Windows 沒有給網路連線清單。{retry}"))
        } else if outcome.timed_out {
            Some(format!(
                "查詢逾時：{} 個網路連線只查到 {} 個。{retry}",
                outcome.total, outcome.answered
            ))
        } else if outcome.unusable() {
            Some(format!("查不到：Windows 的數據使用量服務回報失敗。{retry}"))
        } else if outcome.failed > 0 {
            Some(format!(
                "有 {} 個網路連線查不到，資料不完整。",
                outcome.failed
            ))
        } else if outcome.partial {
            Some("有部分資料讀不到，資料不完整。".to_owned())
        } else {
            None
        };
        let (start, items) = match &self.shown {
            Some((start, items)) => {
                if outcome.unusable()
                    && outcome.answered == 0
                    && let Some(note) = &mut note
                {
                    note.push_str("目前顯示的是上次查到的資料。");
                }
                (*start, items.clone())
            }
            None => (self.window_start(now_filetime()), Vec::new()),
        };
        sample(start, items, outcome.complete(), note)
    }
}

fn sample(
    start: u64,
    items: Vec<AppHistory>,
    complete: bool,
    note: Option<String>,
) -> Reading<AppHistorySample> {
    Reading::Value(AppHistorySample {
        items,
        complete,
        started_at_unix_ms: Some(start.saturating_sub(UNIX_EPOCH_FILETIME) / 10_000),
        started_date: crate::sys::local_time(start)
            .and_then(|t| t.split(' ').next().map(tm_core::Text::from)),
        note: note.map(Text::from),
        cpu_since: None,
        cpu_note: None,
        querying: false,
    })
}

impl Drop for History {
    fn drop(&mut self) {
        if let Some((round, ..)) = &self.round {
            round.closed.store(true, Ordering::SeqCst);
        }
    }
}

/// 真的 Windows 介面。
#[derive(Default)]
struct Windows(Vec<ConnectionProfile>);

impl Backend for Windows {
    fn profiles(&mut self) -> Result<Vec<Option<bool>>, ()> {
        let list = NetworkInformation::GetConnectionProfiles().map_err(drop)?;
        let count = list.Size().map_err(drop)?;
        self.0 = (0..count).filter_map(|i| list.GetAt(i).ok()).collect();
        // 沒有便宜又可靠的方法先知道哪個連線有流量，所以依序查；
        // 目前連著的先查，中途逾時時最主要的資料已經拿到。
        self.0.sort_by_cached_key(|profile| {
            profile
                .GetNetworkConnectivityLevel()
                .map_or(true, |level| level == NetworkConnectivityLevel::None)
        });
        Ok(self
            .0
            .iter()
            .map(|profile| {
                profile
                    .GetConnectionCost()
                    .and_then(|c| c.NetworkCostType())
                    .ok()
                    .map(|t| t == NetworkCostType::Fixed || t == NetworkCostType::Variable)
            })
            .collect())
    }

    fn start(&mut self, index: usize, start: u64, end: u64) -> Result<Box<dyn Pending>, ()> {
        let states = NetworkUsageStates {
            Roaming: TriStates::DoNotCare,
            Shared: TriStates::DoNotCare,
        };
        let operation = self
            .0
            .get(index)
            .ok_or(())?
            .GetAttributedNetworkUsageAsync(
                DateTime {
                    UniversalTime: start as i64,
                },
                DateTime {
                    UniversalTime: end as i64,
                },
                states,
            )
            .map_err(drop)?;
        Ok(Box::new(move || match operation.Status() {
            Ok(AsyncStatus::Started) => None,
            Ok(AsyncStatus::Completed) => Some(match operation.GetResults() {
                Ok(usage) => read(usage.Size(), |index| usage.GetAt(index)),
                Err(_) => Err(()),
            }),
            _ => Some(Err(())),
        }))
    }
}

impl<F: FnMut() -> Option<Answer>> Pending for F {
    fn poll(&mut self) -> Option<Answer> {
        self()
    }
}

fn read(
    count: windows::core::Result<u32>,
    at: impl Fn(u32) -> windows::core::Result<AttributedNetworkUsage>,
) -> Answer {
    let count = count.map_err(drop)?;
    let mut complete = true;
    let mut out = Vec::new();
    for index in 0..count {
        let entry = at(index).and_then(|entry| {
            Ok(Usage {
                id: entry.AttributionId()?.to_string_lossy(),
                sent: entry.BytesSent()?,
                received: entry.BytesReceived()?,
                name: entry
                    .AttributionName()
                    .map(|n| n.to_string_lossy())
                    .unwrap_or_default(),
            })
        });
        match entry {
            Ok(entry) => out.push(entry),
            Err(_) => complete = false,
        }
    }
    Ok((out, complete))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    /// 假的查詢：`stuck` 時永遠不結束。記下送了幾個、同時最多幾個沒結束。
    #[derive(Default)]
    struct Fake {
        profiles: usize,
        stuck: AtomicBool,
        fail: AtomicBool,
        sent: AtomicUsize,
        open: AtomicUsize,
        peak: AtomicUsize,
    }

    struct Asked(Arc<Fake>, usize);

    impl Pending for Asked {
        fn poll(&mut self) -> Option<Answer> {
            if self.0.stuck.load(Ordering::SeqCst) {
                return None;
            }
            // 要問第二次才好，讓「上一個沒結束就送下一個」抓得出來。
            if self.1 > 0 {
                self.1 -= 1;
                return None;
            }
            self.0.open.fetch_sub(1, Ordering::SeqCst);
            Some(if self.0.fail.load(Ordering::SeqCst) {
                Err(())
            } else {
                Ok((
                    vec![Usage {
                        id: "a".into(),
                        name: "A".into(),
                        sent: 1,
                        received: 2,
                    }],
                    true,
                ))
            })
        }
    }

    struct FakeBackend(Arc<Fake>);

    impl Backend for FakeBackend {
        fn profiles(&mut self) -> Result<Vec<Option<bool>>, ()> {
            Ok(vec![Some(false); self.0.profiles])
        }
        fn start(&mut self, _: usize, _: u64, _: u64) -> Result<Box<dyn Pending>, ()> {
            self.0.sent.fetch_add(1, Ordering::SeqCst);
            let open = self.0.open.fetch_add(1, Ordering::SeqCst) + 1;
            self.0.peak.fetch_max(open, Ordering::SeqCst);
            Ok(Box::new(Asked(self.0.clone(), 1)))
        }
    }

    fn fake(profiles: usize) -> Arc<Fake> {
        Arc::new(Fake {
            profiles,
            ..Fake::default()
        })
    }

    fn history(fake: &Arc<Fake>, limit_ms: u64, gate: &Arc<AtomicBool>) -> History {
        let fake = fake.clone();
        History::with_backend(
            Timing {
                limit: Duration::from_millis(limit_ms),
                ..TIMING
            },
            gate.clone(),
            Arc::new(move || Box::new(FakeBackend(fake.clone()))),
        )
    }

    fn until(mut done: impl FnMut() -> bool) {
        let began = Instant::now();
        while !done() {
            assert!(began.elapsed() < Duration::from_secs(5), "等不到");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// 等這一輪結束並收下結果。
    fn settle(history: &mut History) -> AppHistorySample {
        let mut out = None;
        until(|| {
            let answer = history.get(0);
            if history.round.is_none()
                && let Reading::Value(sample) = answer
            {
                out = Some(sample);
            }
            out.is_some()
        });
        out.unwrap()
    }

    fn minutes(n: u64) -> Instant {
        Instant::now() + Duration::from_secs(n * 60)
    }

    #[test]
    fn creating_it_asks_nothing() {
        let fake = fake(3);
        let history = history(&fake, 1_000, &Arc::default());
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(fake.sent.load(Ordering::SeqCst), 0);
        drop(history);
        assert_eq!(fake.sent.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn one_query_at_a_time_and_results_are_added_up() {
        let fake = fake(5);
        let mut history = history(&fake, 5_000, &Arc::default());
        assert!(matches!(history.get(0), Reading::Loading));
        let sample = settle(&mut history);
        assert_eq!(fake.sent.load(Ordering::SeqCst), 5);
        assert_eq!(fake.peak.load(Ordering::SeqCst), 1);
        assert!(sample.complete && sample.note.is_none());
        assert_eq!(sample.items[0].network_bytes, Reading::Value(15));
    }

    #[test]
    fn a_stuck_query_is_never_repeated() {
        let fake = fake(4);
        fake.stuck.store(true, Ordering::SeqCst);
        let gate = Arc::default();
        let mut first = history(&fake, 30, &gate);
        first.get(0);
        let mut note = None;
        until(|| {
            if let Reading::Value(sample) = first.get(0) {
                note = sample.note;
            }
            note.is_some()
        });
        assert!(note.unwrap().contains("不會重送"));
        // 之後過多久、問幾次、另開一份，都還是那一個。
        let mut second = history(&fake, 30, &gate);
        for hours in 1..50 {
            first.get_at(minutes(hours * 60));
            second.get_at(minutes(hours * 60));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(fake.sent.load(Ordering::SeqCst), 1);
        assert_eq!(fake.peak.load(Ordering::SeqCst), 1);
        // 它終於結束：這一輪不再送其他連線，而且要先退避。
        fake.stuck.store(false, Ordering::SeqCst);
        let sample = settle(&mut first);
        assert_eq!(fake.sent.load(Ordering::SeqCst), 1);
        assert!(!sample.complete);
        assert!(sample.note.unwrap().contains("4 個網路連線只查到 1 個"));
        assert_eq!(sample.items.len(), 1);
        first.get_at(minutes(9));
        assert!(first.round.is_none());
        first.get_at(minutes(11));
        assert!(first.round.is_some());
    }

    #[test]
    fn closing_does_not_wait_and_stops_asking() {
        let fake = fake(4);
        fake.stuck.store(true, Ordering::SeqCst);
        let gate: Arc<AtomicBool> = Arc::default();
        let mut history = history(&fake, 60_000, &gate);
        history.get(0);
        until(|| fake.sent.load(Ordering::SeqCst) == 1);
        let began = Instant::now();
        drop(history);
        assert!(began.elapsed() < Duration::from_millis(200));
        // 還沒結束前名額不讓出來。
        assert!(gate.load(Ordering::SeqCst));
        fake.stuck.store(false, Ordering::SeqCst);
        until(|| !gate.load(Ordering::SeqCst));
        assert_eq!(fake.sent.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_result_is_kept_for_ten_minutes() {
        let fake = fake(1);
        let mut history = history(&fake, 5_000, &Arc::default());
        history.get(0);
        settle(&mut history);
        history.get_at(minutes(9));
        assert!(history.round.is_none());
        assert_eq!(fake.sent.load(Ordering::SeqCst), 1);
        assert!(matches!(history.get_at(minutes(11)), Reading::Value(_)));
        until(|| fake.sent.load(Ordering::SeqCst) == 2);
    }

    #[test]
    fn failures_back_off_and_say_why() {
        let delays: Vec<_> = (1..6).map(|n| backoff(n, TIMING).as_secs() / 60).collect();
        assert_eq!(delays, [10, 20, 40, 60, 60]);
        let fake = fake(2);
        fake.fail.store(true, Ordering::SeqCst);
        let mut history = history(&fake, 5_000, &Arc::default());
        history.get(0);
        let sample = settle(&mut history);
        assert!(!sample.complete && sample.items.is_empty());
        assert!(sample.note.unwrap().contains("回報失敗。約 10 分鐘後再試"));
        history.get_at(minutes(11));
        let sample = settle(&mut history);
        assert!(sample.note.unwrap().contains("約 20 分鐘後再試"));
        assert_eq!(fake.sent.load(Ordering::SeqCst), 4);
    }

    #[test]
    fn deleting_history_drops_old_results_and_asks_from_then() {
        let fake = fake(1);
        let mut history = history(&fake, 5_000, &Arc::default());
        history.get(0);
        settle(&mut history);
        let since = now_filetime();
        assert!(matches!(history.get(since), Reading::Loading));
        until(|| fake.sent.load(Ordering::SeqCst) == 2);
    }

    #[test]
    fn a_query_stuck_since_before_the_deletion_is_explained_not_loading() {
        let fake = fake(1);
        fake.stuck.store(true, Ordering::SeqCst);
        let mut history = history(&fake, 30, &Arc::default());
        history.get(0);
        let since = now_filetime();
        assert!(matches!(history.get(since), Reading::Loading));
        until(|| {
            history.get(since).get().is_some_and(|sample| {
                sample.items.is_empty()
                    && !sample.querying
                    && sample.note.as_deref().is_some_and(|n| n.contains("逾時"))
            })
        });
        fake.stuck.store(false, Ordering::SeqCst);
    }

    #[test]
    fn names() {
        assert_eq!(app_name("Edge", r"\device\a\msedge.exe"), "Edge");
        assert_eq!(app_name("", r"\device\a\msedge.exe"), "msedge.exe");
        assert_eq!(app_name(" ", ""), "系統");
    }

    #[test]
    fn unknown_cost_is_not_shown_as_zero() {
        let mut data = HashMap::<String, Sum>::new();
        data.entry("a".into()).or_default().add("A", None, 1, 2);
        data.entry("a".into())
            .or_default()
            .add("A", Some(false), 3, 4);
        data.entry("b".into())
            .or_default()
            .add("B", Some(true), 1, 1);
        data.entry("b".into()).or_default().add("B", None, 0, 0);
        let found = rows(data);
        assert_eq!(found[0].network_bytes, Reading::Value(10));
        assert_eq!(found[0].metered_bytes, Reading::Incomplete);
        assert_eq!(found[0].non_metered_bytes, Reading::Incomplete);
        // 查不到計費但沒有流量：另一邊的數字仍然完整。
        assert_eq!(found[1].metered_bytes, Reading::Value(2));
        assert_eq!(found[1].non_metered_bytes, Reading::Value(0));
    }

    #[test]
    fn attribution_id_separates_programs_with_the_same_name() {
        let mut data = HashMap::<String, Sum>::new();
        data.entry("a".into())
            .or_default()
            .add("Editor", Some(false), 1, 2);
        data.entry("b".into())
            .or_default()
            .add("Editor", Some(true), 3, 4);
        data.entry("a".into())
            .or_default()
            .add("Editor", Some(true), 5, 6);
        let found = rows(data);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].attribution_id.as_ref(), "a");
        assert_eq!(found[0].network_bytes, Reading::Value(14));
        assert_eq!(found[1].network_bytes, Reading::Value(7));
        assert_eq!(found[0].name, found[1].name);
    }
}
