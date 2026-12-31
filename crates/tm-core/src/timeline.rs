//! 效能頁的時間範圍，以及跨日紀錄排成固定格數的時間軸。
//!
//! 一格是一段固定長度的時間；那段沒有任何紀錄就是空的（畫面留空白，不補 0、不連線）。

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;

use crate::daylog::{self, MINUTE_MS, Minute};
use crate::history::{Busy, History, Point};
use crate::model::counted;

/// 長範圍分成幾格：24 小時一格 3 分鐘、7 天 21 分鐘、30 天 90 分鐘。
pub const SLOTS: u64 = 480;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Range {
    /// 60 秒。
    #[default]
    Minute,
    HalfHour,
    Day,
    Week,
    Month,
}

impl Range {
    pub const ALL: [Self; 5] = [
        Self::Minute,
        Self::HalfHour,
        Self::Day,
        Self::Week,
        Self::Month,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Minute => crate::t!(core::timeline::minute),
            Self::HalfHour => crate::t!(core::timeline::half_hour),
            Self::Day => crate::t!(core::timeline::day),
            Self::Week => crate::t!(core::timeline::week),
            Self::Month => crate::t!(core::timeline::month),
        }
    }

    pub fn span_ms(self) -> u64 {
        match self {
            Self::Minute => MINUTE_MS,
            Self::HalfHour => crate::history::SPAN_MS,
            Self::Day => 24 * 60 * MINUTE_MS,
            Self::Week => 7 * 24 * 60 * MINUTE_MS,
            Self::Month => daylog::KEEP_DAYS * 24 * 60 * MINUTE_MS,
        }
    }

    /// 要讀硬碟上的紀錄（不是記憶體裡最近 30 分鐘）。
    pub fn is_stored(self) -> bool {
        matches!(self, Self::Day | Self::Week | Self::Month)
    }
}

/// 連續幾分鐘加起來涵蓋不到這麼久、前後都沒紀錄的，是零星醒來記到的，圖上不畫。
const BLIP_MS: u64 = 90_000;

/// 空白的原因。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blank {
    Asleep,
    Off,
    Paused,
    Closed,
    Unknown,
}

impl Blank {
    pub fn label(self) -> &'static str {
        match self {
            Self::Asleep => crate::t!(core::timeline::asleep),
            Self::Off => crate::t!(core::timeline::off),
            Self::Paused => crate::t!(core::timeline::paused),
            Self::Closed => crate::t!(core::timeline::closed),
            Self::Unknown => crate::t!(core::timeline::unknown),
        }
    }
}

/// Windows 系統事件記錄裡的一件電源事件。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    /// 開始關機或重新開機。
    Down,
    /// 進入睡眠或休眠（快速啟動的關機也會記）。
    Sleep,
    /// 開機；`fast` 是快速啟動。
    Boot { fast: bool },
}

#[derive(Clone, Debug, Default)]
pub struct PowerLog {
    /// 事件記錄最早留到什麼時候；`None`＝讀不到。
    pub since_ms: Option<u64>,
    /// （時刻, 事件），照記錄的順序。
    pub events: Vec<(u64, Power)>,
}

/// 記憶體裡的一點換成紀錄的樣子。
pub fn live_record(point: &Point) -> Minute {
    let known = |values: &mut dyn Iterator<Item = Option<f32>>| {
        values.flatten().fold(None, |a: Option<f64>, b| {
            Some(a.unwrap_or(0.0) + f64::from(b))
        })
    };
    let trace = &point.perf;
    let programs = |list: &[Busy]| {
        list.iter()
            .map(|busy| daylog::Program {
                name: busy.name.to_string(),
                value: busy.value,
            })
            .collect::<Vec<_>>()
    };
    Minute {
        at_ms: point.at_ms,
        samples: 1,
        covered_ms: point.covered_ms,
        cpu_percent: trace.cpu.map(f64::from),
        memory_in_use_bytes: trace.memory_in_use.map(f64::from),
        disk_read_bytes_per_second: known(&mut trace.disks.iter().map(|d| d.read)),
        disk_write_bytes_per_second: known(&mut trace.disks.iter().map(|d| d.write)),
        network_send_bits_per_second: known(
            &mut counted(&trace.networks, |n| n.is_virtual).map(|n| n.send),
        ),
        network_receive_bits_per_second: known(
            &mut counted(&trace.networks, |n| n.is_virtual).map(|n| n.receive),
        ),
        gpu_percent: trace
            .gpus
            .iter()
            .filter_map(|g| g.usage)
            .reduce(f32::max)
            .map(f64::from),
        top_cpu: programs(&point.busy_cpu),
        top_memory: programs(&point.busy_memory),
        top_disk: point.busy_disk.as_deref().map(programs),
        top_network: point.busy_network.as_deref().map(programs),
        top_gpu: point.busy_gpu.as_deref().map(programs),
        slept_ms: point.slept_ms,
        started: point.started,
    }
}

