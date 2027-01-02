//! 找檔案總管與把檔案交給它。只用自己蓋了版本資訊的假 `fm.exe`。
#![cfg(all(windows, target_arch = "x86_64"))]

use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use tm_core::action::{Action, Actions, Target};
use tm_win::actions::WinActions;
use tm_win::peer::{
    file_manager_arguments, file_manager_candidates, running_programs, usable_file_manager,
};
use windows::Win32::System::LibraryLoader::{
    BeginUpdateResourceW, EndUpdateResourceW, UpdateResourceW,
};
use windows::core::PCWSTR;

const FM: &str = "檔案總管 FM";

fn fake() -> PathBuf {
    // 跑測試時 cargo 會一起編範例，放在 target\debug\examples。
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).parent().unwrap();
    target.join("debug").join("examples").join("fake-fm.exe")
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// 版本資訊的一個節點：標頭、名稱、值、子節點，各自對齊 4 位元組。
fn node(key: &str, kind: u16, value: &[u8], value_length: u16, children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0u8; 2];
    out.extend(value_length.to_le_bytes());
    out.extend(kind.to_le_bytes());
    out.extend(wide(key).into_iter().flat_map(u16::to_le_bytes));
    out.resize(out.len().next_multiple_of(4), 0);
    out.extend(value);
    for child in children {
        out.resize(out.len().next_multiple_of(4), 0);
        out.extend(child);
    }
    let length = (out.len() as u16).to_le_bytes();
    out[..2].copy_from_slice(&length);
    out
}

