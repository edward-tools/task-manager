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
        1 => tm_core::t!(win::chain::critical_section),
        2 => tm_core::t!(win::chain::send_message),
        3 => "Mutex",
        4 => "ALPC",
        5 => "COM",
        6 => tm_core::t!(win::chain::thread_wait),
        7 => tm_core::t!(win::chain::process_wait),
        8 => tm_core::t!(win::chain::thread),
        9 => tm_core::t!(win::chain::com),
        11 => tm_core::t!(win::chain::network_io),
        _ => tm_core::t!(win::chain::unknown),
    }
}

fn status(value: i32) -> &'static str {
    match value {
        1 => tm_core::t!(win::chain::no_access),
        2 => tm_core::t!(win::chain::running),
        3 => tm_core::t!(win::chain::blocked),
        4 => tm_core::t!(win::chain::pid_only),
        5 => tm_core::t!(win::chain::pid_only_rpc),
        6 => tm_core::t!(win::chain::owned),
        7 => tm_core::t!(win::chain::not_owned),
        8 => tm_core::t!(win::chain::abandoned),
        10 => tm_core::t!(win::chain::error),
        _ => tm_core::t!(win::chain::unknown),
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
            || tm_core::t!(win::chain::failed),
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
                        tm_core::t!(win::chain::deadlock).to_owned()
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
        Some(error) if out.is_empty() => Err(failed(|| tm_core::t!(win::chain::failed), &error)),
        _ => Ok(out),
    }
}