/// 一段時間的用量：硬碟上每分鐘的紀錄，加上記憶體裡的秒級紀錄。
#[derive(Debug, Default)]
pub struct Recorded {
    /// 舊的在前。
    pub records: Vec<Minute>,
    /// 有用到硬碟上的分鐘紀錄。
    pub stored: bool,
    /// 紀錄涵蓋到哪裡（不含）。
    pub end_ms: Option<u64>,
    /// 讀檔時要告訴使用者的事。
    pub warning: Option<String>,
}

/// `folder` 是歷史資料夾。同一分鐘兩邊都有時，用涵蓋得多的那一份（一樣多用秒級的）。
pub fn recorded(
    folder: Option<&Path>,
    live: &History,
    from_ms: u64,
    to_ms: u64,
) -> io::Result<Recorded> {
    // 每一分鐘秒級紀錄涵蓋多久（看整個記憶體裡的，不受要求的範圍限制）。
    let mut seconds: HashMap<u64, u64> = HashMap::new();
    let mut recent: Vec<Minute> = Vec::new();
    for point in live.points() {
        *seconds.entry(point.at_ms / MINUTE_MS).or_default() += point.covered_ms;
        if (from_ms..=to_ms).contains(&point.at_ms) {
            recent.push(live_record(point));
        }
    }
    let mut warning = None;
    let mut records = Vec::new();
    if let Some(folder) = folder {
        let (found, problem) = daylog::read(folder, from_ms, to_ms)?;
        warning = problem;
        records = found
            .into_iter()
            .filter(|r| {
                let live = seconds.get(&(r.at_ms / MINUTE_MS));
                live.is_none_or(|&live| r.duration_ms() > live)
            })
            .collect();
    }
    let stored = !records.is_empty();
    let minutes: HashSet<u64> = records.iter().map(|r| r.at_ms / MINUTE_MS).collect();
    recent.retain(|r| !minutes.contains(&(r.at_ms / MINUTE_MS)));
    // 分鐘紀錄的時間是那一分鐘的開頭，結尾要再加一分鐘；秒級的時間就是結尾。
    let end_ms = records
        .iter()
        .map(|r| r.at_ms + MINUTE_MS)
        .chain(recent.iter().map(|r| r.at_ms + 1))
        .max();
    records.extend(recent);
    records.sort_by_key(|r| r.at_ms);
    Ok(Recorded {
        records,
        stored,
        end_ms,
        warning,
    })
}

/// 記憶體裡的秒級紀錄併成一分鐘一筆（檔案還沒寫到的最近幾分鐘靠它）。
pub fn live_minutes(live: &History) -> Vec<Minute> {
    let records: Vec<Minute> = live.points().map(live_record).collect();
    records
        .chunk_by(|a, b| a.at_ms / MINUTE_MS == b.at_ms / MINUTE_MS)
        .map(|group| {
            let mut merged = daylog::merge(group);
            merged.at_ms = merged.at_ms / MINUTE_MS * MINUTE_MS;
            merged
        })
        .collect()
}

