//! 誰占用了這個檔案（Restart Manager）。只查詢，絕不呼叫 RmShutdown／RmRestart。

use tm_core::{FileUser, FileUserStatus, ProcessKey};
use windows::Win32::Foundation::{ERROR_INVALID_PARAMETER, WAIT_TIMEOUT};
use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::System::RestartManager::*;
use windows::Win32::System::Threading::{
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR};

use crate::sys::{from_wide, wide};

pub fn file_users(path: &str) -> Result<Vec<FileUser>, String> {
    let meta = std::fs::metadata(path)
        .map_err(|error| tm_core::t!(win::occupancy::open_failed(&error.to_string())))?;
    if meta.is_dir() {
        return Err(tm_core::t!(win::occupancy::folders).to_owned());
    }
    let failed = |code: u32| tm_core::t!(win::occupancy::query_failed(code));
    let mut session = 0u32;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    // SAFETY: 兩個都是有效的輸出，key 長度照規定。
    let started = unsafe { RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())) };
    if started != ERROR_SUCCESS {
        return Err(failed(started.0));
    }
    let file = wide(path);
    let result = (|| {
        // SAFETY: 路徑以 0 結尾，呼叫期間有效。
        let code =
            unsafe { RmRegisterResources(session, Some(&[PCWSTR(file.as_ptr())]), None, None) };
        if code != ERROR_SUCCESS {
            return Err(failed(code.0));
        }
        let mut list: Vec<RM_PROCESS_INFO> = Vec::new();
        for _ in 0..8 {
            let mut needed = 0u32;
            let mut count = list.len() as u32;
            let mut reasons = 0u32;
            // SAFETY: 緩衝長度就是 count。
            let code = unsafe {
                RmGetList(
                    session,
                    &mut needed,
                    &mut count,
                    (!list.is_empty()).then_some(list.as_mut_ptr()),
                    &mut reasons,
                )
            };
            if code == ERROR_SUCCESS {
                list.truncate(count as usize);
                return Ok(list);
            }
            if code != ERROR_MORE_DATA {
                return Err(failed(code.0));
            }
            list = vec![RM_PROCESS_INFO::default(); needed as usize + 4];
        }
        Err(tm_core::t!(win::occupancy::changing).to_owned())
    })();
    // SAFETY: 上面開的工作階段。
    let _ = unsafe { RmEndSession(session) };
    result.map(|list| {
        list.iter()
            .map(|info| file_user(info, current_creation))
            .collect()
    })
}

enum CurrentCreation {
    Running(u64),
    Ended,
    Unknown,
}

fn current_creation(pid: u32) -> CurrentCreation {
    match crate::sys::open_process(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, pid) {
        Ok(handle) => {
            // SAFETY: 以零逾時查看自己的控制代碼是否已結束，不會等待。
            let state = unsafe { WaitForSingleObject(handle.0, 0) };
            if state == windows::Win32::Foundation::WAIT_OBJECT_0 {
                CurrentCreation::Ended
            } else if state == WAIT_TIMEOUT {
                crate::query::creation_time(handle.0)
                    .map_or(CurrentCreation::Unknown, CurrentCreation::Running)
            } else {
                CurrentCreation::Unknown
            }
        }
        Err(error) if error.code() == ERROR_INVALID_PARAMETER.to_hresult() => {
            CurrentCreation::Ended
        }
        Err(_) => CurrentCreation::Unknown,
    }
}

fn file_user(info: &RM_PROCESS_INFO, creation: impl FnOnce(u32) -> CurrentCreation) -> FileUser {
    let pid = info.Process.dwProcessId;
    let time = info.Process.ProcessStartTime;
    let created = u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
    let status = match creation(pid) {
        CurrentCreation::Ended => FileUserStatus::Ended,
        CurrentCreation::Running(current) if created != 0 && current == created => {
            FileUserStatus::Active
        }
        CurrentCreation::Running(_) if created != 0 => FileUserStatus::Ended,
        _ => FileUserStatus::Unverified,
    };
    FileUser {
        key: ProcessKey { pid, created },
        name: from_wide(&info.strAppName).into(),
        status,
    }
}

#[cfg(test)]
#[test]
fn restart_manager_identity_is_kept_and_reused_pid_is_marked_ended() {
    let mut info = RM_PROCESS_INFO::default();
    info.Process.dwProcessId = 77;
    info.Process.ProcessStartTime.dwLowDateTime = 123;
    let user = file_user(&info, |_| CurrentCreation::Running(456));
    assert_eq!(
        user.key,
        tm_core::ProcessKey {
            pid: 77,
            created: 123
        }
    );
    assert_eq!(user.status, tm_core::FileUserStatus::Ended);
    assert_eq!(
        file_user(&info, |_| CurrentCreation::Running(123)).status,
        tm_core::FileUserStatus::Active
    );
}
