//! 六個樣本、等待迴圈，以及幾個不可誤列的情況。

use std::sync::Arc;

use super::*;
use crate::model::{ProcessInfo, Status};
use crate::reading::Reading;

const HOUR: u64 = 60 * 60 * 1000;
/// 現在（Unix 毫秒）。
const NOW: u64 = 1_800_000_000_000;

fn born(hours_ago: u64) -> u64 {
    (NOW - hours_ago * HOUR + 11_644_473_600_000) * 10_000
}

/// `(pid, 父, 檔名, 幾小時前開的, 命令列)`。
fn proc(pid: u32, parent: u32, image: &str, hours: u64, line: &str) -> Process {
    Process {
        key: ProcessKey {
            pid,
            created: born(hours) + u64::from(pid),
        },
        info: Arc::new(ProcessInfo {
            kind: Default::default(),
            name: image.into(),
            image: image.into(),
            category: Category::Background,
            parent_pid: Some(parent),
            publisher: Reading::Unsupported,
            signature: Reading::Unsupported,
            description: Reading::Unsupported,
            path: Reading::Unsupported,
            command_line: Reading::Value(line.into()),
            user: Reading::Unsupported,
            architecture: Reading::Unsupported,
            role: None,
            icon: Reading::Unsupported,
            traits: Default::default(),
        }),
        status: Status::Running,
        efficiency: false,
        cpu: Reading::Value(0.0),
        cpu_seconds: Reading::Value(1),
        memory: Reading::Value(1_000_000),
        working_set: Reading::Unsupported,
        commit: Reading::Unsupported,
        disk: Reading::Value(0),
        network: Reading::Unsupported,
        gpu: Reading::Unsupported,
        gpu_engine: Reading::Unsupported,
        gpu_engines: Arc::from([]),
        npu: Reading::Unsupported,
        npu_engine: Reading::Unsupported,
        power: Reading::Unsupported,
        power_trend: Reading::Unsupported,
        power_trend_score: 0.0,
        threads: Reading::Unsupported,
        handles: Reading::Unsupported,
        ports: Arc::from([]),
        windows: Arc::from([]),
        services: Arc::from([]),
        counters: Default::default(),
    }
}

fn category(mut p: Process, category: Category) -> Process {
    let mut info = (*p.info).clone();
    info.category = category;
    p.info = Arc::new(info);
    p
}

fn cpu(mut p: Process, seconds: u64) -> Process {
    p.cpu_seconds = Reading::Value(seconds);
    p
}

/// Claude 桌面（有視窗）→ 終端機的 pwsh → agy；Claude 對話 → 三層 bash＋powershell、MCP；
/// 排程開的 ComfyUI；Codex；已結束的對話留下的 tail。
fn machine() -> Vec<Process> {
    vec![
        proc(4, 0, "services.exe", 500, ""),
        proc(10, 4, "svchost.exe", 500, ""),
        category(proc(100, 1, "claude.exe", 243, "claude.exe"), Category::App),
        category(proc(110, 1, "codex.exe", 200, "codex.exe"), Category::App),
        // 對話（Claude Code）
        proc(
            200,
            100,
            "claude.exe",
            140,
            "claude.exe --output-format stream-json",
        ),
        proc(201, 200, "tm-ai.exe", 48, "tm-ai.exe mcp"),
        proc(202, 200, "bash.exe", 130, "bash -c ./pack.sh"),
        proc(203, 202, "bash.exe", 130, "bash ./pack.sh"),
        proc(204, 203, "bash.exe", 130, "bash inner.sh"),
        proc(205, 204, "powershell.exe", 130, "powershell -File p.ps1"),
        proc(206, 205, "conhost.exe", 130, ""),
        // 終端機分頁
        proc(300, 100, "pwsh.exe", 131, "pwsh"),
        cpu(proc(301, 300, "agy.exe", 131, "agy"), 100),
        // 不是 AI 開的
        proc(400, 10, "python.exe", 457, "python main.py --listen"),
    ]
}

