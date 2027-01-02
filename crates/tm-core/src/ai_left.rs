//! 「AI 留下的」：AI 工具開出來、主程式已結束或很久沒動的背景程式。純判斷，不碰 Windows。
//!
//! 用法：每次取樣把整份程式清單交給 [`Tracker::update`]。它記住每個程式「誰開的」
//! （認 PID＋建立時間），上層結束後紀錄還在。

use std::collections::{HashMap, HashSet};

use crate::action::is_system_critical;
use crate::model::{Category, Process, ProcessKey, ProcessKind};
use crate::reading::Reading;

/// 多久幾乎沒做事算「很久沒動」。
pub const IDLE_MS: u64 = 6 * 60 * 60 * 1000;
/// 「幾乎沒用處理器」：6 小時內整串用掉的處理器秒數不超過這麼多（單一核心的 1%）。
pub const IDLE_CPU_SECONDS: u64 = 216;
/// 「也沒讀寫」：6 小時內整串讀寫不超過這麼多。
pub const IDLE_IO_BYTES: u64 = 100 * 1024 * 1024;
/// 兩次取樣隔超過這麼久（睡眠、暫停）：中間沒看到的時間不算閒置。
const GAP_MS: u64 = 5 * 60 * 1000;
/// 用開啟以來的平均推斷之前，自己先看它安靜這麼久。
pub const WATCH_MS: u64 = 10 * 60 * 1000;
/// 這 [`WATCH_MS`] 內整串用超過這麼多就算在動（處理器以 100 奈秒為單位、讀寫位元組）。
const WATCH_CPU: u64 = 20 * SECOND;
const WATCH_IO: u64 = 20 * 1024 * 1024;
/// 一秒有幾個 100 奈秒。
const SECOND: u64 = 10_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiTool {
    Claude,
    Codex,
    Antigravity,
    Gemini,
    Cursor,
}

impl AiTool {
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity",
            Self::Gemini => "Gemini",
            Self::Cursor => "Cursor",
        }
    }
}

/// 清單上的一列：一整串程式，以最上面那一個代表。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiLeft {
    pub key: ProcessKey,
    pub tool: AiTool,
    /// 沒看到當初是誰開的，只憑命令列的痕跡：寫「可能是」。
    pub guessed: bool,
    /// 主程式已結束；`false` 是「很久沒動」。
    pub ended: bool,
    /// 有在接受連線：可能是要留著的，預設不勾。
    pub listening: bool,
    /// 在 AI 工具的互動式終端機裡：可能是使用者自己開的，預設不勾。
    pub terminal: bool,
    /// 最近 6 小時幾乎沒做事。
    pub quiet: bool,
    /// 跑了多久。
    pub age_ms: u64,
    /// 整串的記憶體（位元組）。
    pub memory: u64,
    /// 整串（含自己，自己排第一）。
    pub members: Vec<ProcessKey>,
}

/// 執行檔名是不是其中一個（不分大小寫，不配置記憶體）。
fn named(process: &Process, names: &[&str]) -> bool {
    names
        .iter()
        .any(|name| process.info.image.eq_ignore_ascii_case(name))
}

fn command(process: &Process) -> String {
    process
        .info
        .command_line
        .get()
        .map(|c| c.to_lowercase().replace('\\', "/"))
        .unwrap_or_default()
}

/// 這個程式本身是不是 AI 工具。
pub fn tool_of(process: &Process) -> Option<AiTool> {
    let by_name: &[(&str, AiTool)] = &[
        ("claude.exe", AiTool::Claude),
        ("codex.exe", AiTool::Codex),
        ("chatgpt.exe", AiTool::Codex),
        ("agy.exe", AiTool::Antigravity),
        ("antigravity.exe", AiTool::Antigravity),
        ("gemini.exe", AiTool::Gemini),
        ("cursor.exe", AiTool::Cursor),
        ("cursor-agent.exe", AiTool::Cursor),
    ];
    if let Some(&(_, tool)) = by_name.iter().find(|(name, _)| named(process, &[name])) {
        return Some(tool);
    }
    if !named(process, &["node.exe", "bun.exe"]) {
        return None;
    }
    let line = command(process);
    [
        ("@anthropic-ai/claude-code/", AiTool::Claude),
        ("@openai/codex/", AiTool::Codex),
        ("@google/gemini-cli/", AiTool::Gemini),
    ]
    .into_iter()
    .find(|(mark, _)| line.contains(mark))
    .map(|(_, tool)| tool)
}

