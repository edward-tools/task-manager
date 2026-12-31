//! 開機、關機的時間：讀 Windows 的「系統」事件記錄（一般使用者讀得到）。只讀一次。
//!
//! 用到的事件：Kernel-Boot 27（開機；`BootType` 0 完整開機、1 快速啟動、2 從休眠回來）、
//! Kernel-General 13 與 Kernel-Power 109（關機、重新開機）、Kernel-Power 42（睡眠、休眠）。

use std::collections::HashMap;
use std::sync::OnceLock;

use tm_core::timeline::{Power, PowerLog};
use windows::Win32::Foundation::ERROR_NO_MORE_ITEMS;
use windows::Win32::System::EventLog::{
    EVT_HANDLE, EVT_VARIANT, EvtClose, EvtCreateRenderContext, EvtFormatMessage,
    EvtFormatMessageEvent, EvtNext, EvtOpenPublisherMetadata, EvtQuery, EvtQueryChannelPath,
    EvtQueryForwardDirection, EvtQueryReverseDirection, EvtRender, EvtRenderContextUser,
    EvtRenderContextValues, EvtRenderEventValues,
};
use windows::core::{HRESULT, PCWSTR, w};

/// 32 天內的電源事件（圖最長 30 天）。
const EVENTS: PCWSTR = w!(
    "*[System[((Provider[@Name='Microsoft-Windows-Kernel-Boot'] and EventID=27) or \
     (Provider[@Name='Microsoft-Windows-Kernel-General'] and EventID=13) or \
     (Provider[@Name='Microsoft-Windows-Kernel-Power'] and (EventID=109 or EventID=42))) \
     and TimeCreated[timediff(@SystemTime) <= 2764800000]]]"
);

const UINT8: u32 = 4;
const UINT16: u32 = 6;
const INT32: u32 = 7;
const UINT32: u32 = 8;
const UINT64: u32 = 10;
const HEX32: u32 = 20;
const FILETIME: u32 = 17;

struct Owned(EVT_HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: 自己開的。
        let _ = unsafe { EvtClose(self.0) };
    }
}

/// （事件編號, 時刻, `BootType`）。
type Entry = (u16, u64, Option<u32>);

/// 一筆事件：編號、時刻（FILETIME）、`EventData` 的各欄文字。
#[derive(Clone)]
pub(crate) struct Record {
    pub id: u16,
    pub at: u64,
    pub data: Vec<String>,
    /// 提供者名稱。
    pub provider: String,
    /// `EventData` 的 `BugcheckCode`（沒有這一欄是 `None`）。
    pub bugcheck: Option<String>,
    /// Windows 的原文；只有 [`events_with_text`] 取。
    pub message: String,
    /// 在這個記錄裡的編號（`EventRecordID`）。
    pub number: u64,
}

/// 等下一筆最久幾毫秒。都在背景讀；電腦忙或硬碟剛醒時一秒不夠。
const WAIT_MS: u32 = 30_000;

/// `EvtNext` 停下來時：讀完了是 `Some(true)`；讀到一半失敗（逾時）是 `Some(false)`，
/// 已經讀到的照用；一筆都沒有就失敗是 `None`（讀不到）。
fn stopped(error: HRESULT, read: usize) -> Option<bool> {
    if error == ERROR_NO_MORE_ITEMS.to_hresult() {
        Some(true)
    } else {
        (read > 0).then_some(false)
    }
}