/// 每分鐘取樣一次、連看 10 分鐘（到 NOW），讓「很久沒動」推斷得出來。
fn settle(tracker: &mut Tracker, list: &[Process]) -> Vec<AiLeft> {
    let mut rows = Vec::new();
    for back in (0..=10).rev() {
        rows = tracker.update(list, NOW - back * 60_000);
    }
    rows
}

fn pids(rows: &[AiLeft]) -> Vec<u32> {
    let mut pids: Vec<u32> = rows.iter().map(|r| r.key.pid).collect();
    pids.sort_unstable();
    pids
}

fn row(rows: &[AiLeft], pid: u32) -> &AiLeft {
    rows.iter().find(|r| r.key.pid == pid).expect("listed")
}

#[test]
fn the_six_samples() {
    let mut list = machine();
    // 上層（那次對話開的 bash）已經不在的 tail。
    let mut tracker = Tracker::default();
    let mut before = list.clone();
    before.push(proc(500, 100, "claude.exe", 135, "claude.exe"));
    before.push(proc(501, 500, "bash.exe", 131, "bash"));
    before.push(cpu(proc(502, 501, "tail.exe", 130, "tail -f log"), 951));
    tracker.update(&before, NOW - 2 * HOUR);
    list.push(cpu(proc(502, 501, "tail.exe", 130, "tail -f log"), 951));
    let rows = settle(&mut tracker, &list);
    assert_eq!(pids(&rows), [202, 301, 502], "{rows:?}");
    let tail = row(&rows, 502);
    assert!(tail.ended && !tail.guessed && tail.tool == AiTool::Claude);
    let bash = row(&rows, 202);
    assert!(!bash.ended && bash.quiet);
    assert_eq!(bash.members.len(), 5);
    let agy = row(&rows, 301);
    assert!(!agy.ended && agy.quiet && agy.members.len() == 1);
    // 終端機分頁裡的：列出來，但標記起來（預設不選）。
    assert!(agy.terminal && !bash.terminal && !tail.terminal);
}

#[test]
fn a_connected_mcp_server_is_listed_only_after_the_conversation_ends() {
    let mut tracker = Tracker::default();
    let mut list = machine();
    assert!(!pids(&settle(&mut tracker, &list)).contains(&201));
    list.retain(|p| p.key.pid != 200);
    let rows = tracker.update(&list, NOW + 1000);
    assert!(row(&rows, 201).ended);
    assert!(row(&rows, 202).ended);
}

#[test]
fn work_resets_the_clock() {
    let list = |seconds: u64| {
        vec![
            proc(200, 1, "claude.exe", 40, ""),
            cpu(proc(202, 200, "bash.exe", 30, "bash -c build"), seconds),
        ]
    };
    let mut tracker = Tracker::default();
    assert_eq!(pids(&settle(&mut tracker, &list(5))), [202]);
    assert!(tracker.update(&list(500), NOW + 60_000).is_empty());
    assert!(tracker.update(&list(500), NOW + 120_000).is_empty());
    // 之後 6 小時都沒做事（每分鐘一次取樣）。
    let mut rows = Vec::new();
    for minute in 3..=(IDLE_MS / 60_000 + 2) {
        rows = tracker.update(&list(500), NOW + minute * 60_000);
    }
    assert_eq!(pids(&rows), [202]);
}

#[test]
fn started_late_only_explicit_traces_count() {
    let list = vec![
        proc(
            1,
            999,
            "bash.exe",
            10,
            r"bash -c source C:\Users\x\.claude\shell-snapshots\snapshot-bash-1.sh",
        ),
        proc(2, 998, "tail.exe", 10, "tail -f app.log"),
    ];
    let rows = Tracker::default().update(&list, NOW);
    assert_eq!(pids(&rows), [1]);
    assert!(rows[0].guessed && rows[0].ended);
}

