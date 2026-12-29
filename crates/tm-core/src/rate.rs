//! 累計計數器換算成每秒速率。睡眠、暫停回來或計數器歸零時重新起算，
//! 那一筆回 `None`，不會畫出假的尖峰。

/// 兩次取樣隔超過這個就當作中斷（最慢的更新速度是 4 秒）。
pub const MAX_GAP_MS: u64 = 10_000;

/// 一次取樣代表多長的時間：跟上一次的間隔（用量就是那段的平均）。
/// 第一次、中斷之後不知道多長，算一秒；沒取樣的空白不算進去。
pub fn covered_ms(last: Option<u64>, at_ms: u64, restarted: bool) -> u64 {
    last.filter(|_| !restarted)
        .and_then(|last| at_ms.checked_sub(last))
        .filter(|gap| (1..=MAX_GAP_MS).contains(gap))
        .unwrap_or(1000)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Rate {
    last: Option<(u64, u64)>,
}

impl Rate {
    /// `at_ms` 是取樣時間，`total` 是累計值。
    pub fn update(&mut self, at_ms: u64, total: u64) -> Option<f64> {
        let previous = self.last.replace((at_ms, total));
        let (then, before) = previous?;
        let elapsed = at_ms
            .checked_sub(then)
            .filter(|e| (1..=MAX_GAP_MS).contains(e))?;
        let grown = total.checked_sub(before)?;
        Some(grown as f64 * 1000.0 / elapsed as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restarts_after_gap_and_reset() {
        let mut rate = Rate::default();
        assert_eq!(rate.update(1000, 500), None);
        assert_eq!(rate.update(2000, 1500), Some(1000.0));
        // 睡了一小時回來：累計值多很多，不能算成一筆尖峰。
        assert_eq!(rate.update(3_602_000, 9_000_000), None);
        assert_eq!(rate.update(3_603_000, 9_000_100), Some(100.0));
        assert_eq!(rate.update(3_604_000, 5), None);
        assert_eq!(rate.update(3_604_000, 9), None);
    }
}
