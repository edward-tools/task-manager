//! 事件時間軸要的資料：「系統」「應用程式」事件記錄、磁碟分割記錄、AI 動作紀錄。
//! 全部只讀，一般使用者讀得到。分類與合併在 `tm_core::events`。

use std::path::Path;

use tm_core::ailog;
use tm_core::events::{self, AiAction, DiskSeen, Disks, Event, Events, Happened, Log, Raw, Source};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Storage::FileSystem::QueryDosDeviceW;
use windows::Win32::System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime};
use windows::core::{PCWSTR, w};

use crate::origin;
use crate::power_log::{self, Record};

/// 規格收的「系統」事件，30 天內。
const SYSTEM: PCWSTR = w!(
    "*[System[((Provider[@Name='Microsoft-Windows-Kernel-Power'] and EventID=41) or \
     (Provider[@Name='Microsoft-Windows-WER-SystemErrorReporting'] and EventID=1001) or \
     (Provider[@Name='stornvme' or @Name='storahci'] and (EventID=129 or EventID=11)) or \
     (Provider[@Name='disk'] and (EventID=7 or EventID=11 or EventID=51 or EventID=153 or EventID=154)) or \
     (Provider[@Name='Display'] and EventID=4101) or \
     (Provider[@Name='Microsoft-Windows-Resource-Exhaustion-Detector'] and EventID=2004) or \
     (Provider[@Name='Service Control Manager'] and (EventID=7031 or EventID=7034))) \
     and TimeCreated[timediff(@SystemTime) <= 2592000000]]]"
);

const PARTITION: PCWSTR = w!("Microsoft-Windows-Partition/Diagnostic");

/// 一種記錄最多讀幾筆（新的優先）。
const LIMIT: usize = 5_000;

/// FILETIME 轉 Unix 毫秒。
fn unix_ms(filetime: u64) -> u64 {
    (filetime / 10_000).saturating_sub(11_644_473_600_000)
}

fn log(channel: PCWSTR, found: Option<&(Vec<Record>, bool)>) -> Log {
    let mut since_ms = power_log::oldest(channel).map(unix_ms);
    // 沒讀完：只敢說讀到的那一筆之後。
    if let Some((records, false)) = found {
        since_ms = records.last().map(|r| unix_ms(r.at));
    }
    Log {
        // 整個是空的（清掉、停用）分不出有沒有問題，也算讀不到。
        unreadable: found.is_none() || since_ms.is_none(),
        since_ms,
    }
}

fn raw(record: Record) -> Raw {
    Raw {
        provider: record.provider,
        id: u32::from(record.id),
        at_ms: unix_ms(record.at),
        data: record.data,
        bugcheck: record.bugcheck.and_then(|code| code.parse().ok()),
        message: record.message,
    }
}

/// `ScsiN:` 指到哪個 `\Device\RaidPortM`。
fn ports() -> Vec<(String, u32)> {
    (0..32)
        .filter_map(|port: u32| {
            let name: Vec<u16> = format!("Scsi{port}:").encode_utf16().chain([0]).collect();
            let mut target = [0u16; 512];
            // SAFETY: 名稱以 0 結尾；長度跟著緩衝。
            let length =
                unsafe { QueryDosDeviceW(PCWSTR(name.as_ptr()), Some(&mut target)) } as usize;
            let device = target[..length].split(|&c| c == 0).next()?;
            (!device.is_empty()).then(|| (String::from_utf16_lossy(device), port))
        })
        .collect()
}

/// 分割記錄的一筆：磁碟編號、連接埠、型號、序號、容量、匯流排。
fn disk_seen(at_ms: u64, values: Vec<String>) -> Option<DiskSeen> {
    const USB: u32 = 7;
    let [number, adapter, model, serial, capacity, bus] = <[String; 6]>::try_from(values).ok()?;
    Some(DiskSeen {
        at_ms,
        number: number.parse().ok()?,
        adapter: adapter.parse().ok()?,
        model: model.trim().to_owned(),
        // 只有空白的序號等於沒有。
        serial: serial.trim().to_owned(),
        capacity: capacity.parse().ok()?,
        usb: bus.parse() == Ok(USB),
    })
}

/// 每次開機與插拔時 Windows 記下的「這個編號是哪一顆」。
fn disks() -> Disks {
    let seen = power_log::fields(
        PARTITION,
        w!("*[System[EventID=1006]]"),
        &[
            w!("Event/EventData/Data[@Name='DiskNumber']"),
            w!("Event/EventData/Data[@Name='Adapter']"),
            w!("Event/EventData/Data[@Name='Model']"),
            w!("Event/EventData/Data[@Name='SerialNumber']"),
            w!("Event/EventData/Data[@Name='Capacity']"),
            w!("Event/EventData/Data[@Name='BusType']"),
        ],
        LIMIT,
    );
    let mut seen: Vec<DiskSeen> = seen
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(at, values)| disk_seen(unix_ms(at), values))
        .collect();
    seen.sort_by_key(|s| s.at_ms);
    Disks {
        seen,
        ports: ports(),
    }
}

/// 紀錄裡的本地時間（`YYYY-MM-DD HH:MM:SS`）轉 Unix 毫秒。
fn local_to_unix_ms(text: &str) -> Option<u64> {
    let mut parts = text.split(['-', ' ', ':']).map(str::parse::<u16>);
    let mut next = || parts.next()?.ok();
    let local = SYSTEMTIME {
        wYear: next()?,
        wMonth: next()?,
        wDay: next()?,
        wHour: next()?,
        wMinute: next()?,
        wSecond: next()?,
        ..SYSTEMTIME::default()
    };
    let mut utc = SYSTEMTIME::default();
    let mut file = FILETIME::default();
    // SAFETY: 兩個輸出都有效。
    unsafe {
        TzSpecificLocalTimeToSystemTime(None, &local, &mut utc).ok()?;
        SystemTimeToFileTime(&utc, &mut file).ok()?;
    }
    Some(unix_ms(
        u64::from(file.dwHighDateTime) << 32 | u64::from(file.dwLowDateTime),
    ))
}

