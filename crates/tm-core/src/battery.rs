//! 電池：把 Windows 回的原始數字整理成畫面要的值。讀不到的就是讀不到，不猜。

use crate::reading::Reading;

/// 一顆電池回報的原始值（`BATTERY_INFORMATION` 與 `BATTERY_STATUS`）。
#[derive(Clone, Copy, Debug)]
pub struct Pack {
    /// 容量是相對值（不是 mWh）。
    pub relative: bool,
    pub designed: u32,
    pub full: u32,
    pub cycles: u32,
    pub now: u32,
    /// mW；正的是充電、負的是放電。
    pub rate: i32,
}

/// `BATTERY_UNKNOWN_CAPACITY`。
pub const UNKNOWN: u32 = 0xFFFF_FFFF;
/// `BATTERY_UNKNOWN_RATE`。
pub const UNKNOWN_RATE: i32 = i32::MIN;

/// `SYSTEM_POWER_STATUS` 裡用到的欄位。
#[derive(Clone, Copy, Debug)]
pub struct Status {
    pub flag: u8,
    pub ac_line: u8,
    pub percent: u8,
    pub life_seconds: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatterySample {
    pub percent: Reading<f32>,
    /// 接著電源。
    pub plugged: Reading<bool>,
    pub charging: bool,
    /// 瓦；正的是充電、負的是放電。
    pub watts: Reading<f32>,
    /// 照現在的用量還能用多久；接著電源時沒有。
    pub remaining_seconds: Reading<u32>,
    pub designed_mwh: Reading<u64>,
    pub full_mwh: Reading<u64>,
    pub cycles: Reading<u32>,
}

fn known(value: bool) -> Option<()> {
    value.then_some(())
}

/// 每顆都讀得到才加總：少一顆的合計是錯的。
fn total(packs: &[Pack], of: impl Fn(&Pack) -> Option<u64>) -> Option<u64> {
    if packs.is_empty() {
        return None;
    }
    packs.iter().map(of).sum()
}

fn reading<T>(value: Option<T>) -> Reading<T> {
    value.map_or(Reading::Unsupported, Reading::Value)
}

/// `None`＝這台沒有電池。
pub fn summarize(status: Status, packs: &[Pack]) -> Option<BatterySample> {
    // 128＝沒有系統電池；255＝不知道（那就看有沒有列舉到電池）。
    let none = if status.flag == 255 {
        packs.is_empty()
    } else {
        status.flag & 128 != 0
    };
    if none {
        return None;
    }
    let capacity = |of: fn(&Pack) -> u32| {
        total(packs, |p| {
            known(!p.relative && of(p) != UNKNOWN && of(p) != 0)?;
            Some(u64::from(of(p)))
        })
    };
    let (designed, full) = (capacity(|p| p.designed), capacity(|p| p.full));
    let now = total(packs, |p| {
        known(!p.relative && p.now != UNKNOWN)?;
        Some(u64::from(p.now))
    });
    let milliwatts: Option<i64> = (!packs.is_empty())
        .then(|| {
            packs
                .iter()
                .map(|p| {
                    known(!p.relative && p.rate != UNKNOWN_RATE)?;
                    Some(i64::from(p.rate))
                })
                .sum()
        })
        .flatten();
    let plugged = match status.ac_line {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    let percent = if status.percent <= 100 {
        Some(f32::from(status.percent))
    } else {
        now.zip(full)
            .map(|(now, full)| (now as f32 / full as f32 * 100.0).min(100.0))
    };
    let remaining = (plugged != Some(true))
        .then(|| {
            // Windows 有估就用它的（跟工作列一樣）；沒有才照現在的放電瓦數算。
            if status.life_seconds != u32::MAX {
                return Some(status.life_seconds);
            }
            let rate = milliwatts.filter(|&r| r < 0)?;
            u32::try_from(now? * 3600 / rate.unsigned_abs()).ok()
        })
        .flatten();
    let cycles = packs
        .iter()
        .map(|p| p.cycles)
        .max()
        // 0 多半是韌體沒有回報。
        .filter(|&c| c != 0);
    Some(BatterySample {
        percent: reading(percent),
        plugged: reading(plugged),
        charging: status.flag != 255 && status.flag & 8 != 0,
        watts: reading(milliwatts.map(|r| r as f32 / 1000.0)),
        remaining_seconds: reading(remaining),
        designed_mwh: reading(designed),
        full_mwh: reading(full),
        cycles: reading(cycles),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack() -> Pack {
        Pack {
            relative: false,
            designed: 75_000,
            full: 68_000,
            cycles: 120,
            now: 34_000,
            rate: -17_000,
        }
    }

    fn status() -> Status {
        Status {
            flag: 1,
            ac_line: 0,
            percent: 50,
            life_seconds: u32::MAX,
        }
    }

    #[test]
    fn a_desktop_has_no_battery() {
        let none = Status {
            flag: 128,
            ..status()
        };
        assert_eq!(summarize(none, &[]), None);
        let unknown = Status {
            flag: 255,
            ..status()
        };
        assert_eq!(summarize(unknown, &[]), None);
    }

    #[test]
    fn discharging_and_charging() {
        let found = summarize(status(), &[pack()]).unwrap();
        assert_eq!(found.percent, Reading::Value(50.0));
        assert_eq!(found.watts, Reading::Value(-17.0));
        assert_eq!(found.remaining_seconds, Reading::Value(7_200));
        assert_eq!(found.full_mwh, Reading::Value(68_000));
        assert_eq!(found.cycles, Reading::Value(120));
        let charging = Status {
            flag: 8,
            ac_line: 1,
            ..status()
        };
        let found = summarize(
            charging,
            &[Pack {
                rate: 30_000,
                ..pack()
            }],
        )
        .unwrap();
        assert!(found.charging);
        assert_eq!(found.plugged, Reading::Value(true));
        assert_eq!(found.remaining_seconds, Reading::Unsupported);
    }

    #[test]
    fn unreadable_values_stay_unreadable() {
        let odd = Pack {
            relative: true,
            cycles: 0,
            ..pack()
        };
        let found = summarize(status(), &[odd]).unwrap();
        assert_eq!(found.watts, Reading::Unsupported);
        assert_eq!(found.designed_mwh, Reading::Unsupported);
        assert_eq!(found.cycles, Reading::Unsupported);
        assert_eq!(found.percent, Reading::Value(50.0));
        // 列舉不到電池但 Windows 說有：只有電量。
        let found = summarize(status(), &[]).unwrap();
        assert_eq!(found.full_mwh, Reading::Unsupported);
        // 兩顆裡有一顆沒回報瓦數：不給合計。
        let silent = Pack {
            rate: UNKNOWN_RATE,
            ..pack()
        };
        let found = summarize(status(), &[pack(), silent]).unwrap();
        assert_eq!(found.watts, Reading::Unsupported);
        assert_eq!(found.full_mwh, Reading::Value(136_000));
    }
}
