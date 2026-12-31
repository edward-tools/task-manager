//! 事件時間軸要的資料：「系統」「應用程式」事件記錄、磁碟分割記錄、AI 動作紀錄。
//! 全部只讀，一般使用者讀得到。分類與合併在 `tm_core::events`。

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use tm_core::ailog;
use tm_core::events::{
    self, AiAction, AiApp, DiskSeen, Disks, Event, Events, Happened, Log, Raw, Source,
};
use tm_core::serious;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Storage::FileSystem::QueryDosDeviceW;
use windows::Win32::System::EventLog::{
    EVT_HANDLE, EVT_SUBSCRIBE_NOTIFY_ACTION, EvtClose, EvtSubscribe, EvtSubscribeActionDeliver,
    EvtSubscribeToFutureEvents,
};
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

/// 時間軸另外要的「系統」事件：硬體錯誤、更新安裝、開關機。分開查（一個查詢放得下的
/// 條件有限）。
const SYSTEM_MARKS: PCWSTR = w!(
    "*[System[((Provider[@Name='Microsoft-Windows-WHEA-Logger'] and (Level=1 or Level=2)) or \
     (Provider[@Name='Microsoft-Windows-WindowsUpdateClient'] and (EventID=19 or EventID=20)) or \
     (Provider[@Name='Microsoft-Windows-Kernel-Boot'] and EventID=27) or \
     (Provider[@Name='Microsoft-Windows-Kernel-General'] and EventID=13) or \
     (Provider[@Name='Microsoft-Windows-Kernel-Power'] and EventID=109)) \
     and TimeCreated[timediff(@SystemTime) <= 2592000000]]]"
);

/// 「應用程式」事件記錄的安裝與移除。
const INSTALLS: PCWSTR = w!(
    "*[System[Provider[@Name='MsiInstaller'] and (EventID=1033 or EventID=1034) \
     and TimeCreated[timediff(@SystemTime) <= 2592000000]]]"
);

/// 嚴重事件提醒看的「系統」事件（不含時間條件）。
const SERIOUS: &str = "(Provider[@Name='Microsoft-Windows-Kernel-Power'] and EventID=41) or \
    (Provider[@Name='Microsoft-Windows-WER-SystemErrorReporting'] and EventID=1001) or \
    (Provider[@Name='stornvme' or @Name='storahci'] and (EventID=129 or EventID=11)) or \
    (Provider[@Name='disk'] and (EventID=7 or EventID=11 or EventID=51 or EventID=153 or EventID=154)) or \
    (Provider[@Name='Microsoft-Windows-WHEA-Logger'] and (Level=1 or Level=2))";
/// 程式當掉與沒有回應（跟 `origin::CRASHES` 同一組來源）。
const PROGRAMS: &str = "(Provider[@Name='Application Error'] and EventID=1000) or \
    (Provider[@Name='Application Hang'] and EventID=1002)";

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
            Some(ai_event(
                at_ms,
                AiAction {
                    app: AiApp::Tm,
                    task: entry.task,
                    tool: entry.tool,
                    target: entry.target,
                    result: entry.result,
                    confirmation: entry.confirmation,
                },
                message,
            ))
        })
        .collect())
}

fn ai_event(at_ms: u64, action: AiAction, message: String) -> Event {
    Event {
        at_ms,
        what: Happened::Ai(action),
        path: None,
        sources: vec![Source {
            provider: ailog::FILE_NAME.to_owned(),
            id: None,
            message,
        }],
    }
}

/// 檔案總管 FM 的 AI 動作（只讀它的紀錄檔）：`since_ms` 以後的。
fn fm_events(file: &Path, since_ms: u64) -> std::io::Result<Vec<Event>> {
    ailog::try_read_fm(file, |entry| {
        let at_ms = entry
            .at_ms
            .or_else(|| local_to_unix_ms(&entry.time))
            .filter(|&at| at >= since_ms)?;
        let confirmation = fm_confirmation(entry.confirmed, entry.startup);
        Some(ai_event(
            at_ms,
            AiAction {
                app: AiApp::Fm,
                task: entry.task,
                tool: entry.tool,
                target: entry.target,
                result: entry.result,
                confirmation: confirmation.to_owned(),
            },
            String::new(),
        ))
    })
}