#[derive(Clone, Debug, Default)]
pub struct Timeline {
    pub from_ms: u64,
    pub to_ms: u64,
    pub slot_ms: u64,
    pub slots: Vec<Option<Minute>>,
    /// 畫線用的：跟 `slots` 一樣，但不含零星醒來的那幾分鐘。
    drawn: Vec<Option<Minute>>,
    /// 電腦睡眠的時段（起, 迄），舊的在前。
    pub asleep: Vec<(u64, u64)>,
    /// 工作管理員沒開著的時段。
    closed: Vec<(u64, u64)>,
    /// 電腦關機的時段。
    off: Vec<(u64, u64)>,
    /// 使用者暫停紀錄的時段。
    paused: Vec<(u64, u64)>,
    /// 沒有正常關機紀錄、分不出是關機還是沒開 TM 的時段。
    unsure: Vec<(u64, u64)>,
    /// 最早的一筆紀錄；`None`＝完全沒有紀錄。
    pub first_ms: Option<u64>,
    /// 讀檔時要告訴使用者的話。
    pub warning: Option<String>,
}

impl Timeline {
    /// 排成時間軸。同一分鐘檔案與記憶體都有時，用涵蓋得久的那一份。
    pub fn build(stored: Vec<Minute>, live: Vec<Minute>, range: Range, now_ms: u64) -> Self {
        let slot_ms = (range.span_ms() / SLOTS).max(MINUTE_MS);
        // 格線對齊整點倍數，重讀時同一段時間不會換格。圖只畫到現在：
        // 還沒走滿的最後一格併進前一格，每一格都至少一格寬。
        let from_ms = (now_ms.div_ceil(slot_ms).max(SLOTS) - SLOTS) * slot_ms;
        let to_ms = now_ms.max(from_ms + slot_ms);
        let count = ((to_ms - from_ms) / slot_ms).clamp(1, SLOTS);
        let mut minutes = std::collections::BTreeMap::<u64, Minute>::new();
        for record in stored.into_iter().chain(live) {
            let key = record.at_ms / MINUTE_MS;
            match minutes.get_mut(&key) {
                Some(kept) => {
                    // 兩份的睡眠、剛開啟等記號都留著。
                    let slept = kept.slept_ms.max(record.slept_ms);
                    let started = kept.started || record.started;
                    if Minute::duration_ms(kept) < record.duration_ms() {
                        *kept = record;
                    }
                    (kept.slept_ms, kept.started) = (slept, started);
                }
                None => {
                    minutes.insert(key, record);
                }
            }
        }
        let mut earlier: Vec<Minute> = minutes
            .into_values()
            .filter(|r| r.at_ms <= now_ms)
            .collect();
        let records = earlier.split_off(earlier.partition_point(|r| r.at_ms < from_ms));
        let slot = |r: &Minute| ((r.at_ms - from_ms) / slot_ms).min(count - 1);
        let arrange = |records: &[Minute]| {
            let mut slots = vec![None; count as usize];
            for group in records.chunk_by(|a, b| slot(a) == slot(b)) {
                slots[slot(&group[0]) as usize] = Some(daylog::merge(group));
            }
            slots
        };
        let slots = arrange(&records);
        // 零星醒來：很短、而且不是剛剛（剛開啟的幾秒要看得到）。
        let lasting: Vec<Minute> = records
            .chunk_by(|a, b| b.at_ms - a.at_ms <= MINUTE_MS)
            .filter(|run| {
                run.iter().map(Minute::duration_ms).sum::<u64>() > BLIP_MS
                    || run[run.len() - 1].at_ms + 2 * MINUTE_MS >= now_ms
            })
            .flatten()
            .cloned()
            .collect();
        let drawn = arrange(&lasting);
        // 中間只隔醒來那一下的幾段睡眠接成一段。
        let mut asleep: Vec<(u64, u64)> = Vec::new();
        for r in records.iter().filter(|r| r.slept_ms > 0) {
            let from = r.at_ms.saturating_sub(r.slept_ms).max(from_ms);
            match asleep.last_mut() {
                Some(last) if from <= last.1 + 2 * MINUTE_MS => last.1 = r.at_ms,
                _ => asleep.push((from, r.at_ms)),
            }
        }
        // 圖的左邊緣以前那一筆也要看：之後一直沒開的話，空白從它開始。
        let all: Vec<&Minute> = earlier.last().into_iter().chain(&records).collect();
        let closed = all
            .windows(2)
            .filter(|pair| pair[1].started)
            .map(|pair| (pair[0].at_ms + MINUTE_MS, pair[1].at_ms))
            .collect();
        Self {
            from_ms,
            to_ms,
            slot_ms,
            slots,
            drawn,
            asleep,
            closed,
            off: Vec::new(),
            paused: Vec::new(),
            unsure: Vec::new(),
            first_ms: records.first().map(|r| r.at_ms),
            warning: None,
        }
    }

