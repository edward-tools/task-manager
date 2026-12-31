//! 「為什麼慢」那一行的判斷（不含畫面）。只說量得到的事實，不猜原因。
//!
//! 有遲滯：超過進入門檻持續 [`HOLD_MS`] 才出現，要降到（較鬆的）離開門檻以下
//! 同樣久才收掉。中間中斷或讀不到就重新起算。

use std::collections::HashMap;

use crate::format;
use crate::i18n::Localized;
use crate::model::{Process, ProcessKey, ProcessKind, Snapshot, Text};
use crate::rate::MAX_GAP_MS;

/// 持續多久才出現、才收掉。
pub const HOLD_MS: u64 = 5000;
/// (出現, 收掉)：記憶體已使用百分比、CPU 使用率、磁碟忙碌百分比。
const MEMORY: (f64, f64) = (92.0, 88.0);
const CPU: (f64, f64) = (90.0, 75.0);
const DISK: (f64, f64) = (95.0, 75.0);
/// CPU 效能上限是越低越糟：低於前者出現，回到後者以上收掉。
const LIMIT: (f64, f64) = (80.0, 90.0);
/// 效能上限只在 CPU 確實忙（使用率到這個數字）的時候講；閒置時省電不算慢。
const BUSY: f64 = 40.0;

/// 由重到輕；同時好幾件只說最前面那一件。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Cause {
    Memory,
    Cpu,
    Disk(u32),
    CpuLimit,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Slow {
    pub cause: Cause,
    pub text: String,
    /// 同一句的兩種語言（給 AI 照它那邊的語言回）。
    pub said: Localized,
    /// 占最多的那個程式（同名合併後最大的那一個程序）。
    pub process: Option<ProcessKey>,
}

#[derive(Clone, Copy, Default)]
struct State {
    on: bool,
    /// 跟目前狀態相反的條件從什麼時候開始。
    since: Option<u64>,
    /// 最後一次讀到的值與時刻：亮著時漏讀幾秒不閃掉。
    last: Option<(f64, u64)>,
}

#[derive(Default)]
pub struct Judge {
    states: HashMap<Cause, State>,
    last_ms: Option<u64>,
}

impl Judge {
    /// 暫停更新：全部重來。
    pub fn reset(&mut self) {
        self.states.clear();
        self.last_ms = None;
    }

    pub fn check(&mut self, snapshot: &Snapshot) -> Option<Slow> {
        let now = snapshot.at_ms;
        if snapshot.restarted
            || self
                .last_ms
                .is_some_and(|last| now < last || now - last > MAX_GAP_MS)
        {
            self.reset();
        }
        self.last_ms = Some(now);
        let perf = &snapshot.perf;
        let total = snapshot.hardware.memory_total;
        // 跟記憶體卡片的「可用」同一個數字；讀不到才用使用中反推。
        let share = |bytes: u64| bytes as f64 / total as f64 * 100.0;
        let memory = match perf.memory.available.get() {
            Some(free) => Some(100.0 - share(*free)),
            None => perf.memory.in_use.get().map(|used| share(*used)),
        }
        .filter(|_| total > 0);
        let cpu = perf.cpu.total.get().map(|v| f64::from(*v));
        let limit = perf
            .cpu
            .performance_limit
            .get()
            .map(|v| f64::from(*v))
            .filter(|v| *v > 0.0);
        let busy = cpu.is_some_and(|v| v >= BUSY);
        let mut readings = vec![
            (Cause::Memory, memory, memory.map(|v| (v, MEMORY, false))),
            (Cause::Cpu, cpu, cpu.map(|v| (v, CPU, false))),
            (
                Cause::CpuLimit,
                limit,
                limit.map(|v| (if busy { v } else { 100.0 }, LIMIT, true)),
            ),
        ];
        for disk in &perf.disks {
            let active = disk.active.get().map(|v| f64::from(*v));
            readings.push((
                Cause::Disk(disk.disk_number),
                active,
                active.map(|v| (v, DISK, false)),
            ));
        }
        // （原因、要寫的數字、是不是正在恢復中）
        let mut worst: Option<(Cause, f64, bool)> = None;
        for (cause, value, rule) in readings {
            let state = self.states.entry(cause).or_default();
            let (Some(value), Some((compared, (enter, leave), lower_is_worse))) = (value, rule)
            else {
                state.since = None;
                match state.last.filter(|l| state.on && now - l.1 < HOLD_MS) {
                    Some((kept, _)) if worst.is_none_or(|w| cause < w.0) => {
                        worst = Some((cause, kept, false));
                    }
                    Some(_) => {}
                    None => *state = State::default(),
                }
                continue;
            };
            state.last = Some((value, now));
            let flip = match (state.on, lower_is_worse) {
                (false, false) => compared >= enter,
                (true, false) => compared < leave,
                (false, true) => compared < enter,
                (true, true) => compared >= leave,
            };
            if !flip {
                state.since = None;
            } else if now - *state.since.get_or_insert(now) >= HOLD_MS {
                state.on = !state.on;
                state.since = None;
            }
            if state.on && worst.is_none_or(|w| cause < w.0) {
                // 已經降下來、還沒滿收掉的時間：寫明，免得看起來自相矛盾。
                worst = Some((cause, value, flip));
            }
        }
        worst.map(|(cause, value, recovering)| {
            let line = || {
                let mut slow = describe(snapshot, cause, value);
                if recovering {
                    slow.text.push_str(crate::t!(core::slow::recovering));
                }
                slow
            };
            let said = Localized::new(|| line().text);
            Slow { said, ..line() }
        })
    }
}