/// FM 只記「按過確定沒有」；寫進啟動資料夾那一種一定問過。其他沒按的分不出有沒有問。
fn fm_confirmation(confirmed: bool, startup: bool) -> &'static str {
    match (confirmed, startup) {
        (true, _) => "allowed",
        (false, true) => "declined",
        (false, false) => "unknown",
    }
}

/// 測試用：FM 的紀錄改讀別的檔（`tm.exe --fm-ai-log`，只有偵錯版收）。
static FM_LOG: OnceLock<PathBuf> = OnceLock::new();

pub fn use_fm_log(file: PathBuf) {
    let _ = FM_LOG.set(file);
}

fn fm_log() -> Option<PathBuf> {
    FM_LOG
        .get()
        .cloned()
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|local| ailog::fm_file(Path::new(&local))))
}

/// 同一個事件記錄的兩次查詢併起來；有一邊沒讀完，只敢用它讀到的時間之後。一邊查詢
/// 失敗：另一邊讀到的照用，整個算沒讀完。
fn both(
    first: Option<(Vec<Record>, bool)>,
    second: Option<(Vec<Record>, bool)>,
) -> Option<(Vec<Record>, bool)> {
    let failed = first.is_none() || second.is_none();
    let parts: Vec<(Vec<Record>, bool)> = [first, second].into_iter().flatten().collect();
    if parts.is_empty() {
        return None;
    }
    let cut = parts
        .iter()
        .filter(|(_, done)| !done)
        .filter_map(|(list, _)| list.last().map(|r| r.at))
        .max();
    let mut records: Vec<Record> = parts.into_iter().flat_map(|(list, _)| list).collect();
    records.sort_by_key(|r| std::cmp::Reverse(r.at));
    if let Some(cut) = cut {
        records.retain(|r| r.at >= cut);
    }
    Some((records, cut.is_none() && !failed))
}

/// 分類一批原始紀錄；有磁碟事件才去對型號。
fn classified(raws: Vec<Raw>) -> Vec<Event> {
    let has_disk = raws
        .iter()
        .any(|r| [events::STORNVME, events::STORAHCI, events::DISK].contains(&&*r.provider));
    let disks = if has_disk { disks() } else { Disks::default() };
    raws.into_iter()
        .filter_map(|r| events::classify(r, &disks))
        .collect()
}

fn raws(found: Option<(Vec<Record>, bool)>) -> impl Iterator<Item = Raw> {
    found.map(|r| r.0).unwrap_or_default().into_iter().map(raw)
}

/// (新的, 連看過的, 下次從第幾筆接, 是不是還沒讀完)
type Since = (Vec<Record>, Vec<Record>, Option<u64>, bool);

/// 一個記錄裡要的那幾種。讀不到是 `None`。
fn channel_since(
    channel: PCWSTR,
    which: &str,
    cursor: Option<u64>,
    seen_ms: u64,
    now_ms: u64,
) -> Option<Since> {
    let wide = |filter: String| -> Vec<u16> { filter.encode_utf16().chain([0]).collect() };
    // 先記下現在最新的編號再查：查的時候又寫進來的下次才讀。
    let everything = wide("*".to_owned());
    let newest = power_log::events_with_text(channel, PCWSTR(everything.as_ptr()), 1)?
        .0
        .first()
        .map_or(0, |r| r.number);
    // 編號比記下的小：記錄被清掉過，重新照時間接。
    let cursor = cursor.filter(|&c| newest >= c);
    let age = now_ms
        .saturating_sub(seen_ms.saturating_sub(serious::CRASH_WINDOW_MS))
        .min(events::KEEP_MS)
        + 1000;
    let recent = format!("TimeCreated[timediff(@SystemTime) <= {age}]");
    let filter = wide(format!("*[System[({which}) and {recent}]]"));
    let (mut all, done) = power_log::events_with_text(channel, PCWSTR(filter.as_ptr()), LIMIT)?;
    let Some(cursor) = cursor else {
        // 還沒有編號可接：照時間分新舊；沒讀完就先不記，下次再照時間讀。
        let new = all
            .iter()
            .filter(|r| unix_ms(r.at) > seen_ms)
            .cloned()
            .collect();
        let next = all.iter().map(|r| r.number).max().unwrap_or(0).max(newest);
        // 沒有編號可接的不算「沒讀完」：接不下去，反覆重讀也一樣。
        return Some((new, all, done.then_some(next), false));
    };
    // 這裡是直接給 `EvtQuery` 的 XPath，不是 XML：大於要寫 `>`。
    let filter = wide(format!(
        "*[System[({which}) and (EventRecordID > {cursor})]]"
    ));
    let (new, done) = power_log::events_forward(channel, PCWSTR(filter.as_ptr()), LIMIT)?;
    let all_read = done && new.len() < LIMIT;
    let next = resume_at(cursor, newest, &new, all_read);
    let seen: std::collections::HashSet<u64> = all.iter().map(|r| r.number).collect();
    all.extend(new.iter().filter(|r| !seen.contains(&r.number)).cloned());
    all.sort_by_key(|r| std::cmp::Reverse(r.at));
    Some((new, all, Some(next), !all_read))
}

