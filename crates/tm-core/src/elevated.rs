//! 要系統管理員才讀得到的資料（由 `tm-admin` 讀，傳回 `tm`）與啟動影響的分級。

use serde::{Deserialize, Serialize};

use crate::i18n::Localized;
use crate::model::{ProcessKey, StartupImpact};

/// 開機紀錄裡的一個程式。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootEntry {
    /// 執行檔完整路徑。
    pub path: String,
    pub command_line: String,
    pub cpu_us: u64,
    pub disk_bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootRecord {
    /// 紀錄檔的時間（FILETIME）。
    pub recorded: u64,
    pub entries: Vec<BootEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkCounter {
    pub key: ProcessKey,
    pub received: u64,
    pub sent: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElevatedData {
    pub boot: Result<BootRecord, Localized>,
    pub network: Vec<NetworkCounter>,
}

/// 微軟公開的分級：低＝CPU 少於 300 ms 且磁碟少於 292 KB；高＝CPU 超過 1 秒或磁碟超過 3 MB。
pub fn startup_impact(cpu_us: u64, disk_bytes: u64) -> StartupImpact {
    if cpu_us > 1_000_000 || disk_bytes > 3 * 1024 * 1024 {
        StartupImpact::High
    } else if cpu_us < 300_000 && disk_bytes < 292 * 1024 {
        StartupImpact::Low
    } else {
        StartupImpact::Medium
    }
}

/// 同一個執行檔的開機用量合計：（CPU 微秒, 磁碟位元組）；沒有紀錄是 `None`。
pub fn boot_usage(record: &BootRecord, path: &str) -> Option<(u64, u64)> {
    record
        .entries
        .iter()
        .filter(|e| e.path.eq_ignore_ascii_case(path))
        .fold(None, |sum, e| {
            let (cpu, disk) = sum.unwrap_or((0u64, 0u64));
            Some((
                cpu.saturating_add(e.cpu_us),
                disk.saturating_add(e.disk_bytes),
            ))
        })
}

/// 歷程資料的比對鍵：套件（全名或 AUMID）取系列名，其他取小寫全文。
pub fn app_key(id: &str) -> String {
    let id = id.to_lowercase();
    if id.contains('\\') {
        return id;
    }
    let head = id.split('!').next().unwrap_or(&id);
    let parts: Vec<&str> = head.split('_').collect();
    match parts.as_slice() {
        // 名稱_版本_架構_資源_發行者
        [name, _, _, _, publisher] => format!("{name}_{publisher}"),
        [name, publisher] => format!("{name}_{publisher}"),
        _ => id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impact_thresholds() {
        const KB: u64 = 1024;
        assert_eq!(startup_impact(299_999, 292 * KB - 1), StartupImpact::Low);
        assert_eq!(startup_impact(300_000, 0), StartupImpact::Medium);
        assert_eq!(startup_impact(0, 292 * KB), StartupImpact::Medium);
        assert_eq!(
            startup_impact(1_000_000, 3 * KB * KB),
            StartupImpact::Medium
        );
        assert_eq!(startup_impact(1_000_001, 0), StartupImpact::High);
        assert_eq!(startup_impact(0, 3 * KB * KB + 1), StartupImpact::High);
    }

    #[test]
    fn package_names_match_across_sources() {
        assert_eq!(
            app_key("Microsoft.Paint_11.0.0.0_x64__8wekyb3d8bbwe"),
            app_key("Microsoft.Paint_8wekyb3d8bbwe!App")
        );
        assert_eq!(
            app_key(r"\Device\HarddiskVolume3\A_b.exe"),
            r"\device\harddiskvolume3\a_b.exe"
        );
    }

    #[test]
    fn usage_sums_processes_of_the_same_program() {
        let entry = |path: &str, cpu| BootEntry {
            path: path.to_owned(),
            command_line: String::new(),
            cpu_us: cpu,
            disk_bytes: 1,
        };
        let record = BootRecord {
            recorded: 0,
            entries: vec![entry(r"C:\a.exe", 1), entry(r"c:\A.exe", 2)],
        };
        assert_eq!(boot_usage(&record, r"C:\a.exe"), Some((3, 2)));
        assert_eq!(boot_usage(&record, r"C:\b.exe"), None);
    }
}