/// 新的在前走過 `channel` 裡符合 `filter` 的事件，取 `paths` 這幾欄交給 `each`，
/// 最多 `limit` 筆。回傳有沒有讀完；讀不到是 `None`。
fn walk(
    channel: PCWSTR,
    filter: PCWSTR,
    paths: &[PCWSTR],
    limit: usize,
    forward: bool,
    mut each: impl FnMut(EVT_HANDLE, &[EVT_VARIANT]),
) -> Option<bool> {
    // SAFETY: 字串在呼叫期間有效；把手由 `Owned` 關。
    let (context, results) = unsafe {
        let context = Owned(EvtCreateRenderContext(Some(paths), EvtRenderContextValues.0).ok()?);
        let direction = if forward {
            EvtQueryForwardDirection.0
        } else {
            EvtQueryReverseDirection.0
        };
        let flags = EvtQueryChannelPath.0 | direction;
        let results = Owned(EvtQuery(None, channel, filter, flags).ok()?);
        (context, results)
    };
    // u64：對齊 EVT_VARIANT。16 KB 放得下一筆當掉紀錄。
    let mut buffer = vec![0u64; 2048];
    for read in 0..limit {
        let mut handles = [0isize; 1];
        let mut count = 0;
        // SAFETY: 緩衝長度照 slice。
        let next = unsafe { EvtNext(results.0, &mut handles, WAIT_MS, 0, &mut count) };
        if let Err(error) = next {
            // 讀完了也是回錯誤。
            return stopped(error.code(), read);
        }
        if count == 0 {
            break;
        }
        let event = Owned(EVT_HANDLE(handles[0]));
        let (mut used, mut values) = (0, 0);
        // SAFETY: 長度照緩衝。
        let rendered = unsafe {
            EvtRender(
                Some(context.0),
                event.0,
                EvtRenderEventValues.0,
                (buffer.len() * size_of::<u64>()) as u32,
                Some(buffer.as_mut_ptr().cast()),
                &mut used,
                &mut values,
            )
        };
        if rendered.is_err() || (values as usize) < paths.len() {
            continue;
        }
        // SAFETY: 成功時緩衝開頭是 `values` 個 EVT_VARIANT，字串指標指進同一塊緩衝。
        let all = unsafe {
            std::slice::from_raw_parts(buffer.as_ptr().cast::<EVT_VARIANT>(), paths.len())
        };
        each(event.0, all);
    }
    Some(true)
}

/// 一欄的文字（字串、整數、布林）；其他型別是空的。
fn text(value: &EVT_VARIANT) -> String {
    // SAFETY: 照 `Type` 取對應的欄位；字串指標指進 render 的緩衝。
    unsafe {
        match value.Type {
            STRING if !value.Anonymous.StringVal.is_null() => {
                String::from_utf16_lossy(value.Anonymous.StringVal.as_wide())
            }
            UINT8 => value.Anonymous.ByteVal.to_string(),
            UINT16 => value.Anonymous.UInt16Val.to_string(),
            INT32 => value.Anonymous.Int32Val.to_string(),
            UINT32 | HEX32 => value.Anonymous.UInt32Val.to_string(),
            UINT64 => value.Anonymous.UInt64Val.to_string(),
            _ => String::new(),
        }
    }
}

/// `EventData` 依序的每一欄。用路徑 `Event/EventData/Data` 取的話，欄位有名字時
/// 只拿得到最後一欄。
fn properties(context: EVT_HANDLE, event: EVT_HANDLE, buffer: &mut Vec<u64>) -> Vec<String> {
    let (mut used, mut count) = (0, 0);
    let mut render = |buffer: &mut Vec<u64>, used: &mut u32| {
        // SAFETY: 長度照緩衝。
        unsafe {
            EvtRender(
                Some(context),
                event,
                EvtRenderEventValues.0,
                (buffer.len() * size_of::<u64>()) as u32,
                Some(buffer.as_mut_ptr().cast()),
                used,
                &mut count,
            )
        }
    };
    if render(buffer, &mut used).is_err() {
        // 放不下：照它要的大小再來一次。
        buffer.resize(
            (used as usize).div_ceil(size_of::<u64>()).max(buffer.len()),
            0,
        );
        if render(buffer, &mut used).is_err() {
            return Vec::new();
        }
    }
    // SAFETY: 成功時緩衝開頭是 `count` 個 EVT_VARIANT。
    let all = unsafe {
        std::slice::from_raw_parts(buffer.as_ptr().cast::<EVT_VARIANT>(), count as usize)
    };
    all.iter().map(text).collect()
}

fn filetime(value: &EVT_VARIANT) -> Option<u64> {
    if value.Type != FILETIME {
        return None;
    }
    // SAFETY: 型別對了才取。
    Some(unsafe { value.Anonymous.FileTimeVal })
}

