//! 每個程式的累計值換成速率。鑰匙是 PID＋建立時間，PID 重用不會接到舊資料。

use std::collections::HashMap;

use tm_core::power::Trend;
use tm_core::rate::{MAX_GAP_MS, Rate};
use tm_core::{ProcessKey, Reading};

/// 這一次讀到的累計值。
#[derive(Clone, Copy, Debug, Default)]
pub struct Totals {
    /// 使用者＋核心時間（100 ns）。
    pub cpu_time: u64,
    /// 磁碟讀＋寫位元組。
    pub disk: Option<u64>,
    /// 網路收＋送位元組。
    pub network_with_loopback: Option<u64>,
    pub network_without_loopback: Option<u64>,
    pub page_faults: u32,
    pub working_set: u64,
}

/// 差值；第一次、中斷後、計數器歸零的那一筆是拿不到。
#[derive(Clone, Copy, Debug, Default)]
pub struct Deltas {
    /// 占整台 CPU 的百分比。
    pub cpu: Reading<f32>,
    /// 每秒位元組。
    pub disk: Reading<u64>,
    /// 每秒位元。
    pub network_bits: Reading<u64>,
    /// 每秒位元，不含本機迴路。
    pub network_external_bits: Reading<u64>,
    pub page_faults: Reading<u64>,
    pub working_set: Reading<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct Track {
    cpu: Rate,
    disk: Rate,
    network_with_loopback: Rate,
    network_without_loopback: Rate,
    last_used_loopback: Option<bool>,
    previous: Option<(u64, u32, u64)>,
    pub trend: Trend,
}

impl Track {
    pub fn update(&mut self, at_ms: u64, totals: Totals, logical: u32) -> Deltas {
        let cpu = self.cpu.update(at_ms, totals.cpu_time).map(|per_second| {
            (per_second / 1e7 / f64::from(logical.max(1)) * 100.0).min(100.0) as f32
        });
        let disk = rate(&mut self.disk, at_ms, totals.disk);
        let with_loopback = rate(
            &mut self.network_with_loopback,
            at_ms,
            totals.network_with_loopback,
        );
        let without_loopback = rate(
            &mut self.network_without_loopback,
            at_ms,
            totals.network_without_loopback,
        );
        let uses_loopback = totals.network_with_loopback.is_some();
        let same_source = self.last_used_loopback.replace(uses_loopback) == Some(uses_loopback);
        let network = if same_source {
            if uses_loopback {
                with_loopback
            } else {
                without_loopback
            }
        } else {
            None
        };
        let previous = self
            .previous
            .replace((at_ms, totals.page_faults, totals.working_set))
            .filter(|(then, ..)| {
                at_ms
                    .checked_sub(*then)
                    .is_some_and(|gap| (1..=MAX_GAP_MS).contains(&gap))
            });
        Deltas {
            cpu: reading(cpu),
            disk: reading(disk.map(|v| v.round() as u64)),
            network_bits: reading(network.map(|v| (v * 8.0).round() as u64)),
            network_external_bits: reading(without_loopback.map(|v| (v * 8.0).round() as u64)),
            page_faults: reading(
                previous.map(|(_, faults, _)| u64::from(totals.page_faults.wrapping_sub(faults))),
            ),
            working_set: reading(
                previous.map(|(_, _, set)| totals.working_set as i64 - set as i64),
            ),
        }
    }
}

fn rate(rate: &mut Rate, at_ms: u64, total: Option<u64>) -> Option<f64> {
    match total {
        Some(total) => rate.update(at_ms, total),
        None => {
            *rate = Rate::default();
            None
        }
    }
}

pub fn reading<T>(value: Option<T>) -> Reading<T> {
    value.map_or(Reading::Unsupported, Reading::Value)
}

/// 只留這次看到的程式：結束的整筆丟掉（連同控制代碼）。
pub fn sweep<V>(map: &mut HashMap<ProcessKey, V>, seen: impl Iterator<Item = ProcessKey>) {
    let seen: std::collections::HashSet<ProcessKey> = seen.collect();
    map.retain(|key, _| seen.contains(key));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn totals(cpu_time: u64, disk: u64) -> Totals {
        Totals {
            cpu_time,
            disk: Some(disk),
            network_with_loopback: Some(disk),
            network_without_loopback: None,
            page_faults: 10,
            working_set: 1000,
        }
    }

    #[test]
    fn rates_and_first_sample() {
        let mut track = Track::default();
        let first = track.update(1000, totals(0, 0), 4);
        assert_eq!(first.cpu, Reading::Unsupported);
        assert_eq!(first.page_faults, Reading::Unsupported);
        // 1 秒裡用掉 1 秒 CPU、4 個邏輯處理器 = 25%。
        let next = track.update(2000, totals(10_000_000, 500), 4);
        assert_eq!(next.cpu, Reading::Value(25.0));
        assert_eq!(next.disk, Reading::Value(500));
        assert_eq!(next.network_bits, Reading::Value(4000));
        assert_eq!(next.working_set, Reading::Value(0));
    }

    #[test]
    fn pid_reuse_does_not_inherit() {
        let old = ProcessKey { pid: 7, created: 1 };
        let new = ProcessKey { pid: 7, created: 2 };
        let mut map: HashMap<ProcessKey, Track> = HashMap::new();
        map.entry(old)
            .or_default()
            .update(1000, totals(9_000_000_000, 1 << 30), 4);
        sweep(&mut map, [new].into_iter());
        assert!(map.is_empty());
        let deltas = map.entry(new).or_default().update(2000, totals(5, 5), 4);
        assert_eq!(deltas.cpu, Reading::Unsupported);
        assert_eq!(deltas.disk, Reading::Unsupported);
    }

    #[test]
    fn sleeping_restarts_the_deltas() {
        let mut track = Track::default();
        track.update(1000, totals(0, 0), 4);
        let woke = track.update(3_601_000, totals(10_000_000_000, 1 << 40), 4);
        assert_eq!(woke.cpu, Reading::Unsupported);
        assert_eq!(woke.disk, Reading::Unsupported);
        assert_eq!(woke.working_set, Reading::Unsupported);
        let next = track.update(3_602_000, totals(10_000_000_000, 1 << 40), 4);
        assert_eq!(next.cpu, Reading::Value(0.0));
        assert_eq!(next.disk, Reading::Value(0));
    }
    #[test]
    fn source_switch_and_missing_counts_rebase() {
        let mut track = Track::default();
        let samples = [
            (Some(10_000), Some(0), Some(0), None, None),
            (Some(11_000), Some(250), Some(50), Some(8_000), Some(50)),
            (None, Some(500), None, None, None),
            (None, Some(750), Some(150), Some(2_000), None),
            (Some(30_000), Some(1000), Some(200), None, Some(50)),
            (Some(31_000), Some(1250), Some(250), Some(8_000), Some(50)),
            (None, None, None, None, None),
            (None, Some(1750), Some(350), None, None),
        ];
        for (i, (network_with_loopback, network_without_loopback, disk, net_rate, disk_rate)) in
            samples.into_iter().enumerate()
        {
            let totals = Totals {
                network_with_loopback,
                network_without_loopback,
                disk,
                ..Totals::default()
            };
            let d = track.update(i as u64 * 1000, totals, 1);
            assert_eq!(d.network_bits, reading(net_rate), "sample {i}");
            assert_eq!(d.disk, reading(disk_rate), "sample {i}");
        }
    }

    #[test]
    fn percent_uses_the_count_without_loopback() {
        let mut track = Track::default();
        let totals = |with, without| Totals {
            network_with_loopback: Some(with),
            network_without_loopback: without,
            ..Totals::default()
        };
        track.update(1000, totals(0, Some(0)), 1);
        let both = track.update(2000, totals(1_000_000, Some(10)), 1);
        assert_eq!(both.network_bits, Reading::Value(8_000_000));
        assert_eq!(both.network_external_bits, Reading::Value(80));
        let only = track.update(3000, totals(2_000_000, None), 1);
        assert_eq!(only.network_bits, Reading::Value(8_000_000));
        assert_eq!(only.network_external_bits, Reading::Unsupported);
    }
}