fn ai_events(file: &Path) -> std::io::Result<Vec<Event>> {
    let entries = ailog::try_read(file)?;
    Ok(entries
        .into_iter()
        .filter_map(|entry| {
            let at_ms = entry.at_ms.or_else(|| local_to_unix_ms(&entry.time))?;
            let message = entry.message.clone().unwrap_or_default();
            Some(Event {
                at_ms,
                what: Happened::Ai(AiAction {
                    tool: entry.tool,
                    target: entry.target,
                    result: entry.result,
                    confirmation: entry.confirmation,
                }),
                sources: vec![Source {
                    provider: ailog::FILE_NAME.to_owned(),
                    id: None,
                    message,
                }],
            })
        })
        .collect())
}

/// 讀一次（要在背景叫）。`now_ms` 往前 30 天；`ai_log` 是 AI 動作紀錄檔。
pub fn read(ai_log: Option<&Path>, now_ms: u64) -> Events {
    let system = power_log::events_with_text(w!("System"), SYSTEM, LIMIT);
    let programs = power_log::events_with_text(w!("Application"), origin::CRASHES, LIMIT);
    let logs = (
        log(w!("System"), system.as_ref()),
        log(w!("Application"), programs.as_ref()),
    );
    let system: Vec<Raw> = system
        .map(|r| r.0)
        .unwrap_or_default()
        .into_iter()
        .map(raw)
        .collect();
    // 有磁碟事件才需要對型號。
    let has_disk = system
        .iter()
        .any(|r| [events::STORNVME, events::STORAHCI, events::DISK].contains(&&*r.provider));
    let disks = if has_disk { disks() } else { Disks::default() };
    let mut found: Vec<Event> = system
        .into_iter()
        .chain(
            programs
                .map(|r| r.0)
                .unwrap_or_default()
                .into_iter()
                .map(raw),
        )
        .filter_map(|r| events::classify(r, &disks))
        .collect();
    let mut ai_unreadable = false;
    if let Some(file) = ai_log {
        match ai_events(file) {
            Ok(events) => found.extend(events),
            Err(_) => ai_unreadable = true,
        }
    }
    found.retain(|e| now_ms.saturating_sub(e.at_ms) <= events::KEEP_MS);
    Events {
        ai_unreadable,
        ..Events::new(found, logs.0, logs.1)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn a_blank_serial_is_no_serial() {
        let values = ["1", "0", " X ", "   ", "1000", "17"].map(String::from);
        let seen = disk_seen(5, values.to_vec()).unwrap();
        assert_eq!((seen.serial.as_str(), seen.model.as_str()), ("", "X"));
    }

    #[test]
    fn an_ai_log_that_is_there_but_unreadable_is_said() {
        // 路徑是資料夾：在，但讀不到。
        let folder = std::env::temp_dir().join(format!("tm-ai-dir-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let read = ai_events(&folder);
        std::fs::remove_dir(&folder).unwrap();
        assert!(read.is_err());
        let missing = std::env::temp_dir().join("tm-no-such-ai-log.jsonl");
        assert!(ai_events(&missing).unwrap().is_empty());
    }

    /// 這台電腦的記錄讀得到（只讀），30 天一秒內。
    #[test]
    fn this_machine_reads_thirty_days_within_a_second() {
        let now = std::time::SystemTime::UNIX_EPOCH
            .elapsed()
            .unwrap()
            .as_millis() as u64;
        let started = Instant::now();
        let found = read(None, now);
        let took = started.elapsed();
        println!(
            "{took:?}，事件 {} 筆，系統 {:?}，應用程式 {:?}",
            found.events.len(),
            found.system,
            found.application
        );
        let _zh = tm_core::i18n::pin(tm_core::i18n::Lang::Zh);
        for row in found.rows(0, u64::MAX, None) {
            println!(
                "{} x{}  {} ~ {}",
                row.what.text(),
                row.count,
                crate::window::local_time(row.first_ms).unwrap(),
                crate::window::local_time(row.last_ms).unwrap()
            );
        }
        assert!(found.complete());
        assert!(took < Duration::from_secs(1), "{took:?}");
    }

    #[test]
    fn old_log_lines_keep_their_local_time() {
        let at = local_to_unix_ms("2026-06-15 13:45:09").unwrap();
        assert_eq!(
            crate::window::local_time_seconds(at).unwrap(),
            "2026/6/15 13:45:09"
        );
        assert_eq!(local_to_unix_ms("nonsense"), None);
    }

    /// 1.1.5 寫的行（沒有毫秒）與新寫的行都讀得到。
    #[test]
    fn ai_actions_come_from_the_log_file() {
        let file = std::env::temp_dir().join(format!("tm-events-ai-{}.jsonl", std::process::id()));
        let old = r#"{"time":"2026-06-15 13:45:09","tool":"end_process","target":"a.exe","result":"done","message":null,"confirmation":"not_asked"}"#;
        let new = r#"{"time":"x","at_ms":1234,"tool":"startup_set","target":"b","result":"declined","message":"no","confirmation":"asked"}"#;
        std::fs::write(&file, format!("{old}\nbroken\n{new}\n")).unwrap();
        let found = ai_events(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(
            Some(found[0].at_ms),
            local_to_unix_ms("2026-06-15 13:45:09")
        );
        assert_eq!(
            (found[1].at_ms, found[1].sources[0].message.as_str()),
            (1234, "no")
        );
    }
}