/// 各提供者的訊息範本（開一次留著用）。
#[derive(Default)]
struct Publishers(HashMap<String, Option<Owned>>);

impl Publishers {
    /// 這筆事件的原文；Windows 組不出來是空字串。
    fn message(&mut self, provider: &str, event: EVT_HANDLE) -> String {
        let publisher = self.0.entry(provider.to_owned()).or_insert_with(|| {
            let name: Vec<u16> = provider.encode_utf16().chain([0]).collect();
            // SAFETY: 名稱以 0 結尾。
            unsafe { EvtOpenPublisherMetadata(None, PCWSTR(name.as_ptr()), None, 0, 0) }
                .ok()
                .map(Owned)
        });
        let Some(publisher) = publisher else {
            return String::new();
        };
        let mut buffer = vec![0u16; 4096];
        let mut used = 0;
        // SAFETY: 長度照緩衝。
        let formatted = unsafe {
            EvtFormatMessage(
                Some(publisher.0),
                Some(event),
                0,
                None,
                EvtFormatMessageEvent.0,
                Some(&mut buffer),
                &mut used,
            )
        };
        if formatted.is_err() {
            return String::new();
        }
        let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..end])
    }
}

fn read_records(
    channel: PCWSTR,
    filter: PCWSTR,
    limit: usize,
    with_text: bool,
    forward: bool,
) -> Option<(Vec<Record>, bool)> {
    let paths = [
        w!("Event/System/EventID"),
        w!("Event/System/TimeCreated/@SystemTime"),
        w!("Event/System/Provider/@Name"),
        w!("Event/System/EventRecordID"),
    ];
    // SAFETY: 不給路徑就是「`EventData` 的全部」；把手由 `Owned` 關。
    let user = unsafe { Owned(EvtCreateRenderContext(None, EvtRenderContextUser.0).ok()?) };
    let mut buffer = vec![0u64; 2048];
    let code = [w!("Event/EventData/Data[@Name='BugcheckCode']")];
    let mut publishers = Publishers::default();
    let mut found = Vec::new();
    let complete = walk(channel, filter, &paths, limit, forward, |event, all| {
        // SAFETY: 型別對了才取。
        let id = (all[0].Type == UINT16).then(|| unsafe { all[0].Anonymous.UInt16Val });
        if let (Some(id), Some(at)) = (id, filetime(&all[1])) {
            let provider = text(&all[2]);
            let message = if with_text {
                publishers.message(&provider, event)
            } else {
                String::new()
            };
            let bugcheck = (with_text && id == 41)
                .then(|| one_value(event, &code))
                .flatten();
            found.push(Record {
                id,
                at,
                data: properties(user.0, event, &mut buffer),
                provider,
                bugcheck,
                message,
                // SAFETY: 型別對了才取。
                number: if all[3].Type == UINT64 {
                    unsafe { all[3].Anonymous.UInt64Val }
                } else {
                    0
                },
            });
        }
    })?;
    Some((found, complete))
}

/// 一筆事件裡的一欄。
fn one_value(event: EVT_HANDLE, path: &[PCWSTR; 1]) -> Option<String> {
    let mut buffer = [0u64; 64];
    let (mut used, mut count) = (0, 0);
    // SAFETY: 路徑是常數；長度照緩衝；把手由 `Owned` 關。
    unsafe {
        let context = Owned(EvtCreateRenderContext(Some(path), EvtRenderContextValues.0).ok()?);
        EvtRender(
            Some(context.0),
            event,
            EvtRenderEventValues.0,
            size_of_val(&buffer) as u32,
            Some(buffer.as_mut_ptr().cast()),
            &mut used,
            &mut count,
        )
        .ok()?;
        let value = &*buffer.as_ptr().cast::<EVT_VARIANT>();
        Some(text(value)).filter(|t| count > 0 && !t.is_empty())
    }
}

/// 新的在前讀 `channel` 裡符合 `filter` 的事件，最多 `limit` 筆；讀不到是 `None`。
pub(crate) fn events(channel: PCWSTR, filter: PCWSTR, limit: usize) -> Option<Vec<Record>> {
    read_records(channel, filter, limit, false, false).map(|r| r.0)
}

