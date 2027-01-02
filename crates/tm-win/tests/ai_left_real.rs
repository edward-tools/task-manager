//! 「AI 留下的」用真正的取樣實測（只動測試自己開的程式），以及花的時間與記憶體。
//! `cargo test -p tm-win --test ai_left_real -- --ignored --nocapture --test-threads=1`

use std::alloc::{GlobalAlloc, Layout, System};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};

use tm_core::action::{Action, ActionError, Actions, Done};
use tm_core::ai_left::Tracker;
use tm_core::{ProcessKey, Snapshot, Source};
use tm_win::WinSource;
use tm_win::actions::WinActions;

/// 目前配置中的位元組。
static LIVE: AtomicIsize = AtomicIsize::new(0);

struct Counting;

// SAFETY: 原樣轉給系統配置器，只多記大小。
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LIVE.fetch_add(layout.size() as isize, Ordering::Relaxed);
        // SAFETY: 呼叫端的保證原樣傳下去。
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size() as isize, Ordering::Relaxed);
        // SAFETY: 同上。
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// 取樣到符合為止。
fn until(source: &mut WinSource, ready: impl Fn(&Snapshot) -> bool) -> Snapshot {
    let began = Instant::now();
    loop {
        let snapshot = source.snapshot(now_ms());
        if ready(&snapshot) {
            return snapshot;
        }
        assert!(began.elapsed() < Duration::from_secs(20), "等不到");
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// 假的 AI 工具：開一個只會 sleep 的 bash 迴圈（最多 3 分鐘），收到一行就自己結束。
const FAKE: &str = r#"
use std::process::{Command, Stdio};
fn main() {
    let child = Command::new(r"C:\Program Files\Git\usr\bin\bash.exe")
        .args(["-c", "i=0; while [ $i -lt 180 ]; do /usr/bin/sleep 1; i=$((i+1)); done"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    println!("{}", child.id());
    std::io::stdin().read_line(&mut String::new()).unwrap();
}
"#;

fn build_fake() -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("ai-left");
    std::fs::create_dir_all(&folder).unwrap();
    let source = folder.join("fake.rs");
    std::fs::write(&source, FAKE).unwrap();
    let exe = folder.join("claude.exe");
    let built = Command::new("rustc")
        .arg("--edition=2024")
        .arg("-o")
        .arg(&exe)
        .arg(&source)
        .status()
        .unwrap();
    assert!(built.success());
    exe
}

struct Own(Child);

impl Drop for Own {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "實測：要有 Git 的 bash"]
fn what_a_fake_tool_leaves_is_listed_and_ended() {
    let mut claude = Own(Command::new(build_fake())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap());
    let mut line = String::new();
    BufReader::new(claude.0.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let bash: u32 = line.trim().parse().unwrap();

    let mut source = WinSource::new();
    until(&mut source, |s| {
        s.processes.iter().any(|p| p.key.pid == bash)
    });
    std::thread::sleep(Duration::from_secs(3));
    let alive = source.snapshot(now_ms());
    let ours = |s: &Snapshot| {
        s.ai_left
            .iter()
            .find(|row| row.members.iter().any(|k| k.pid == bash))
            .cloned()
    };
    assert!(ours(&alive).is_none(), "工具還在、迴圈剛開始：不列");

    writeln!(claude.0.stdin.as_mut().unwrap(), "go").unwrap();
    claude.0.wait().unwrap();
    let left = until(&mut source, |s| ours(s).is_some());
    let row = ours(&left).unwrap();
    assert!(row.ended && !row.guessed && !row.terminal);
    assert_eq!(row.key.pid, bash);
    let names: Vec<(u32, String)> = row
        .members
        .iter()
        .filter_map(|k| left.processes.iter().find(|p| p.key == *k))
        .map(|p| (p.key.pid, p.info.image.to_string()))
        .collect();
    println!(
        "列出：{} ended={} {names:?}（全部 {} 列）",
        row.tool.name(),
        row.ended,
        left.ai_left.len()
    );
    for other in left.ai_left.iter().filter(|r| r.key != row.key) {
        let names: Vec<(u32, String, Option<u32>)> = other
            .members
            .iter()
            .filter_map(|k| left.processes.iter().find(|p| p.key == *k))
            .map(|p| (p.key.pid, p.info.image.to_string(), p.info.parent_pid))
            .collect();
        println!(
            "另一列（不動它）：{} ended={} guessed={} 小時={:.1} {names:?}",
            other.tool.name(),
            other.ended,
            other.guessed,
            other.age_ms as f64 / 3_600_000.0
        );
    }
    assert!(
        names.iter().all(|(_, image)| {
            ["bash.exe", "sleep.exe", "conhost.exe"].contains(&image.as_str())
        })
    );

    // 清單的結束動作：列出來的逐一結束，自己先結束的略過。
    let actions = WinActions::new();
    for &key in &row.members {
        let result = actions.perform(Action::EndProcess { key }).wait();
        println!("結束 {}：{result:?}", key.pid);
        assert!(matches!(
            result,
            Ok(Done::Ok) | Err(ActionError::Gone | ActionError::Replaced)
        ));
    }
    std::thread::sleep(Duration::from_secs(2));
    let after = source.snapshot(now_ms());
    let still: Vec<ProcessKey> = after
        .processes
        .iter()
        .map(|p| p.key)
        .filter(|k| row.members.contains(k))
        .collect();
    assert!(still.is_empty(), "{still:?}");
    assert!(ours(&after).is_none());
    // 這串之外的沒被動到：測試自己與它的上層還在。
    let me = std::process::id();
    assert!(after.processes.iter().any(|p| p.key.pid == me));
}

#[test]
#[ignore = "量時間與記憶體"]
fn tracker_cost_on_this_pc() {
    let mut source = WinSource::new();
    until(&mut source, |s| s.perf.cpu.total.get().is_some());
    std::thread::sleep(Duration::from_secs(5));
    let processes = source.snapshot(now_ms()).processes;
    drop(source);
    std::thread::sleep(Duration::from_secs(1));

    let before = LIVE.load(Ordering::Relaxed);
    let mut tracker = Tracker::default();
    let start = now_ms();
    let first = Instant::now();
    drop(tracker.update(&processes, start));
    let first = first.elapsed();
    let rest = Instant::now();
    for step in 1..=200 {
        drop(tracker.update(&processes, start + step * 2_000));
    }
    println!(
        "{} 個程式：第一次 {:?}，之後平均 {:?}，常駐多用 {} KB",
        processes.len(),
        first,
        rest.elapsed() / 200,
        (LIVE.load(Ordering::Relaxed) - before) / 1024
    );
}