    /// 讀硬碟（在背景叫）。`folder` 是 `None`＝沒有存紀錄的地方。
    pub fn load(
        folder: Option<&Path>,
        live: &History,
        range: Range,
        now_ms: u64,
    ) -> Result<Self, String> {
        let mut stored = Vec::new();
        let mut warning = None;
        let mut first = None;
        if let Some(folder) = folder {
            let from = now_ms.saturating_sub(range.span_ms() + range.span_ms() / SLOTS);
            let failed = |e: std::io::Error| crate::t!(core::record::read_failed(&e.to_string()));
            (stored, warning) = daylog::read(folder, from, now_ms).map_err(failed)?;
            stored.extend(daylog::last_before(folder, from).map_err(failed)?);
            first = daylog::first_at(folder).map_err(failed)?;
        }
        let mut timeline = Self::build(stored, live_minutes(live), range, now_ms);
        timeline.first_ms = [first, timeline.first_ms].into_iter().flatten().min();
        timeline.warning = warning;
        timeline.paused = folder.map(daylog::pauses).unwrap_or_default();
        Ok(timeline)
    }

    /// 加上進行中、還沒寫進檔案的暫停。
    pub fn pausing(&mut self, from_ms: Option<u64>, now_ms: u64) {
        self.paused.extend(from_ms.map(|from| (from, now_ms)));
    }

    /// 照系統事件記錄分出關機的時段。記錄沒涵蓋到的空白分不出是關機還是沒開 TM，
    /// 不標「TM 沒有開著」。
    pub fn apply_power(&mut self, log: &PowerLog) {
        let Some(since) = log.since_ms else {
            self.closed.clear();
            return;
        };
        self.closed.retain_mut(|(from, to)| {
            *from = (*from).max(since);
            from < to
        });
        let (mut down, mut sleep, mut booted) = (None, None, since);
        for &(at, event) in &log.events {
            match event {
                Power::Down => down = Some(at),
                Power::Sleep => sleep = Some(at),
                Power::Boot { fast } => {
                    match down.take().or(sleep.filter(|_| fast)) {
                        Some(from) => self.off.push((from, at)),
                        // 斷電、當機：不知道什麼時候停的。
                        None => self.unsure.push((booted, at)),
                    }
                    (sleep, booted) = (None, at);
                }
            }
        }
    }

    /// 整張圖涵蓋多久：左邊緣是 `from_ms`、右邊緣是 `to_ms`。
    pub fn span_ms(&self) -> u64 {
        self.to_ms - self.from_ms
    }

    /// 圖上離右邊緣幾秒的位置是什麼時刻。
    pub fn at_age(&self, seconds: f32) -> u64 {
        let ago = (f64::from(seconds.max(0.)) * 1000.) as u64;
        self.to_ms.saturating_sub(ago).max(self.from_ms)
    }

    /// 那一格結束的時間（最後一格到現在為止）。
    pub fn slot_end(&self, start_ms: u64) -> u64 {
        let last = self.from_ms + (self.slots.len() as u64).saturating_sub(1) * self.slot_ms;
        if start_ms >= last {
            self.to_ms
        } else {
            start_ms + self.slot_ms
        }
    }

    /// 圖上的點：（距右邊緣秒數, 值），舊的在前；沒紀錄的格子是 `None`。
    /// 比一格寬的最後一格給兩個點，整格指到的都是它。
    pub fn series(&self, read: impl Fn(&Minute) -> Option<f64>) -> Vec<(f32, Option<f32>)> {
        let half = self.slot_ms / 2;
        let mut points = Vec::with_capacity(self.slots.len() + 1);
        for (i, slot) in self.drawn.iter().enumerate() {
            let start = self.from_ms + i as u64 * self.slot_ms;
            let value = slot.as_ref().and_then(&read).map(|v| v as f32);
            let age = |at: u64| self.to_ms.saturating_sub(at) as f32 / 1000.0;
            points.push((age(start + half), value));
            let tail = self.slot_end(start).saturating_sub(half);
            if tail > start + half {
                points.push((age(tail), value));
            }
        }
        points
    }

