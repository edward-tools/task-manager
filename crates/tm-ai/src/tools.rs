//! 工具、參數、錯誤代碼的唯一清單。命令列、MCP、主程式端與說明文件都照這裡。

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    Integer,
    Text,
    Boolean,
    Choice(&'static [&'static str]),
}

#[derive(Debug)]
pub struct Param {
    pub name: &'static str,
    pub kind: Type,
    pub required: bool,
    pub help: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// 只看。
    Look,
    /// 會改東西（結束、改優先順序、服務、啟動項目）。
    Act,
}

#[derive(Debug)]
pub struct Tool {
    pub name: &'static str,
    pub effect: Effect,
    pub params: &'static [Param],
    pub description: &'static str,
}

impl Tool {
    /// 命令列的寫法。
    pub fn command(&self) -> String {
        self.name.replace('_', "-")
    }
}

/// 參數在命令列的寫法。
pub fn flag(param: &str) -> String {
    format!("--{}", param.replace('_', "-"))
}

const fn param(name: &'static str, kind: Type, required: bool, help: &'static str) -> Param {
    Param {
        name,
        kind,
        required,
        help,
    }
}

const fn optional(name: &'static str, kind: Type, help: &'static str) -> Param {
    param(name, kind, false, help)
}

const fn required(name: &'static str, kind: Type, help: &'static str) -> Param {
    param(name, kind, true, help)
}

const PID: Param = required("pid", Type::Integer, "程式的 PID。");
const CREATED: Param = required(
    "created_filetime",
    Type::Text,
    "程式的建立時間，照 processes 回的字串原樣給；用來確認是同一個程式。",
);
const OFFSET: Param = optional(
    "offset",
    Type::Integer,
    "從第幾筆開始（翻頁用 next_offset）。",
);

pub const SORTS: &[&str] = &[
    "cpu", "memory", "disk", "network", "gpu", "npu", "name", "pid",
];
pub const PRIORITIES: &[&str] = &[
    "low",
    "below_normal",
    "normal",
    "above_normal",
    "high",
    "realtime",
];
pub const SERVICE_OPS: &[&str] = &["start", "stop", "restart"];
pub const SERVICE_STATES: &[&str] = &["running", "stopped"];

