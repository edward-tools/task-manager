//! 分析等候鏈結（Wait Chain Traversal，公開 API）。

use std::collections::HashMap;

use tm_core::ProcessKey;
use tm_core::action::*;
use windows::Win32::System::Diagnostics::Debug::*;
use windows::Win32::System::Threading::PROCESS_ACCESS_RIGHTS;

use super::proc::{Result, failed, open_checked, threads_of};
use crate::nt::ProcessList;
use crate::sys::from_wide;

fn kind(value: i32) -> &'static str {
    match value {
        1 => "重要區段",
        2 => "傳送訊息",
        3 => "Mutex",
        4 => "ALPC",
        5 => "COM",
        6 => "執行緒等候",
        7 => "程序等候",
        8 => "執行緒",
        9 => "COM 啟用",
        11 => "網路 I/O",
        _ => "未知",
    }
}

fn status(value: i32) -> &'static str {
    match value {
        1 => "沒有存取權",
        2 => "正常執行中",
        3 => "已封鎖",
        4 => "只有程序 ID",
        5 => "程序 ID（遠端呼叫）",
        6 => "持有中",
        7 => "未持有",
        8 => "已放棄",
        10 => "錯誤",
        _ => "未知",
    }
}

/// `WctThreadType`
const THREAD_NODE: i32 = 8;

struct Session(*const core::ffi::c_void);

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: 只有這個物件擁有它。
        unsafe { CloseThreadWaitChainSession(self.0) };
    }
}

pub fn wait_chain(key: ProcessKey) -> Result<Vec<WaitThread>> {
    let _held = open_checked(key, PROCESS_ACCESS_RIGHTS(0))?;
    // SAFETY: 同步模式，不用回呼。
    let session =
        unsafe { OpenThreadWaitChainSession(OPEN_THREAD_WAIT_CHAIN_SESSION_FLAGS(0), None) };
    if session.is_null() {
        return Err(failed(
            "無法分析等候鏈結",
            &windows::core::Error::from_thread(),
        ));
    }
    let session = Session(session.cast_const().cast());
    // 鏈結裡的程序要帶建立時間，畫面才不會在 PID 重用時結束到別的程式。
    let mut list = ProcessList::default();
    let alive: HashMap<u32, ProcessKey> = if list.refresh() {
        list.raw.iter().map(|r| (r.pid, r.key())).collect()
    } else {
        HashMap::new()
    };
    let mut out = Vec::new();
    let mut denied = None;
    for tid in threads_of(key.pid) {
        let mut nodes = [WAITCHAIN_NODE_INFO::default(); 16];
        let mut count = nodes.len() as u32;
        let mut cycle = windows::core::BOOL(0);
        // SAFETY: 陣列長度由 count 給。
        let result = unsafe {
            GetThreadWaitChain(
                session.0,
                None,
                WAIT_CHAIN_THREAD_OPTIONS(7),
                tid,
                &mut count,
                nodes.as_mut_ptr(),
                &mut cycle,
            )
        };
        if let Err(error) = result {
            denied = Some(error);
            continue;
        }
        let nodes = nodes[..(count as usize).min(16)]
            .iter()
            .map(|node| {
                let what = node.ObjectType.0;
                let thread = what == THREAD_NODE;
                // SAFETY: 依 ObjectType 讀對應的聯集成員。
                let (pid, tid, wait_ms, name) = unsafe {
                    if thread {
                        let t = node.Anonymous.ThreadObject;
                        (Some(t.ProcessId), Some(t.ThreadId), Some(t.WaitTime), None)
                    } else {
                        let name = from_wide(&node.Anonymous.LockObject.ObjectName);
                        (None, None, None, Some(name).filter(|n| !n.is_empty()))
                    }
                };
                WaitNode {
                    kind: kind(what).to_owned(),
                    status: if cycle.as_bool() && thread {
                        "鎖死".to_owned()
                    } else {
                        status(node.ObjectStatus.0).to_owned()
                    },
                    pid,
                    process: pid.and_then(|pid| alive.get(&pid).copied()),
                    tid,
                    name,
                    wait_ms,
                }
            })
            .collect();
        out.push(WaitThread {
            tid,
            nodes,
            deadlock: cycle.as_bool(),
        });
    }
    match denied {
        Some(error) if out.is_empty() => Err(failed("無法分析等候鏈結", &error)),
        _ => Ok(out),
    }
}
