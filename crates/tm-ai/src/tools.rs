//! 工具、參數、錯誤代碼的唯一清單。命令列、MCP、主程式端與說明文件都照這裡。

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tm_core::t;

/// 給人讀的句子：用的時候才照目前語言取。
pub type Words = fn() -> &'static str;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    Integer,
    Text,
    Boolean,
    Choice(&'static [&'static str]),
    /// 欄位名稱的清單（`fields`），只收這些名稱。
    Fields(&'static [&'static str]),
}

#[derive(Debug)]
pub struct Param {
    pub name: &'static str,
    pub kind: Type,
    pub required: bool,
    pub help: Words,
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
    pub description: Words,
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

const fn param(name: &'static str, kind: Type, required: bool, help: Words) -> Param {
    Param {
        name,
        kind,
        required,
        help,
    }
}

const fn optional(name: &'static str, kind: Type, help: Words) -> Param {
    param(name, kind, false, help)
}

const fn required(name: &'static str, kind: Type, help: Words) -> Param {
    param(name, kind, true, help)
}

const PID: Param = required("pid", Type::Integer, || t!(ai::param::pid));
const CREATED: Param = required("created_filetime", Type::Text, || t!(ai::param::created));
/// 每個工具都收：同一次要求的步驟用同一個編號（只用來分組，不代表授權）。
const TASK: Param = optional("task", Type::Text, || t!(ai::param::task));
const OFFSET: Param = optional("offset", Type::Integer, || t!(ai::param::offset));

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
/// 跟 `tm_core::events::Category::code` 同一組。
pub const EVENT_CATEGORIES: &[&str] = &[
    "crash", "disk", "display", "memory", "program", "service", "ai", "security", "hardware",
    "update", "install", "power",
];
pub const SERVICE_STATES: &[&str] = &["running", "stopped"];

const fn fields(names: &'static [&'static str]) -> Param {
    optional(crate::fields::NAME, Type::Fields(names), || {
        t!(ai::param::fields)
    })
}

const PROCESSES_FIELDS: &[&str] = &[
    "ai_left",
    "pid",
    "created_filetime",
    "name",
    "image",
    "category",
    "status",
    "cpu_percent",
    "memory_bytes",
    "disk_bytes_per_second",
    "network_bits_per_second",
    "gpu_percent",
    "npu_percent",
    "ports",
];
const PROCESS_FIELDS: &[&str] = &[
    "pid",
    "created_filetime",
    "name",
    "image",
    "category",
    "status",
    "cpu_percent",
    "memory_bytes",
    "disk_bytes_per_second",
    "network_bits_per_second",
    "gpu_percent",
    "npu_percent",
    "ports",
    "parent_pid",
    "signature",
    "publisher",
    "description",
    "path",
    "command_line",
    "user",
    "architecture",
    "elevated",
    "priority",
    "efficiency_mode",
    "threads",
    "handles",
    "cpu_seconds",
    "working_set_bytes",
    "commit_bytes",
    "gpu_engine",
    "npu_engine",
    "power_estimate",
    "window_titles",
    "services",
    "origin",
    "curve",
];
const PERFORMANCE_FIELDS: &[&str] = &[
    "cpu", "memory", "disks", "networks", "gpus", "npus", "battery",
];
const HISTORY_FIELDS: &[&str] = &[
    "at_unix_ms",
    "samples",
    "cpu_percent",
    "memory_in_use_bytes",
    "disk_read_bytes_per_second",
    "disk_write_bytes_per_second",
    "network_send_bits_per_second",
    "network_receive_bits_per_second",
    "gpu_percent",
    "top_cpu",
    "top_memory",
    "top_disk",
    "top_network",
    "top_gpu",
];
const EVENTS_FIELDS: &[&str] = &[
    "first_unix_ms",
    "last_unix_ms",
    "category",
    "text",
    "count",
    "sources",
    "ai",
];
const SECURITY_FIELDS: &[&str] = &[
    "kind",
    "title",
    "fact",
    "why",
    "advice",
    "name",
    "path",
    "first_seen_unix_ms",
];
const PORTS_FIELDS: &[&str] = &[
    "protocol",
    "local_address",
    "local_port",
    "state",
    "pid",
    "remote_address",
    "remote_port",
    "created_filetime",
    "name",
    "container",
];
const WHO_LOCKS_FIELDS: &[&str] = &["pid", "created_filetime", "name", "status"];
const SERVICES_FIELDS: &[&str] = &[
    "name",
    "description",
    "group",
    "state",
    "pid",
    "created_filetime",
];
const STARTUP_FIELDS: &[&str] = &[
    "source",
    "name",
    "enabled",
    "kind",
    "running",
    "signature",
    "publisher",
    "command_line",
    "impact",
    "startup_disk_bytes",
    "startup_cpu_ms",
];
const OVERVIEW_FIELDS: &[&str] = &[
    "why_slow",
    "usage",
    "busiest",
    "last_10_minutes",
    "peaks_last_30_minutes",
    "events_last_24_hours",
    "events_total",
    "events_range",
    "security_findings",
    "open_alerts",
];