fn describe(snapshot: &Snapshot, cause: Cause, value: f64) -> Slow {
    let (head, verb, top) = match cause {
        Cause::Memory => (
            crate::t!(core::slow::memory_left(&format::percent(
                (100.0 - value).max(0.0)
            ))),
            crate::t!(core::slow::top),
            biggest(&snapshot.processes, |p| p.memory.get().map(|v| *v as f64))
                .map(|t| (t.0, t.1, format::bytes(t.2 as u64))),
        ),
        Cause::Cpu => (
            crate::t!(core::slow::cpu_usage(&format::percent(value))),
            crate::t!(core::slow::top),
            biggest(&snapshot.processes, |p| p.cpu.get().map(|v| f64::from(*v)))
                .map(|t| (t.0, t.1, format::percent(t.2))),
        ),
        Cause::Disk(number) => {
            let name = snapshot
                .perf
                .disks
                .iter()
                .find(|d| d.disk_number == number)
                .map_or_else(
                    || crate::t!(core::slow::disk_name(number)),
                    |d| crate::i18n::relabel_hardware(&d.name).into_owned(),
                );
            (
                crate::t!(core::slow::disk_busy(&name, &format::percent(value))),
                if snapshot.perf.disks.len() > 1 {
                    crate::t!(core::slow::busiest_all_disks)
                } else {
                    crate::t!(core::slow::busiest)
                },
                biggest(&snapshot.processes, |p| p.disk.get().map(|v| *v as f64))
                    .map(|t| (t.0, t.1, format::disk_rate(t.2))),
            )
        }
        Cause::CpuLimit => (
            crate::t!(core::slow::cpu_limit(&format::percent(value))),
            "",
            None,
        ),
    };
    let (text, process) = match top {
        Some((name, key, amount)) => (
            crate::t!(core::slow::with_top(
                &head,
                verb,
                &crate::i18n::relabel_program(&name),
                &amount
            )),
            Some(key),
        ),
        None => (head, None),
    };
    // 有好幾顆磁碟時分不出程式在用哪一顆：點了看那顆磁碟。
    let shared = matches!(cause, Cause::Disk(_)) && snapshot.perf.disks.len() > 1;
    Slow {
        cause,
        text,
        said: Localized::default(),
        process: process.filter(|_| !shared),
    }
}

