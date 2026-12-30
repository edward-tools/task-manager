//! AI 看得到的全部文字，逐字對照 1.1.3 錄下的中文基準（`golden/zh.json`）。
//! 改了中文要重錄時：`TM_GOLDEN=write cargo test -p tm-ai --test golden`（要先確認是故意改的）。
//! 英文跑同一組情境：不可以有中文字，欄位與代碼跟中文版完全相同。
//! 只在偵錯版跑：正式版不看 `TM_AI_PIPE`。
#![cfg(all(windows, debug_assertions))]

mod common;

use std::io::{BufRead, BufReader, Cursor, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use serde_json::{Value, json};
use tm_ai::client::Client;
use tm_ai::server::Server;
use tm_ai::service::{Ask, Service};
use tm_ai::{docs, mcp, tools};
use tm_core::action::{
    Action, ActionError, Actions, AffinityInfo, Completer, Done, DumpJob, ElevatedStatus, Pending,
    TreeMember, WaitThread,
};
use tm_core::alert::{Past, Record, Told};
use tm_core::daylog::{self, Recorder};
use tm_core::fake::FakeActions;
use tm_core::history::History;
use tm_core::i18n::{self, Lang};
use tm_core::settings::AiAllow;
use tm_core::{ProcessKey, Reading, Snapshot};

const EXE: &str = env!("CARGO_BIN_EXE_tm-ai");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

type Lines = Vec<(String, String)>;

fn chinese(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c, '\u{2E80}'..='\u{9FFF}' | '\u{FF00}'..='\u{FFEF}'))
}

/// 時刻每次都不同：換成固定值。工具回覆裡那段 JSON 字串展開來比。
fn normalize(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, value) in map.iter_mut() {
                if key.ends_with("unix_ms") && value.is_number() {
                    *value = 0.into();
                } else if key == "text"
                    && let Some(inner) = value
                        .as_str()
                        .and_then(|s| serde_json::from_str::<Value>(s).ok())
                        .filter(Value::is_object)
                {
                    *value = inner;
                    normalize(value);
                } else {
                    normalize(value);
                }
            }
        }
        Value::Array(list) => list.iter_mut().for_each(normalize),
        _ => {}
    }
}

fn add(out: &mut Lines, label: impl Into<String>, mut value: Value) {
    normalize(&mut value);
    let version = env!("CARGO_PKG_VERSION");
    out.push((
        label.into(),
        value.to_string().replace(version, "<version>"),
    ));
}

fn world() -> Shared {
    let shared = Shared::default();
    {
        let mut world = shared.lock().unwrap();
        world.processes = vec![
            process(100, 11, "busy.exe", 50.0),
            process(200, 22, "idle.exe", 1.0),
            process(300, 33, "csrss.exe", 0.5),
        ];
        world.listening = vec![
            (
                8080,
                ProcessKey {
                    pid: 100,
                    created: 11,
                },
            ),
            (
                9090,
                ProcessKey {
                    pid: 999,
                    created: 1,
                },
            ),
        ];
        world.gpu_after = 1;
    }
    shared
}

/// 動作卡著（等 Windows 的確認視窗）的假實作。
#[derive(Default)]
struct Waiting(Mutex<Vec<Completer<Done>>>);

impl Actions for Waiting {
    fn perform(&self, _action: Action) -> Pending<Done> {
        let (done, pending) = tm_core::action::pending();
        self.0.lock().unwrap().push(done);
        pending
    }
    fn dump(&self, _: ProcessKey, _: String) -> DumpJob {
        unimplemented!()
    }
    fn tree(&self, _: ProcessKey) -> Pending<Vec<TreeMember>> {
        unimplemented!()
    }
    fn affinity(&self, _: ProcessKey) -> Pending<AffinityInfo> {
        unimplemented!()
    }
    fn wait_chain(&self, _: ProcessKey) -> Pending<Vec<WaitThread>> {
        unimplemented!()
    }
    fn power_requests(&self) -> Pending<String> {
        unimplemented!()
    }
    fn elevated_status(&self) -> ElevatedStatus {
        ElevatedStatus::default()
    }
    fn debugger_available(&self) -> bool {
        false
    }
    fn suggest_dump_path(&self, _: &str) -> String {
        String::new()
    }
}

