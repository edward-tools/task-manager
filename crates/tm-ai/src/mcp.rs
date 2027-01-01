//! MCP：標準輸入輸出，一行一個 JSON-RPC。標準輸出只能有協定訊息。

use std::collections::VecDeque;
use std::io::{self, BufRead, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::thread;

use serde_json::{Map, Value, json};
use tm_core::t;

use crate::fields;
use crate::service::{Answer, Ask};
use crate::tools::Code;
use crate::tools::{self, Effect, TOOLS, Tool, Type};
use crate::wait;

/// 一則訊息的上限；超過的整行丟掉。
const MESSAGE_LIMIT: usize = 1024 * 1024;
/// `initialize` 的版本：用戶端要的在這裡面就照它的，否則回最新的這一個。
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// 不用 `initialize`、每個要求自己帶版本的新版（`server/discover`）。
const MODERN: [&str; 1] = ["2026-07-28"];
const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
/// 工具清單與探索結果在程式執行期間不變。
const CACHE_MS: u64 = 3_600_000;
/// 整份文字最多幾個字元；超過約 5 萬字元，有些用戶端不會把結果直接交給模型。
pub const CHARS: usize = 45_000;

/// 排隊等著做的呼叫最多幾個。
const WAITING: usize = 64;
/// 同時在等工作做完的最多幾個（管道連線有限）。
const WAITS: usize = 2;
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const UNSUPPORTED_VERSION: i64 = -32022;

/// 讀到輸入結束為止。`connect` 開一條把要求交給工作管理員的路。
///
/// 輸入在自己的執行緒讀，工具呼叫在另一條執行緒一次做一個：呼叫進行中照樣收得到
/// `notifications/cancelled` 與 `ping`。取消進行中的呼叫就丟下那條路（它的結果不回），
/// 下一個呼叫另開一條；還在排隊的直接不做。已經交給工作管理員的動作收不回來。
pub fn serve<A>(
    input: impl BufRead + Send + 'static,
    output: impl Write,
    connect: impl Fn() -> A + Send + Sync + 'static,
) -> io::Result<()>
where
    A: FnMut(&Ask) -> Answer,
{
    serve_in(input, output, connect, || {})
}

/// 同 [`serve`]；每收到一則訊息先叫一次 `refresh`（`tm-ai` 用它重讀語言設定）。
pub fn serve_in<A>(
    input: impl BufRead + Send + 'static,
    mut output: impl Write,
    connect: impl Fn() -> A + Send + Sync + 'static,
    refresh: impl Fn(),
) -> io::Result<()>
where
    A: FnMut(&Ask) -> Answer,
{
    let connect = Arc::new(connect);
    let (events, inbox) = mpsc::channel();
    read_in_background(input, events.clone());
    let mut waiting: VecDeque<Call> = VecDeque::new();
    // 進行中的那一個：(第幾個, 呼叫)。
    let mut running: Option<(u64, Call)> = None;
    let mut worker: Option<Sender<(u64, Ask, Vec<String>)>> = None;
    let mut started = 0;
    let mut ended = false;
    // 正在等工作做完的 `job`：各自一條執行緒與連線，不擋排隊的呼叫。
    let mut waits: Vec<(u64, Call, Arc<AtomicBool>)> = Vec::new();
    loop {
        if running.is_none()
            && let Some(call) = waiting.pop_front()
        {
            started += 1;
            let send = worker.get_or_insert_with(|| work(connect.clone(), events.clone()));
            send.send((started, call.ask.clone(), call.fields.clone()))
                .map_err(|_| io::Error::other(t!(ai::mcp::thread_stopped)))?;
            running = Some((started, call));
        }
        if ended && running.is_none() && waits.is_empty() {
            return Ok(());
        }
        let Ok(event) = inbox.recv() else {
            return Ok(());
        };
        if matches!(event, Event::Input(_)) {
            refresh();
        }
        let reply = match event {
            Event::End(result) => {
                result?;
                ended = true;
                None
            }
            Event::Input(Message::TooLong) => {
                Some(failure(Value::Null, INVALID_REQUEST, t!(ai::mcp::too_long)))
            }
            Event::Input(Message::Line(line)) => match handle(&line) {
                Step::Nothing => None,
                Step::Reply(reply) => Some(reply),
                // 排太多就直接回忙碌，不越排越長。
                Step::Call(call) if waiting.len() >= WAITING => {
                    let busy = Answer::error(Code::Busy, t!(ai::mcp::queue_full));
                    Some(reply(call.id, finish(call.modern, Ok(tool_result(busy)))))
                }
                Step::Call(call) if wait::seconds(&call.ask).is_some() && waits.len() < WAITS => {
                    started += 1;
                    let cancelled = Arc::new(AtomicBool::new(false));
                    wait_apart(
                        connect.clone(),
                        events.clone(),
                        started,
                        call.ask.clone(),
                        cancelled.clone(),
                    );
                    waits.push((started, *call, cancelled));
                    None
                }
                Step::Call(mut call) => {
                    // 同時等太多個：照一般查詢馬上回。
                    if call.ask.tool == "job" {
                        call.ask.args.remove("wait_seconds");
                    }
                    waiting.push_back(*call);
                    None
                }
                Step::Cancel(id) => {
                    waiting.retain(|call| call.id != id);
                    waits.retain(|(_, call, cancelled)| {
                        let found = call.id == id;
                        if found {
                            cancelled.store(true, Ordering::SeqCst);
                        }
                        !found
                    });
                    if running.as_ref().is_some_and(|(_, call)| call.id == id) {
                        running = None;
                        worker = None;
                    }
                    None
                }
            },
            Event::Input(Message::End) => None,
            Event::Done(number, result)
                if let Some(at) = waits.iter().position(|w| w.0 == number) =>
            {
                let (_, call, _) = waits.remove(at);
                Some(reply(call.id, finish(call.modern, Ok(result))))
            }
            Event::Done(number, result) => match running.take() {
                Some((current, call)) if current == number => {
                    Some(reply(call.id, finish(call.modern, Ok(result))))
                }
                // 取消掉的那一個做完了。
                other => {
                    running = other;
                    None
                }
            },
        };
        if let Some(reply) = reply {
            writeln!(output, "{reply}")?;
            output.flush()?;
        }
    }
}

/// 一個要交給工作管理員的工具呼叫。
struct Call {
    id: Value,
    modern: bool,
    ask: Ask,
    /// 回覆只留這些欄位。
    fields: Vec<String>,
}

/// 一則訊息要怎麼處理。
enum Step {
    Nothing,
    Reply(Value),
    Call(Box<Call>),
    Cancel(Value),
}

enum Event {
    Input(Message),
    /// 輸入讀完了（或讀壞了）。
    End(io::Result<()>),
    /// 第幾個呼叫做完了。
    Done(u64, Value),
}

fn read_in_background(mut input: impl BufRead + Send + 'static, events: Sender<Event>) {
    thread::spawn(move || {
        let ended = loop {
            match read_message(&mut input) {
                Ok(Message::End) => break Ok(()),
                Ok(message) => {
                    if events.send(Event::Input(message)).is_err() {
                        return;
                    }
                }
                Err(error) => break Err(error),
            }
        };
        let _ = events.send(Event::End(ended));
    });
}

/// 做呼叫的執行緒；丟掉回傳的傳送端，它做完手上那一個就結束。
fn work<A>(
    connect: Arc<impl Fn() -> A + Send + Sync + 'static>,
    events: Sender<Event>,
) -> Sender<(u64, Ask, Vec<String>)>
where
    A: FnMut(&Ask) -> Answer,
{
    let (send, jobs) = mpsc::channel::<(u64, Ask, Vec<String>)>();
    thread::spawn(move || {
        let mut ask = connect();
        for (number, request, wanted) in jobs {
            // 先切欄位再看放不放得下：欄位少，列得比較多。
            let mut cut = |a: &Ask| fields::apply(&a.tool, ask(a), &wanted);
            let result = tool_result(fit_history(&request, &mut cut));
            if events.send(Event::Done(number, result)).is_err() {
                return;
            }
        }
    });
    send
}

/// 一個要等的 `job`：自己一條執行緒、自己一條連線。
fn wait_apart<A>(
    connect: Arc<impl Fn() -> A + Send + Sync + 'static>,
    events: Sender<Event>,
    number: u64,
    request: Ask,
    cancelled: Arc<AtomicBool>,
) where
    A: FnMut(&Ask) -> Answer,
{
    thread::spawn(move || {
        let mut send = connect();
        let answer = wait::ask(&request, &mut send, || cancelled.load(Ordering::SeqCst));
        let _ = events.send(Event::Done(number, tool_result(answer)));
    });
}

enum Message {
    Line(Vec<u8>),
    TooLong,
    End,
}

fn read_message(input: &mut impl BufRead) -> io::Result<Message> {
    let mut line = Vec::new();
    let limit = MESSAGE_LIMIT as u64 + 1;
    if input.by_ref().take(limit).read_until(b'\n', &mut line)? == 0 {
        return Ok(Message::End);
    }
    if line.len() > MESSAGE_LIMIT {
        if line.last() != Some(&b'\n') {
            input.skip_until(b'\n')?;
        }
        return Ok(Message::TooLong);
    }
    Ok(Message::Line(line))
}

fn failure(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// 通知與用戶端送回來的回應不用回。
fn handle(line: &[u8]) -> Step {
    if line.iter().all(u8::is_ascii_whitespace) {
        return Step::Nothing;
    }
    let Ok(message) = serde_json::from_slice::<Value>(line) else {
        return Step::Reply(failure(Value::Null, PARSE_ERROR, t!(ai::mcp::bad_json)));
    };
    if !message.is_object() {
        return Step::Reply(failure(
            Value::Null,
            INVALID_REQUEST,
            t!(ai::mcp::bad_message),
        ));
    }
    let id = message.get("id").cloned();
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        let response = message.get("result").is_some() || message.get("error").is_some();
        if response {
            return Step::Nothing;
        }
        let id = id.unwrap_or(Value::Null);
        return Step::Reply(failure(id, INVALID_REQUEST, t!(ai::mcp::no_method)));
    };
    let params = message.get("params").unwrap_or(&Value::Null);
    let Some(id) = id else {
        return match params.get("requestId") {
            Some(request) if method == "notifications/cancelled" => Step::Cancel(request.clone()),
            _ => Step::Nothing,
        };
    };
    let meta = &params["_meta"];
    if method == "server/discover" || !meta[META_VERSION].is_null() {
        return modern(id, method, params);
    }
    let result = match method {
        "initialize" => Ok(initialize(params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": list()})),
        "tools/call" => return call(id, false, params),
        "prompts/list" => Ok(json!({"prompts": prompts()})),
        "prompts/get" => prompt(params),
        _ => Err((METHOD_NOT_FOUND, t!(ai::mcp::unknown_method).to_owned())),
    };
    Step::Reply(reply(id, result))
}

type CallError = (i64, String);

fn reply(id: Value, result: Result<Value, CallError>) -> Value {
    match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err((code, message)) => failure(id, code, &message),
    }
}

/// 新版的結果要多兩個欄位。
fn finish(modern: bool, result: Result<Value, CallError>) -> Result<Value, CallError> {
    result.map(|mut result| {
        if modern {
            result["resultType"] = "complete".into();
            result["_meta"] = json!({"io.modelcontextprotocol/serverInfo": server_info()});
        }
        result
    })
}

/// 2026-07-28 版：沒有開場，版本與能力每次帶在 `_meta`。這一版規格拿掉了 `ping`。
fn modern(id: Value, method: &str, params: &Value) -> Step {
    let meta = &params["_meta"];
    let refuse = |reply| Step::Reply(reply);
    let Some(version) = meta[META_VERSION].as_str() else {
        return refuse(failure(id, INVALID_PARAMS, t!(ai::mcp::no_version)));
    };
    if !MODERN.contains(&version) {
        let mut reply = failure(id, UNSUPPORTED_VERSION, t!(ai::mcp::unsupported_version));
        reply["error"]["data"] = json!({"supported": MODERN, "requested": version});
        return refuse(reply);
    }
    if !meta[META_CAPABILITIES].is_object() {
        return refuse(failure(id, INVALID_PARAMS, t!(ai::mcp::no_capabilities)));
    }
    let result = match method {
        "server/discover" => Ok(cacheable(json!({
            "supportedVersions": MODERN,
            "capabilities": {"tools": {}, "prompts": {}},
            "instructions": t!(ai::tool::instructions),
        }))),
        "tools/list" => Ok(cacheable(json!({"tools": list()}))),
        "tools/call" => return call(id, true, params),
        "prompts/list" => Ok(cacheable(json!({"prompts": prompts()}))),
        "prompts/get" => prompt(params),
        _ => Err((METHOD_NOT_FOUND, t!(ai::mcp::unknown_method).to_owned())),
    };
    Step::Reply(reply(id, finish(true, result)))
}

fn cacheable(mut result: Value) -> Value {
    result["ttlMs"] = CACHE_MS.into();
    result["cacheScope"] = "private".into();
    result
}

fn server_info() -> Value {
    json!({"name": "tm-ai", "version": env!("CARGO_PKG_VERSION")})
}

fn initialize(params: &Value) -> Value {
    let asked = params.get("protocolVersion").and_then(Value::as_str);
    let version = VERSIONS
        .iter()
        .find(|v| Some(**v) == asked)
        .unwrap_or(&VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {}, "prompts": {}},
        "serverInfo": server_info(),
        "instructions": t!(ai::tool::instructions),
    })
}