/// 命令列裡明確指向某個 AI 工具的痕跡。
fn trace(line: &str) -> Option<AiTool> {
    [
        (".claude/shell-snapshots/", AiTool::Claude),
        ("/temp/claude/", AiTool::Claude),
        ("/tmp/claude-", AiTool::Claude),
        (".codex/shell_snapshots/", AiTool::Codex),
        (".codex/tmp/", AiTool::Codex),
        (".gemini/antigravity", AiTool::Antigravity),
    ]
    .into_iter()
    .find(|(mark, _)| line.contains(mark))
    .map(|(_, tool)| tool)
}

fn is_shell(process: &Process) -> bool {
    named(
        process,
        &[
            "cmd.exe",
            "powershell.exe",
            "pwsh.exe",
            "bash.exe",
            "sh.exe",
            "zsh.exe",
        ],
    )
}

fn is_console_host(process: &Process) -> bool {
    named(process, &["conhost.exe"])
}

/// 命令列去掉最前面的程式路徑。
fn arguments(line: &str) -> &str {
    let line = line.trim_start();
    match line.strip_prefix('"') {
        Some(rest) => rest.split_once('"').map_or("", |(_, rest)| rest),
        None => line
            .split_once(char::is_whitespace)
            .map_or("", |(_, rest)| rest),
    }
}

/// 殼開起來等人打字（不是叫它跑一段指令或腳本）。
fn interactive(process: &Process, line: &str) -> bool {
    if !is_shell(process) {
        return false;
    }
    // Cursor、Antigravity 的 PowerShell 分頁用 `-noexit -command` 載入殼層整合，仍是互動的。
    if line.contains("shellintegration") {
        return true;
    }
    let posix = named(process, &["bash.exe", "sh.exe", "zsh.exe"]);
    let cmd = named(process, &["cmd.exe"]);
    !arguments(line).split_whitespace().any(|word| {
        matches!(word, "-c" | "-command" | "-file" | "-encodedcommand")
            // `bash -lc`
            || posix && word.len() <= 4 && word.starts_with('-') && word.contains('c')
            // `bash build.sh`
            || posix && !word.starts_with('-')
            // `cmd /d/s/c`；`/k` 跑完留著等人打字，仍是互動的。
            || cmd && word.starts_with('/') && word.contains("/c")
    })
}

/// `cmd /c npx …` 這種啟動套件的形狀（MCP 伺服器常見）。
fn package_launcher(process: &Process, line: &str) -> bool {
    if !named(process, &["cmd.exe"]) {
        return false;
    }
    let mut words = line.split_whitespace();
    if !words.any(|word| word.starts_with('/') && word.ends_with("/c")) {
        return false;
    }
    words.next().is_some_and(|word| {
        let word = word.trim_matches('"');
        let name = word.rsplit('/').next().unwrap_or(word);
        matches!(name.split('.').next(), Some("npx" | "uvx" | "bunx"))
    })
}

/// 從名稱與命令列看得出的事；不會變，記住就不用每次重比。
#[derive(Clone, Copy, Debug)]
struct Facts {
    tool: Option<AiTool>,
    trace: Option<AiTool>,
    mcp: bool,
    interactive: bool,
    launcher: bool,
}

fn facts(process: &Process) -> Facts {
    let line = command(process);
    let mentions = |text: &str| text.contains("mcp") || text.contains("modelcontextprotocol");
    Facts {
        tool: tool_of(process),
        trace: trace(&line),
        mcp: mentions(&line) || mentions(&process.info.image.to_ascii_lowercase()),
        interactive: interactive(process, &line),
        launcher: package_launcher(process, &line),
    }
}

