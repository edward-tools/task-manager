//! 登入的工作階段。

use tm_core::{Reading, Text, User};
use windows::Win32::System::RemoteDesktop::*;
use windows::core::PWSTR;

use crate::sys::from_pwstr;
use crate::track::reading;

fn status(state: WTS_CONNECTSTATE_CLASS) -> &'static str {
    match state {
        s if s == WTSActive => "使用中",
        s if s == WTSDisconnected => "已中斷連線",
        s if s == WTSConnected => "已連線",
        s if s == WTSIdle => "閒置",
        _ => "其他",
    }
}

fn client_name(session: u32) -> Reading<Text> {
    let mut buffer = PWSTR::null();
    let mut size = 0u32;
    // SAFETY: 成功時用 WTSFreeMemory 釋放。
    unsafe {
        if WTSQuerySessionInformationW(None, session, WTSClientName, &mut buffer, &mut size)
            .is_err()
        {
            return Reading::Unsupported;
        }
        let name = from_pwstr(buffer);
        WTSFreeMemory(buffer.0.cast());
        Reading::Value(name.into())
    }
}

pub fn list() -> Reading<Vec<User>> {
    let mut level = 1u32;
    let mut sessions = std::ptr::null_mut();
    let mut count = 0u32;
    // SAFETY: 成功時用 WTSFreeMemoryExW 釋放。
    unsafe {
        if WTSEnumerateSessionsExW(None, &mut level, 0, &mut sessions, &mut count).is_err() {
            return Reading::Unsupported;
        }
        let out = std::slice::from_raw_parts(sessions, count as usize)
            .iter()
            .filter_map(|s| {
                let name = from_pwstr(s.pUserName);
                if name.is_empty() {
                    return None;
                }
                let domain = from_pwstr(s.pDomainName);
                let station = from_pwstr(s.pSessionName);
                let station = if station.eq_ignore_ascii_case("console") {
                    "主控台".to_owned()
                } else {
                    station
                };
                let full = (!domain.is_empty()).then(|| Text::from(format!("{domain}\\{name}")));
                Some(User {
                    name: name.into(),
                    full_name: reading(full),
                    session: s.SessionId,
                    session_name: Reading::Value(station.into()),
                    client_name: client_name(s.SessionId),
                    status: status(s.State).into(),
                })
            })
            .collect();
        let _ = WTSFreeMemoryExW(WTSTypeSessionInfoLevel1, sessions.cast(), count);
        Reading::Value(out)
    }
}
