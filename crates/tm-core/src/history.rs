//! 最近 30 分鐘：效能快照加上每一刻最忙的幾個程式。

use std::collections::VecDeque;
use std::sync::Arc;

use crate::model::{
    AcceleratorSample, GpuEngineId, PerfSample, Process, ProcessKey, ProcessKind, Snapshot, Text,
};
use crate::rate::{MAX_GAP_MS, covered_ms};
use crate::reading::Reading;

/// 保留多久。
pub const SPAN_MS: u64 = 30 * 60 * 1000;
/// 每一刻記幾個最忙的。
pub const TOP: usize = 6;

#[derive(Clone, Debug)]
pub struct Busy {
    pub key: ProcessKey,
    pub name: Text,
    pub cpu: Reading<f32>,
    pub memory: Reading<u64>,
}

/// 曲線只要數字：整份效能快照（名稱、位址、統計表）留 30 分鐘太占記憶體。
#[derive(Clone, Debug)]
pub struct Trace {
    pub cpu: Option<f32>,
    pub kernel: Option<f32>,
    pub logical: Box<[Option<f32>]>,
    pub watts: Option<f32>,
    /// 位元組。
    pub memory_in_use: Option<f32>,
    pub disks: Box<[DiskTrace]>,
    pub networks: Box<[NetworkTrace]>,
    pub gpus: Box<[AcceleratorTrace]>,
    pub npus: Box<[AcceleratorTrace]>,
}

#[derive(Clone, Copy, Debug)]
pub struct DiskTrace {
    pub number: u32,
    pub active: Option<f32>,
    pub read: Option<f32>,
    pub write: Option<f32>,
}

#[derive(Clone, Copy, Debug)]
pub struct NetworkTrace {
    pub id: u64,
    pub send: Option<f32>,
    pub receive: Option<f32>,
    pub is_virtual: bool,
}

#[derive(Clone, Debug)]
pub struct AcceleratorTrace {
    pub id: u64,
    pub usage: Option<f32>,
    pub dedicated: Option<f32>,
    pub shared: Option<f32>,
    pub engines: Box<[(GpuEngineId, Option<f32>)]>,
}