pub static TOOLS: [Tool; 13] = [
    Tool {
        name: "processes",
        effect: Effect::Look,
        params: &[
            optional(
                "sort",
                Type::Choice(SORTS),
                "排序欄位，預設 cpu（大的在前；name、pid 由小到大）。",
            ),
            optional(
                "filter",
                Type::Text,
                "名稱、發行者、PID、路徑、命令列、連接埠一起找；空白分開的詞全部要符合。",
            ),
            optional("limit", Type::Integer, "最多幾筆，預設 30，上限 200。"),
            OFFSET,
        ],
        description: "列出正在執行的程式與各自的 CPU、記憶體、磁碟、網路、GPU、NPU 用量。要找最忙或占最多的程式時用它。回傳的 pid 與 created_filetime 是結束程式、改優先順序時要帶的識別。使用者可能沒有開放命令列，那時 filter 不找命令列。",
    },
    Tool {
        name: "process",
        effect: Effect::Look,
        params: &[
            PID,
            optional(
                "created_filetime",
                Type::Text,
                "給了就核對是不是同一個程式。",
            ),
        ],
        description: "看單一程式的細節：路徑、命令列、使用者、發行者、優先順序、連接埠、服務、視窗標題。先用 processes 找到 pid。畫面上開著或釘住這個程式的曲線時，另附 curve（最近 30 分鐘、最多 60 點，同一執行檔的程序合計）。命令列與視窗標題使用者可能沒有開放。",
    },
    Tool {
        name: "performance",
        effect: Effect::Look,
        params: &[],
        description: "整台電腦現在的 CPU（含每個邏輯處理器的時脈）、記憶體、磁碟、網路、GPU、NPU 狀態。要問電腦忙不忙、記憶體夠不夠時用它。",
    },
    Tool {
        name: "history",
        effect: Effect::Look,
        params: &[
            optional(
                "minutes",
                Type::Integer,
                "看最近幾分鐘，預設 30，上限 43200（30 天）。",
            ),
            optional(
                "from_unix_ms",
                Type::Integer,
                "起始時刻（Unix 毫秒）；給了就不看 minutes。",
            ),
            optional(
                "to_unix_ms",
                Type::Integer,
                "結束時刻（Unix 毫秒），預設現在。",
            ),
            optional("at_unix_ms", Type::Integer, "只看某一刻當時最忙的程式。"),
            optional(
                "limit",
                Type::Integer,
                "最多幾個點，預設 60，上限 500（超過就併點取平均；MCP 放不下時會併得更粗）。",
            ),
        ],
        description: "過去的用量：最近 30 分鐘是每秒的紀錄，更久是每分鐘一筆、保留 30 天。每個點附當時用 CPU、記憶體、磁碟、網路、GPU 最多的程式。程式沒開、睡眠、關機那段沒有資料。查一段時間時另附那段的提醒紀錄（alerts）。",
    },
    Tool {
        name: "ports",
        effect: Effect::Look,
        params: &[
            optional("port", Type::Integer, "只看這個本機連接埠。"),
            optional("pid", Type::Integer, "只看這個程式的連線。"),
            optional(
                "listening",
                Type::Boolean,
                "true 只看在等連線的（沒有遠端位址）。",
            ),
            optional("limit", Type::Integer, "最多幾筆，預設 50，上限 500。"),
            OFFSET,
        ],
        description: "連接埠與連線清單，附擁有它的程式。要查哪個程式占用某個連接埠、或某個程式開了哪些連線時用它。",
    },
    Tool {
        name: "who_locks",
        effect: Effect::Look,
        params: &[required("path", Type::Text, "檔案的完整路徑。")],
        description: "查哪些程式正開著某個檔案。檔案刪不掉、搬不動時用它。processes 是空的代表沒有人占用；查不到會回錯誤，兩者不同。",
    },
    Tool {
        name: "services",
        effect: Effect::Look,
        params: &[
            optional("filter", Type::Text, "用名稱、描述、群組找。"),
            optional(
                "state",
                Type::Choice(SERVICE_STATES),
                "只看執行中或已停止的。",
            ),
            optional("limit", Type::Integer, "最多幾筆，預設 50，上限 500。"),
            OFFSET,
        ],
        description: "Windows 服務清單：名稱、狀態、PID、描述、群組。啟動或停止服務前先用它找服務名稱。",
    },
    Tool {
        name: "startup",
        effect: Effect::Look,
        params: &[
            optional(
                "filter",
                Type::Text,
                "用名稱、發行者、命令列、捷徑檔名或登錄值名稱找。",
            ),
            optional("limit", Type::Integer, "最多幾筆，預設 50，上限 500。"),
            OFFSET,
        ],
        description: "開機時自動啟動的項目：名稱、來源、是否啟用、啟動影響。要停用或啟用前先用它拿 source 與 name。命令列使用者可能沒有開放。",
    },
    Tool {
        name: "end_process",
        effect: Effect::Act,
        params: &[PID, CREATED],
        description: "結束一個程式（未儲存的資料會遺失）。只在使用者要求結束時用。pid 與 created_filetime 要跟 processes 回的一致，不一致就不動。系統關鍵程式要使用者在畫面上確認。使用者可能沒有開放這一類（回 status＝not_allowed，不要重試）。",
    },
    Tool {
        name: "set_priority",
        effect: Effect::Act,
        params: &[
            PID,
            CREATED,
            required("priority", Type::Choice(PRIORITIES), "要設成的優先順序。"),
        ],
        description: "變更一個程式的優先順序。只在使用者要求時用。即時（realtime）與系統關鍵程式要使用者在畫面上確認。使用者可能沒有開放這一類（回 status＝not_allowed，不要重試）。",
    },
    Tool {
        name: "service_control",
        effect: Effect::Act,
        params: &[
            required("name", Type::Text, "服務名稱（services 回的 name）。"),
            required("op", Type::Choice(SERVICE_OPS), "start、stop 或 restart。"),
        ],
        description: "啟動、停止或重新啟動一個 Windows 服務。只在使用者要求時用。需要系統管理員權限時，由使用者在 Windows 的確認視窗按（工作管理員以系統管理員開著、或使用者在它這次開著時已經同意過，就不會跳，直接做）。使用者可能沒有開放這一類（回 status＝not_allowed，不要重試）。",
    },
    Tool {
        name: "startup_set",
        effect: Effect::Act,
        params: &[
            required("source", Type::Text, "startup 回的 source，原樣給。"),
            required(
                "name",
                Type::Text,
                "startup 回的 name，要跟 source 是同一項。",
            ),
            required("enabled", Type::Boolean, "true 啟用，false 停用。"),
        ],
        description: "啟用或停用一個開機啟動項目。只在使用者要求時用。全機項目要使用者在 Windows 的確認視窗按（工作管理員以系統管理員開著、或使用者在它這次開著時已經同意過，就不會跳，直接做）。使用者可能沒有開放這一類（回 status＝not_allowed，不要重試）。",
    },
    Tool {
        name: "job",
        effect: Effect::Look,
        params: &[required("id", Type::Integer, "動作回的 job.id。")],
        description: "查一個動作的結果。status 是 waiting_user 時表示還在等使用者同意，隔幾秒再查，不要重做那個動作。",
    },
];

