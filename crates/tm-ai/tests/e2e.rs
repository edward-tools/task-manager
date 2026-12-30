//! 端到端：假的主程式資料來源＋真的管道＋真的 `tm-ai.exe`，經命令列與 MCP 各走一次
//! 「找出最忙的程式 → 查連接埠 → 結束指定的測試程式」。
//! 被結束的是這個測試自己開的子行程；其他列都是假的。
//! 只在偵錯版跑：正式版不看 `TM_AI_PIPE`。
#![cfg(all(windows, debug_assertions))]

mod common;

use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use common::*;
use serde_json::{Value, json};
use tm_ai::client::Client;
use tm_ai::server::Server;
use tm_ai::service::Answer;
use tm_ai::tools::Code;
use tm_core::ProcessKey;
use windows::Win32::Foundation::{FILETIME, HANDLE};
use windows::Win32::System::Threading::GetProcessTimes;

const EXE: &str = env!("CARGO_BIN_EXE_tm-ai");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CHILD: &str = "TM_AI_E2E_CHILD";

/// 子行程跑的部分：開一個只聽本機的連接埠，然後等著被結束。
#[test]
fn test_child() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    println!("\nPORT {}", listener.local_addr().unwrap().port());
    std::io::stdout().flush().unwrap();
    std::thread::sleep(Duration::from_secs(60));
}

/// 測試自己開的程式；測完（或失敗）用自己的控制代碼收掉。
struct Target {
    child: Child,
    key: ProcessKey,
    port: u16,
}

impl Drop for Target {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Target {
    fn start() -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "test_child", "--nocapture"])
            .env(CHILD, "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let port = loop {
            let line = lines.next().expect("子行程沒有回連接埠").unwrap();
            if let Some(port) = line.strip_prefix("PORT ") {
                break port.parse().unwrap();
            }
        };
        let mut times = [FILETIME::default(); 4];
        let [created, exit, kernel, user] = &mut times;
        // SAFETY: handle 是自己開的子行程；四個都可寫。
        unsafe { GetProcessTimes(HANDLE(child.as_raw_handle()), created, exit, kernel, user) }
            .unwrap();
        let created = u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime);
        let key = ProcessKey {
            pid: child.id(),
            created,
        };
        Target { child, key, port }
    }

    fn ended(&mut self) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if self.child.try_wait().unwrap().is_some() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }
}

fn pipe() -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    format!(
        r"\\.\pipe\tm-ai-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    )
}

/// 假來源裡：兩個假程式加上測試自己開的那一個（最忙）。
fn start(target: &Target) -> (Server, String) {
    let world = Shared::default();
    {
        let mut world = world.lock().unwrap();
        world.processes = vec![
            process(4, 1, "quiet.exe", 1.0),
            process(
                target.key.pid,
                target.key.created,
                "tm-test-target.exe",
                90.0,
            ),
            process(8, 1, "other.exe", 5.0),
        ];
        world.listening = vec![(target.port, target.key)];
    }
    // 結束用真的實作：只會對上面那個自己開的子行程下手（其他是假的 PID，測試不會要求）。
    let actions = Arc::new(tm_win::actions::WinActions::new());
    let service = Arc::new(service(&world, actions, &Events::default()));
    let name = pipe();
    let server = Server::start(service, Some(&name)).unwrap().unwrap();
    (server, name)
}

fn command(pipe: &str, args: &[&str]) -> Command {
    let mut command = Command::new(EXE);
    command
        .args(args)
        .env("TM_AI_PIPE", pipe)
        .creation_flags(CREATE_NO_WINDOW);
    command
}

fn run(pipe: &str, args: &[&str]) -> (Output, Value) {
    let output = command(pipe, args).output().unwrap();
    let text = String::from_utf8(output.stdout.clone()).expect("輸出要是 UTF-8");
    let value = serde_json::from_str(&text).unwrap_or(Value::Null);
    (output, value)
}

