//! 單一程式的曲線。只記打開中與釘住的那幾個；沒有要記的就什麼都不做。
//!
//! 認程式靠執行檔路徑（不分大小寫），重開之後接得下去；同一路徑的程序加在一起。
//! 路徑讀不到的只能認這一次執行（PID 加啟動時間）。

use std::collections::{HashMap, VecDeque};

use crate::history::SPAN_MS;
use crate::model::{Process, ProcessKey, ProcessKind, Snapshot, same_path};
use crate::rate::MAX_GAP_MS;
use crate::rows::combined_gpu;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Who {
    /// 小寫的完整路徑。
    Path(String),
    Process(ProcessKey),
}

impl Who {
    pub fn of(process: &Process) -> Self {
        match process.info.path.get() {
            Some(path) => Self::Path(path.to_lowercase()),
            None => Self::Process(process.key),
        }
    }

    pub fn matches(&self, process: &Process) -> bool {
        match self {
            Self::Path(path) => process.info.path.get().is_some_and(|p| same_path(p, path)),
            Self::Process(key) => process.key == *key,
        }
    }
}

/// 依序：CPU（%）、記憶體（位元組）、磁碟（位元組/秒）、網路（位元/秒）、GPU（%）。
pub const METRICS: usize = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    pub at_ms: u64,
    /// `None`＝沒在執行，或那一項讀不到。
    pub values: [Option<f64>; METRICS],
    /// 有幾個程序。
    pub processes: u32,
    /// 前一筆到這一筆中間斷過（睡眠、暫停更新）：線不能接起來。
    pub gap_before: bool,
    /// 這一筆之後暫停或恢復過：下一筆不能接上來。
    gap_after: bool,
}

pub fn sample(who: &Who, snapshot: &Snapshot) -> Sample {
    let mut found = Sample {
        at_ms: snapshot.at_ms,
        ..Sample::default()
    };
    let matching = || {
        snapshot
            .processes
            .iter()
            .filter(|p| p.info.kind == ProcessKind::Normal && who.matches(p))
    };
    for process in matching() {
        found.processes += 1;
        let values = [
            process.cpu.get().map(|v| f64::from(*v)),
            process.memory.get().map(|v| *v as f64),
            process.disk.get().map(|v| *v as f64),
            process.network.get().map(|v| *v as f64),
            None,
        ];
        for (total, value) in found.values.iter_mut().zip(values) {
            if let Some(value) = value {
                *total = Some(total.unwrap_or(0.0) + value);
            }
        }
    }
    // GPU 照清單分組的算法：同一個實體引擎相加、取最忙的引擎。
    if found.processes > 0 {
        found.values[4] = combined_gpu(matching().map(|p| (p.gpu, &*p.gpu_engines)))
            .get()
            .copied();
    }
    found
}

#[derive(Clone, Default)]
pub struct Curves {
    series: HashMap<Who, VecDeque<Sample>>,
}

impl Curves {
    /// `held`：面板開著但沒在看的那一條，記到的留著、不再往下記。
    pub fn record(&mut self, snapshot: &Snapshot, wanted: &[Who], held: Option<&Who>) {
        self.series
            .retain(|who, _| wanted.contains(who) || held == Some(who));
        for who in wanted {
            let series = self.series.entry(who.clone()).or_default();
            let mut next = sample(who, snapshot);
            // 同一刻（打開時先記一筆）或時鐘往回：換掉，不重複。
            while let Some(last) = series.back().filter(|s| s.at_ms >= next.at_ms) {
                next.gap_before = last.gap_before;
                next.gap_after = last.gap_after;
                series.pop_back();
            }
            if let Some(last) = series.back() {
                next.gap_before |=
                    last.gap_after || snapshot.restarted || next.at_ms - last.at_ms > MAX_GAP_MS;
            }
            series.push_back(next);
            while series
                .front()
                .is_some_and(|s| next.at_ms - s.at_ms > SPAN_MS)
            {
                series.pop_front();
            }
        }
    }

    /// 暫停或恢復更新：手上的線到這裡斷開。
    pub fn interrupt(&mut self) {
        for series in self.series.values_mut() {
            if let Some(last) = series.back_mut() {
                last.gap_after = true;
            }
        }
    }

    pub fn samples(&self, who: &Who) -> impl Iterator<Item = &Sample> {
        self.series.get(who).into_iter().flatten()
    }