    /// 這個時刻沒有線的話是為什麼；有畫線（又不在睡眠中）是 `None`。
    pub fn blank_at(&self, at_ms: u64) -> Option<Blank> {
        let within = |list: &[(u64, u64)]| list.iter().any(|&(a, b)| a <= at_ms && at_ms < b);
        if within(&self.asleep) {
            return Some(Blank::Asleep);
        }
        let index = at_ms.checked_sub(self.from_ms)? / self.slot_ms.max(1);
        let index = (index as usize).min(self.drawn.len().checked_sub(1)?);
        self.drawn[index].is_none().then(|| {
            if within(&self.off) {
                Blank::Off
            } else if within(&self.paused) {
                Blank::Paused
            } else if within(&self.unsure) {
                Blank::Unknown
            } else if within(&self.closed) {
                Blank::Closed
            } else {
                Blank::Unknown
            }
        })
    }

    /// 這個時刻沒有用量紀錄的原因。那一格點得到紀錄（例如睡眠中醒一下）就不算沒有。
    pub fn no_usage_at(&self, at_ms: u64) -> Option<Blank> {
        match self.slot_at(at_ms) {
            Some((_, Some(_))) => None,
            _ => self.blank_at(at_ms),
        }
    }

    /// 這個時刻落在哪一格：（那格開始的時間, 那格的紀錄）。
    pub fn slot_at(&self, at_ms: u64) -> Option<(u64, Option<&Minute>)> {
        if at_ms > self.to_ms {
            return None;
        }
        let index = (at_ms.checked_sub(self.from_ms)? / self.slot_ms.max(1))
            .min((self.slots.len() as u64).checked_sub(1)?);
        let slot = self.slots.get(usize::try_from(index).ok()?)?;
        Some((self.from_ms + index * self.slot_ms, slot.as_ref()))
    }

    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Snapshot;

    const NOW: u64 = 20_000 * 24 * 60 * MINUTE_MS;

    fn record(minutes_ago: u64, cpu: f64) -> Minute {
        Minute {
            at_ms: NOW - minutes_ago * MINUTE_MS,
            samples: 60,
            covered_ms: MINUTE_MS,
            cpu_percent: Some(cpu),
            ..Minute::default()
        }
    }

    #[test]
    fn time_without_records_stays_empty_not_zero() {
        // 兩小時前開了三分鐘，之後關著，最近三分鐘又開。
        let stored = vec![
            record(120, 10.0),
            record(119, 20.0),
            record(118, 30.0),
            record(2, 50.0),
        ];
        let line = Timeline::build(stored, Vec::new(), Range::Day, NOW);
        assert_eq!(line.slot_ms, 3 * MINUTE_MS);
        assert_eq!(line.slots.len() as u64, SLOTS);
        let series = line.series(|m| m.cpu_percent);
        let known: Vec<f32> = series.iter().filter_map(|p| p.1).collect();
        assert_eq!(known, [20.0, 50.0]);
        let (start, found) = line.slot_at(NOW - 119 * MINUTE_MS).unwrap();
        assert_eq!(start, NOW - 120 * MINUTE_MS);
        assert_eq!(found.unwrap().cpu_percent, Some(20.0));
        assert_eq!(line.slot_at(NOW - 60 * MINUTE_MS).unwrap().1, None);
        assert_eq!(line.first_ms, Some(NOW - 120 * MINUTE_MS));
        // 沒紀錄的欄位是 None。
        assert!(line.series(|m| m.gpu_percent).iter().all(|p| p.1.is_none()));
    }

    #[test]
    fn the_longer_covering_copy_of_a_minute_wins() {
        let stored = vec![record(10, 10.0)];
        let mut short = record(10, 90.0);
        short.covered_ms = 1000;
        let fresh = record(1, 40.0);
        let line = Timeline::build(stored, vec![short, fresh], Range::Day, NOW);
        // 看格子裡的紀錄（單獨一分鐘的圖上不畫）。
        let known: Vec<f64> = line
            .slots
            .iter()
            .flatten()
            .filter_map(|m| m.cpu_percent)
            .collect();
        assert_eq!(known, [10.0, 40.0]);
    }

