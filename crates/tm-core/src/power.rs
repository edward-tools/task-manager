//! 用電量估算。內建的公式沒有公開，這裡是自己的相對分數：
//!
//! 分數 = CPU%（占整台）× 1.0 + GPU%（最忙的引擎）× 0.5 + 磁碟 MB/s × 0.1
//!
//! CPU 拿不到就不估（不把缺資料當成 0）；GPU、磁碟拿不到時，把總權重分給有資料的項目。
//! 趨勢是最近 2 分鐘分數的平均。

use std::collections::VecDeque;

use crate::model::PowerLevel;
use crate::rate::MAX_GAP_MS;

pub const CPU_WEIGHT: f32 = 1.0;
pub const GPU_WEIGHT: f32 = 0.5;
/// 每 MB/s。
pub const DISK_WEIGHT: f32 = 0.1;

/// 各級的下限（低、中、高、非常高）。
pub const LIMITS: [f32; 4] = [0.5, 3.0, 10.0, 30.0];

pub const TREND_MS: u64 = 120_000;

pub fn score(
    cpu_percent: Option<f32>,
    gpu_percent: Option<f32>,
    disk_bytes_per_s: Option<u64>,
) -> Option<f32> {
    let cpu = cpu_percent?;
    let gpu = gpu_percent.map_or(0.0, |g| g * GPU_WEIGHT);
    let disk = disk_bytes_per_s.map_or(0.0, |d| d as f32 / (1024.0 * 1024.0) * DISK_WEIGHT);
    let mut weight = CPU_WEIGHT;
    if gpu_percent.is_some() {
        weight += GPU_WEIGHT;
    }
    if disk_bytes_per_s.is_some() {
        weight += DISK_WEIGHT;
    }
    Some((cpu * CPU_WEIGHT + gpu + disk) * ((CPU_WEIGHT + GPU_WEIGHT + DISK_WEIGHT) / weight))
}

pub fn level(score: f32) -> PowerLevel {
    match LIMITS.iter().filter(|&&limit| score >= limit).count() {
        0 => PowerLevel::VeryLow,
        1 => PowerLevel::Low,
        2 => PowerLevel::Moderate,
        3 => PowerLevel::High,
        _ => PowerLevel::VeryHigh,
    }
}

/// 一個程式最近 2 分鐘的分數。
#[derive(Clone, Debug, Default)]
pub struct Trend {
    points: VecDeque<(u64, f32)>,
}

impl Trend {
    /// 回傳目前的平均。中斷過（隔太久或時鐘往回）就重新起算。
    pub fn push(&mut self, at_ms: u64, score: f32) -> f32 {
        if self
            .points
            .back()
            .is_some_and(|&(last, _)| at_ms < last || at_ms - last > MAX_GAP_MS)
        {
            self.points.clear();
        }
        self.points.push_back((at_ms, score));
        while self
            .points
            .front()
            .is_some_and(|&(t, _)| t + TREND_MS < at_ms)
        {
            self.points.pop_front();
        }
        self.points.iter().map(|p| p.1).sum::<f32>() / self.points.len() as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_at_the_limits() {
        for (value, expected) in [
            (0.0, PowerLevel::VeryLow),
            (0.49, PowerLevel::VeryLow),
            (0.5, PowerLevel::Low),
            (3.0, PowerLevel::Moderate),
            (10.0, PowerLevel::High),
            (30.0, PowerLevel::VeryHigh),
            (500.0, PowerLevel::VeryHigh),
        ] {
            assert_eq!(level(value), expected, "{value}");
        }
    }

    #[test]
    fn missing_data_is_not_zero() {
        assert_eq!(score(None, Some(90.0), Some(1 << 20)), None);
        assert_eq!(score(Some(2.0), None, None), Some(3.2));
        assert_eq!(score(Some(2.0), Some(10.0), Some(10 << 20)), Some(8.0));
    }

    #[test]
    fn trend_averages_two_minutes_and_restarts_after_gap() {
        let mut trend = Trend::default();
        assert_eq!(trend.push(0, 10.0), 10.0);
        assert_eq!(trend.push(1000, 0.0), 5.0);
        for second in 2..=121 {
            trend.push(second * 1000, 0.0);
        }
        // 第 0 秒那筆超過 2 分鐘，不再算。
        assert_eq!(trend.push(122_000, 0.0), 0.0);
        assert_eq!(trend.push(3_600_000, 40.0), 40.0);
    }
}