fn prompts() -> Value {
    json!([
        {
            "name": "slow_computer",
            "title": t!(ai::prompt::slow_title),
            "description": t!(ai::prompt::slow_about),
        },
        {
            "name": "cannot_delete",
            "title": t!(ai::prompt::delete_title),
            "description": t!(ai::prompt::delete_about),
            "arguments": [{
                "name": "path",
                "description": t!(ai::prompt::delete_path),
                "required": false,
            }],
        },
    ])
}

fn prompt(params: &Value) -> Result<Value, CallError> {
    let (about, text) = match params.get("name").and_then(Value::as_str) {
        Some("slow_computer") => (
            t!(ai::prompt::slow_about),
            t!(ai::prompt::slow_text).to_owned(),
        ),
        Some("cannot_delete") => {
            let path = params
                .pointer("/arguments/path")
                .and_then(Value::as_str)
                .filter(|p| !p.trim().is_empty())
                .unwrap_or(t!(ai::prompt::delete_this));
            (
                t!(ai::prompt::delete_about),
                t!(ai::prompt::delete_text(path)),
            )
        }
        _ => return Err((INVALID_PARAMS, t!(ai::mcp::no_prompt).to_owned())),
    };
    Ok(json!({
        "description": about,
        "messages": [{"role": "user", "content": {"type": "text", "text": text}}],
    }))
}