    #[test]
    fn minutes_not_yet_written_come_from_memory() {
        let mut live = History::default();
        for second in 0..90 {
            let mut perf = crate::PerfSample::default();
            perf.cpu.total = crate::Reading::Value(25.0);
            live.push(&Snapshot {
                at_ms: NOW - 120_000 + second * 1000,
                perf: std::sync::Arc::new(perf),
                ..Snapshot::default()
            });
        }
        let minutes = live_minutes(&live);
        assert_eq!(minutes.len(), 2);
        assert_eq!(minutes[0].at_ms, NOW - 2 * MINUTE_MS);
        let line = Timeline::load(None, &live, Range::Week, NOW).unwrap();
        assert!(!line.is_empty());
        assert_eq!(line.first_ms, Some(NOW - 2 * MINUTE_MS));
        assert!(
            Timeline::load(None, &History::default(), Range::Month, NOW)
                .unwrap()
                .is_empty()
        );
    }

    /// 格線剛過（或快到）時：最左邊點得到、最右邊是現在、游標看到的值就是點下去的那一格。
    #[test]
    fn every_slot_can_be_pointed_at_and_the_right_edge_is_now() {
        for range in [Range::Day, Range::Week, Range::Month] {
            let slot_ms = range.span_ms() / SLOTS;
            for past in [0, MINUTE_MS, slot_ms / 2, slot_ms - MINUTE_MS] {
                let now = NOW + past;
                let stored: Vec<Minute> = (0..range.span_ms() / MINUTE_MS)
                    .map(|i| {
                        let at = now - i * MINUTE_MS;
                        Minute {
                            at_ms: at,
                            ..record(0, (at / slot_ms % 97) as f64)
                        }
                    })
                    .collect();
                let line = Timeline::build(stored, Vec::new(), range, now);
                assert_eq!(line.to_ms, now, "{range:?} +{past}");
                assert!(line.from_ms >= now - range.span_ms());
                let series = line.series(|m| m.cpu_percent);
                let middles = (0..line.slots.len() as u64)
                    .map(|i| line.from_ms + i * line.slot_ms + line.slot_ms / 2);
                for at in [line.from_ms, now].into_iter().chain(middles) {
                    let found = line.slot_at(at).expect("點得到").1.unwrap();
                    let age = (now - at) as f32 / 1000.;
                    let shown = series
                        .iter()
                        .min_by(|a, b| (a.0 - age).abs().total_cmp(&(b.0 - age).abs()))
                        .unwrap();
                    assert!((shown.0 - age).abs() <= line.slot_ms as f32 / 2000. + 1.);
                    assert_eq!(
                        shown.1,
                        found.cpu_percent.map(|v| v as f32),
                        "{range:?} +{past} at {age}"
                    );
                }
            }
        }
    }