pub fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.name == name)
}

/// 錯誤代碼。固定，不會隨訊息改。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    NotRunning,
    AiOff,
    Busy,
    BadRequest,
    NotFound,
    Gone,
    Replaced,
    NeedsAdmin,
    UserDeclined,
    Denied,
    Unsupported,
    Failed,
}

impl Code {
    pub const ALL: [Code; 12] = [
        Code::NotRunning,
        Code::AiOff,
        Code::Busy,
        Code::BadRequest,
        Code::NotFound,
        Code::Gone,
        Code::Replaced,
        Code::NeedsAdmin,
        Code::UserDeclined,
        Code::Denied,
        Code::Unsupported,
        Code::Failed,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Code::NotRunning => "not_running",
            Code::AiOff => "ai_off",
            Code::Busy => "busy",
            Code::BadRequest => "bad_request",
            Code::NotFound => "not_found",
            Code::Gone => "gone",
            Code::Replaced => "replaced",
            Code::NeedsAdmin => "needs_admin",
            Code::UserDeclined => "user_declined",
            Code::Denied => "denied",
            Code::Unsupported => "unsupported",
            Code::Failed => "failed",
        }
    }

    /// 是什麼意思、下一步做什麼。
    pub fn meaning(self) -> &'static str {
        match self {
            Code::NotRunning => "工作管理員 TM 沒有開。請使用者打開它。",
            Code::AiOff => "「AI 連線」沒有打開。請使用者在工作管理員 TM 打開。",
            Code::Busy => "忙碌中或超過時間。等幾秒再試一次。",
            Code::BadRequest => "參數缺少或不對。照 message 修正參數。",
            Code::NotFound => "找不到指定的服務、啟動項目、檔案或工作。先用查詢工具重新取得。",
            Code::Gone => "那個程式已經結束。不用再做。",
            Code::Replaced => "這個 PID 現在是別的程式，沒有動它。重新用 processes 查。",
            Code::NeedsAdmin => "需要系統管理員權限而沒有拿到。請使用者自己處理。",
            Code::UserDeclined => "使用者按了否或沒有回應，什麼都沒改。不要重做，先問使用者。",
            Code::Denied => "Windows 不允許（受保護的程式或系統擋下）。",
            Code::Unsupported => "這個項目或這台電腦不支援。",
            Code::Failed => "其他失敗，原因在 message。",
        }
    }
}

