//! 「記錄者」用真的鎖、真的兩個行程：一次只有一個拿得到，放掉或當掉之後另一個接手，
//! 記到的秒數不多不少。

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use tm_app::demo::DemoSource;
use tm_core::cpu_record::{CpuKeeper, CpuRecord};
use tm_core::{Snapshot, Source};
use tm_win::recorder::Recorder;

const ROLE: &str = "TM_RECORDER_HOLDER";

/// 只有一個程序、累計 CPU 秒數是 `seconds` 的取樣。
fn sample(at_ms: u64, seconds: u64) -> Snapshot {
    let mut snapshot = DemoSource::new(50).snapshot(0);
    snapshot
        .processes
        .retain(|p| p.display_pid().is_some() && p.info.path.get().is_some());
    snapshot.processes.truncate(1);
    snapshot.processes[0].cpu_seconds = tm_core::Reading::Value(seconds);
    snapshot.at_ms = at_ms;
    snapshot
}

fn saved(file: &Path) -> Option<u64> {
    let path = sample(0, 0).processes[0].info.path.get().unwrap().clone();
    CpuRecord::load(file).0.seconds(&path)
}

/// 子行程：當記錄者記 30 秒，等父行程說可以了才放掉。
fn hold(folder: &Path) {
    let mut recorder = Recorder::new(folder);
    assert!(recorder.claim());
    let (mut keeper, _) = CpuKeeper::new(Some(folder.join("cpu-history.json")));
    keeper.sample(&sample(1000, 100), true);
    keeper.sample(&sample(2000, 130), true);
    println!("holding");
    std::io::stdout().flush().unwrap();
    std::io::stdin().read_line(&mut String::new()).unwrap();
    keeper.hand_over().unwrap();
    recorder.release();
}

/// 開一個握著角色的子行程。第二個值要留到它結束：先關掉的話它印結果時會失敗。
fn holder(folder: &Path) -> (Child, impl Sized) {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "two_processes_take_turns_recording",
            "--nocapture",
        ])
        .env(ROLE, folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let ready = lines.any(|line| line.unwrap().ends_with("holding"));
    assert!(ready, "子行程沒有拿到角色");
    (child, lines)
}

#[test]
fn two_processes_take_turns_recording() {
    if let Some(folder) = std::env::var_os(ROLE) {
        hold(Path::new(&folder));
        return;
    }
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/testdata")
        .join(format!("processes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let file = folder.join("cpu-history.json");

    let (mut child, output) = holder(&folder);
    let mut recorder = Recorder::new(&folder);
    assert!(!recorder.claim(), "別人握著還拿得到");
    let (mut keeper, _) = CpuKeeper::new(Some(file.clone()));
    keeper.sample(&sample(1500, 100), false);
    keeper.sample(&sample(2500, 135), false);
    child.stdin.take().unwrap().write_all(b"go\n").unwrap();
    assert!(child.wait().unwrap().success());
    drop(output);
    assert_eq!(saved(&file), Some(30));

    // 接手：第一筆只當基準，之後的 10 秒加上去。
    assert!(recorder.claim());
    keeper.sample(&sample(3000, 135), true);
    keeper.sample(&sample(4000, 145), true);
    keeper.hand_over().unwrap();
    recorder.release();
    assert_eq!(saved(&file), Some(40));

    // 握著的那個當掉（只結束自己開的這一個）：角色照樣放得出來。
    let (mut child, _output) = holder(&folder);
    assert!(!recorder.claim());
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(recorder.claim());
    // 同一個行程裡的第二個物件拿不到，放掉之後才拿得到。
    let mut other = Recorder::new(&folder);
    assert!(!other.claim());
    recorder.release();
    assert!(other.claim());
    let _ = std::fs::remove_dir_all(&folder);
}
