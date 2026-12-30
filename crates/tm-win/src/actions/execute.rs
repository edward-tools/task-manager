//! 固定指令的執行。`tm`（一般權限）與 `tm-admin`（提權）走同一份。

use std::sync::Arc;

use tm_core::action::*;
use tm_core::admin::*;

use super::platform::Platform;
use super::proc::{self, Result};
use super::{powercfg, system_ops, waitchain, window};

pub fn process(key: tm_core::ProcessKey, op: ProcessOp) -> Result<Done> {
    match op {
        ProcessOp::End => proc::end(key),
        ProcessOp::Priority(priority) => proc::set_priority(key, priority),
        ProcessOp::Affinity(affinity) => proc::set_affinity(key, affinity),
        ProcessOp::Efficiency { on, restore } => proc::set_efficiency(key, on, restore),
        ProcessOp::UacVirtualization(on) => proc::set_uac_virtualization(key, on),
        ProcessOp::Window(op) => window::apply(key, op),
    }
}

/// 傾印、提權資料、Ping 由呼叫端處理；其他在這裡。
pub fn command(platform: &Arc<dyn Platform>, command: Command) -> Result<Reply> {
    let platform = platform.as_ref();
    Ok(match command {
        Command::Process { key, op } => Reply::Done(process(key, op)?),
        Command::Affinity { key } => Reply::Affinity(proc::affinity(key)?),
        Command::WaitChain { key } => Reply::WaitChain(waitchain::wait_chain(key)?),
        Command::Service { name, op } => Reply::Done(system_ops::service(platform, &name, op)?),
        Command::Startup { source, enable } => Reply::Done(system_ops::startup(
            platform,
            &source,
            enable,
            crate::sys::now_filetime(),
        )?),
        Command::Session { session, user, op } => {
            Reply::Done(system_ops::session(platform, session, &user, &op)?)
        }
        Command::PowerRequests => Reply::PowerRequests(powercfg::requests()?),
        Command::Ping
        | Command::Bilingual
        | Command::DumpStart { .. }
        | Command::DumpPoll { .. }
        | Command::DumpCancel { .. }
        | Command::ElevatedData => return Err(ActionError::Unsupported),
    })
}
