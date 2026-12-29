use std::ops::RangeInclusive;

use tm_core::rate::MAX_GAP_MS;
use windows::Win32::System::WindowsProgramming::{
    QueryInterruptTimePrecise, QueryUnbiasedInterruptTimePrecise,
};

/// 兩種時鐘的讀取有先後，用前後兩筆 unbiased 夾出差值的範圍。
pub fn sleep_offset() -> RangeInclusive<u64> {
    // SAFETY: 只讀取系統時鐘。
    unsafe {
        let before = QueryUnbiasedInterruptTimePrecise();
        let interrupt = QueryInterruptTimePrecise();
        let after = QueryUnbiasedInterruptTimePrecise();
        interrupt.saturating_sub(after)..=interrupt.saturating_sub(before)
    }
}

#[derive(Default)]
pub struct Continuity {
    last_at: Option<u64>,
    offset: Option<RangeInclusive<u64>>,
    slept_ms: u64,
}

impl Continuity {
    /// 上一次 [`Self::restarted`] 看到的這段時間裡，電腦睡了多久（毫秒）；
    /// 太短（不超過中斷的門檻）當成沒睡。
    pub fn slept_ms(&self) -> u64 {
        self.slept_ms
    }

    pub fn restarted(&mut self, at_ms: u64, offset: RangeInclusive<u64>) -> bool {
        let gap = self
            .last_at
            .replace(at_ms)
            .is_some_and(|last| at_ms.checked_sub(last).is_none_or(|gap| gap > MAX_GAP_MS));
        self.slept_ms = 0;
        let Some(old) = self.offset.take() else {
            self.offset = Some(offset);
            return gap;
        };
        let slept = offset.start() > old.end();
        // 兩個時鐘的單位是 100 奈秒。
        let asleep = offset.start().saturating_sub(*old.end()) / 10_000;
        if asleep > MAX_GAP_MS {
            self.slept_ms = asleep;
        }
        // 同一段清醒期間累積交集，可排除 API 呼叫之間的排程時間。
        let lower = *offset.start().max(old.start());
        let upper = *offset.end().min(old.end());
        self.offset = Some(if lower <= upper {
            lower..=upper
        } else {
            offset
        });
        gap || slept
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn awake_clock_and_short_sleep() {
        let mut time = Continuity::default();
        assert!(!time.restarted(0, 90..=110));
        assert!(!time.restarted(1000, 95..=105));
        assert!(time.restarted(1001, 106..=108));
        assert!(!time.restarted(2000, 106..=108));
        assert!(time.restarted(12_001, 106..=108));
        assert!(time.restarted(12_000, 106..=108));
        assert_eq!(time.slept_ms(), 0);
        // 睡了一小時（單位 100 奈秒）。
        assert!(time.restarted(3_612_000, 36_000_000_108..=36_000_000_110));
        assert_eq!(time.slept_ms(), 3_600_000);
        assert!(!time.restarted(3_613_000, 36_000_000_108..=36_000_000_110));
        assert_eq!(time.slept_ms(), 0);
    }
}
