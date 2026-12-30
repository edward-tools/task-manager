//! 執行系統目錄的 `powercfg.exe /requests`（需要系統管理員）。
//! 路徑與參數都寫死，不接受外面給的任何東西。

use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use tm_core::action::ActionError;
use windows::Win32::Globalization::{CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

use super::proc::{self, Result};
use crate::query::Devices;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const TIMEOUT: Duration = Duration::from_secs(20);

pub fn requests() -> Result<String> {
    if !proc::self_elevated() {
        return Err(ActionError::NeedsAdmin);
    }
    let mut folder = [0u16; 260];
    // SAFETY: 緩衝大小即陣列長度。
    let length = unsafe { GetSystemDirectoryW(Some(&mut folder)) } as usize;
    if length == 0 || length >= folder.len() {
        return Err(ActionError::failed(|| {
            tm_core::t!(win::powercfg::no_system_folder).to_owned()
        }));
    }
    let program = PathBuf::from(String::from_utf16_lossy(&folder[..length])).join("powercfg.exe");
    let mut command = Command::new(program);
    command.arg("/requests");
    let output = run(command, TIMEOUT)?;
    let text = from_oem(&output.stdout);
    if !output.status.success() || text.trim().is_empty() {
        let why = from_oem(&output.stderr);
        let why = if why.trim().is_empty() { text } else { why };
        return Err(ActionError::failed(|| {
            tm_core::t!(win::powercfg::failed(why.trim()))
        }));
    }
    Ok(drive_letters(&text, &Devices::load()))
}

/// 在期限內跑完；卡住就結束那個行程，不讓系統管理員的小程式一直等。
fn run(mut command: Command, limit: Duration) -> Result<Output> {
    let failed = |e: std::io::Error| {
        ActionError::failed(|| tm_core::t!(win::powercfg::not_run(&e.to_string())))
    };
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(failed)?;
    // 邊跑邊收，輸出再多也不會塞住。
    let collect = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            bytes
        })
    };
    let stdout = collect(child.stdout.take().map(|p| Box::new(p) as _));
    let stderr = collect(child.stderr.take().map(|p| Box::new(p) as _));
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(failed)? {
            break status;
        }
        if start.elapsed() >= limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(ActionError::failed(|| {
                tm_core::t!(win::powercfg::timed_out).to_owned()
            }));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    Ok(Output {
        status,
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    })
}

/// `\Device\HarddiskVolume3\...` 換成磁碟代號；沒有代號的照原樣。
fn drive_letters(text: &str, devices: &Devices) -> String {
    text.split_inclusive('\n')
        .map(|line| {
            line.find(r"\Device\")
                .and_then(|at| {
                    let path = devices.to_drive(&line[at..])?;
                    Some(format!("{}{path}", &line[..at]))
                })
                .unwrap_or_else(|| line.to_owned())
        })
        .collect()
}

/// 主控台程式轉出來的文字用的是系統的 OEM 字碼頁。
fn from_oem(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    let flags = MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0);
    // SAFETY: 先問長度再轉，緩衝大小即長度。
    unsafe {
        let length = MultiByteToWideChar(CP_OEMCP, flags, bytes, None);
        let mut wide = vec![0u16; length.max(0) as usize];
        MultiByteToWideChar(CP_OEMCP, flags, bytes, Some(&mut wide));
        String::from_utf16_lossy(&wide)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_that_hangs_is_stopped() {
        let mut command = Command::new("ping.exe");
        command.args(["-n", "30", "127.0.0.1"]);
        let start = Instant::now();
        assert!(run(command, Duration::from_millis(200)).is_err());
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn device_paths_become_drive_letters() {
        let devices = Devices::load();
        let system = std::env::var("SystemDrive").unwrap();
        // 找出系統磁碟的裝置路徑，換回來要是同一個代號。
        let mut device = [0u16; 512];
        let name: Vec<u16> = system.encode_utf16().chain([0]).collect();
        // SAFETY: 名稱以 0 結尾。
        unsafe {
            windows::Win32::Storage::FileSystem::QueryDosDeviceW(
                windows::core::PCWSTR(name.as_ptr()),
                Some(&mut device),
            )
        };
        let device = crate::sys::from_wide(&device);
        assert_eq!(
            drive_letters(&format!("[PROCESS] {device}\\a.exe\r\n無。"), &devices),
            format!("[PROCESS] {system}\\a.exe\r\n無。")
        );
    }

    #[test]
    fn plain_text_survives_the_code_page() {
        assert_eq!(from_oem(b"SYSTEM:\r\nNone.\r\n"), "SYSTEM:\r\nNone.\r\n");
        assert_eq!(from_oem(b""), "");
    }
}