/// 下次從第幾筆之後接：都讀完了是查之前最新的那一筆（中間不相干的不必再看），沒讀完只到
/// 真的讀過的最後一筆。
fn resume_at(cursor: u64, newest: u64, new: &[Record], all_read: bool) -> u64 {
    let last = new.iter().map(|r| r.number).max().unwrap_or(cursor);
    if all_read { last.max(newest) } else { last }
}

/// 嚴重事件與程式當掉、沒有回應；兩個記錄各照自己的記錄編號接著讀，一個讀不到不影響
/// 另一個。只讀這幾種，比 [`read`] 快得多（要在背景叫）。
pub fn recent(state: &serious::State, now_ms: u64) -> serious::Recent {
    let mut cursors = state.cursors;
    let (mut new, mut all) = (Vec::new(), Vec::new());
    let mut unfinished = false;
    for (channel, which, cursor) in [
        (w!("System"), SERIOUS, &mut cursors.system),
        (w!("Application"), PROGRAMS, &mut cursors.application),
    ] {
        if let Some((fresh, every, next, more)) =
            channel_since(channel, which, *cursor, state.seen_ms, now_ms)
        {
            new.extend(fresh);
            all.extend(every);
            *cursor = next;
            unfinished |= more;
        }
    }
    let sorted = |records: Vec<Record>| {
        let found = classified(records.into_iter().map(raw).collect());
        Events::new(found, Log::default(), Log::default()).events
    };
    serious::Recent {
        new: sorted(new),
        all: sorted(all),
        cursors,
        unfinished,
    }
}

/// 有新的嚴重事件或程式當掉時，Windows 叫一下；平常什麼都不做。
pub struct Watch {
    // 先關訂閱（`Drop` 會等進行中的回呼做完），旗標才能放掉。
    _subscriptions: Vec<Subscription>,
    new: Arc<AtomicBool>,
}

struct Subscription(EVT_HANDLE);

// SAFETY: 事件記錄的把手可以在任何執行緒關。
unsafe impl Send for Subscription {}

impl Drop for Subscription {
    fn drop(&mut self) {
        // SAFETY: 自己開的。
        let _ = unsafe { EvtClose(self.0) };
    }
}

unsafe extern "system" fn arrived(
    action: EVT_SUBSCRIBE_NOTIFY_ACTION,
    context: *const c_void,
    _event: EVT_HANDLE,
) -> u32 {
    if action == EvtSubscribeActionDeliver {
        // SAFETY: `context` 是 `Watch::new` 的旗標，訂閱關掉之前都在。
        unsafe { &*context.cast::<AtomicBool>() }.store(true, Ordering::SeqCst);
    }
    0
}

impl tm_core::action::EventWatch for Watch {
    fn take(&self) -> bool {
        self.new.swap(false, Ordering::SeqCst)
    }
}