pub static TOOLS: [Tool; 17] = [
    Tool {
        name: "processes",
        effect: Effect::Look,
        params: &[
            optional("sort", Type::Choice(SORTS), || t!(ai::param::sort)),
            optional("filter", Type::Text, || t!(ai::param::filter)),
            optional("ai_left", Type::Boolean, || t!(ai::param::ai_left)),
            optional("limit", Type::Integer, || t!(ai::param::limit_processes)),
            OFFSET,
            fields(PROCESSES_FIELDS),
            TASK,
        ],
        description: || t!(ai::tool::processes),
    },
    Tool {
        name: "process",
        effect: Effect::Look,
        params: &[
            PID,
            optional("created_filetime", Type::Text, || {
                t!(ai::param::check_created)
            }),
            fields(PROCESS_FIELDS),
            TASK,
        ],
        description: || t!(ai::tool::process),
    },
    Tool {
        name: "performance",
        effect: Effect::Look,
        params: &[fields(PERFORMANCE_FIELDS), TASK],
        description: || t!(ai::tool::performance),
    },
    Tool {
        name: "history",
        effect: Effect::Look,
        params: &[
            optional("minutes", Type::Integer, || t!(ai::param::minutes)),
            optional("from_unix_ms", Type::Integer, || {
                t!(ai::param::from_unix_ms)
            }),
            optional("to_unix_ms", Type::Integer, || t!(ai::param::to_unix_ms)),
            optional("at_unix_ms", Type::Integer, || t!(ai::param::at_unix_ms)),
            optional("limit", Type::Integer, || t!(ai::param::limit_points)),
            fields(HISTORY_FIELDS),
            TASK,
        ],
        description: || t!(ai::tool::history),
    },
    Tool {
        name: "events",
        effect: Effect::Look,
        params: &[
            optional("snapshot", Type::Integer, || t!(ai::param::snapshot)),
            optional("minutes", Type::Integer, || t!(ai::param::event_minutes)),
            optional("from_unix_ms", Type::Integer, || {
                t!(ai::param::from_unix_ms)
            }),
            optional("to_unix_ms", Type::Integer, || t!(ai::param::to_unix_ms)),
            optional("category", Type::Choice(EVENT_CATEGORIES), || {
                t!(ai::param::category)
            }),
            optional("limit", Type::Integer, || t!(ai::param::limit_events)),
            OFFSET,
            fields(EVENTS_FIELDS),
            TASK,
        ],
        description: || t!(ai::tool::events),
    },
    Tool {
        name: "security",
        effect: Effect::Look,
        params: &[fields(SECURITY_FIELDS), TASK],
        description: || t!(ai::tool::security),
    },
    Tool {
        name: "ports",
        effect: Effect::Look,
        params: &[
            optional("port", Type::Integer, || t!(ai::param::port)),
            optional("pid", Type::Integer, || t!(ai::param::port_owner)),
            optional("listening", Type::Boolean, || t!(ai::param::listening)),
            optional("limit", Type::Integer, || t!(ai::param::limit_list)),
            OFFSET,
            fields(PORTS_FIELDS),
            TASK,
        ],
        description: || t!(ai::tool::ports),
    },
    Tool {
        name: "who_locks",
        effect: Effect::Look,
        params: &[
            required("path", Type::Text, || t!(ai::param::path)),
            fields(WHO_LOCKS_FIELDS),
            TASK,
        ],
        description: || t!(ai::tool::who_locks),
    },
    Tool {
        name: "services",
        effect: Effect::Look,
        params: &[
            optional("filter", Type::Text, || t!(ai::param::service_filter)),
            optional("state", Type::Choice(SERVICE_STATES), || {
                t!(ai::param::state)
            }),
            optional("limit", Type::Integer, || t!(ai::param::limit_list)),
            OFFSET,
            fields(SERVICES_FIELDS),
            TASK,
        ],
        description: || t!(ai::tool::services),
    },
    Tool {
        name: "startup",
        effect: Effect::Look,
        params: &[
            optional("filter", Type::Text, || t!(ai::param::startup_filter)),
            optional("limit", Type::Integer, || t!(ai::param::limit_list)),
            OFFSET,
            fields(STARTUP_FIELDS),
            TASK,
        ],
        description: || t!(ai::tool::startup),
    },
    Tool {
        name: "end_process",
        effect: Effect::Act,
        params: &[PID, CREATED, TASK],
        description: || t!(ai::tool::end_process),
    },
    Tool {
        name: "set_priority",
        effect: Effect::Act,
        params: &[
            PID,
            CREATED,
            required("priority", Type::Choice(PRIORITIES), || {
                t!(ai::param::priority)
            }),
            TASK,
        ],
        description: || t!(ai::tool::set_priority),
    },
    Tool {
        name: "service_control",
        effect: Effect::Act,
        params: &[
            required("name", Type::Text, || t!(ai::param::service_name)),
            required("op", Type::Choice(SERVICE_OPS), || {
                t!(ai::param::service_op)
            }),
            TASK,
        ],
        description: || t!(ai::tool::service_control),
    },
    Tool {
        name: "startup_set",
        effect: Effect::Act,
        params: &[
            required("source", Type::Text, || t!(ai::param::source)),
            required("name", Type::Text, || t!(ai::param::startup_name)),
            required("enabled", Type::Boolean, || t!(ai::param::enabled)),
            TASK,
        ],
        description: || t!(ai::tool::startup_set),
    },
    Tool {
        name: "job",
        effect: Effect::Look,
        params: &[
            required("id", Type::Integer, || t!(ai::param::job_id)),
            optional("wait_seconds", Type::Integer, || {
                t!(ai::param::wait_seconds)
            }),
            TASK,
        ],
        description: || t!(ai::tool::job),
    },
    Tool {
        name: "overview",
        effect: Effect::Look,
        params: &[fields(OVERVIEW_FIELDS), TASK],
        description: || t!(ai::tool::overview),
    },
    Tool {
        name: "report",
        effect: Effect::Look,
        params: &[
            optional("minutes", Type::Integer, || t!(ai::param::report_minutes)),
            optional("from_unix_ms", Type::Integer, || {
                t!(ai::param::from_unix_ms)
            }),
            optional("to_unix_ms", Type::Integer, || t!(ai::param::to_unix_ms)),
            TASK,
        ],
        description: || t!(ai::tool::report),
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
            Code::NotRunning => t!(ai::code::not_running),
            Code::AiOff => t!(ai::code::ai_off),
            Code::Busy => t!(ai::code::busy),
            Code::BadRequest => t!(ai::code::bad_request),
            Code::NotFound => t!(ai::code::not_found),
            Code::Gone => t!(ai::code::gone),
            Code::Replaced => t!(ai::code::replaced),
            Code::NeedsAdmin => t!(ai::code::needs_admin),
            Code::UserDeclined => t!(ai::code::user_declined),
            Code::Denied => t!(ai::code::denied),
            Code::Unsupported => t!(ai::code::unsupported),
            Code::Failed => t!(ai::code::failed),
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
        return Err(t!(ai::cli::unknown_param(tool.name, unknown)));
    }
    for param in tool.params {
        let Some(value) = args.get_mut(param.name) else {
            if param.required {
                return Err(t!(ai::cli::missing_param(
                    tool.name,
                    param.name,
                    (param.help)()
                )));
            }
            continue;
        };
        let good = match param.kind {
            Type::Fields(known) => {
                // 命令列給成 `a,b`。
                if let Some(text) = value.as_str() {
                    *value = text.split(',').collect::<Vec<_>>().into();
                }
                let Some(list) = value
                    .as_array()
                    .filter(|list| list.iter().all(Value::is_string))
                else {
                    return Err(t!(ai::cli::wrong_type(
                        tool.name,
                        param.name,
                        t!(ai::cli::field_list)
                    )));
                };
                let wrong = list
                    .iter()
                    .filter_map(Value::as_str)
                    .find(|name| !known.contains(name));
                if let Some(wrong) = wrong {
                    let known = known.join(", ");
                    return Err(t!(ai::cli::unknown_field(tool.name, wrong, &known)));
                }
                true
            }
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
        if good && param.name == "task" && !value.as_str().is_some_and(tm_core::ailog::valid_task) {
            return Err(t!(ai::cli::bad_task).to_owned());
        }
        if !good {
            let expect = match param.kind {
                Type::Integer => t!(ai::cli::integer).to_owned(),
                Type::Boolean => t!(ai::cli::boolean).to_owned(),
                Type::Text => t!(ai::cli::text).to_owned(),
                Type::Choice(choices) => t!(ai::cli::choices(choices)),
                Type::Fields(_) => t!(ai::cli::field_list).to_owned(),
            };
            return Err(t!(ai::cli::wrong_type(tool.name, param.name, &expect)));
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
            return Err(t!(ai::cli::unknown_flag(&tool.command(), word)));
        };
        let Some(text) = words.next() else {
            return Err(t!(ai::cli::needs_value(word)));
        };
        let value = match param.kind {
            Type::Integer => text.parse::<u64>().ok().map(Value::from),
            Type::Boolean => text.parse::<bool>().ok().map(Value::from),
            Type::Text | Type::Choice(_) | Type::Fields(_) => None,
        }
        .unwrap_or_else(|| Value::String(text.clone()));
        if args.insert(param.name.to_owned(), value).is_some() {
            return Err(t!(ai::cli::repeated(word)));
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
