//! 數字轉成畫面上的字。

/// 千分位。
pub fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// 一位小數、千分位。
fn one_decimal(value: f64) -> String {
    let tenths = (value.max(0.0) * 10.0).round() as u64;
    format!("{}.{}", grouped(tenths / 10), tenths % 10)
}

pub const MIB: f64 = 1024.0 * 1024.0;
pub const GIB: f64 = MIB * 1024.0;

pub fn percent(value: f64) -> String {
    format!("{}%", one_decimal(value))
}

/// 程式清單的記憶體欄：固定用 MB。
pub fn megabytes(bytes: f64) -> String {
    format!("{} MB", one_decimal(bytes / MIB))
}

/// 磁碟欄：固定用 MB/秒。
pub fn disk_rate(bytes_per_second: f64) -> String {
    crate::t!(core::format::rate(&one_decimal(bytes_per_second / MIB)))
}

/// 處理程序頁的寫法：「0.0%」「0.0 MB/秒」寫成「0%」「0 MB/秒」。
pub fn bare_zero(text: String) -> String {
    match text.strip_prefix("0.0") {
        Some(unit) => format!("0{unit}"),
        None => text,
    }
}

/// 網路欄：固定用 Mbps。
pub fn network_rate(bits_per_second: f64) -> String {
    format!("{} Mbps", one_decimal(bits_per_second / 1_000_000.0))
}

/// 自動挑單位。
pub fn bytes(value: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut size = value as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit + 1 < UNITS.len() {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{value} B")
    } else {
        format!("{} {}", one_decimal(size), UNITS[unit])
    }
}

/// `1:02:03:04`（天:時:分:秒），跟內建的上線時間一樣。
pub fn uptime(seconds: u64) -> String {
    format!(
        "{}:{:02}:{:02}:{:02}",
        seconds / 86_400,
        seconds / 3_600 % 24,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// `0:12:34`。
pub fn duration(seconds: u64) -> String {
    format!(
        "{}:{:02}:{:02}",
        seconds / 3_600,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// 多久以前。
pub fn ago(seconds: u64) -> String {
    match seconds {
        0 => crate::t!(core::format::now).to_owned(),
        1..60 => crate::t!(core::format::seconds_ago(seconds)),
        _ => crate::t!(core::format::minutes_ago(seconds / 60, seconds % 60)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(1_234_567), "1,234,567");
        assert_eq!(megabytes(1.5 * GIB), "1,536.0 MB");
        assert_eq!(percent(12.34), "12.3%");
        assert_eq!(bytes(1536), "1.5 KB");
        assert_eq!(uptime(90_061), "1:01:01:01");
        assert_eq!(ago(75), "1 分 15 秒前");
    }
}