/// 同上，多帶 Windows 的原文與藍屏代碼，以及有沒有讀完。
pub(crate) fn events_with_text(
    channel: PCWSTR,
    filter: PCWSTR,
    limit: usize,
) -> Option<(Vec<Record>, bool)> {
    read_records(channel, filter, limit, true, false)
}

/// 同 [`events_with_text`]，但舊的在前：照記錄編號接著讀用的。停在一半時讀到的是最舊的
/// 那幾筆，下次從讀到的最後一筆接。
pub(crate) fn events_forward(
    channel: PCWSTR,
    filter: PCWSTR,
    limit: usize,
) -> Option<(Vec<Record>, bool)> {
    read_records(channel, filter, limit, true, true)
}

/// 新的在前，每筆只取指定的幾欄：（時刻, 各欄文字）。
pub(crate) fn fields(
    channel: PCWSTR,
    filter: PCWSTR,
    values: &[PCWSTR],
    limit: usize,
) -> Option<Vec<(u64, Vec<String>)>> {
    let mut paths = vec![w!("Event/System/TimeCreated/@SystemTime")];
    paths.extend_from_slice(values);
    let mut found = Vec::new();
    walk(channel, filter, &paths, limit, false, |_, all| {
        if let Some(at) = filetime(&all[0]) {
            found.push((at, all[1..].iter().map(text).collect()));
        }
    })?;
    Some(found)
}

/// 這個記錄裡最舊一筆的時刻（FILETIME）；讀不到或是空的為 `None`。
pub(crate) fn oldest(channel: PCWSTR) -> Option<u64> {
    let paths = [w!("Event/System/TimeCreated/@SystemTime")];
    // SAFETY: 字串是常數；把手由 `Owned` 關。
    unsafe {
        let context = Owned(EvtCreateRenderContext(Some(&paths), EvtRenderContextValues.0).ok()?);
        let flags = EvtQueryChannelPath.0 | EvtQueryForwardDirection.0;
        let results = Owned(EvtQuery(None, channel, w!("*"), flags).ok()?);
        let mut handles = [0isize; 1];
        let mut count = 0;
        EvtNext(results.0, &mut handles, WAIT_MS, 0, &mut count).ok()?;
        let event = Owned(EVT_HANDLE(handles[0]));
        let mut buffer = [0u64; 16];
        let (mut used, mut values) = (0, 0);
        EvtRender(
            Some(context.0),
            event.0,
            EvtRenderEventValues.0,
            size_of_val(&buffer) as u32,
            Some(buffer.as_mut_ptr().cast()),
            &mut used,
            &mut values,
        )
        .ok()?;
        filetime(&*buffer.as_ptr().cast::<EVT_VARIANT>())
    }
}

const STRING: u32 = 1;

/// 照記錄順序讀符合 `query` 的事件，最多 `limit` 筆；讀不到是 `None`。
fn query(query: PCWSTR, limit: usize) -> Option<Vec<Entry>> {
    let paths = [
        w!("Event/System/EventID"),
        w!("Event/System/TimeCreated/@SystemTime"),
        w!("Event/EventData/Data[@Name='BootType']"),
    ];
    // SAFETY: 字串是常數；把手由 `Owned` 關。
    let (context, results) = unsafe {
        let context = Owned(EvtCreateRenderContext(Some(&paths), EvtRenderContextValues.0).ok()?);
        let flags = EvtQueryChannelPath.0 | EvtQueryForwardDirection.0;
        let results = Owned(EvtQuery(None, w!("System"), query, flags).ok()?);
        (context, results)
    };
    let mut found = Vec::new();
    while found.len() < limit {
        let mut handles = [0isize; 1];
        let mut count = 0;
        // SAFETY: 緩衝長度照 slice。讀完了回傳錯誤。
        if unsafe { EvtNext(results.0, &mut handles, WAIT_MS, 0, &mut count) }.is_err()
            || count == 0
        {
            break;
        }
        let event = Owned(EVT_HANDLE(handles[0]));
        found.extend(values(context.0, event.0));
    }
    Some(found)
}

