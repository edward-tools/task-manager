//! 最近 30 分鐘：效能快照加上每一刻最忙的幾個程式。

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use crate::model::{
    AcceleratorSample, GpuEngineId, PerfSample, Process, ProcessKind, Snapshot, Text,
};
use crate::rate::{MAX_GAP_MS, covered_ms};
use crate::reading::Reading;
use crate::rows::combined_gpu;

/// 保留多久。
pub const SPAN_MS: u64 = 30 * 60 * 1000;
/// 每一刻記幾個最忙的。
pub const TOP: usize = 6;

/// 清單的一列：同名的一般程序合起來。
#[derive(Clone, Debug)]
pub struct Busy {
    pub name: Text,
    /// 同名程序有幾個。
    pub processes: usize,
    /// 這份清單那一欄的合計：CPU、GPU 百分比，記憶體位元組，磁碟每秒位元組，
    /// 網路每秒位元。
    pub value: f64,
}

impl Busy {
    /// 兩個程序以上在名稱後面寫幾個。
    pub fn label(&self) -> String {
        let name = crate::i18n::relabel_program(&self.name);
        if self.processes > 1 {
            format!("{name} ({})", self.processes)
        } else {
            name.into_owned()
        }
    }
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
    /// 電量百分比。
    pub battery: Option<f32>,
    /// 充放電瓦數（不分方向；方向看卡片）。
    pub battery_watts: Option<f32>,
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
            battery: p.battery.as_ref().and_then(|b| small(b.percent)),
            // 正的是充電、負的是放電。
            battery_watts: p.battery.as_ref().and_then(|b| small(b.watts)),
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
    /// 磁碟、網路、GPU 有在用的；`None`＝那一刻一個程式的數字都讀不到。
    pub busy_disk: Option<Vec<Busy>>,
    pub busy_network: Option<Vec<Busy>>,
    pub busy_gpu: Option<Vec<Busy>>,
}

/// 複製很便宜：點是共用的，只複製指標（「AI 連線」就是這樣拿同一份資料）。
#[derive(Clone, Default)]
pub struct History {
    points: VecDeque<Arc<Point>>,
    /// 放過任何一點了。
    pushed: bool,
}

/// 固定名稱跟原本一樣就共用同一份字串，不一樣（系統那幾列換過語言）才另外做一份。
pub(crate) fn shared(name: &Text, canonical: &str) -> Text {
    if **name == *canonical {
        name.clone()
    } else {
        canonical.into()
    }
}

/// 同名的一般程序。
type Named<'a> = Vec<(&'a Text, Vec<&'a Process>)>;

fn by_name(processes: &[Process]) -> Named<'_> {
    let mut groups: HashMap<&Text, Vec<&Process>> = HashMap::new();
    for process in processes {
        if process.info.kind == ProcessKind::Normal {
            groups.entry(&process.info.name).or_default().push(process);
        }
    }
    groups.into_iter().collect()
}

/// 照名稱合計排出前幾名。
fn top(groups: &Named<'_>, total: impl Fn(&[&Process]) -> Option<f64>) -> Vec<Busy> {
    let mut ranked: Vec<_> = groups
        .iter()
        .filter_map(|(name, members)| {
            let canonical = crate::i18n::canonical_program(name);
            Some((total(members)?, canonical, *name, members.len()))
        })
        .collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    ranked.truncate(TOP);
    // 這幾份清單要留 30 分鐘：只能占剛好的大小（排名用的那一塊有全部的名稱那麼大）。
    let mut list = Vec::with_capacity(ranked.len());
    for (value, canonical, name, processes) in ranked {
        list.push(Busy {
            value,
            name: shared(name, &canonical),
            processes,
        });
    }
    list
}

fn summed(members: &[&Process], own: impl Fn(&Process) -> Option<f64>) -> Option<f64> {
    members
        .iter()
        .filter_map(|p| own(p))
        .fold(None, |a, b| Some(a.unwrap_or(0.0) + b))
}