#[test]
fn command_line_find_busiest_check_port_end_it() {
    let mut target = Target::start();
    let (_server, pipe) = start(&target);

    let (output, list) = run(&pipe, &["processes", "--limit", "1"]);
    assert!(output.status.success(), "{list}");
    let top = &list["data"]["processes"][0];
    assert_eq!(top["pid"], target.key.pid);
    let pid = target.key.pid.to_string();
    let created = top["created_filetime"].as_str().unwrap().to_owned();

    let (_, ports) = run(&pipe, &["ports", "--pid", &pid, "--listening", "true"]);
    assert_eq!(ports["data"]["connections"][0]["local_port"], target.port);

    // 建立時間錯了：拒絕，程式還在。
    let (output, wrong) = run(
        &pipe,
        &["end-process", "--pid", &pid, "--created-filetime", "1"],
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(wrong["error"]["code"], "replaced");
    let (output, missing) = run(&pipe, &["end-process", "--pid", &pid]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(missing["error"]["code"], "bad_request");
    assert!(target.child.try_wait().unwrap().is_none());

    // `--lang` 跟著要求送到主程式那一端。
    for (lang, chinese) in [("zh", true), ("en", false)] {
        let args = ["process", "--pid", "999999", "--lang", lang];
        let (_, gone) = run(&pipe, &args);
        assert_eq!(gone["error"]["code"], "gone", "{gone}");
        let message = gone["error"]["message"].as_str().unwrap();
        assert_eq!(!message.is_ascii(), chinese, "{message}");
    }

    let (output, done) = run(
        &pipe,
        &["end-process", "--pid", &pid, "--created-filetime", &created],
    );
    assert!(output.status.success(), "{done}");
    assert_eq!(done["data"]["job"]["status"], "done", "{done}");
    assert!(target.ended());
}

#[test]
fn mcp_find_busiest_check_port_end_it() {
    let mut target = Target::start();
    let (_server, pipe) = start(&target);
    let mut child = command(&pipe, &["mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut send = |message: Value| {
        writeln!(input, "{message}").unwrap();
        let line = output.next().unwrap().unwrap();
        serde_json::from_str::<Value>(&line).unwrap()
    };
    let hello = send(json!({"jsonrpc": "2.0", "id": 0, "method": "initialize",
        "params": {"protocolVersion": "2025-06-18"}}));
    assert_eq!(hello["result"]["serverInfo"]["name"], "tm-ai");
    let mut call = |name: &str, arguments: Value| {
        let reply = send(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": name, "arguments": arguments}}));
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        serde_json::from_str::<Value>(text).unwrap()
    };

    let list = call("processes", json!({"sort": "cpu", "limit": 1}));
    let top = &list["data"]["processes"][0];
    assert_eq!(top["pid"], target.key.pid);
    let created = top["created_filetime"].clone();
    let ports = call("ports", json!({"pid": target.key.pid}));
    assert_eq!(ports["data"]["connections"][0]["local_port"], target.port);
    let done = call(
        "end_process",
        json!({"pid": target.key.pid, "created_filetime": created}),
    );
    assert_eq!(done["data"]["job"]["status"], "done", "{done}");
    assert!(target.ended());

    drop(input);
    assert!(child.wait().unwrap().success());
}

/// 在工作管理員切換語言後，開著的 `tm-ai mcp` 下一次呼叫就換；`--lang` 蓋過設定。
#[test]
fn a_running_mcp_server_picks_up_the_new_language() {
    let local = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("language-{}", std::process::id()));
    let folder = local.join("TaskManagerTm");
    std::fs::create_dir_all(&folder).unwrap();
    let choose = |language: &str| {
        let settings = json!({"language": language}).to_string();
        std::fs::write(folder.join("settings.json"), settings).unwrap();
    };
    for (words, after) in [(&["mcp"][..], false), (&["mcp", "--lang", "zh"][..], true)] {
        choose("Zh");
        let mut child = command(&pipe(), words)
            .env("LOCALAPPDATA", &local)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut first_tool = || {
            let ask = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
            writeln!(input, "{ask}").unwrap();
            let line = output.next().unwrap().unwrap();
            let reply: Value = serde_json::from_str(&line).unwrap();
            let said = reply["result"]["tools"][0]["description"].as_str().unwrap();
            !said.is_ascii()
        };
        assert!(first_tool());
        choose("En");
        assert_eq!(first_tool(), after);
        drop(input);
        assert!(child.wait().unwrap().success());
    }
    std::fs::remove_dir_all(&local).unwrap();
}

#[test]
fn off_before_and_after_and_one_window_at_a_time() {
    let name = pipe();
    let ask_it = |running: fn() -> bool| {
        let mut client = Client::new(Some(name.clone())).unwrap();
        client.assume_running(running);
        match client.ask(&ask("processes", json!({}))) {
            Answer::Data(_) => None,
            Answer::Error { code, .. } => Some(code),
        }
    };
    assert_eq!(ask_it(|| false), Some(Code::NotRunning));
    assert_eq!(ask_it(|| true), Some(Code::AiOff));
    let service = || {
        let actions = Arc::new(tm_core::fake::FakeActions::new());
        Arc::new(service(&Shared::default(), actions, &Events::default()))
    };
    let server = Server::start(service(), Some(&name)).unwrap().unwrap();
    assert!(Server::start(service(), Some(&name)).unwrap().is_none());
    assert_eq!(ask_it(|| true), None);
    drop(server);
    assert_eq!(ask_it(|| true), Some(Code::AiOff));
    // 關掉的退出碼。
    let (output, value) = run(&name, &["processes"]);
    assert!(matches!(output.status.code(), Some(3 | 4)), "{value}");
}