/// 一個暫時資料夾，放掉就刪。
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("golden-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn call(out: &mut Lines, service: &Service, label: &str, tool: &str, args: Value) -> Value {
    let answer = serde_json::to_value(service.handle(&ask(tool, args))).unwrap();
    add(out, format!("{label}: {tool}"), answer.clone());
    answer
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn replies(out: &mut Lines) {
    let fake = Arc::new(FakeActions::new());
    let events = Events::default();
    let shared = world();
    let service = service(&shared, fake.clone(), &events);
    let s = &service;
    call(out, s, "list", "processes", json!({"limit": 2}));
    call(out, s, "filter", "processes", json!({"filter": "idle"}));
    call(out, s, "one", "process", json!({"pid": 200}));
    call(out, s, "gone", "process", json!({"pid": 999}));
    call(
        out,
        s,
        "replaced",
        "process",
        json!({"pid": 100, "created_filetime": "9"}),
    );
    call(out, s, "perf", "performance", json!({}));
    shared.lock().unwrap().gpu_asleep = true;
    call(out, s, "asleep", "performance", json!({}));
    shared.lock().unwrap().gpu_asleep = false;
    call(out, s, "all", "ports", json!({}));
    call(out, s, "relative", "who_locks", json!({"path": "a.txt"}));
    call(
        out,
        s,
        "missing",
        "who_locks",
        json!({"path": r"C:\no\such\file.txt"}),
    );
    let files = Folder::new("locks");
    let unknown = files.0.join("unknown.txt");
    std::fs::write(&unknown, "x").unwrap();
    let unknown = unknown.to_string_lossy().into_owned();
    let locked =
        serde_json::to_value(s.handle(&ask("who_locks", json!({"path": unknown})))).unwrap();
    add(out, "query failed: who_locks", locked);
    call(out, s, "all", "services", json!({}));
    call(out, s, "all", "startup", json!({}));
    let spooler = json!({"filter": "Spooler"});
    call(out, s, "one", "services", spooler);
    service.set_allow(AiAllow {
        commands: false,
        ..AiAllow::ALL
    });
    call(out, s, "unshared", "process", json!({"pid": 200}));
    call(out, s, "unshared", "startup", json!({}));
    service.set_allow(AiAllow {
        processes: false,
        services: false,
        startup: false,
        ..AiAllow::ALL
    });
    let end = json!({"pid": 100, "created_filetime": "11"});
    let stop = json!({"name": "Spooler", "op": "stop"});
    let disable = json!({"source": startup_source().key(), "name": "範例", "enabled": false});
    call(out, s, "not allowed", "end_process", end.clone());
    call(out, s, "not allowed", "service_control", stop.clone());
    call(out, s, "not allowed", "startup_set", disable.clone());
    service.set_allow(AiAllow::ALL);
    call(out, s, "done", "end_process", end.clone());
    let high = json!({"pid": 100, "created_filetime": "11", "priority": "high"});
    call(out, s, "done", "set_priority", high);
    call(out, s, "done", "service_control", stop.clone());
    let start = json!({"name": "W32Time", "op": "start"});
    call(out, s, "done", "service_control", start);
    let restart = json!({"name": "Spooler", "op": "restart"});
    call(out, s, "done", "service_control", restart);
    call(out, s, "done", "startup_set", disable.clone());
    call(out, s, "no job", "job", json!({"id": 999}));
    call(
        out,
        s,
        "no service",
        "service_control",
        json!({"name": "nothing", "op": "stop"}),
    );
    call(
        out,
        s,
        "no item",
        "startup_set",
        json!({"source": "x", "name": "y", "enabled": true}),
    );
    let waiting = call(
        out,
        s,
        "critical",
        "end_process",
        json!({"pid": 300, "created_filetime": "33"}),
    );
    let id = waiting["data"]["job"]["id"].as_u64().unwrap();
    service.answer(id, false);
    call(out, s, "declined", "job", json!({"id": id}));
    for (label, error) in [
        ("gone", ActionError::Gone),
        ("replaced", ActionError::Replaced),
        ("needs admin", ActionError::NeedsAdmin),
        ("denied", ActionError::Denied),
        ("unsupported", ActionError::Unsupported),
    ] {
        fake.answer_with(move |_| Err(error.clone()));
        call(out, s, label, "end_process", end.clone());
    }
    fake.answer_with(|_| Ok(Done::OpenedSettings));
    call(out, s, "opened settings", "startup_set", disable);
    for (label, tool, args) in [
        ("unknown tool", "delete", json!({})),
        ("missing", "end_process", json!({"pid": 1})),
        ("unknown param", "performance", json!({"force": true})),
        ("integer", "process", json!({"pid": "x"})),
        ("boolean", "ports", json!({"listening": 1})),
        ("text", "who_locks", json!({"path": ""})),
        ("choice", "processes", json!({"sort": "color"})),
        (
            "range",
            "history",
            json!({"from_unix_ms": 5, "to_unix_ms": 1}),
        ),
    ] {
        call(out, s, label, tool, args);
    }
    call(out, s, "empty", "history", json!({}));
    call(out, s, "nothing", "history", json!({"at_unix_ms": 1000}));
    service.stop();
    call(out, s, "off", "processes", json!({}));

    // 等 Windows 的確認視窗、等畫面的確認。
    let actions = Arc::new(Waiting::default());
    let slow = Service::with_waits(
        config(&world(), actions, &events),
        Duration::from_millis(50),
        Duration::from_secs(60),
    );
    call(out, &slow, "slow", "service_control", stop);
    slow.set_ask_first(true);
    call(out, &slow, "asked", "end_process", end);
}

fn history_replies(out: &mut Lines) {
    let folder = Folder::new("history");
    let minute = (now() - 10 * daylog::MINUTE_MS) / daylog::MINUTE_MS * daylog::MINUTE_MS;
    let snapshot = |at_ms: u64, cpu: f32| {
        let mut perf = tm_core::PerfSample::default();
        perf.cpu.total = Reading::Value(cpu);
        Snapshot {
            at_ms,
            processes: vec![process(1, 1, "old.exe", cpu)],
            perf: Arc::new(perf),
            ..Snapshot::default()
        }
    };
    let mut recorder = Recorder::new(folder.0.clone());
    recorder.push(&snapshot(minute, 40.0), true);
    drop(recorder);
    let past = {
        let _zh = i18n::pin(Lang::Zh);
        let record = Record {
            told: Told::Cpu {
                percent: 95.0,
                seconds: 60,
            },
            top: Vec::new(),
        };
        Past {
            at_ms: minute + 1,
            text: record.line(),
            record: Some(record),
        }
    };
    let line = serde_json::to_string(&past).unwrap();
    std::fs::write(folder.0.join(tm_core::alert::PAST_FILE), line + "\n").unwrap();
    let shared = world();
    let mut settings = config(&shared, Arc::new(FakeActions::new()), &Events::default());
    settings.history_dir = Some(folder.0.clone());
    let service = Service::new(settings);
    let mut live = History::default();
    live.push(&snapshot(minute + 2 * daylog::MINUTE_MS, 10.0));
    service.publish(&live);
    let range = json!({"from_unix_ms": minute, "to_unix_ms": minute + 3 * daylog::MINUTE_MS});
    call(out, &service, "range", "history", range);
    let moment = json!({"at_unix_ms": minute + 500});
    call(out, &service, "moment", "history", moment);
    // 畫面在記曲線的程式。
    let processes = shared.lock().unwrap().processes.clone();
    let who = tm_core::curves::Who::of(&processes[0]);
    let curves = Arc::new(Mutex::new(tm_core::curves::Curves::default()));
    let watched = Snapshot {
        at_ms: now(),
        processes,
        ..Snapshot::default()
    };
    curves
        .lock()
        .unwrap()
        .record(&watched, std::slice::from_ref(&who), None);
    service.share_curves(curves);
    call(out, &service, "curve", "process", json!({"pid": 100}));
}

#[derive(Clone, Default)]
struct Output(Arc<Mutex<Vec<u8>>>);

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn protocol(out: &mut Lines) {
    let meta = |version: &str| json!({"io.modelcontextprotocol/protocolVersion": version, "io.modelcontextprotocol/clientCapabilities": {}});
    let request = |id: u32, method: &str, params: Value| {
        json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
    };
    let input = [
        request(1, "initialize", json!({"protocolVersion": "2025-06-18"})),
        request(2, "server/discover", json!({"_meta": meta("2026-07-28")})),
        request(3, "tools/list", json!({})),
        "not json".to_owned(),
        "[1]".to_owned(),
        json!({"jsonrpc": "2.0", "id": 4}).to_string(),
        request(5, "nope", json!({})),
        request(6, "nope", json!({"_meta": meta("2026-07-28")})),
        request(7, "tools/list", json!({"_meta": meta("1999-01-01")})),
        request(
            8,
            "tools/list",
            json!({"_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}}),
        ),
        request(9, "server/discover", json!({})),
        request(10, "tools/call", json!({})),
        request(11, "tools/call", json!({"name": "delete"})),
        request(
            12,
            "tools/call",
            json!({"name": "processes", "arguments": []}),
        ),
        request(13, "tools/call", json!({"name": "process"})),
        "x".repeat(1024 * 1024 + 1),
    ]
    .join("\n");
    let output = Output::default();
    mcp::serve(Cursor::new(input.into_bytes()), output.clone(), || {
        |_: &Ask| tm_ai::service::Answer::Data(json!({}))
    })
    .unwrap();
    let bytes = output.0.lock().unwrap().clone();
    for (index, line) in String::from_utf8(bytes).unwrap().lines().enumerate() {
        add(
            out,
            format!("mcp {index}"),
            serde_json::from_str(line).unwrap(),
        );
    }
}

fn client_and_server(out: &mut Lines) {
    let name = |what: &str| format!(r"\\.\pipe\tm-ai-golden-{what}-{}", std::process::id());
    for (label, running) in [("closed", (|| false) as fn() -> bool), ("off", || true)] {
        let mut client = Client::new(Some(name("absent"))).unwrap();
        client.assume_running(running);
        let answer = client.ask(&ask("processes", json!({})));
        add(
            out,
            format!("client {label}"),
            serde_json::to_value(answer).unwrap(),
        );
    }
    let service = Arc::new(service(
        &world(),
        Arc::new(FakeActions::new()),
        &Events::default(),
    ));
    for (label, sent) in [
        ("garbage", "garbage".to_owned()),
        ("too long", "x".repeat(70_000)),
    ] {
        let pipe_name = name(label.split(' ').next().unwrap());
        let _server = Server::start(service.clone(), Some(&pipe_name))
            .unwrap()
            .unwrap();
        let mut pipe = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&pipe_name)
            .unwrap();
        // 太長的那次伺服器不收完就回話。
        let _ = pipe.write_all(format!("{sent}\n").as_bytes());
        let mut line = String::new();
        BufReader::new(&pipe).read_line(&mut line).unwrap();
        add(
            out,
            format!("server {label}"),
            serde_json::from_str(&line).unwrap(),
        );
    }
}

/// 真的執行檔。設定與紀錄的位置指到暫時資料夾，語言由那裡的設定決定。
fn command_line(out: &mut Lines, language: &str) {
    let local = Folder::new("local");
    std::fs::create_dir_all(local.0.join("TaskManagerTm")).unwrap();
    std::fs::write(
        local.0.join("TaskManagerTm").join("settings.json"),
        json!({"language": language}).to_string(),
    )
    .unwrap();
    for words in [
        &["--help"][..],
        &["help"],
        &["version"],
        &[],
        &["kill"],
        &["end-process", "--pid", "1"],
        &["processes", "--what", "1"],
        &["processes", "--sort"],
        &["processes", "--limit", "1", "--limit", "2"],
    ] {
        let output = Command::new(EXE)
            .args(words)
            .env("LOCALAPPDATA", &local.0)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .unwrap();
        let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap().replace("\r\n", "\n");
        add(
            out,
            format!("tm-ai {}", words.join(" ")),
            json!({
                "stdout": text(output.stdout),
                "stderr": text(output.stderr),
                "exit": output.status.code(),
            }),
        );
    }
}

fn everything(lang: Lang) -> Lines {
    i18n::set(lang);
    let mut out = Vec::new();
    protocol(&mut out);
    replies(&mut out);
    history_replies(&mut out);
    client_and_server(&mut out);
    command_line(
        &mut out,
        match lang {
            Lang::Zh => "Zh",
            Lang::En => "En",
        },
    );
    out.push(("tools table".into(), docs::tool_table()));
    out.push(("errors table".into(), docs::error_table()));
    for code in tools::Code::ALL {
        out.push((format!("code {}", code.name()), code.meaning().to_owned()));
    }
    out
}

/// 欄位的先後看整個工作區開了哪些 serde_json 功能，跟這一版無關：JSON（包含字串裡的）
/// 照內容比，每個字串仍要逐字一樣。
fn meaning(text: &str) -> Value {
    fn open(value: &mut Value) {
        match value {
            Value::Object(map) => map.values_mut().for_each(open),
            Value::Array(list) => list.iter_mut().for_each(open),
            Value::String(text) => {
                if let Ok(mut inner @ Value::Object(_)) = serde_json::from_str(text) {
                    open(&mut inner);
                    *value = inner;
                }
            }
            _ => {}
        }
    }
    let mut value = serde_json::from_str(text).unwrap_or_else(|_| text.into());
    open(&mut value);
    value
}

/// 假世界裡寫死的字：程式、服務、啟動項目自己的資料（「登錄機碼」也是假來源自己寫的，
/// 不是工作管理員的類型名稱）。
const USER_DATA: [&str; 6] = ["測試卡", "測試", " 服務", "範例", "拒絕存取", "登錄機碼"];

/// 欄位、代碼、數字要一樣；中文版裡沒有中文字的字串（代碼、列舉值、名稱）也要一樣。
fn same_shape(zh: &Value, en: &Value, at: &str) {
    match (zh, en) {
        (Value::Object(zh), Value::Object(en)) => {
            let keys = |m: &serde_json::Map<String, Value>| m.keys().cloned().collect::<Vec<_>>();
            assert_eq!(keys(zh), keys(en), "{at}");
            for (key, value) in zh {
                same_shape(value, &en[key], &format!("{at}.{key}"));
            }
        }
        (Value::Array(zh), Value::Array(en)) => {
            assert_eq!(zh.len(), en.len(), "{at}");
            for (index, (zh, en)) in zh.iter().zip(en).enumerate() {
                same_shape(zh, en, &format!("{at}[{index}]"));
            }
        }
        (Value::String(zh), Value::String(en)) => {
            if !chinese(zh) {
                assert_eq!(zh, en, "{at}");
            }
        }
        _ => assert_eq!(zh, en, "{at}"),
    }
}

/// 兩種語言跑同一組情境。畫面語言是整個行程共用的，所以只有一個測試。
#[test]
fn chinese_is_word_for_word_1_1_3_and_english_has_no_chinese() {
    let got = everything(Lang::Zh);
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/zh.json");
    if std::env::var_os("TM_GOLDEN").is_some_and(|v| v == "write") {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, serde_json::to_string_pretty(&got).unwrap() + "\n").unwrap();
    }
    let want: Lines = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(got.len(), want.len());
    for ((label, got), (same, want)) in got.iter().zip(&want) {
        assert_eq!(label, same);
        assert_eq!(meaning(got), meaning(want), "{label}");
    }

    let english = everything(Lang::En);
    assert_eq!(english.len(), got.len());
    let mut left = Vec::new();
    for ((label, zh), (same, en)) in got.iter().zip(&english) {
        assert_eq!(label, same);
        if let (Ok(zh), Ok(en)) = (
            serde_json::from_str::<Value>(zh),
            serde_json::from_str::<Value>(en),
        ) {
            same_shape(&zh, &en, label);
        }
        let mut own = en.clone();
        for data in USER_DATA {
            own = own.replace(data, "");
        }
        if chinese(&own) {
            left.push(format!("{label}: {en}"));
        }
    }
    assert!(left.is_empty(), "{}", left.join("\n"));
}