impl Trace {
    pub fn new(p: &PerfSample) -> Self {
        let big = |r: Reading<u64>| r.get().map(|v| *v as f32);
        let small = |r: Reading<f32>| r.get().copied();
        let accelerator = |a: &AcceleratorSample| AcceleratorTrace {
            id: a.adapter_id,
            usage: small(a.utilization),
            dedicated: big(a.dedicated_used),
            shared: big(a.shared_used),
            engines: a.engines.iter().map(|e| (e.2, small(e.1))).collect(),
        };
        Self {
            cpu: small(p.cpu.total),
            kernel: small(p.cpu.kernel),
            watts: small(p.cpu.package_watts),
            logical: p
                .cpu
                .logical
                .get()
                .map_or_else(Box::default, |v| v.clone().into()),
            memory_in_use: big(p.memory.in_use),
            disks: p
                .disks
                .iter()
                .map(|d| DiskTrace {
                    number: d.disk_number,
                    active: small(d.active),
                    read: big(d.read),
                    write: big(d.write),
                })
                .collect(),
            networks: p
                .networks
                .iter()
                .map(|n| NetworkTrace {
                    id: n.interface_id,
                    send: big(n.send_bps),
                    receive: big(n.receive_bps),
                    is_virtual: n.is_virtual,
                })
                .collect(),
            gpus: p.gpus.iter().map(accelerator).collect(),
            npus: p.npus.iter().map(accelerator).collect(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Point {
    pub at_ms: u64,
    /// 這一點代表多長的時間（併成更少的點時照它加權）。
    pub covered_ms: u64,
    /// 這一點之前中斷過，曲線要斷開。
    pub gap_before: bool,
    /// 這一點之前電腦睡了多久（毫秒）。
    pub slept_ms: u64,
    /// 這次開啟後的第一點。
    pub started: bool,
    pub perf: Trace,
    pub busy_cpu: Vec<Busy>,
    pub busy_memory: Vec<Busy>,
}

/// 複製很便宜：點是共用的，只複製指標（「AI 連線」就是這樣拿同一份資料）。
#[derive(Clone, Default)]
pub struct History {
    points: VecDeque<Arc<Point>>,
    /// 放過任何一點了。
    pushed: bool,
}

/// 取前幾名；拿不到值的不列。
fn top<K: PartialOrd + Copy>(
    processes: &[Process],
    key: impl Fn(&Process) -> Option<K>,
) -> Vec<Busy> {
    let mut best: Vec<(K, &Process)> = Vec::with_capacity(TOP + 1);
    for process in processes
        .iter()
        .filter(|p| p.info.kind == ProcessKind::Normal)
    {
        let Some(k) = key(process) else { continue };
        let at = best.partition_point(|(other, _)| *other >= k);
        if at < TOP {
            best.insert(at, (k, process));
            best.truncate(TOP);
        }
    }
    best.into_iter()
        .map(|(_, p)| Busy {
            key: p.key,
            name: p.info.name.clone(),
            cpu: p.cpu,
            memory: p.memory,
        })
        .collect()
}

impl History {
    pub fn push(&mut self, snapshot: &Snapshot) {
        // 時鐘往回跳就丟掉「未來」的點。
        while self
            .points
            .back()
            .is_some_and(|p| p.at_ms >= snapshot.at_ms)
        {
            self.points.pop_back();
        }
        let gap_before = self
            .points
            .back()
            .is_some_and(|last| snapshot.restarted || snapshot.at_ms - last.at_ms > MAX_GAP_MS);
        self.points.push_back(Arc::new(Point {
            at_ms: snapshot.at_ms,
            covered_ms: covered_ms(
                self.points.back().map(|p| p.at_ms),
                snapshot.at_ms,
                snapshot.restarted,
            ),
            gap_before,
            slept_ms: snapshot.slept_ms,
            started: !std::mem::replace(&mut self.pushed, true),
            perf: Trace::new(&snapshot.perf),
            busy_cpu: top(&snapshot.processes, |p| p.cpu.get().copied()),
            busy_memory: top(&snapshot.processes, |p| p.memory.get().copied()),
        }));
        let oldest = snapshot.at_ms.saturating_sub(SPAN_MS);
        // 30 分鐘外最近的那一點留著：圖的線要從左邊緣進來。其他地方看不到它。
        while self.points.get(1).is_some_and(|p| p.at_ms < oldest) {
            self.points.pop_front();
        }
    }

    /// 30 分鐘內第一點的位置。
    fn first_kept(&self) -> usize {
        self.points.back().map_or(0, |last| {
            self.points
                .partition_point(|p| p.at_ms + SPAN_MS < last.at_ms)
        })
    }

    pub fn len(&self) -> usize {
        self.points.len() - self.first_kept()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// 全部的點，舊的在前。
    pub fn points(&self) -> impl Iterator<Item = &Point> {
        self.points.range(self.first_kept()..).map(|p| &**p)
    }

    pub fn latest(&self) -> Option<&Point> {
        self.points.back().map(|p| &**p)
    }

    /// 最近 `span_ms` 的某個數值：（距今秒數, 值），舊的在前。拿不到是 `None`，不是 0。
    pub fn series(
        &self,
        span_ms: u64,
        read: impl Fn(&Trace) -> Option<f32>,
    ) -> Vec<(f32, Option<f32>)> {
        let Some(now) = self.points.back().map(|p| p.at_ms) else {
            return Vec::new();
        };
        let start = self.points.partition_point(|p| p.at_ms + span_ms < now);
        let mut series = Vec::with_capacity(self.points.len() - start + 1);
        // 最舊那點通常不剛好在左邊緣：用視窗外的前一點算出邊緣的值，左邊才不會空一段。
        // 中間有中斷或沒有更早的紀錄就照舊留空白。
        if let (Some(before), Some(first)) = (
            start.checked_sub(1).and_then(|i| self.points.get(i)),
            self.points.get(start),
        ) && !first.gap_before
            && now - first.at_ms < span_ms
            && let (Some(old), Some(new)) = (read(&before.perf), read(&first.perf))
        {
            let part = (now - span_ms - before.at_ms) as f32 / (first.at_ms - before.at_ms) as f32;
            series.push((span_ms as f32 / 1000.0, Some(old + (new - old) * part)));
        }
        for p in self.points.range(start..) {
            let age = (now - p.at_ms) as f32 / 1000.0;
            // 空白段：插一個沒有值的點，線就斷開。
            if p.gap_before && !series.is_empty() {
                series.push((age + 0.001, None));
            }
            series.push((age, read(&p.perf)));
        }
        series
    }

    /// 兩個指定時刻之間是否有中斷。
    pub fn crosses_gap(&self, first: u64, second: u64) -> bool {
        let start = self
            .points
            .partition_point(|p| p.at_ms <= first.min(second));
        self.points
            .range(start..)
            .take_while(|p| p.at_ms <= first.max(second))
            .any(|p| p.gap_before)
    }

    /// 離指定時刻最近的一點。空白段裡點下去是沒有資料。
    pub fn at(&self, at_ms: u64) -> Option<&Point> {
        let after = self.points.partition_point(|p| p.at_ms < at_ms);
        let kept = self.first_kept();
        if after < kept {
            return None;
        }
        let right = self.points.get(after)?;
        if right.at_ms == at_ms {
            return Some(right);
        }
        let left = self
            .points
            .get(after.checked_sub(1).filter(|i| *i >= kept)?)?;
        if right.gap_before {
            return None;
        }
        [left, right]
            .into_iter()
            .min_by_key(|p| p.at_ms.abs_diff(at_ms))
            .map(|p| &**p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rows::tests::process;

    fn snapshot(at_ms: u64) -> Snapshot {
        let processes = (1..=10)
            .map(|i| {
                let mut p = process(i, 1, None, "a");
                p.cpu = Reading::Value(i as f32);
                if i == 10 {
                    p.cpu = Reading::NeedsAdmin;
                }
                p
            })
            .collect();
        Snapshot {
            at_ms,
            processes,
            ..Snapshot::default()
        }
    }

    #[test]
    fn keeps_thirty_minutes_and_top_busy() {
        let mut history = History::default();
        for second in 0..2000 {
            history.push(&snapshot(second * 1000));
        }
        assert_eq!(history.len(), 1801);
        let point = history.at(1_500_400).unwrap();
        assert_eq!(point.at_ms, 1_500_000);
        let pids: Vec<u32> = point.busy_cpu.iter().map(|b| b.key.pid).collect();
        assert_eq!(pids, [9, 8, 7, 6, 5, 4]);
        let series = history.series(60_000, |_| None);
        assert_eq!(series.len(), 61);
        assert_eq!(series[0], (60.0, None));
        assert_eq!(series[60], (0.0, None));
        // 睡了十分鐘回來（假時鐘）：中間留空白，不接線。
        history.push(&snapshot(2_600_000));
        let series = history.series(SPAN_MS, |_| Some(1.0));
        assert_eq!(series[series.len() - 2].1, None);
        assert!(history.at(2_300_000).is_none());
        history.push(&snapshot(1_000_000));
        assert_eq!(history.latest().unwrap().at_ms, 1_000_000);
    }

    #[test]
    fn the_line_enters_from_the_left_edge() {
        let mut history = History::default();
        // 剛開程式不到 60 秒：左邊照舊是空白。
        for at in [1_000, 2_000, 5_000] {
            history.push(&snapshot(at));
        }
        assert_eq!(history.series(60_000, |_| Some(1.0))[0].0, 4.0);
        // 忙的時候隔 1、3、4 秒不等：左邊緣一直有值。
        let mut at = 5_000;
        for step in [1_000, 3_000, 4_000].repeat(40) {
            at += step;
            history.push(&snapshot(at));
            if at > 70_000 {
                let series = history.series(60_000, |_| Some(1.0));
                assert_eq!(series[0], (60.0, Some(1.0)), "{at}");
                assert!(series[1].0 < 60.0);
            }
        }
        // 邊緣的值照前後兩點的比例。
        let series = history.series(2_500, |_| Some(2.0));
        assert_eq!(series[0], (2.5, Some(2.0)));
        // 前面是中斷：不接過去。
        history.push(&Snapshot {
            restarted: true,
            ..snapshot(at + 30_000)
        });
        assert_eq!(history.series(10_000, |_| Some(1.0)), [(0.0, Some(1.0))]);
    }

    #[test]
    fn the_point_kept_for_the_edge_is_not_part_of_the_thirty_minutes() {
        let mut history = History::default();
        for step in 0..700 {
            history.push(&snapshot(1_000 + step * 3_000));
        }
        let now = history.latest().unwrap().at_ms;
        assert!(history.points().all(|p| p.at_ms + SPAN_MS >= now));
        assert_eq!(history.points().count(), history.len());
        let first = history.points().next().unwrap().at_ms;
        assert!(history.at(first - 1).is_none());
        assert_eq!(
            history.series(SPAN_MS, |_| Some(1.0))[0],
            ((SPAN_MS / 1000) as f32, Some(1.0))
        );
    }

    #[test]
    fn gap_rejects_even_clicks_next_to_its_endpoints() {
        let mut history = History::default();
        history.push(&snapshot(1000));
        history.push(&Snapshot {
            restarted: true,
            ..snapshot(2000)
        });
        history.push(&snapshot(90_000));
        for time in [999, 1001, 1999, 2001, 89_999, 90_001] {
            assert!(history.at(time).is_none(), "{time}");
        }
        for time in [1000, 2000, 90_000] {
            assert_eq!(history.at(time).unwrap().at_ms, time);
        }
    }
}