/// 同名合併後占最多的：(名稱, 其中最大的那個程序, 合計)。
fn biggest(
    processes: &[Process],
    value: impl Fn(&Process) -> Option<f64>,
) -> Option<(Text, ProcessKey, f64)> {
    let mut totals: HashMap<&Text, (f64, f64, ProcessKey)> = HashMap::new();
    for process in processes {
        if process.info.kind != ProcessKind::Normal {
            continue;
        }
        let Some(value) = value(process) else {
            continue;
        };
        let entry = totals
            .entry(&process.info.name)
            .or_insert((0.0, value, process.key));
        entry.0 += value;
        if value > entry.1 {
            (entry.1, entry.2) = (value, process.key);
        }
    }
    totals
        .into_iter()
        .filter(|(_, t)| t.0 > 0.0)
        .max_by(|a, b| a.1.0.total_cmp(&b.1.0).then_with(|| b.0.cmp(a.0)))
        .map(|(name, t)| (name.clone(), t.2, t.0))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::reading::Reading;
    use crate::rows::tests::process;

    fn snapshot(second: u64, used: u64, cpu: f32, limit: f32) -> Snapshot {
        let mut perf = crate::PerfSample::default();
        perf.cpu.total = Reading::Value(cpu);
        perf.cpu.performance_limit = Reading::Value(limit);
        perf.memory.in_use = Reading::Value(used);
        let hardware = crate::Hardware {
            memory_total: 100,
            ..Default::default()
        };
        let mut a = process(1, 1, None, "a");
        let mut b = process(2, 1, None, "b");
        let mut c = process(3, 1, None, "b");
        (a.memory, b.memory, c.memory) = (
            Reading::Value(400),
            Reading::Value(200),
            Reading::Value(300),
        );
        Snapshot {
            at_ms: second * 1000,
            processes: vec![a, b, c],
            perf: Arc::new(perf),
            hardware: Arc::new(hardware),
            ..Snapshot::default()
        }
    }

    #[test]
    fn with_more_than_one_disk_no_program_is_blamed_for_one_of_them() {
        let disk = |number| crate::DiskSample {
            disk_number: number,
            name: format!("磁碟 {number}").into(),
            active: Reading::Value(if number == 0 { 99.0 } else { 0.0 }),
            model: "".into(),
            kind: Reading::Unsupported,
            capacity: Reading::Unsupported,
            read: Reading::Unsupported,
            write: Reading::Unsupported,
            response_ms: Reading::Unsupported,
            formatted: Reading::Unsupported,
            system_disk: Reading::Unsupported,
            page_file: Reading::Unsupported,
            volumes: Vec::new(),
            space_reads: 0,
            temperature_c: Reading::Unsupported,
            id: None,
            asleep: false,
        };
        for count in [1, 2] {
            let mut judge = Judge::default();
            let mut line = None;
            for s in 0..=6 {
                let mut snapshot = snapshot(s, 10, 1.0, 100.0);
                let mut perf = (*snapshot.perf).clone();
                perf.disks = (0..count).map(disk).collect();
                snapshot.perf = Arc::new(perf);
                snapshot.processes[0].disk = Reading::Value(100);
                line = judge.check(&snapshot);
            }
            let line = line.unwrap();
            assert_eq!(line.process.is_some(), count == 1, "{}", line.text);
            assert_eq!(line.text.contains("所有磁碟合計"), count > 1);
        }
    }

    #[test]
    fn appears_after_a_while_and_leaves_only_well_below_the_line() {
        let mut judge = Judge::default();
        let mut at = |s, used| judge.check(&snapshot(s, used, 1.0, 100.0));
        for s in 0..5 {
            assert_eq!(at(s, 94), None, "{s}");
        }
        let line = at(5, 94).unwrap();
        assert_eq!(line.cause, Cause::Memory);
        assert!(line.text.starts_with("記憶體剩 6"), "{}", line.text);
        // 同名合併：b 合計 500，比 a 多；跳到 b 裡面最大的那一個。
        assert!(line.text.contains("占最多：b "), "{}", line.text);
        assert_eq!(line.process.unwrap().pid, 3);
        // 在兩個門檻之間晃：一直留著。
        for s in 6..20 {
            assert!(at(s, 89).is_some());
        }
        // 短暫掉下去不算。
        assert!(at(20, 50).is_some());
        assert!(at(21, 94).is_some());
        for s in 22..27 {
            assert!(at(s, 50).is_some(), "{s}");
        }
        assert_eq!(at(27, 50), None);
    }

    #[test]
    fn says_only_the_worst_and_starts_over_after_a_gap() {
        let mut judge = Judge::default();
        for s in 0..=5 {
            judge.check(&snapshot(s, 10, 99.0, 50.0));
        }
        let line = judge.check(&snapshot(6, 10, 99.0, 50.0)).unwrap();
        assert_eq!(line.cause, Cause::Cpu);
        for s in 7..=12 {
            judge.check(&snapshot(s, 10, 60.0, 50.0));
        }
        let line = judge.check(&snapshot(13, 10, 60.0, 50.0)).unwrap();
        assert_eq!(line.cause, Cause::CpuLimit);
        assert_eq!(line.process, None);
        assert!(line.text.contains("Windows 回報"));
        assert_eq!(judge.check(&snapshot(600, 10, 60.0, 50.0)), None);
    }

    #[test]
    fn an_idle_processor_or_a_zero_limit_is_not_slow_and_memory_counts_what_is_available() {
        let mut judge = Judge::default();
        for s in 0..=8 {
            assert_eq!(judge.check(&snapshot(s, 10, 2.0, 50.0)), None, "{s}");
            assert_eq!(judge.check(&snapshot(s, 10, 60.0, 0.0)), None, "{s}");
        }
        // 使用中只有一半，但可用只剩 3（其餘是已修改分頁）。
        let tight = |s| {
            let mut snapshot = snapshot(s, 50, 1.0, 100.0);
            let mut perf = (*snapshot.perf).clone();
            perf.memory.available = Reading::Value(3);
            snapshot.perf = Arc::new(perf);
            snapshot
        };
        let mut judge = Judge::default();
        for s in 0..5 {
            judge.check(&tight(s));
        }
        let line = judge.check(&tight(5)).unwrap();
        assert!(line.text.starts_with("記憶體剩 3"), "{}", line.text);
    }
}