fn version_block(product: &str, (major, minor, patch): (u16, u16, u16)) -> Vec<u8> {
    let ms = (u32::from(major) << 16) | u32::from(minor);
    let ls = u32::from(patch) << 16;
    let fixed: Vec<u8> = [
        0xFEEF_04BD,
        0x0001_0000,
        ms,
        ls,
        ms,
        ls,
        0x3F,
        0,
        4,
        1,
        0,
        0,
        0,
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect();
    let value: Vec<u8> = wide(product)
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect();
    let text = node("ProductName", 1, &value, (value.len() / 2) as u16, &[]);
    let table = node("040404b0", 1, &[], 0, &[text]);
    let strings = node("StringFileInfo", 1, &[], 0, &[table]);
    let translation = node("Translation", 0, &[0x04, 0x04, 0xB0, 0x04], 4, &[]);
    let variables = node("VarFileInfo", 1, &[], 0, &[translation]);
    node(
        "VS_VERSION_INFO",
        0,
        &fixed,
        fixed.len() as u16,
        &[strings, variables],
    )
}

/// 在 `folder` 放一份蓋了版本資訊的假程式。
fn program(folder: &Path, product: &str, version: (u16, u16, u16)) -> PathBuf {
    std::fs::create_dir_all(folder).unwrap();
    let file = folder.join("fm.exe");
    std::fs::copy(fake(), &file).unwrap();
    let name: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    let block = version_block(product, version);
    // SAFETY: name 以 0 結尾；block 在呼叫期間有效。型別 16 是版本資訊、名稱 1。
    unsafe {
        let update = BeginUpdateResourceW(PCWSTR(name.as_ptr()), false).unwrap();
        UpdateResourceW(
            update,
            PCWSTR(std::ptr::without_provenance(16)),
            PCWSTR(std::ptr::without_provenance(1)),
            0x0404,
            Some(block.as_ptr().cast()),
            block.len() as u32,
        )
        .unwrap();
        EndUpdateResourceW(update, false).unwrap();
    }
    file
}

fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/testdata")
        .join(format!("peer-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

/// 假程式寫下的參數；寫完就刪掉，下一次重新寫。
fn received(program: &Path) -> Vec<String> {
    let args = program.with_extension("args");
    let start = Instant::now();
    loop {
        if let Ok(text) = std::fs::read_to_string(&args) {
            std::fs::remove_file(&args).unwrap();
            return text.lines().map(str::to_owned).collect();
        }
        assert!(start.elapsed() < Duration::from_secs(20), "沒收到參數");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn only_a_new_enough_file_manager_counts() {
    let root = folder("versions");
    let old = program(&root.join("old"), FM, (1, 5, 2));
    let other = program(&root.join("other"), "別的程式", (9, 0, 0));
    let plain = root.join("fm.exe");
    std::fs::copy(fake(), &plain).unwrap();
    let good = program(&root.join("中 文 & %TEMP%"), FM, (1, 6, 0));
    let newer = program(&root.join("newer"), FM, (2, 0, 0));
    let missing = root.join("none").join("fm.exe");

    let rejected = [missing, old, other, plain];
    assert_eq!(usable_file_manager(rejected.clone()), None);
    let mut all = rejected.to_vec();
    all.push(good.clone());
    all.push(newer.clone());
    assert_eq!(usable_file_manager(all), Some(good));
    assert_eq!(usable_file_manager([newer.clone()]), Some(newer));
}

#[test]
fn both_program_names_are_looked_for_and_the_new_one_comes_first() {
    let root = folder("names");
    let local = root.join("local");
    let installed = local.join("Programs").join("FileManagerFm");
    // 每一輪找一次：回傳合用的那一個。
    let find = |running: &[&PathBuf]| {
        usable_file_manager(file_manager_candidates(
            |name| {
                running
                    .iter()
                    .filter(|p| p.file_name().is_some_and(|n| n == name))
                    .map(|p| (*p).clone())
                    .collect()
            },
            Some(local.clone()),
        ))
    };
    let named = |folder: &Path, name: &str| {
        let file = program(folder, FM, (1, 8, 1));
        let renamed = folder.join(name);
        std::fs::rename(file, &renamed).unwrap();
        renamed
    };
    assert_eq!(find(&[]), None);
    let installed_old = named(&installed, "fm.exe");
    assert_eq!(find(&[]), Some(installed_old.clone()));
    let installed_new = named(&installed, "FileManagerFm.exe");
    let installed_old = named(&installed, "fm.exe");
    assert_eq!(find(&[]), Some(installed_new));
    // 正在執行的比安裝位置的先。
    let running_old = named(&root.join("a"), "fm.exe");
    assert_eq!(find(&[&running_old]), Some(running_old.clone()));
    let running_new = named(&root.join("b"), "FileManagerFm.exe");
    assert_eq!(find(&[&running_old, &running_new]), Some(running_new));
    assert!(installed_old.exists());
}

#[test]
fn a_running_file_manager_is_found_by_its_full_path() {
    let root = folder("running");
    let file = program(&root.join("開 著"), FM, (1, 6, 0));
    let mut child = Command::new(&file).spawn().unwrap();
    let wanted = std::fs::canonicalize(&file).unwrap();
    let found = running_programs("fm.exe")
        .into_iter()
        .any(|p| std::fs::canonicalize(p).is_ok_and(|p| p == wanted));
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(found);
}

/// 要交給 FM 的路徑：空白、中文、`&`、`%`、很長、磁碟根目錄。
fn awkward() -> Vec<String> {
    vec![
        r"C:\a b\中文 & %TEMP%\x^y (1).txt".to_owned(),
        format!(r"D:\{}\檔.txt", "很長的資料夾名稱 ".repeat(60)),
        r"C:\".to_owned(),
        r"\\server\share\a b\".to_owned(),
    ]
}

#[test]
fn the_whole_path_arrives_as_one_argument() {
    let root = folder("arguments");
    let manager = program(&root.join("假 的"), FM, (1, 6, 0));
    let actions = WinActions::new();
    for path in awkward() {
        actions
            .perform(Action::OpenInFileManager {
                manager: manager.to_string_lossy().into_owned(),
                target: Target::Path(path.clone()),
            })
            .wait()
            .unwrap();
        assert_eq!(received(&manager), ["--select", path.as_str()]);
        // 系統管理員身分時走的那一串也要拆回一樣的兩個參數。
        Command::new(&manager)
            .raw_arg(file_manager_arguments(&path))
            .status()
            .unwrap();
        assert_eq!(received(&manager), ["--select", path.as_str()]);
    }
}

#[test]
fn a_file_manager_that_is_no_longer_new_enough_is_not_started() {
    let root = folder("downgraded");
    let manager = program(&root.join("舊 的"), FM, (1, 5, 2));
    let result = WinActions::new()
        .perform(Action::OpenInFileManager {
            manager: manager.to_string_lossy().into_owned(),
            target: Target::Path(r"C:\x".into()),
        })
        .wait();
    assert!(result.is_err());
    std::thread::sleep(Duration::from_millis(500));
    assert!(!manager.with_extension("args").exists(), "不該啟動它");
}

#[test]
fn a_missing_file_manager_is_an_error() {
    let actions = WinActions::new();
    let result = actions
        .perform(Action::OpenInFileManager {
            manager: folder("missing")
                .join("fm.exe")
                .to_string_lossy()
                .into_owned(),
            target: Target::Path(r"C:\x".into()),
        })
        .wait();
    assert!(result.is_err());
}