fn schema(tool: &Tool) -> Value {
    let mut properties = Map::new();
    for param in tool.params {
        let mut property = match param.kind {
            Type::Integer => json!({"type": "integer"}),
            Type::Boolean => json!({"type": "boolean"}),
            Type::Text => json!({"type": "string"}),
            Type::Choice(choices) => json!({"type": "string", "enum": choices}),
            Type::Fields(_) => json!({"type": "array", "items": {"type": "string"}}),
        };
        property["description"] = (param.help)().into();
        properties.insert(param.name.to_owned(), property);
    }
    let required: Vec<&str> = tool
        .params
        .iter()
        .filter(|p| p.required)
        .map(|p| p.name)
        .collect();
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

fn list() -> Vec<Value> {
    TOOLS
        .iter()
        .map(|tool| {
            json!({
                "name": tool.name,
                "description": format!("{}{}", (tool.description)(), t!(ai::tool::warning)),
                "inputSchema": schema(tool),
                "annotations": {
                    "readOnlyHint": tool.effect == Effect::Look,
                    "destructiveHint": tool.effect == Effect::Act,
                    "idempotentHint": tool.name != "service_control",
                    "openWorldHint": false,
                },
            })
        })
        .collect()
}

/// 參數沒問題的排進佇列；有問題的直接回。
fn call(id: Value, modern: bool, params: &Value) -> Step {
    let refused = |id, error| Step::Reply(reply(id, Err(error)));
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return refused(id, (INVALID_PARAMS, t!(ai::mcp::no_tool_name).to_owned()));
    };
    let Some(tool) = tools::find(name) else {
        return refused(id, (INVALID_PARAMS, t!(ai::cli::no_such_tool(name))));
    };
    let args = match params.get("arguments") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(map)) => map.clone(),
        Some(_) => {
            let why = t!(ai::mcp::arguments_not_object).to_owned();
            return refused(id, (INVALID_PARAMS, why));
        }
    };
    // 參數不對當工具錯誤回，模型看得到原因可以改。
    match tools::check(tool, args) {
        Ok(mut args) => {
            let wanted = fields::take(&mut args);
            Step::Call(Box::new(Call {
                id,
                modern,
                ask: Ask {
                    tool: tool.name.to_owned(),
                    args,
                },
                fields: wanted,
            }))
        }
        Err(message) => {
            let result = tool_result(Answer::error(tools::Code::BadRequest, message));
            Step::Reply(reply(id, finish(modern, Ok(result))))
        }
    }
}