#[test]
fn what_the_user_sees_and_services_are_never_listed() {
    let mut list = vec![
        proc(200, 1, "claude.exe", 40, ""),
        proc(201, 200, "bash.exe", 30, "bash -c work"),
        category(proc(202, 201, "notepad.exe", 30, ""), Category::App),
        proc(203, 202, "helper.exe", 30, ""),
        proc(204, 201, "sleep.exe", 30, ""),
    ];
    let mut tracker = Tracker::default();
    // 底下有使用者的視窗：整串不列，其他的照看。
    assert_eq!(pids(&settle(&mut tracker, &list)), [204]);
    list.retain(|p| p.key.pid != 200 && p.key.pid != 201);
    assert_eq!(pids(&tracker.update(&list, NOW + 1000)), [204]);
}

#[test]
fn listening_is_marked() {
    let mut server = proc(201, 200, "bash.exe", 10, "bash -c ./serve.sh");
    server.ports = Arc::from([8000u16]);
    let rows = settle(
        &mut Tracker::default(),
        &[proc(200, 1, "claude.exe", 40, ""), server],
    );
    assert!(rows[0].listening);
}

/// 在 `at` 才開的程式。
fn born_at(mut p: Process, at: u64) -> Process {
    p.key.created = (at + 11_644_473_600_000) * 10_000 + u64::from(p.key.pid);
    p
}

#[test]
fn an_old_shell_that_keeps_compiling_is_not_listed() {
    let mut tracker = Tracker::default();
    for step in 0..240u64 {
        let at = NOW + step * 5_000;
        let list = [
            proc(200, 1, "claude.exe", 40, ""),
            proc(202, 200, "bash.exe", 30, "bash -c cargo build"),
            born_at(
                cpu(proc(1000 + step as u32, 202, "rustc.exe", 0, ""), 2),
                at,
            ),
        ];
        assert!(tracker.update(&list, at).is_empty(), "step {step}");
    }
}

#[test]
fn a_loop_that_only_sleeps_is_listed_after_watching_it() {
    let mut tracker = Tracker::default();
    for step in 0..60u64 {
        let at = NOW + step * 20_000;
        let list = [
            proc(200, 1, "claude.exe", 40, ""),
            proc(202, 200, "bash.exe", 30, "bash -c until"),
            born_at(
                cpu(proc(1000 + step as u32, 202, "sleep.exe", 0, ""), 0),
                at,
            ),
        ];
        let rows = tracker.update(&list, at);
        assert_eq!(rows.len(), usize::from(step >= 30), "step {step}");
    }
}

#[test]
fn usage_across_a_sleep_gap_does_not_count() {
    let list = |seconds| {
        [
            proc(200, 1, "claude.exe", 40, ""),
            cpu(proc(202, 200, "bash.exe", 30, "bash -c x"), seconds),
        ]
    };
    let mut tracker = Tracker::default();
    assert_eq!(settle(&mut tracker, &list(1)).len(), 1);
    assert_eq!(tracker.update(&list(100), NOW + HOUR).len(), 1);
}

#[test]
fn a_connected_mcp_chain_is_not_listed() {
    const SERVER: &str =
        "node C:/x/node_modules/@modelcontextprotocol/server-filesystem/dist/index.js";
    let chain = |first: &str| {
        vec![
            proc(200, 1, "claude.exe", 40, ""),
            proc(201, 200, "cmd.exe", 30, first),
            proc(202, 201, "node.exe", 30, "node npx-cli.js"),
            proc(203, 202, "cmd.exe", 30, "cmd /d /s /c server"),
            proc(204, 203, "node.exe", 30, SERVER),
        ]
    };
    for first in [
        "cmd /c npx -y @modelcontextprotocol/server-filesystem",
        r"C:\Windows\system32\cmd.exe /d /s /c npx.cmd -y some-server",
    ] {
        let list = chain(first);
        assert!(settle(&mut Tracker::default(), &list).is_empty(), "{first}");
    }
    // 名字只在最底下：整串一樣不列。
    assert!(settle(&mut Tracker::default(), &chain("cmd /c start-it")).is_empty());
    for line in ["bash -c 'run mcp-server'", "cmd /c uvx some-tool"] {
        let list = [
            proc(200, 1, "claude.exe", 40, ""),
            proc(
                201,
                200,
                if line.starts_with("cmd") {
                    "cmd.exe"
                } else {
                    "bash.exe"
                },
                30,
                line,
            ),
        ];
        assert!(settle(&mut Tracker::default(), &list).is_empty(), "{line}");
    }
}