    /// `since` 以後的併成最多 `max` 點，不跨中斷、也不跨程式開始與結束合併。每段：
    /// 時間取最後一筆，程序數取最多的，數值是平均。段數比 `max` 還多時丟最舊的。
    pub fn thinned(&self, who: &Who, since: u64, max: usize) -> Vec<Sample> {
        let all: Vec<Sample> = self
            .samples(who)
            .filter(|s| s.at_ms >= since)
            .copied()
            .collect();
        let max = max.max(1);
        let runs =
            || all.chunk_by(|a, b| !b.gap_before && (a.processes == 0) == (b.processes == 0));
        let mut size = all.len().div_ceil(max).max(1);
        let count = |size| runs().map(|r| r.len().div_ceil(size)).sum::<usize>();
        while count(size) > max && size < all.len() {
            size += 1;
        }
        let mut points: Vec<Sample> = runs()
            .flat_map(|run| run.chunks(size))
            .map(|chunk| {
                let mut out = chunk[chunk.len() - 1];
                out.gap_before = chunk[0].gap_before;
                out.processes = chunk.iter().map(|s| s.processes).max().unwrap_or(0);
                for (i, value) in out.values.iter_mut().enumerate() {
                    let known: Vec<f64> = chunk.iter().filter_map(|s| s.values[i]).collect();
                    *value =
                        (!known.is_empty()).then(|| known.iter().sum::<f64>() / known.len() as f64);
                }
                out
            })
            .collect();
        points.drain(..points.len().saturating_sub(max));
        points
    }

    pub fn is_empty(&self) -> bool {
        self.series.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::reading::Reading;
    use crate::rows::tests::process;

    fn running(pid: u32, path: &str, cpu: f32) -> Process {
        let mut p = process(pid, 1, None, "a.exe");
        let mut info = (*p.info).clone();
        info.path = Reading::Value(path.into());
        p.info = Arc::new(info);
        p.cpu = Reading::Value(cpu);
        p
    }

    fn at(second: u64, processes: Vec<Process>) -> Snapshot {
        Snapshot {
            at_ms: second * 1000,
            processes,
            ..Snapshot::default()
        }
    }

    #[test]
    fn a_restarted_program_continues_and_nothing_is_kept_when_not_watched() {
        let first = running(1, r"C:\x\A.exe", 3.0);
        let who = Who::of(&first);
        let mut curves = Curves::default();
        curves.record(
            &at(1, vec![first, running(2, r"c:\x\a.exe", 4.0)]),
            std::slice::from_ref(&who),
            None,
        );
        curves.record(&at(2, Vec::new()), std::slice::from_ref(&who), None);
        // 換了 PID，路徑一樣。
        curves.record(
            &at(3, vec![running(9, r"C:\x\a.exe", 5.0)]),
            std::slice::from_ref(&who),
            None,
        );
        let cpu: Vec<Option<f64>> = curves.samples(&who).map(|s| s.values[0]).collect();
        assert_eq!(cpu, [Some(7.0), None, Some(5.0)]);
        // 併得再粗，程式結束與重開的地方也分段：有數值就一定有程序數。
        let merged: Vec<(Option<f64>, u32)> = curves
            .thinned(&who, 0, 3)
            .iter()
            .map(|s| (s.values[0], s.processes))
            .collect();
        assert_eq!(merged, [(Some(7.0), 2), (None, 0), (Some(5.0), 1)]);
        // 睡一覺回來：標成中斷，合併也不跨過去。
        curves.record(&at(600, Vec::new()), std::slice::from_ref(&who), None);
        assert!(curves.samples(&who).last().unwrap().gap_before);
        assert!(curves.thinned(&who, 0, 3).last().unwrap().gap_before);
        // 段數比上限多丟最舊的；太舊的不給。
        assert_eq!(curves.thinned(&who, 0, 1).len(), 1);
        assert_eq!(curves.thinned(&who, 600_000, 60).len(), 1);
        // 暫停過：就算只隔一秒也不接。
        curves.interrupt();
        curves.record(&at(601, Vec::new()), std::slice::from_ref(&who), None);
        assert!(curves.samples(&who).last().unwrap().gap_before);
        // 超過 30 分鐘的丟掉。
        curves.record(
            &at(3 + SPAN_MS / 1000, Vec::new()),
            std::slice::from_ref(&who),
            None,
        );
        // 剩 3 秒、600 秒、601 秒、現在這四筆。
        assert_eq!(curves.samples(&who).count(), 4);
        curves.record(&at(9999, Vec::new()), &[], None);
        assert!(curves.is_empty());
    }
}