/// 檢查並整理參數：不認得的、缺的、型別不對的都不收；`null` 當沒給。
pub fn check(tool: &Tool, mut args: Map<String, Value>) -> Result<Map<String, Value>, String> {
    args.retain(|_, value| !value.is_null());
    if let Some(unknown) = args
        .keys()
        .find(|k| !tool.params.iter().any(|p| p.name == *k))
    {
        return Err(format!("{} 沒有 {unknown} 這個參數。", tool.name));
    }
    for param in tool.params {
        let Some(value) = args.get_mut(param.name) else {
            if param.required {
                return Err(format!(
                    "{} 缺少參數 {}：{}",
                    tool.name, param.name, param.help
                ));
            }
            continue;
        };
        let good = match param.kind {
            Type::Integer => value.as_u64().is_some(),
            Type::Boolean => value.is_boolean(),
            Type::Text => {
                // 建立時間給成數字也認得。
                if let Some(number) = value.as_u64() {
                    *value = Value::String(number.to_string());
                }
                value.as_str().is_some_and(|s| !s.is_empty())
            }
            Type::Choice(choices) => value.as_str().is_some_and(|s| choices.contains(&s)),
        };
        if !good {
            let expect = match param.kind {
                Type::Integer => "0 以上的整數".to_owned(),
                Type::Boolean => "true 或 false".to_owned(),
                Type::Text => "文字".to_owned(),
                Type::Choice(choices) => choices.join("、"),
            };
            return Err(format!("{} 的 {} 要是{expect}。", tool.name, param.name));
        }
    }
    Ok(args)
}

/// 命令列的 `--名稱 值` 轉成參數。
pub fn from_command_line(tool: &Tool, words: &[String]) -> Result<Map<String, Value>, String> {
    let mut args = Map::new();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        let Some(param) = tool.params.iter().find(|p| flag(p.name) == *word) else {
            return Err(format!("{} 不認得「{word}」。", tool.command()));
        };
        let Some(text) = words.next() else {
            return Err(format!("{word} 後面要接一個值。"));
        };
        let value = match param.kind {
            Type::Integer => text.parse::<u64>().ok().map(Value::from),
            Type::Boolean => text.parse::<bool>().ok().map(Value::from),
            Type::Text | Type::Choice(_) => None,
        }
        .unwrap_or_else(|| Value::String(text.clone()));
        if args.insert(param.name.to_owned(), value).is_some() {
            return Err(format!("{word} 重複給了。"));
        }
    }
    check(tool, args)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn map(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn codes_serialize_to_their_names() {
        for code in Code::ALL {
            assert_eq!(serde_json::to_value(code).unwrap(), code.name());
        }
    }

    #[test]
    fn identity_is_required_for_actions_and_types_are_checked() {
        let end = find("end_process").unwrap();
        for bad in [
            json!({}),
            json!({"pid": 4}),
            json!({"created_filetime": "1"}),
            json!({"pid": "4", "created_filetime": "1"}),
            json!({"pid": 4, "created_filetime": ""}),
            json!({"pid": 4, "created_filetime": "1", "force": true}),
            json!({"pid": -1, "created_filetime": "1"}),
        ] {
            assert!(check(end, map(bad.clone())).is_err(), "{bad}");
        }
        let good = check(end, map(json!({"pid": 4, "created_filetime": 7}))).unwrap();
        assert_eq!(good["created_filetime"], "7");
        // 每個會改東西的工具都要帶對象識別。
        for tool in &TOOLS {
            if tool.effect == Effect::Act {
                let identity: Vec<&str> = tool
                    .params
                    .iter()
                    .filter(|p| p.required)
                    .map(|p| p.name)
                    .collect();
                assert!(
                    identity.contains(&"created_filetime") || identity.contains(&"name"),
                    "{}",
                    tool.name
                );
            }
        }
    }

    #[test]
    fn command_line_words_become_typed_arguments() {
        let words =
            |line: &str| -> Vec<String> { line.split_whitespace().map(str::to_owned).collect() };
        let set = find("startup_set").unwrap();
        let args = from_command_line(set, &words("--source s --name 5 --enabled false")).unwrap();
        assert_eq!(
            Value::Object(args),
            json!({"source":"s","name":"5","enabled":false})
        );
        for bad in ["--source", "--what 1", "--source a --source a", "x"] {
            assert!(from_command_line(set, &words(bad)).is_err(), "{bad}");
        }
    }
}