#[test]
fn terminals_in_ai_tools() {
    for line in [
        "pwsh",
        r#"pwsh.exe -noexit -command "try { . \"x/shellIntegration.ps1\" } catch {}""#,
    ] {
        let list = [
            category(proc(100, 1, "cursor.exe", 40, ""), Category::App),
            proc(300, 100, "pwsh.exe", 30, line),
            proc(301, 300, "conhost.exe", 30, ""),
        ];
        let mut tracker = Tracker::default();
        assert!(settle(&mut tracker, &list).is_empty(), "{line}");
        // AI 工具關掉之後留下的照列。
        let rows = tracker.update(&list[1..], NOW + 1000);
        assert!(rows[0].ended && !rows[0].terminal);
    }
}

#[test]
fn a_shell_running_a_script_is_not_a_terminal() {
    for (image, line, listed) in [
        (
            "cmd.exe",
            r#""C:\Windows\system32\cmd.exe" /K setup.bat"#,
            false,
        ),
        (
            "bash.exe",
            r#""C:\Program Files\Git\bin\bash.exe" --login -i"#,
            false,
        ),
        (
            "bash.exe",
            r#""C:\Program Files\Git\usr\bin\bash.exe" C:/x/wait.sh"#,
            true,
        ),
    ] {
        let list = [
            proc(200, 1, "claude.exe", 40, ""),
            proc(201, 200, image, 30, line),
        ];
        let rows = settle(&mut Tracker::default(), &list);
        assert_eq!(!rows.is_empty(), listed, "{line}");
        assert!(rows.iter().all(|row| !row.terminal), "{line}");
    }
}

#[test]
fn the_same_tool_relaunching_itself_stays_in_the_chain() {
    let list = [
        proc(200, 1, "claude.exe", 40, ""),
        proc(202, 200, "bash.exe", 30, "bash -c codex exec"),
        proc(
            203,
            202,
            "node.exe",
            30,
            "node x/@openai/codex/bin/codex.js",
        ),
        proc(204, 203, "codex.exe", 30, "codex exec"),
        proc(205, 204, "bash.exe", 30, "bash -c x"),
    ];
    let rows = settle(&mut Tracker::default(), &list);
    // 外面的 bash 只是殼：列裡面那個，子程式都收在同一串。
    assert_eq!(pids(&rows), [203], "{rows:?}");
    assert_eq!(rows[0].members.len(), 3);
}

#[test]
fn a_guessed_one_is_ended_only_when_that_tool_is_closed() {
    const LINE: &str = "bash -c source /c/x/.claude/shell-snapshots/s.sh";
    let orphan = |hours| proc(1, 999, "bash.exe", hours, LINE);
    let claude = category(proc(100, 2, "claude.exe", 40, ""), Category::App);
    // 上層斷掉、Claude 還開著、開不到 6 小時：不列。
    assert!(settle(&mut Tracker::default(), &[claude.clone(), orphan(1)]).is_empty());
    // 6 小時以上又沒動：很久沒動，寫「可能是」。
    let rows = settle(&mut Tracker::default(), &[claude, orphan(10)]);
    assert!(rows[0].guessed && !rows[0].ended && rows[0].quiet);
    // Claude 全關了：主程式已結束。
    let rows = Tracker::default().update(&[orphan(1)], NOW);
    assert!(rows[0].guessed && rows[0].ended);
}