/// 訂閱不成（事件記錄服務不在）是 `None`。
pub fn watch() -> Option<Watch> {
    let new = Arc::new(AtomicBool::new(false));
    let context = Arc::as_ptr(&new).cast::<c_void>();
    let subscribe = |channel: PCWSTR, which: &str| {
        let filter: Vec<u16> = format!("*[System[{which}]]")
            .encode_utf16()
            .chain([0])
            .collect();
        // SAFETY: 字串在呼叫期間有效；`context` 比訂閱活得久（欄位放掉的順序）。
        unsafe {
            EvtSubscribe(
                None,
                None,
                channel,
                PCWSTR(filter.as_ptr()),
                None,
                Some(context),
                Some(arrived),
                EvtSubscribeToFutureEvents.0,
            )
        }
        .ok()
        .map(Subscription)
    };
    let subscriptions: Vec<Subscription> = [
        subscribe(w!("System"), SERIOUS),
        subscribe(w!("Application"), PROGRAMS),
    ]
    .into_iter()
    .flatten()
    .collect();
    if subscriptions.is_empty() {
        return None;
    }
    Some(Watch {
        _subscriptions: subscriptions,
        new,
    })
}

/// 讀一次（要在背景叫）。`now_ms` 往前 30 天；`ai_log` 是 AI 動作紀錄檔。
pub fn read(ai_log: Option<&Path>, now_ms: u64) -> Events {
    let system = both(
        power_log::events_with_text(w!("System"), SYSTEM, LIMIT),
        power_log::events_with_text(w!("System"), SYSTEM_MARKS, LIMIT),
    );
    let programs = both(
        power_log::events_with_text(w!("Application"), origin::CRASHES, LIMIT),
        power_log::events_with_text(w!("Application"), INSTALLS, LIMIT),
    );
    let logs = (
        log(w!("System"), system.as_ref()),
        log(w!("Application"), programs.as_ref()),
    );
    let mut found = classified(raws(system).chain(raws(programs)).collect());
    let mut ai_unreadable = false;
    let mine = ai_log.map(ai_events);
    let since = now_ms.saturating_sub(events::KEEP_MS);
    let theirs = fm_log().map(|file| fm_events(&file, since));
    for read in [mine, theirs].into_iter().flatten() {
        match read {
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
    fn an_fm_action_only_says_what_its_record_can_tell() {
        let folder = std::env::temp_dir().join(format!("tm-fm-said-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("ai-log.jsonl");
        let line = |confirmed: bool, more: &str| {
            format!(
                "{{\"time\":\"2026-12-31 13:45:00\",\"at_ms\":5,\"tool\":\"compress\",\
                 \"target\":\"a\",\"result\":\"done\",\"confirmed\":{confirmed}{more}}}\n"
            )
        };
        let text = [
            line(true, ""),
            line(false, ",\"startup\":true"),
            line(false, ""),
            line(true, ",\"startup\":true"),
        ];
        std::fs::write(&file, text.concat()).unwrap();
        let said: Vec<String> = fm_events(&file, 0)
            .unwrap()
            .into_iter()
            .filter_map(|e| match e.what {
                Happened::Ai(action) => Some(action.confirmation),
                _ => None,
            })
            .collect();
        std::fs::remove_dir_all(folder).unwrap();
        assert_eq!(said, ["allowed", "declined", "unknown", "allowed"]);
    }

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
    fn a_read_that_stopped_early_cuts_the_other_one_too() {
        let record = |at| Record {
            id: 1,
            at,
            data: Vec::new(),
            provider: String::new(),
            bugcheck: None,
            message: String::new(),
            number: 0,
        };
        let all = both(
            Some((vec![record(9), record(1)], true)),
            Some((vec![record(8), record(5)], false)),
        )
        .unwrap();
        assert_eq!(all.0.iter().map(|r| r.at).collect::<Vec<_>>(), [9, 8, 5]);
        assert!(!all.1);
        // 一邊查詢失敗：另一邊的留著，算沒讀完。
        let one = both(None, Some((vec![record(3)], true))).unwrap();
        assert_eq!((one.0.len(), one.1), (1, false));
        assert!(both(None, None).is_none());
    }

    /// 只讀嚴重事件的那條查詢在這台電腦也查得動；訂閱得起來、沒事不叫。
    #[test]
    fn serious_events_can_be_read_and_watched() {
        use tm_core::action::EventWatch as _;
        let now = std::time::SystemTime::UNIX_EPOCH
            .elapsed()
            .unwrap()
            .as_millis() as u64;
        let started = Instant::now();
        let mut state = serious::State::starting(now - events::KEEP_MS);
        let found = recent(&state, now);
        println!("{:?}，嚴重與當掉 {} 筆", started.elapsed(), found.all.len());
        assert!(found.all.windows(2).all(|w| w[0].at_ms <= w[1].at_ms));
        assert!(found.cursors.system.is_some() && found.cursors.application.is_some());
        // 兩個游標從 0 讀起：查詢跑不動的話游標會停在 0。
        state.cursors = serious::Cursors {
            system: Some(0),
            application: Some(0),
        };
        let from_zero = recent(&state, now).cursors;
        assert!(
            from_zero.system > Some(0) && from_zero.application > Some(0),
            "{from_zero:?}"
        );
        // 記下的編號比記錄裡的大（記錄清掉過）：照時間重新接。
        state.cursors.application = Some(u64::MAX);
        assert!(recent(&state, now).cursors.application < Some(u64::MAX));
        let watch = watch().expect("訂閱");
        assert!(!watch.take());
    }

    /// 照記錄編號續讀（只讀這台的記錄），後面的筆數跟 `Get-WinEvent` 一致。
    #[test]
    fn reading_on_from_a_record_number_matches_get_winevent() {
        let now = std::time::SystemTime::UNIX_EPOCH
            .elapsed()
            .unwrap()
            .as_millis() as u64;
        for (channel, name) in [(w!("System"), "System"), (w!("Application"), "Application")] {
            let which = "Level=2";
            let since = now - 7 * 24 * 60 * 60 * 1000;
            let (_, all, newest, _) = channel_since(channel, which, None, since, now).unwrap();
            let newest = newest.expect("讀完了");
            assert!(all.len() > 3, "{name} 的錯誤事件太少，測不出來");
            // 從倒數第四筆之後接著讀。
            let mut numbers: Vec<u64> = all.iter().map(|r| r.number).collect();
            numbers.sort_unstable();
            let cursor = numbers[numbers.len() - 4];
            let (new, _, next, _) =
                channel_since(channel, which, Some(cursor), since, now).expect("續讀查詢要跑得動");
            let next = next.expect("續讀有編號");
            let script = format!(
                "@(Get-WinEvent -LogName {name} -FilterXPath '*[System[Level=2]]' -MaxEvents 200 | \
                 Where-Object {{ $_.RecordId -gt {cursor} -and $_.RecordId -le {next} }}).Count"
            );
            let out = std::process::Command::new("powershell.exe")
                .env_remove("PSModulePath")
                .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                .output()
                .unwrap();
            let expected: usize = String::from_utf8_lossy(&out.stdout).trim().parse().unwrap();
            // 剛好是倒數那三筆（測試期間又寫進來的不算）。
            let got = new.iter().filter(|r| r.number <= newest).count();
            assert_eq!(got, 3, "{name}");
            let got = new.iter().filter(|r| r.number <= next).count();
            println!("{name}: 編號 {cursor} 之後 {got} 筆，Get-WinEvent {expected} 筆");
            assert!(next >= newest);
            assert_eq!(got, expected, "{name}");
            assert!(new.iter().all(|r| r.number > cursor));
        }
    }

    #[test]
    fn a_read_that_stopped_early_resumes_after_the_last_one_read() {
        let record = |number| Record {
            id: 1,
            at: number,
            data: Vec::new(),
            provider: String::new(),
            bugcheck: None,
            message: String::new(),
            number,
        };
        assert_eq!(resume_at(10, 99, &[record(11), record(14)], false), 14);
        assert_eq!(resume_at(10, 99, &[], false), 10);
        assert_eq!(resume_at(10, 99, &[record(11)], true), 99);
        assert_eq!(resume_at(10, 99, &[record(120)], true), 120);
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
