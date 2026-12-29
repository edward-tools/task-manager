//! 只對這支測試自己開的假程式做傾印，寫在暫存資料夾、測完刪掉。
#![cfg(windows)]

#[path = "../../tm-admin/tests/pe/mod.rs"]
mod pe;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use tm_core::action::*;
use tm_core::dump_exit;
use tm_core::{ProcessKey, Source};
use tm_win::actions::WinActions;
use tm_win::actions::platform::WindowsPlatform;
use tm_win::actions::state::SharedState;
use tm_win::admin::{AdminClient, PlainLauncher};

const EXE: &str = env!("CARGO_BIN_EXE_tm-dump");

#[test]
fn role_sleep() {
    if std::env::var_os("TM_SLEEP").is_some() {
        std::thread::sleep(Duration::from_secs(60));
    }
}

struct Fake(Child, ProcessKey);

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn sleeper() -> Fake {
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["role_sleep", "--exact"])
        .env("TM_SLEEP", "1")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let key = tm_win::WinSource::new()
        .snapshot(0)
        .processes
        .iter()
        .find(|p| p.key.pid == child.id())
        .map(|p| p.key)
        .unwrap();
    Fake(child, key)
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("tm-dump-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn actions() -> WinActions {
    WinActions::with(
        Arc::new(WindowsPlatform::default()),
        AdminClient::new(Box::new(PlainLauncher(PathBuf::from("不存在.exe")))),
        SharedState::new(None),
        PathBuf::from(EXE),
    )
}

fn run(key: ProcessKey, out: &Path) -> i32 {
    Command::new(EXE)
        .args(["--pid", &key.pid.to_string()])
        .args(["--created", &key.created.to_string()])
        .arg("--out")
        .arg(out)
        .status()
        .unwrap()
        .code()
        .unwrap()
}

#[test]
fn writes_a_dump_of_the_chosen_process_with_progress() {
    let folder = folder("ok");
    let fake = sleeper();
    let path = folder.join("a.DMP").to_string_lossy().into_owned();
    let mut job = actions().dump(fake.1, path.clone());
    let done = job
        .result
        .wait_timeout(Duration::from_secs(60))
        .expect("沒寫完");
    let Ok(Done::Dumped { bytes, .. }) = done else {
        panic!("{done:?}");
    };
    let data = std::fs::read(&path).unwrap();
    assert_eq!(data.len() as u64, bytes);
    assert_eq!(&data[..4], b"MDMP");
    assert!(job.estimate.load(std::sync::atomic::Ordering::Relaxed) > 1);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn refuses_a_reused_pid_and_never_overwrites() {
    let folder = folder("refuse");
    let fake = sleeper();
    let out = folder.join("b.DMP");
    let stale = ProcessKey {
        created: fake.1.created + 1,
        ..fake.1
    };
    assert_eq!(run(stale, &out), dump_exit::REPLACED);
    assert!(!out.exists());
    std::fs::write(&out, b"mine").unwrap();
    assert_eq!(run(fake.1, &out), dump_exit::EXISTS);
    let again = actions().dump(fake.1, out.to_string_lossy().into_owned());
    assert!(matches!(again.result.wait(), Err(ActionError::Failed(_))));
    assert_eq!(std::fs::read(&out).unwrap(), b"mine");
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn running_out_of_space_removes_the_partial_file() {
    let folder = folder("full");
    let out = folder.join("c.DMP");
    let failed = tm_dump::write_new(&out, |mut file| {
        std::io::Write::write_all(&mut file, b"half").unwrap();
        Err(windows::Win32::Foundation::ERROR_DISK_FULL
            .to_hresult()
            .into())
    });
    assert_eq!(failed.unwrap_err().code, dump_exit::DISK_FULL);
    assert!(!out.exists());
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn cancelling_removes_the_partial_file() {
    let folder = folder("cancel");
    let fake = sleeper();
    let path = folder.join("d.DMP").to_string_lossy().into_owned();
    let job = actions().dump(fake.1, path.clone());
    job.cancel();
    assert_eq!(job.result.wait(), Err(ActionError::Cancelled));
    assert!(!Path::new(&path).exists());
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn has_manifest_version_information_and_is_the_only_one_that_dumps() {
    pe::check_resources(EXE, "tm-dump.exe");
    let names = pe::imports(&std::fs::read(EXE).unwrap());
    assert!(names.iter().any(|n| n == "MiniDumpWriteDump"));
    for name in &pe::FORBIDDEN[1..] {
        assert!(!names.iter().any(|n| n == name), "匯入了 {name}");
    }
}