/// 使用者自己看得到、或系統的程式：不列，它開出來的也不算 AI 開的。
fn not_leftover(process: &Process) -> bool {
    let info = &process.info;
    info.kind != ProcessKind::Normal
        || info.category != Category::Background
        || !process.services.is_empty()
        || is_system_critical(info)
}

#[derive(Clone, Copy, Debug)]
struct Origin {
    tool: AiTool,
    /// 開它的那個 AI 工具（那次對話）；`None` 是從痕跡猜的。
    opener: Option<ProcessKey>,
}

#[derive(Clone, Copy, Debug)]
struct Activity {
    /// 從這時起幾乎沒做事。
    quiet_since: u64,
    window_start: u64,
    cpu: u64,
    io: u64,
    /// 最近 [`WATCH_MS`] 這一段。
    recent_start: u64,
    recent_cpu: u64,
    recent_io: u64,
    /// 看到它做過事：不能再用開啟以來的平均推斷。
    was_busy: bool,
}

impl Activity {
    fn since(at_ms: u64, was_busy: bool) -> Self {
        Self {
            quiet_since: at_ms,
            window_start: at_ms,
            cpu: 0,
            io: 0,
            recent_start: at_ms,
            recent_cpu: 0,
            recent_io: 0,
            was_busy,
        }
    }
}

#[derive(Debug, Default)]
pub struct Tracker {
    origins: HashMap<ProcessKey, Origin>,
    facts: HashMap<ProcessKey, Facts>,
    /// 上次取樣每個程式的累計用量（處理器 100 奈秒、讀寫位元組）。
    totals: HashMap<ProcessKey, (u64, u64)>,
    activity: HashMap<ProcessKey, Activity>,
    last_ms: u64,
}

fn used(process: &Process) -> (u64, u64) {
    let c = &process.counters;
    let whole = || process.cpu_seconds.get().copied().unwrap_or(0) * SECOND;
    (
        c.cpu_100ns.get().copied().unwrap_or_else(whole),
        c.io_read_bytes.get().copied().unwrap_or(0) + c.io_write_bytes.get().copied().unwrap_or(0),
    )
}

/// 建立時間（FILETIME）到 `at_ms`（Unix 毫秒）過了多久。
fn age_ms(key: ProcessKey, at_ms: u64) -> u64 {
    let now = at_ms.saturating_add(11_644_473_600_000);
    now.saturating_sub(key.created / 10_000)
}