/// 有在用（大於 0）的前幾名；一個程式的數字都讀不到是 `None`。
fn active(
    groups: &Named<'_>,
    readable: impl Fn(&Process) -> Option<f64>,
    total: impl Fn(&[&Process]) -> Option<f64>,
) -> Option<Vec<Busy>> {
    groups
        .iter()
        .flat_map(|(_, members)| members)
        .any(|p| readable(p).is_some())
        .then(|| top(groups, |m| total(m).filter(|v| *v > 0.0)))
}

fn cpu_of(p: &Process) -> Option<f64> {
    p.cpu.get().map(|v| f64::from(*v))
}

fn memory_of(p: &Process) -> Option<f64> {
    p.memory.get().map(|v| *v as f64)
}

fn disk_of(p: &Process) -> Option<f64> {
    p.disk.get().map(|v| *v as f64)
}

fn network_of(p: &Process) -> Option<f64> {
    p.network.get().map(|v| *v as f64)
}

fn gpu_of(p: &Process) -> Option<f64> {
    p.gpu.get().map(|v| f64::from(*v))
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
        let named = by_name(&snapshot.processes);
        let gpu_total = |members: &[&Process]| {
            combined_gpu(members.iter().map(|p| (p.gpu, &*p.gpu_engines)))
                .get()
                .copied()
        };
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
            busy_cpu: top(&named, |m| summed(m, cpu_of)),
            busy_memory: top(&named, |m| summed(m, memory_of)),
            busy_disk: active(&named, disk_of, |m| summed(m, disk_of)),
            busy_network: active(&named, network_of, |m| summed(m, network_of)),
            busy_gpu: active(&named, gpu_of, gpu_total),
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

    /// 這些清單留 30 分鐘：名稱再多，每份也只能占前幾名的大小，名稱共用不另做。
    #[test]
    fn kept_lists_hold_only_the_top_and_share_names() {
        let processes: Vec<_> = (1..=100)
            .map(|i| {
                let mut p = process(i, 1, None, &format!("app{i:03}"));
                p.cpu = Reading::Value(i as f32);
                p.disk = Reading::Value(u64::from(i));
                p
            })
            .collect();
        let mut history = History::default();
        history.push(&Snapshot {
            at_ms: 1000,
            processes: processes.clone(),
            ..Snapshot::default()
        });
        let point = history.latest().unwrap();
        for list in [&point.busy_cpu, point.busy_disk.as_ref().unwrap()] {
            assert_eq!(list.len(), TOP);
            assert_eq!(list.capacity(), TOP);
            assert_eq!(&*list[0].name, "app100");
            assert!(Arc::ptr_eq(&list[0].name, &processes[99].info.name));
        }
    }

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
    fn a_program_of_many_processes_is_ranked_by_what_they_add_up_to() {
        let mut processes: Vec<Process> = (1..=6)
            .map(|i| {
                let mut p = crate::rows::tests::process(i, 1, None, &format!("solo{i}"));
                p.cpu = Reading::Value(10.0 + i as f32);
                p
            })
            .collect();
        processes.extend((10..20).map(|i| {
            let mut p = crate::rows::tests::process(i, 1, None, "many");
            p.cpu = Reading::Value(5.0);
            p
        }));
        let mut history = History::default();
        history.push(&Snapshot {
            at_ms: 1000,
            processes,
            ..Snapshot::default()
        });
        let point = history.at(1000).unwrap();
        assert_eq!(point.busy_cpu.len(), TOP);
        let first = &point.busy_cpu[0];
        assert_eq!(
            (&*first.name, first.value, first.processes),
            ("many", 50.0, 10)
        );
        assert_eq!(first.label(), "many (10)");
        assert_eq!(point.busy_cpu[1].label(), "solo6");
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
        // 同名的十個合成一列；讀不到的那個也算在程序數裡。
        let busy: Vec<(String, f64)> = point
            .busy_cpu
            .iter()
            .map(|b| (b.label(), b.value))
            .collect();
        assert_eq!(busy, [("a (10)".to_owned(), 45.0)]);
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