fn values(context: EVT_HANDLE, event: EVT_HANDLE) -> Option<Entry> {
    // u64：對齊 EVT_VARIANT。
    let mut buffer = [0u64; 64];
    let (mut used, mut count) = (0, 0);
    // SAFETY: 長度照緩衝。
    unsafe {
        EvtRender(
            Some(context),
            event,
            EvtRenderEventValues.0,
            size_of_val(&buffer) as u32,
            Some(buffer.as_mut_ptr().cast()),
            &mut used,
            &mut count,
        )
    }
    .ok()?;
    if count < 3 {
        return None;
    }
    // SAFETY: 成功時緩衝開頭是 `count` 個 EVT_VARIANT；照 Type 取對應的欄位。
    unsafe {
        let all = std::slice::from_raw_parts(buffer.as_ptr().cast::<EVT_VARIANT>(), 3);
        let id = (all[0].Type == UINT16).then(|| all[0].Anonymous.UInt16Val)?;
        let at = (all[1].Type == FILETIME).then(|| all[1].Anonymous.FileTimeVal)?;
        let boot = (all[2].Type == UINT32).then(|| all[2].Anonymous.UInt32Val);
        Some((id, (at / 10_000).saturating_sub(11_644_473_600_000), boot))
    }
}

fn power(entry: &Entry) -> Option<(u64, Power)> {
    let &(id, at, boot) = entry;
    let event = match (id, boot) {
        (27, Some(0)) => Power::Boot { fast: false },
        (27, Some(1)) => Power::Boot { fast: true },
        (13 | 109, _) => Power::Down,
        (42, _) => Power::Sleep,
        // 從休眠回來：電腦沒有關機。
        _ => return None,
    };
    Some((at, event))
}

fn load() -> PowerLog {
    let oldest = query(w!("*"), 1).and_then(|e| e.first().map(|e| e.1));
    let Some(events) = query(EVENTS, 10_000) else {
        return PowerLog::default();
    };
    PowerLog {
        since_ms: oldest,
        events: events.iter().filter_map(power).collect(),
    }
}

/// 第一次叫的時候讀（要在背景叫）。
pub fn read() -> &'static PowerLog {
    static LOG: OnceLock<PowerLog> = OnceLock::new();
    LOG.get_or_init(load)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_that_stops_halfway_keeps_what_it_has() {
        let timeout = HRESULT::from_win32(1460);
        assert_eq!(stopped(ERROR_NO_MORE_ITEMS.to_hresult(), 0), Some(true));
        assert_eq!(stopped(timeout, 3), Some(false));
        assert_eq!(stopped(timeout, 0), None);
    }

    /// 欄位有名字的事件（開機紀錄）要整串拿到，不能只剩最後一欄。
    #[test]
    fn named_event_fields_are_all_read() {
        let boot =
            w!("*[System[Provider[@Name='Microsoft-Windows-Kernel-General'] and EventID=12]]");
        let found = events(w!("System"), boot, 1).unwrap();
        let data = &found[0].data;
        // 第一欄是 MajorVersion。
        assert!(data.len() > 5 && data[0] == "10", "{data:?}");
    }

    #[test]
    fn events_become_power_changes() {
        assert_eq!(
            power(&(27, 5, Some(1))),
            Some((5, Power::Boot { fast: true }))
        );
        assert_eq!(power(&(27, 5, Some(2))), None);
        assert_eq!(power(&(109, 5, None)), Some((5, Power::Down)));
        assert_eq!(power(&(42, 5, None)), Some((5, Power::Sleep)));
    }

    /// 這台電腦的系統事件記錄讀得到（只讀）。
    #[test]
    fn this_machine_has_a_readable_system_log() {
        let log = read();
        assert!(log.since_ms.is_some());
        println!("最早 {:?}，電源事件 {} 筆", log.since_ms, log.events.len());
        for event in log.events.iter().rev().take(6) {
            println!("{event:?}");
        }
    }
}
