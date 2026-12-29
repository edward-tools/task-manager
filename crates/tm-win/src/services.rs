//! 服務清單。只用列舉與查設定的權限。

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use tm_core::{ProcessKey, Reading, Service, ServiceState, Text};
use windows::Win32::System::Services::*;
use windows::core::PCWSTR;

use crate::classify::service_group;
use crate::nt::{ProcessList, stable_keys};
use crate::sys::{from_pwstr, wide};

struct Manager(SC_HANDLE);

impl Drop for Manager {
    fn drop(&mut self) {
        // SAFETY: 只有這個物件擁有它。
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

fn manager() -> windows::core::Result<Manager> {
    // SAFETY: 回傳的控制代碼由 Manager 關閉。
    unsafe {
        OpenSCManagerW(
            PCWSTR::null(),
            PCWSTR::null(),
            SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE,
        )
    }
    .map(Manager)
}

#[derive(Clone, Debug)]
pub struct Listed {
    pub name: String,
    pub display: String,
    pub pid: u32,
    pub state: ServiceState,
}

fn state(value: SERVICE_STATUS_CURRENT_STATE) -> ServiceState {
    match value {
        SERVICE_RUNNING => ServiceState::Running,
        SERVICE_START_PENDING => ServiceState::Starting,
        SERVICE_STOP_PENDING => ServiceState::Stopping,
        SERVICE_CONTINUE_PENDING => ServiceState::Continuing,
        SERVICE_PAUSE_PENDING => ServiceState::Pausing,
        SERVICE_PAUSED => ServiceState::Paused,
        _ => ServiceState::Stopped,
    }
}

fn enumerate(manager: &Manager, which: ENUM_SERVICE_STATE) -> Option<Vec<Listed>> {
    let mut buffer: Vec<u64> = vec![0; 32 * 1024];
    let mut out = Vec::new();
    let mut resume = 0u32;
    loop {
        // SAFETY: u64 緩衝看成位元組。
        let bytes = unsafe {
            std::slice::from_raw_parts_mut(buffer.as_mut_ptr().cast::<u8>(), buffer.len() * 8)
        };
        let (mut needed, mut count) = (0u32, 0u32);
        // SAFETY: 緩衝長度由 slice 給。
        let result = unsafe {
            EnumServicesStatusExW(
                manager.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                which,
                Some(bytes),
                &mut needed,
                &mut count,
                Some(&mut resume),
                PCWSTR::null(),
            )
        };
        // SAFETY: 系統寫了 count 筆結構，字串指在同一塊緩衝裡。
        unsafe {
            let entries = std::slice::from_raw_parts(
                buffer.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(),
                count as usize,
            );
            for entry in entries {
                out.push(Listed {
                    name: from_pwstr(entry.lpServiceName),
                    display: from_pwstr(entry.lpDisplayName),
                    pid: entry.ServiceStatusProcess.dwProcessId,
                    state: state(entry.ServiceStatusProcess.dwCurrentState),
                });
            }
        }
        match result {
            Ok(()) => return Some(out),
            // ERROR_MORE_DATA：從 resume 繼續。
            Err(e) if e.code().0 as u32 == 0x8007_00ea && count > 0 => {}
            Err(e) if e.code().0 as u32 == 0x8007_00ea => {
                buffer.resize(buffer.len() + needed as usize / 8 + 1, 0);
            }
            Err(_) => return None,
        }
    }
}

/// 服務的執行檔命令列（要 `SERVICE_QUERY_CONFIG`）。
fn binary_path(manager: &Manager, name: &str) -> Option<String> {
    let name = wide(name);
    // SAFETY: 名稱以 0 結尾；控制代碼由 Manager 關閉。
    let service = Manager(unsafe {
        OpenServiceW(manager.0, PCWSTR(name.as_ptr()), SERVICE_QUERY_CONFIG).ok()?
    });
    let mut buffer = vec![0u64; 1024];
    let mut needed = 0u32;
    let config = buffer.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
    // SAFETY: 緩衝 8 KB，是這個查詢的上限。
    unsafe { QueryServiceConfigW(service.0, Some(config), 8192, &mut needed) }.ok()?;
    // SAFETY: 呼叫成功，字串指在緩衝裡。
    Some(unsafe { from_pwstr((*config).lpBinaryPathName) })
}

#[derive(Default)]
pub struct Catalog {
    groups: HashMap<(String, String), (Instant, Text)>,
    processes: ProcessList,
}

impl Catalog {
    pub fn list(&mut self) -> Reading<Vec<Service>> {
        let Ok(manager) = manager() else {
            return Reading::Unsupported;
        };
        self.processes.refresh();
        let before = self.processes.identities();
        let Some(mut listed) = enumerate(&manager, SERVICE_STATE_ALL) else {
            return Reading::Unsupported;
        };
        let stable = if self.processes.refresh() {
            stable_keys(&before, &self.processes.identities())
        } else {
            HashMap::new()
        };
        let names: HashSet<(&str, &str)> = listed
            .iter()
            .map(|s| (s.name.as_str(), s.display.as_str()))
            .collect();
        self.groups.retain(|(name, display), (at, _)| {
            at.elapsed() < Duration::from_secs(60)
                && names.contains(&(name.as_str(), display.as_str()))
        });
        listed.sort_by(|a, b| tm_core::rows::compare_text(&a.name, &b.name));
        Reading::Value(
            listed
                .into_iter()
                .map(|s| {
                    let group = self
                        .groups
                        .entry((s.name.clone(), s.display.clone()))
                        .or_insert_with(|| {
                            let group = binary_path(&manager, &s.name)
                                .and_then(|line| service_group(&line).map(Text::from))
                                .unwrap_or_else(|| "".into());
                            (Instant::now(), group)
                        })
                        .1
                        .clone();
                    let process_key = stable.get(&s.pid).copied().filter(|k| k.pid != 0);
                    Service {
                        name: s.name.into(),
                        pid: process_key.map(|k| k.pid),
                        process_key,
                        description: s.display.into(),
                        state: s.state,
                        group,
                    }
                })
                .collect(),
        )
    }
}

/// 每個程序裡的服務：（服務名稱, 顯示名稱），照顯示名稱排。
pub fn hosted(services: &[Service]) -> HashMap<ProcessKey, Vec<(Text, Text)>> {
    let mut out: HashMap<ProcessKey, Vec<(Text, Text)>> = HashMap::new();
    for service in services {
        if let Some(key) = service.process_key {
            out.entry(key)
                .or_default()
                .push((service.name.clone(), service.description.clone()));
        }
    }
    for names in out.values_mut() {
        names.sort_by(|a, b| a.1.cmp(&b.1));
    }
    out
}
