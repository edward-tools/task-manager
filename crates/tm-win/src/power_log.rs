//! 開機、關機的時間：讀 Windows 的「系統」事件記錄（一般使用者讀得到）。只讀一次。
//!
//! 用到的事件：Kernel-Boot 27（開機；`BootType` 0 完整開機、1 快速啟動、2 從休眠回來）、
//! Kernel-General 13 與 Kernel-Power 109（關機、重新開機）、Kernel-Power 42（睡眠、休眠）。

use std::sync::OnceLock;

use tm_core::timeline::{Power, PowerLog};
use windows::Win32::System::EventLog::{
    EVT_HANDLE, EVT_VARIANT, EvtClose, EvtCreateRenderContext, EvtNext, EvtQuery,
    EvtQueryChannelPath, EvtQueryForwardDirection, EvtQueryReverseDirection, EvtRender,
    EvtRenderContextValues, EvtRenderEventValues,
};
use windows::core::{PCWSTR, w};

/// 32 天內的電源事件（圖最長 30 天）。
const EVENTS: PCWSTR = w!(
    "*[System[((Provider[@Name='Microsoft-Windows-Kernel-Boot'] and EventID=27) or \
     (Provider[@Name='Microsoft-Windows-Kernel-General'] and EventID=13) or \
     (Provider[@Name='Microsoft-Windows-Kernel-Power'] and (EventID=109 or EventID=42))) \
     and TimeCreated[timediff(@SystemTime) <= 2764800000]]]"
);

const UINT16: u32 = 6;
const UINT32: u32 = 8;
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
pub(crate) struct Record {
    pub id: u16,
    pub at: u64,
    pub data: Vec<String>,
}

/// 新的在前讀 `channel` 裡符合 `filter` 的事件，最多 `limit` 筆；讀不到是 `None`。
pub(crate) fn events(channel: PCWSTR, filter: PCWSTR, limit: usize) -> Option<Vec<Record>> {
    let paths = [
        w!("Event/System/EventID"),
        w!("Event/System/TimeCreated/@SystemTime"),
        w!("Event/EventData/Data"),
    ];
    // SAFETY: 字串是常數；把手由 `Owned` 關。
    let (context, results) = unsafe {
        let context = Owned(EvtCreateRenderContext(Some(&paths), EvtRenderContextValues.0).ok()?);
        let flags = EvtQueryChannelPath.0 | EvtQueryReverseDirection.0;
        let results = Owned(EvtQuery(None, channel, filter, flags).ok()?);
        (context, results)
    };
    let mut found = Vec::new();
    while found.len() < limit {
        let mut handles = [0isize; 1];
        let mut count = 0;
        // SAFETY: 緩衝長度照 slice。讀完了回傳錯誤。
        if unsafe { EvtNext(results.0, &mut handles, 1000, 0, &mut count) }.is_err() || count == 0 {
            break;
        }
        let event = Owned(EVT_HANDLE(handles[0]));
        found.extend(record(context.0, event.0));
    }
    Some(found)
}

const STRING: u32 = 1;
/// 字串陣列（`EVT_VARIANT_TYPE_ARRAY`）。
const STRINGS: u32 = 128 | STRING;

fn record(context: EVT_HANDLE, event: EVT_HANDLE) -> Option<Record> {
    // u64：對齊 EVT_VARIANT。8 KB 放得下一筆當掉紀錄。
    let mut buffer = [0u64; 1024];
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
    // SAFETY: 成功時緩衝開頭是 `count` 個 EVT_VARIANT，字串指標指進同一塊緩衝。
    unsafe {
        let all = std::slice::from_raw_parts(buffer.as_ptr().cast::<EVT_VARIANT>(), 3);
        let id = (all[0].Type == UINT16).then(|| all[0].Anonymous.UInt16Val)?;
        let at = (all[1].Type == FILETIME).then(|| all[1].Anonymous.FileTimeVal)?;
        let text = |value: PCWSTR| {
            if value.is_null() {
                String::new()
            } else {
                String::from_utf16_lossy(value.as_wide())
            }
        };
        let data = match all[2].Type {
            STRING => vec![text(all[2].Anonymous.StringVal)],
            STRINGS => {
                std::slice::from_raw_parts(all[2].Anonymous.StringArr, all[2].Count as usize)
                    .iter()
                    .map(|&value| text(PCWSTR(value.0)))
                    .collect()
            }
            _ => Vec::new(),
        };
        Some(Record { id, at, data })
    }
}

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
        if unsafe { EvtNext(results.0, &mut handles, 1000, 0, &mut count) }.is_err() || count == 0 {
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