impl Tracker {
    pub fn update(&mut self, processes: &[Process], at_ms: u64) -> Vec<AiLeft> {
        let parent = crate::rows::parents(processes);
        let mut children = vec![Vec::new(); processes.len()];
        for (i, p) in parent.iter().enumerate() {
            if let Some(p) = *p {
                children[p].push(i);
            }
        }
        let mut known = HashMap::with_capacity(processes.len());
        let facts: Vec<Facts> = processes
            .iter()
            .map(|p| {
                let found = self.facts.get(&p.key).copied().unwrap_or_else(|| facts(p));
                // 命令列還沒讀到的下次再看。
                if !matches!(p.info.command_line, Reading::Loading) {
                    known.insert(p.key, found);
                }
                found
            })
            .collect();
        self.facts = known;
        let tools: Vec<Option<AiTool>> = facts.iter().map(|f| f.tool).collect();

        // 由上往下傳「誰開的」。
        let mut origins: Vec<Option<Origin>> = vec![None; processes.len()];
        // 使用者的程式底下：不算 AI 開的。
        let mut cut = vec![false; processes.len()];
        // 是留下來的候選：有人開它，而且不是那個 AI 工具自己
        // （跟上層同一個工具的子程式算同一串）。
        let mut candidate = vec![false; processes.len()];
        let mut stack: Vec<usize> = (0..processes.len())
            .filter(|&i| parent[i].is_none())
            .collect();
        while let Some(i) = stack.pop() {
            let process = &processes[i];
            let own = match parent[i] {
                Some(p) if tools[p].is_some() => Some(Origin {
                    tool: tools[p].expect("checked"),
                    opener: Some(processes[p].key),
                }),
                Some(p) if cut[p] => {
                    cut[i] = true;
                    None
                }
                Some(p) => origins[p].or_else(|| self.origins.get(&process.key).copied()),
                None => self.origins.get(&process.key).copied(),
            };
            if tools[i].is_none() && not_leftover(process) {
                cut[i] = true;
            } else if !cut[i] {
                origins[i] =
                    own.or_else(|| facts[i].trace.map(|tool| Origin { tool, opener: None }));
            }
            candidate[i] = origins[i].is_some_and(|o| {
                tools[i] != Some(o.tool)
                    || parent[i].is_some_and(|p| candidate[p] && tools[p] == tools[i])
            });
            stack.extend(&children[i]);
        }

        let index: HashMap<ProcessKey, usize> = processes
            .iter()
            .enumerate()
            .map(|(i, p)| (p.key, i))
            .collect();
        let first = self.last_ms == 0;
        let gap = at_ms.saturating_sub(self.last_ms);
        let delta: Vec<(u64, u64)> = processes
            .iter()
            .map(|p| {
                let now = used(p);
                match self.totals.get(&p.key) {
                    Some(&was) => (now.0.saturating_sub(was.0), now.1.saturating_sub(was.1)),
                    // 上次取樣之後才開的：用掉的全算；第一次取樣不知道何時用的。
                    None if !first && age_ms(p.key, at_ms) <= gap + 1000 => now,
                    None => (0, 0),
                }
            })
            .collect();

        let mut found = Vec::new();
        let mut seen = HashSet::new();
        let mut roots: Vec<usize> = (0..processes.len())
            .filter(|&i| candidate[i] && !parent[i].is_some_and(|p| candidate[p]))
            .collect();
        while let Some(root) = roots.pop() {
            let mut members = vec![root];
            let mut at = 0;
            let mut mixed = false;
            while at < members.len() {
                for &child in &children[members[at]] {
                    if candidate[child] {
                        members.push(child);
                    } else {
                        mixed = true;
                    }
                }
                at += 1;
            }
            // 底下有不能動的（使用者的視窗之類）：整串不列，往下一層看。
            if mixed || is_console_host(&processes[root]) {
                roots.extend(children[root].iter().copied().filter(|&c| candidate[c]));
                continue;
            }
            let origin = origins[root].expect("candidate has an origin");
            let opener_alive = origin.opener.is_some_and(|k| index.contains_key(&k));
            let ended = match origin.opener {
                Some(_) => !opener_alive,
                // 沒看到是誰開的：上層常常只是換了行程（Git Bash），
                // 同一種工具還開著就不能說主程式已結束。
                None => parent[root].is_none() && !tools.contains(&Some(origin.tool)),
            };
            let mut terminal = false;
            if opener_alive {
                // AI 工具自己直接開的非命令列程式是它的零件；MCP 伺服器還連著。
                let direct = parent[root].map(|p| processes[p].key) == origin.opener;
                let own_part = direct && !is_shell(&processes[root]);
                let mcp = direct && facts[root].launcher || members.iter().any(|&m| facts[m].mcp);
                if own_part || mcp {
                    continue;
                }
                // 終端機分頁：裡面沒有跑很久的程式就是空的，不列。
                terminal = direct && facts[root].interactive;
                if terminal
                    && !members.iter().any(|&m| {
                        let p = &processes[m];
                        !is_shell(p) && !is_console_host(p) && age_ms(p.key, at_ms) >= IDLE_MS
                    })
                {
                    continue;
                }
            }

            // 終端機裡開著一個長時間的程式：列那個程式，不列外面的殼。
            let mut shown = root;
            loop {
                let mut inside = children[shown]
                    .iter()
                    .copied()
                    .filter(|&c| !is_console_host(&processes[c]));
                match (inside.next(), inside.next()) {
                    (Some(only), None)
                        if is_shell(&processes[shown])
                            && !is_shell(&processes[only])
                            && age_ms(processes[only].key, at_ms) >= IDLE_MS =>
                    {
                        shown = only;
                    }
                    _ => break,
                }
            }
            if shown != root {
                members = vec![shown];
                let mut at = 0;
                while at < members.len() {
                    members.extend(children[members[at]].iter().copied());
                    at += 1;
                }
            }

            let key = processes[shown].key;
            let age = age_ms(key, at_ms);
            let (cpu, io) = members
                .iter()
                .fold((0, 0), |sum, &m| (sum.0 + delta[m].0, sum.1 + delta[m].1));
            let activity = self
                .activity
                .entry(key)
                .or_insert_with(|| Activity::since(at_ms, false));
            // 睡眠、螢幕關著：中間沒看到的時間不算閒置，那一筆用量也不算。
            let asleep = gap > GAP_MS && !first;
            let (cpu, io) = if asleep { (0, 0) } else { (cpu, io) };
            if asleep {
                activity.quiet_since = (activity.quiet_since + gap).min(at_ms);
                activity.recent_start = (activity.recent_start + gap).min(at_ms);
            }
            if at_ms.saturating_sub(activity.window_start) >= IDLE_MS {
                (activity.window_start, activity.cpu, activity.io) = (at_ms, 0, 0);
            }
            if at_ms.saturating_sub(activity.recent_start) >= WATCH_MS {
                (
                    activity.recent_start,
                    activity.recent_cpu,
                    activity.recent_io,
                ) = (at_ms, 0, 0);
            }
            activity.cpu += cpu;
            activity.io += io;
            activity.recent_cpu += cpu;
            activity.recent_io += io;
            if activity.cpu > IDLE_CPU_SECONDS * SECOND
                || activity.io > IDLE_IO_BYTES
                || activity.recent_cpu > WATCH_CPU
                || activity.recent_io > WATCH_IO
            {
                *activity = Activity::since(at_ms, true);
            }
            // 開超過 6 小時、從開啟以來的平均就低於門檻：不必等 TM 看滿 6 小時。
            let (total_cpu, total_io) = members.iter().fold((0u64, 0u64), |sum, &m| {
                let (cpu, io) = used(&processes[m]);
                (sum.0 + cpu, sum.1 + io)
            });
            let low_average = age >= IDLE_MS
                && u128::from(total_cpu) * u128::from(IDLE_MS)
                    <= u128::from(IDLE_CPU_SECONDS * SECOND) * u128::from(age)
                && u128::from(total_io) * u128::from(IDLE_MS)
                    <= u128::from(IDLE_IO_BYTES) * u128::from(age);
            let watched = at_ms.saturating_sub(activity.quiet_since);
            let quiet =
                watched >= IDLE_MS || (low_average && !activity.was_busy && watched >= WATCH_MS);
            seen.insert(key);
            if !ended && !quiet {
                continue;
            }
            found.push(AiLeft {
                key,
                tool: origin.tool,
                guessed: origin.opener.is_none(),
                ended,
                listening: members.iter().any(|&m| !processes[m].ports.is_empty()),
                terminal,
                quiet,
                age_ms: age,
                memory: members
                    .iter()
                    .filter_map(|&m| processes[m].memory.get())
                    .sum(),
                members: members.iter().map(|&m| processes[m].key).collect(),
            });
        }

        self.origins = processes
            .iter()
            .zip(&origins)
            .filter_map(|(p, o)| o.map(|o| (p.key, o)))
            .collect();
        self.totals = processes.iter().map(|p| (p.key, used(p))).collect();
        self.activity.retain(|key, _| seen.contains(key));
        self.last_ms = at_ms;
        found.sort_by_key(|row| (std::cmp::Reverse(row.memory), row.key));
        found
    }
}

#[cfg(test)]
#[path = "ai_left_tests.rs"]
mod tests;
