//! 建立傾印檔。`MiniDumpWriteDump` 只出現在這個套件。
#![cfg(windows)]

use std::fs::{File, OpenOptions};
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use tm_core::ProcessKey;
use tm_core::dump_exit;
use tm_core::i18n::Localized;
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::Debug::*;
use windows::Win32::System::Threading::*;

#[derive(Debug, PartialEq, Eq)]
pub struct Failure {
    pub code: i32,
    /// 兩種語言都帶著：寫到標準錯誤，讓叫它的那邊照自己的語言顯示。
    pub message: Localized,
}

fn failure(code: i32, message: impl Fn() -> String) -> Failure {
    Failure {
        code,
        message: Localized::new(message),
    }
}

fn from_windows(what: fn() -> &'static str, error: &windows::core::Error) -> Failure {
    let code = error.code();
    let is = |e: WIN32_ERROR| code == e.to_hresult() || code.0 as u32 == e.0;
    if is(ERROR_DISK_FULL) || is(ERROR_HANDLE_DISK_FULL) {
        failure(dump_exit::DISK_FULL, || {
            tm_core::t!(win::dump::no_space).to_owned()
        })
    } else if is(ERROR_ACCESS_DENIED) {
        failure(dump_exit::ACCESS, || tm_core::t!(win::dump::denied(what())))
    } else {
        failure(dump_exit::OTHER, || {
            tm_core::t!(win::dump::failed(
                what(),
                error.message().trim(),
                code.0 as u32
            ))
        })
    }
}

/// 只建新檔；寫失敗就把自己建的檔刪掉。回傳大小。
pub fn write_new(
    path: &Path,
    write: impl FnOnce(&File) -> Result<(), windows::core::Error>,
) -> Result<u64, Failure> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => failure(dump_exit::EXISTS, || {
                tm_core::t!(win::dump::file_exists).to_owned()
            }),
            std::io::ErrorKind::StorageFull => failure(dump_exit::DISK_FULL, || {
                tm_core::t!(win::dump::no_space).to_owned()
            }),
            _ => failure(dump_exit::OTHER, || {
                tm_core::t!(win::dump::create_failed(&e.to_string()))
            }),
        })?;
    let result = write(&file)
        .map_err(|e| from_windows(|| tm_core::t!(win::dump::dump_failed), &e))
        .and_then(|()| {
            file.metadata().map(|m| m.len()).map_err(|e| {
                failure(dump_exit::OTHER, || {
                    tm_core::t!(win::dump::read_failed(&e.to_string()))
                })
            })
        });
    drop(file);
    if result.is_err() {
        let _ = std::fs::remove_file(path);
    }
    result
}

struct Process(HANDLE);

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: 只有這個物件擁有它。
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// 開目標並在同一個控制代碼上核對建立時間。
fn open(key: ProcessKey) -> Result<Process, Failure> {
    let access = PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_DUP_HANDLE;
    // SAFETY: 回傳的控制代碼交給 Process 關閉。
    let process = unsafe { OpenProcess(access, false, key.pid) }
        .map(Process)
        .map_err(|e| {
            if e.code() == ERROR_INVALID_PARAMETER.to_hresult() {
                failure(dump_exit::GONE, || tm_core::t!(win::dump::gone).to_owned())
            } else {
                from_windows(|| tm_core::t!(win::dump::open_failed), &e)
            }
        })?;
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: 四個都是輸出。
    unsafe { GetProcessTimes(process.0, created, exited, kernel, user) }
        .map_err(|e| from_windows(|| tm_core::t!(win::dump::no_time), &e))?;
    let created = u64::from(times[0].dwHighDateTime) << 32 | u64::from(times[0].dwLowDateTime);
    if created != key.created {
        return Err(failure(dump_exit::REPLACED, || {
            tm_core::t!(win::dump::replaced).to_owned()
        }));
    }
    Ok(process)
}

/// 內容跟內建的「建立傾印檔案」一樣是完整記憶體。
pub fn dump(key: ProcessKey, path: &Path) -> Result<u64, Failure> {
    let process = open(key)?;
    write_new(path, |file| {
        let kind = MiniDumpWithFullMemory
            | MiniDumpWithHandleData
            | MiniDumpWithUnloadedModules
            | MiniDumpWithFullMemoryInfo
            | MiniDumpWithThreadInfo;
        // SAFETY: 兩個控制代碼在呼叫期間有效。
        unsafe {
            MiniDumpWriteDump(
                process.0,
                key.pid,
                HANDLE(file.as_raw_handle()),
                kind,
                None,
                None,
                None,
            )
        }
    })
}

/// `--pid N --created T --out 路徑`。
pub fn parse(args: impl IntoIterator<Item = String>) -> Option<(ProcessKey, String)> {
    let mut args = args.into_iter();
    let (mut pid, mut created, mut out) = (None, None, None);
    while let Some(arg) = args.next() {
        let value = args.next()?;
        match arg.as_str() {
            "--pid" => pid = value.parse().ok(),
            "--created" => created = value.parse().ok(),
            "--out" => out = Some(value),
            _ => return None,
        }
    }
    Some((
        ProcessKey {
            pid: pid?,
            created: created?,
        },
        out?,
    ))
}