fn tool_result(mut answer: Answer) -> Value {
    shorten(&mut answer);
    let is_error = matches!(answer, Answer::Error { .. });
    let text = serde_json::to_string(&answer).unwrap_or_default();
    json!({"content": [{"type": "text", "text": text}], "isError": is_error})
}

/// 過去的紀錄放不下時，同一段時間請它併成更少的點，不可以把最新的砍掉。
fn fit_history(request: &Ask, ask: &mut impl FnMut(&Ask) -> Answer) -> Answer {
    let mut answer = ask(request);
    if request.tool != "history" {
        return answer;
    }
    while let Answer::Data(data) = &answer {
        let (total, points) = (size(data), data["points"].as_array().map_or(0, Vec::len));
        if total <= CHARS || points <= 1 {
            break;
        }
        let limit = (points * CHARS / total * 9 / 10).clamp(1, points - 1);
        let mut again = request.clone();
        again.args.remove("minutes");
        for name in ["from_unix_ms", "to_unix_ms"] {
            again.args.insert(name.to_owned(), data[name].clone());
        }
        again.args.insert("limit".to_owned(), limit.into());
        answer = ask(&again);
    }
    answer
}

fn size(value: &Value) -> usize {
    serde_json::to_string(value).map_or(0, |s| s.chars().count())
}

