//! `tm` 與 `tm-admin` 之間的固定指令清單。清單以外的東西一律拒絕。
//! 故意沒有「執行某個程式」這種指令。

use serde::{Deserialize, Serialize};

use crate::action::*;
use crate::elevated::ElevatedData;

/// 提權小程式這麼久沒有要求、手上也沒有工作，就自己結束。
pub const IDLE: std::time::Duration = std::time::Duration::from_secs(300);
use crate::model::{Priority, ProcessKey, StartupSource};

/// 對一個程序做的事（一定跟著 [`ProcessKey`]）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProcessOp {
    End,
    Priority(Priority),
    Affinity(Affinity),
    /// `restore`：關掉時要還原成的優先順序。
    Efficiency {
        on: bool,
        restore: Priority,
    },
    UacVirtualization(bool),
    Window(WindowOp),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Command {
    Ping,
    Process {
        key: ProcessKey,
        op: ProcessOp,
    },
    Affinity {
        key: ProcessKey,
    },
    WaitChain {
        key: ProcessKey,
    },
    Service {
        name: String,
        op: ServiceOp,
    },
    Startup {
        source: StartupSource,
        enable: bool,
    },
    Session {
        session: u32,
        user: String,
        op: SessionOp,
    },
    DumpStart {
        key: ProcessKey,
        path: String,
    },
    DumpPoll {
        job: u32,
    },
    DumpCancel {
        job: u32,
    },
    ElevatedData,
    /// 系統目錄的 `powercfg /requests`。沒有參數。
    PowerRequests,
    /// 之後的回覆裡，訊息帶中英兩份。1.1.2 的 `tm` 不會送，拿到的照舊是一個字串；
    /// 1.1.2 的小程式不認得它、回錯誤，照樣能用。
    Bilingual,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Reply {
    Pong {
        elevated: bool,
        /// 讀歷程、改啟動項目用的身分（原本登入者）。
        user_sid: String,
    },
    Done(Done),
    Affinity(AffinityInfo),
    WaitChain(Vec<WaitThread>),
    Dump {
        job: u32,
    },
    /// `result` 是 `None` 表示還在寫。
    DumpState {
        written: u64,
        result: Option<Result<Done, ActionError>>,
    },
    ElevatedData(Box<ElevatedData>),
    /// `powercfg` 的原始輸出。
    PowerRequests(String),
}

pub type Response = Result<Reply, ActionError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_listed_commands_parse() {
        for bad in [
            r#""Run""#,
            r#"{"Run":{"command":"cmd.exe"}}"#,
            r#"{"Process":{"key":{"pid":1},"op":"End"}}"#,
            r#"{"Process":{"key":{"pid":1,"created":2},"op":"Inject"}}"#,
            r#"not json"#,
        ] {
            assert!(serde_json::from_str::<Command>(bad).is_err(), "{bad}");
        }
        assert!(serde_json::from_str::<Command>(r#""Ping""#).is_ok());
    }
}