    #[test]
    fn reads_the_stored_files_and_reports_the_first_record() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/testdata")
            .join(format!("timeline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let old = record(10 * 24 * 60, 5.0);
        let new = record(30, 60.0);
        for r in [&old, &new] {
            let day = r.at_ms / (24 * 60 * MINUTE_MS);
            let line = serde_json::to_string(r).unwrap();
            std::fs::write(folder.join(format!("day-{day}.jsonl")), line + "\n").unwrap();
        }
        let live = History::default();
        let day = Timeline::load(Some(&folder), &live, Range::Day, NOW).unwrap();
        // 這個範圍裡只有一筆，但紀錄是從十天前開始的。
        assert_eq!(day.slots.iter().flatten().count(), 1);
        assert_eq!(day.first_ms, Some(old.at_ms));
        let month = Timeline::load(Some(&folder), &live, Range::Month, NOW).unwrap();
        assert_eq!(month.slots.iter().flatten().count(), 2);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// 假時鐘：從 `from` 到 `to`（分鐘前）每秒取一次，CPU 固定；`slept` 是醒來第一筆看到的睡眠分鐘數。
    fn awake(
        all: &mut daylog::Aggregator,
        out: &mut Vec<Minute>,
        from: u64,
        seconds: u64,
        slept: u64,
    ) {
        for second in 0..seconds {
            let mut perf = crate::PerfSample::default();
            perf.cpu.total = crate::Reading::Value(30.0);
            out.extend(all.push(&Snapshot {
                at_ms: NOW - from * MINUTE_MS + second * 1000,
                perf: std::sync::Arc::new(perf),
                restarted: second == 0 && slept > 0,
                slept_ms: if second == 0 { slept * MINUTE_MS } else { 0 },
                ..Snapshot::default()
            }));
        }
    }

    fn lines(line: &Timeline) -> usize {
        line.series(|m| m.cpu_percent)
            .iter()
            .filter(|p| p.1.is_some())
            .count()
    }

    fn known_at(line: &Timeline, minutes_ago: u64) -> bool {
        let age = (line.to_ms - (NOW - minutes_ago * MINUTE_MS)) as f32 / 1000.0;
        let half = line.slot_ms as f32 / 2000.0;
        line.series(|m| m.cpu_percent)
            .iter()
            .any(|p| (p.0 - age).abs() <= half && p.1.is_some())
    }

    const RANGES: [Range; 3] = [Range::Day, Range::Week, Range::Month];

    #[test]
    fn traditional_sleep_is_marked_and_not_averaged_in() {
        let (mut all, mut out) = (daylog::Aggregator::default(), Vec::new());
        awake(&mut all, &mut out, 600, 600, 0);
        // 睡了九小時。
        awake(&mut all, &mut out, 50, 3000, 540);
        out.extend(all.finish());
        let woke = out.iter().find(|r| r.slept_ms > 0).unwrap();
        assert_eq!(woke.covered_ms, 60_000);
        for range in RANGES {
            let line = Timeline::build(out.clone(), Vec::new(), range, NOW);
            assert_eq!(line.blank_at(NOW - 300 * MINUTE_MS), Some(Blank::Asleep));
            assert!(lines(&line) > 0);
        }
    }

    #[test]
    fn wake_blips_during_modern_standby_are_not_drawn_but_can_be_picked() {
        let (mut all, mut out) = (daylog::Aggregator::default(), Vec::new());
        awake(&mut all, &mut out, 600, 600, 0);
        // 每 15 分鐘醒 10 秒。
        for ago in (60..=570).rev().step_by(15) {
            awake(&mut all, &mut out, ago, 10, 14);
        }
        awake(&mut all, &mut out, 30, 1800, 29);
        out.extend(all.finish());
        for range in RANGES {
            let line = Timeline::build(out.clone(), Vec::new(), range, NOW);
            // 醒來的那一刻附近（不在頭尾兩段的格子）沒有畫線，但點得到紀錄。
            assert!(!known_at(&line, 300), "{range:?}");
            assert_eq!(line.blank_at(NOW - 307 * MINUTE_MS), Some(Blank::Asleep));
            assert!(line.slot_at(NOW - 300 * MINUTE_MS).unwrap().1.is_some());
            // 格子裡點得到紀錄：不能說沒有用量紀錄。
            assert_eq!(line.no_usage_at(NOW - 300 * MINUTE_MS), None);
        }
    }

    #[test]
    fn a_few_minutes_open_still_shows() {
        let (mut all, mut out) = (daylog::Aggregator::default(), Vec::new());
        awake(&mut all, &mut out, 300, 180, 0);
        out.extend(all.finish());
        for range in RANGES {
            let line = Timeline::build(out.clone(), Vec::new(), range, NOW);
            assert!(known_at(&line, 299), "{range:?}");
        }
        // 剛開啟幾秒也看得到。
        let now = vec![Minute {
            covered_ms: 5000,
            ..record(0, 10.0)
        }];
        assert!(lines(&Timeline::build(now, Vec::new(), Range::Day, NOW)) > 0);
    }

    #[test]
    fn closed_and_reopened_reads_differently_from_sleep() {
        let mut stored: Vec<Minute> = (0..5).map(|i| record(600 - i, 20.0)).collect();
        stored.extend((0..5).map(|i| record(100 - i, 20.0)));
        stored[5].started = true;
        let line = Timeline::build(stored.clone(), Vec::new(), Range::Day, NOW);
        assert_eq!(line.blank_at(NOW - 300 * MINUTE_MS), Some(Blank::Closed));
        assert_eq!(line.blank_at(NOW - 599 * MINUTE_MS), None);
        // 舊紀錄沒有記號：不猜。
        stored[5].started = false;
        let line = Timeline::build(stored, Vec::new(), Range::Day, NOW);
        assert_eq!(line.blank_at(NOW - 300 * MINUTE_MS), Some(Blank::Unknown));
    }

    #[test]
    fn switched_off_paused_and_closed_each_say_so() {
        let ago = |minutes: u64| NOW - minutes * MINUTE_MS;
        let mut stored: Vec<Minute> = (0..5).map(|i| record(600 - i, 20.0)).collect();
        stored.extend((0..5).map(|i| record(100 - i, 20.0)));
        stored[5].started = true;
        let why = |log: &PowerLog, minutes: u64| {
            let mut line = Timeline::build(stored.clone(), Vec::new(), Range::Day, NOW);
            line.apply_power(log);
            line.blank_at(ago(minutes))
        };
        let log = |events: &[(u64, Power)]| PowerLog {
            since_ms: Some(ago(10_000)),
            events: events.iter().map(|&(m, e)| (ago(m), e)).collect(),
        };
        // 關掉 TM 後繼續用、晚上關機、開機後過一陣子才開 TM：三段。
        for fast in [false, true] {
            let down = if fast { Power::Sleep } else { Power::Down };
            let night = log(&[(500, down), (300, Power::Boot { fast })]);
            assert_eq!(why(&night, 550), Some(Blank::Closed), "{fast}");
            assert_eq!(why(&night, 400), Some(Blank::Off), "{fast}");
            assert_eq!(why(&night, 200), Some(Blank::Closed), "{fast}");
        }
        // 沒有開關機：只是沒開 TM。
        assert_eq!(why(&log(&[]), 400), Some(Blank::Closed));
        // 斷電（沒有關機紀錄就開機）：分不出來。睡眠不能當成完整開機前的關機。
        let cut = log(&[(500, Power::Sleep), (300, Power::Boot { fast: false })]);
        assert_eq!(why(&cut, 400), Some(Blank::Unknown));
        assert_eq!(why(&cut, 200), Some(Blank::Closed));
        // 讀不到事件記錄、或記錄沒留到那麼早。
        assert_eq!(why(&PowerLog::default(), 400), Some(Blank::Unknown));
        let short = PowerLog {
            since_ms: Some(ago(200)),
            events: Vec::new(),
        };
        assert_eq!(why(&short, 400), Some(Blank::Unknown));
        assert_eq!(why(&short, 150), Some(Blank::Closed));
    }

    /// 圖的左邊緣以前那一筆、暫停的那一段都從硬碟讀得到。
    #[test]
    fn the_blank_before_the_range_and_the_pause_are_read_from_disk() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/testdata")
            .join(format!("timeline-gap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let friday = record(3 * 24 * 60, 5.0);
        let mut today: Vec<Minute> = (0..3).map(|i| record(100 - i, 60.0)).collect();
        today[0].started = true;
        for r in today.iter().chain([&friday]) {
            let day = r.at_ms / (24 * 60 * MINUTE_MS);
            let path = folder.join(format!("day-{day}.jsonl"));
            let mut text = std::fs::read_to_string(&path).unwrap_or_default();
            text += &(serde_json::to_string(r).unwrap() + "\n");
            std::fs::write(path, text).unwrap();
        }
        let ago = |minutes: u64| NOW - minutes * MINUTE_MS;
        std::fs::write(
            folder.join("pauses.jsonl"),
            format!("[{},{}]\n", ago(300), ago(200)),
        )
        .unwrap();
        let line = Timeline::load(Some(&folder), &History::default(), Range::Day, NOW).unwrap();
        assert_eq!(line.blank_at(ago(1000)), Some(Blank::Closed));
        assert_eq!(line.blank_at(ago(250)), Some(Blank::Paused));
        assert_eq!(line.blank_at(ago(150)), Some(Blank::Closed));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn old_blips_without_marks_are_not_dots_either() {
        let stored: Vec<Minute> = (1..30)
            .map(|i| Minute {
                covered_ms: 10_000,
                ..record(i * 15, 20.0)
            })
            .collect();
        for range in RANGES {
            let line = Timeline::build(stored.clone(), Vec::new(), range, NOW);
            assert_eq!(lines(&line), 0, "{range:?}");
            assert_eq!(line.blank_at(NOW - 150 * MINUTE_MS), Some(Blank::Unknown));
        }
    }
}