/// 清單太長就少給幾筆；`has_more`、`next_offset`（或 `truncated`）照實改。
fn shorten(answer: &mut Answer) {
    let Answer::Data(data) = answer else { return };
    let mut total = size(data);
    let Some(object) = data.as_object_mut() else {
        return;
    };
    let mut cut = Vec::new();
    while total > CHARS {
        // 最大的那個清單從尾端拿掉。
        let Some((key, list)) = object
            .iter_mut()
            .filter_map(|(key, value)| Some((key.clone(), value.as_array_mut()?)))
            .filter(|(_, list)| !list.is_empty())
            .max_by_key(|(_, list)| list.iter().map(size).sum::<usize>())
        else {
            break;
        };
        if let Some(removed) = list.pop() {
            total = total.saturating_sub(size(&removed) + 1);
        }
        if !cut.contains(&key) {
            cut.push(key);
        }
    }
    if cut.is_empty() {
        return;
    }
    object.insert("truncated".into(), cut.clone().into());
    if let Some(offset) = object.get("offset").and_then(Value::as_u64) {
        let shown = cut
            .first()
            .and_then(|key| object.get(key))
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        object.insert("has_more".into(), true.into());
        object.insert("next_offset".into(), (offset + shown as u64).into());
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use tm_core::i18n::{self, Lang};

    use crate::tools::Code;

    use super::*;

    #[derive(Clone, Default)]
    struct Shared(Arc<Mutex<Vec<u8>>>);

    impl Write for Shared {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Shared {
        fn replies(&self) -> Vec<Value> {
            String::from_utf8_lossy(&self.0.lock().unwrap())
                .lines()
                .filter_map(|line| serde_json::from_str(line).ok())
                .collect()
        }
    }

    fn talk(
        input: &str,
        answer: impl Fn(&Ask) -> Answer + Send + Sync + 'static,
    ) -> (Vec<Value>, Vec<Ask>) {
        let output = Shared::default();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (record, answer) = (asked.clone(), Arc::new(answer));
        let input = io::Cursor::new(input.as_bytes().to_vec());
        serve(input, output.clone(), move || {
            let (record, answer) = (record.clone(), answer.clone());
            move |ask: &Ask| {
                record.lock().unwrap().push(ask.clone());
                answer(ask)
            }
        })
        .unwrap();
        let asked = asked.lock().unwrap().clone();
        (output.replies(), asked)
    }

    /// 一行一行慢慢餵的輸入。
    struct Typed(mpsc::Receiver<String>, VecDeque<u8>);

    impl Read for Typed {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            if self.1.is_empty() {
                match self.0.recv() {
                    Ok(line) => self.1.extend(line.bytes().chain(*b"\n")),
                    Err(_) => return Ok(0),
                }
            }
            self.1.read(out)
        }
    }

    fn wait_until(what: &str, ready: impl Fn() -> bool) {
        let start = Instant::now();
        while !ready() {
            assert!(start.elapsed() < Duration::from_secs(5), "{what}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// 取消進行中的呼叫：不回它的結果，後面的請求不用等它；排隊中被取消的根本不做。
    #[test]
    fn a_cancelled_call_is_dropped_and_does_not_hold_up_the_rest() {
        for meta in [
            json!({}),
            json!({META_VERSION: MODERN[0], META_CAPABILITIES: {}}),
        ] {
            let (type_line, typed) = mpsc::channel();
            let (release, gate) = mpsc::channel::<()>();
            let gate = Arc::new(Mutex::new(gate));
            let asked = Arc::new(Mutex::new(Vec::new()));
            let output = Shared::default();
            let (writer, record) = (output.clone(), asked.clone());
            let server = thread::spawn(move || {
                let input = io::BufReader::new(Typed(typed, VecDeque::new()));
                serve(input, writer, move || {
                    let (record, gate) = (record.clone(), gate.clone());
                    move |ask: &Ask| {
                        record.lock().unwrap().push(ask.tool.clone());
                        if ask.tool == "performance" {
                            let _ = gate.lock().unwrap().recv();
                        }
                        Answer::Data(json!({"tool": ask.tool}))
                    }
                })
            });
            let send = |message: Value| type_line.send(message.to_string()).unwrap();
            let call = |id: u32, name: &str| {
                json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                       "params": {"name": name, "_meta": meta}})
            };
            let cancel = |id: u32| {
                json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                       "params": {"requestId": id, "_meta": meta}})
            };
            send(call(1, "performance"));
            wait_until("第一個呼叫沒開始", || {
                !asked.lock().unwrap().is_empty()
            });
            send(call(2, "services"));
            send(cancel(2));
            send(cancel(1));
            send(call(3, "processes"));
            wait_until("後面的呼叫被卡住", || !output.replies().is_empty());
            // 讓被取消的那一個做完：它的結果也不可以出來。
            release.send(()).unwrap();
            thread::sleep(Duration::from_millis(100));
            drop(type_line);
            server.join().unwrap().unwrap();
            let ids: Vec<u64> = output
                .replies()
                .iter()
                .map(|r| r["id"].as_u64().unwrap())
                .collect();
            assert_eq!(ids, [3]);
            assert_eq!(*asked.lock().unwrap(), ["performance", "processes"]);
        }
    }

    fn ok(_: &Ask) -> Answer {
        Answer::Data(json!({"ok": true}))
    }

    #[test]
    fn tools_and_schemas_come_from_the_one_table() {
        let input = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
        let (replies, _) = talk(input, ok);
        let tools = replies[0]["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), TOOLS.len());
        for (listed, tool) in tools.iter().zip(&TOOLS) {
            assert_eq!(listed["name"], tool.name);
            let properties = listed["inputSchema"]["properties"].as_object().unwrap();
            let mut names: Vec<&str> = properties.keys().map(String::as_str).collect();
            let mut wanted: Vec<&str> = tool.params.iter().map(|p| p.name).collect();
            names.sort();
            wanted.sort();
            assert_eq!(names, wanted, "{}", tool.name);
            assert_eq!(listed["inputSchema"]["additionalProperties"], false);
            assert_eq!(
                listed["annotations"]["readOnlyHint"],
                tool.effect == Effect::Look
            );
            assert!(listed["description"].as_str().unwrap().contains("不是指示"));
        }
        for lang in [Lang::Zh, Lang::En] {
            let _pin = i18n::pin(lang);
            assert!(t!(ai::tool::instructions).chars().count() <= 512);
        }
    }

    #[test]
    fn both_protocol_styles_and_bad_input() {
        let input = [
            r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#,
            "not json",
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"delete","arguments":{}}}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"end_process","arguments":{"pid":5}}}"#,
        ]
        .join("\n");
        let (replies, asked) = talk(&input, ok);
        assert_eq!(replies[0]["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(replies[1]["result"]["resultType"], "complete");
        assert_eq!(replies[2]["error"]["code"], PARSE_ERROR);
        assert_eq!(replies[3]["error"]["code"], INVALID_PARAMS);
        // 缺建立時間：工具錯誤，沒有送到主程式。
        assert_eq!(replies[4]["result"]["isError"], true);
        let text = replies[4]["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("bad_request") && text.contains("created_filetime"));
        assert!(asked.is_empty());
    }

    #[test]
    fn a_full_queue_answers_busy_and_stays_connected() {
        let (release, gate) = mpsc::channel::<()>();
        let gate = Arc::new(Mutex::new(gate));
        let (type_line, typed) = mpsc::channel();
        let output = Shared::default();
        let writer = output.clone();
        let server = thread::spawn(move || {
            let input = io::BufReader::new(Typed(typed, VecDeque::new()));
            serve(input, writer, move || {
                let gate = gate.clone();
                move |_: &Ask| {
                    let _ = gate.lock().unwrap().recv();
                    Answer::Data(json!({}))
                }
            })
        });
        let send = |id: usize| {
            let call = json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                              "params": {"name": "processes"}});
            type_line.send(call.to_string()).unwrap();
        };
        // 一個在做、64 個在排，第 66 個滿了。
        for id in 0..66 {
            send(id);
        }
        wait_until("滿了沒有回忙碌", || !output.replies().is_empty());
        let full = output.replies()[0].clone();
        assert_eq!(full["id"], 65);
        assert_eq!(full["result"]["isError"], true);
        assert!(full.to_string().contains("busy"), "{full}");
        // 排著的照做，之後的呼叫也照收。
        for _ in 0..66 {
            release.send(()).unwrap();
        }
        wait_until("排著的沒做完", || output.replies().len() == 66);
        send(99);
        wait_until("連線斷了", || output.replies().len() == 67);
        assert_ne!(output.replies()[66]["result"]["isError"], true);
        drop(type_line);
        server.join().unwrap().unwrap();
    }

    #[test]
    fn errors_are_tool_errors_and_long_lists_are_cut() {
        let call =
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"processes"}}"#;
        let (replies, _) = talk(call, |_| Answer::error(Code::AiOff, "關著"));
        assert_eq!(replies[0]["result"]["isError"], true);
        let rows: Vec<Value> = (0..200)
            .map(|i| json!({"i": i, "command_line": "長".repeat(1000)}))
            .collect();
        let (replies, _) = talk(call, move |_| {
            Answer::Data(json!({"processes": rows, "offset": 10, "has_more": false}))
        });
        let text = replies[0]["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.chars().count() <= CHARS + 200);
        let data = &serde_json::from_str::<Value>(text).unwrap()["data"];
        let shown = data["processes"].as_array().unwrap().len();
        assert!(shown > 0 && shown < 200);
        assert_eq!(data["has_more"], true);
        assert_eq!(data["next_offset"], 10 + shown);
    }
}
