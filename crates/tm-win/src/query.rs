//! 每個程式只問一次的屬性，以及每次都要問的小數字。

use std::ffi::c_void;
use tm_core::i18n::code;

use tm_core::{ProcessKey, Reading, Text};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, GetLastError, HANDLE, HLOCAL, LocalFree, SetLastError, WIN32_ERROR,
};
use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSidToSidW};
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::QueryDosDeviceW;
use windows::Win32::Storage::Packaging::Appx::GetPackageFullName;
use windows::Win32::System::SystemInformation::IMAGE_FILE_MACHINE;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::core::{PCWSTR, PWSTR};

use crate::nt;
use crate::sys::{Handle, from_pwstr, from_wide, open_process, wide};

/// 為什麼拿不到。
pub fn denied<T>(error: Option<windows::core::Error>) -> Reading<T> {
    match error {
        Some(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => Reading::NeedsAdmin,
        _ => Reading::Unsupported,
    }
}

/// `\Device\HarddiskVolume3` 對到 `C:`。
#[derive(Default)]
pub struct Devices(Vec<(String, String)>);

impl Devices {
    fn device(drive: &str) -> Option<String> {
        let name = wide(drive);
        let mut target = [0u16; 4096];
        // SAFETY: 名稱以 0 結尾。只讀 DOS 裝置命名空間中的映射。
        let length = unsafe { QueryDosDeviceW(PCWSTR(name.as_ptr()), Some(&mut target)) };
        (length > 0).then(|| from_wide(&target))
    }

    pub fn load() -> Self {
        Self(
            (b'A'..=b'Z')
                .filter_map(|letter| {
                    let drive = format!("{}:", letter as char);
                    Self::device(&drive).map(|device| (device, drive))
                })
                .collect(),
        )
    }

    pub fn refresh_drive(&mut self, path: &str) {
        let Some(drive) = drive_prefix(path) else {
            return;
        };
        self.0.retain(|(_, name)| !name.eq_ignore_ascii_case(drive));
        if let Some(device) = Self::device(drive) {
            self.0.push((device, drive.to_ascii_uppercase()));
        }
    }

    pub fn to_drive(&self, path: &str) -> Option<String> {
        self.0
            .iter()
            .find_map(|(device, drive)| {
                let rest = path.strip_prefix(device.as_str())?;
                rest.starts_with('\\').then(|| format!("{drive}{rest}"))
            })
            .or_else(|| {
                [r"\Device\Mup\", r"\??\UNC\"]
                    .iter()
                    .find_map(|prefix| path.strip_prefix(prefix).map(|rest| format!(r"\\{rest}")))
            })
    }

    pub fn remote(&self, path: &str) -> bool {
        if path.starts_with(r"\\?\UNC\") || (path.starts_with(r"\\") && !path.starts_with(r"\\?\"))
        {
            return true;
        }
        let Some(drive) = drive_prefix(path) else {
            return false;
        };
        self.0.iter().any(|(device, name)| {
            name.eq_ignore_ascii_case(drive)
                && [
                    r"\Device\Mup",
                    r"\Device\LanmanRedirector",
                    r"\Device\WebDavRedirector",
                ]
                .iter()
                .any(|prefix| device.starts_with(prefix))
        })
    }
}

fn drive_prefix(path: &str) -> Option<&str> {
    path.strip_prefix(r"\\?\")
        .unwrap_or(path)
        .get(..2)
        .filter(|d| d.as_bytes()[0].is_ascii_alphabetic() && d.ends_with(':'))
}

pub fn sid_string(sid: PSID) -> Option<String> {
    let mut text = PWSTR::null();
    // SAFETY: SID 來自權杖資訊；字串用 LocalFree 釋放。
    unsafe {
        ConvertSidToStringSidW(sid, &mut text).ok()?;
        let key = from_pwstr(text);
        LocalFree(Some(HLOCAL(text.0.cast())));
        Some(key)
    }
}

/// 帳戶查詢可能要等網域，與程序屬性分開。
pub fn account_name(key: &str) -> Text {
    let wide_key = wide(key);
    let mut sid = PSID::default();
    let mut name = [0u16; 256];
    let mut domain = [0u16; 256];
    let (mut name_len, mut domain_len) = (name.len() as u32, domain.len() as u32);
    let mut kind = SID_NAME_USE::default();
    // SAFETY: 轉換後的 SID 由 LocalFree 釋放；緩衝與長度相符。
    unsafe {
        if ConvertStringSidToSidW(PCWSTR(wide_key.as_ptr()), &mut sid).is_err() {
            return key.into();
        }
        let found = LookupAccountSidW(
            None,
            sid,
            Some(PWSTR(name.as_mut_ptr())),
            &mut name_len,
            Some(PWSTR(domain.as_mut_ptr())),
            &mut domain_len,
            &mut kind,
        );
        LocalFree(Some(HLOCAL(sid.0)));
        if found.is_ok() {
            from_wide(&name).into()
        } else {
            key.into()
        }
    }
}

fn token_value<T: Default>(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> Option<T> {
    let mut value = T::default();
    let mut returned = 0u32;
    // SAFETY: 大小即 T。
    unsafe {
        GetTokenInformation(
            token,
            class,
            Some((&mut value as *mut T).cast()),
            size_of::<T>() as u32,
            &mut returned,
        )
    }
    .ok()?;
    Some(value)
}

/// 權杖是不是提權的。
pub fn token_elevated(token: HANDLE) -> Option<bool> {
    token_value::<TOKEN_ELEVATION>(token, TokenElevation).map(|e| e.TokenIsElevated != 0)
}

#[derive(Default)]
pub struct Token {
    pub sid: Reading<String>,
    pub elevated: Reading<bool>,
    pub app_container: Reading<bool>,
    pub virtualization: Reading<&'static str>,
}

pub fn token(process: HANDLE) -> Token {
    let mut handle = HANDLE::default();
    // SAFETY: 成功時控制代碼交給 Handle 關閉。
    if let Err(error) = unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut handle) } {
        let why: Reading<()> = denied(Some(error));
        let admin = why == Reading::NeedsAdmin;
        fn missing<T>(admin: bool) -> Reading<T> {
            if admin {
                Reading::NeedsAdmin
            } else {
                Reading::Unsupported
            }
        }
        return Token {
            sid: missing(admin),
            elevated: missing(admin),
            app_container: missing(admin),
            virtualization: missing(admin),
        };
    }
    let handle = Handle(handle);
    let flag = |class| crate::track::reading(token_value::<u32>(handle.0, class).map(|v| v != 0));
    let virtualization = match (
        token_value::<u32>(handle.0, TokenVirtualizationAllowed),
        token_value::<u32>(handle.0, TokenVirtualizationEnabled),
    ) {
        (Some(0), _) => Reading::Value(code::NOT_ALLOWED),
        (Some(_), Some(0)) => Reading::Value(code::DISABLED),
        (Some(_), Some(_)) => Reading::Value(code::ENABLED),
        _ => Reading::Unsupported,
    };
    // TOKEN_USER：開頭是指向 SID 的指標，SID 放在後面。
    let mut buffer = [0u64; 32];
    let mut returned = 0u32;
    // SAFETY: 緩衝大小如下。
    let user = unsafe {
        GetTokenInformation(
            handle.0,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            &mut returned,
        )
    }
    .ok()
    .and_then(|()| {
        // SAFETY: 呼叫成功，緩衝開頭是 TOKEN_USER。
        let user = unsafe { &*(buffer.as_ptr().cast::<TOKEN_USER>()) };
        sid_string(user.User.Sid)
    });
    Token {
        sid: crate::track::reading(user),
        elevated: flag(TokenElevation),
        app_container: flag(TokenIsAppContainer),
        virtualization,
    }
}

pub fn image_path(process: HANDLE, kind: PROCESS_NAME_FORMAT) -> Option<String> {
    let mut buffer = vec![0u16; 32768];
    let mut length = buffer.len() as u32;
    // SAFETY: 緩衝與長度相符。
    unsafe { QueryFullProcessImageNameW(process, kind, PWSTR(buffer.as_mut_ptr()), &mut length) }
        .ok()?;
    Some(String::from_utf16_lossy(&buffer[..length as usize]))
}

pub fn checked_path<H>(
    opened: Result<H, windows::core::Error>,
    expected: ProcessKey,
    created: impl FnOnce(&H) -> Option<u64>,
    handle_path: impl FnOnce(&H) -> Option<String>,
    pid_path: impl FnOnce() -> Option<String>,
) -> (Option<H>, Reading<Text>) {
    match opened {
        Ok(handle) if created(&handle) == Some(expected.created) => {
            let path = crate::track::reading(handle_path(&handle).map(Text::from));
            (Some(handle), path)
        }
        Ok(_) => (None, Reading::Unsupported),
        Err(error) => (
            None,
            pid_path().map_or_else(|| denied(Some(error)), |p| Reading::Value(p.into())),
        ),
    }
}

pub fn package_name(process: HANDLE) -> Reading<Text> {
    let mut buffer = [0u16; 256];
    let mut length = buffer.len() as u32;
    // SAFETY: 緩衝與長度相符。
    let result =
        unsafe { GetPackageFullName(process, &mut length, Some(PWSTR(buffer.as_mut_ptr()))) };
    match result.0 {
        0 => Reading::Value(from_wide(&buffer).into()),
        // APPMODEL_ERROR_NO_PACKAGE：本來就不是封裝應用程式。
        15700 => Reading::Value("".into()),
        _ => Reading::Unsupported,
    }
}

fn machine_name(machine: IMAGE_FILE_MACHINE) -> Option<&'static str> {
    Some(match machine.0 {
        0x8664 => "x64",
        0x014c => "x86",
        0xaa64 => "ARM64",
        0x01c0 | 0x01c4 => "ARM",
        _ => return None,
    })
}

/// （架構, 平台）。
pub fn machine(process: HANDLE) -> (Reading<Text>, Reading<Text>) {
    let mut info = PROCESS_MACHINE_INFORMATION::default();
    // SAFETY: 大小相符。
    let architecture = unsafe {
        GetProcessInformation(
            process,
            ProcessMachineTypeInfo,
            (&mut info as *mut PROCESS_MACHINE_INFORMATION).cast::<c_void>(),
            size_of::<PROCESS_MACHINE_INFORMATION>() as u32,
        )
    }
    .ok()
    .and_then(|()| machine_name(info.ProcessMachine));
    let mut wow = IMAGE_FILE_MACHINE::default();
    let mut native = IMAGE_FILE_MACHINE::default();
    // SAFETY: 兩個都是輸出。
    let platform = unsafe { IsWow64Process2(process, &mut wow, Some(&mut native)) }
        .ok()
        // 0 = 不是 WOW64，跟系統一樣是 64 位元。
        .map(|()| {
            if wow.0 == 0 {
                code::BITS64
            } else {
                code::BITS32
            }
        });
    (
        crate::track::reading(architecture.map(Text::from)),
        crate::track::reading(platform.map(Text::from)),
    )
}

pub fn dpi_awareness(process: HANDLE) -> Reading<Text> {
    // SAFETY: 只讀；回傳的情境值不需要釋放。
    let name = unsafe {
        let context = GetDpiAwarenessContextForProcess(process);
        let is = |other| AreDpiAwarenessContextsEqual(context, other).as_bool();
        if context.0.is_null() {
            None
        } else if is(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) {
            Some(code::PER_MONITOR_V2)
        } else if is(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE) {
            Some(code::PER_MONITOR)
        } else if is(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE) {
            Some(code::DPI_SYSTEM)
        } else if is(DPI_AWARENESS_CONTEXT_UNAWARE_GDISCALED) {
            Some(code::UNAWARE_SCALED)
        } else if is(DPI_AWARENESS_CONTEXT_UNAWARE) {
            Some(code::UNAWARE)
        } else {
            None
        }
    };
    crate::track::reading(name.map(Text::from))
}

#[derive(Default)]
pub struct Mitigations {
    pub dep: Reading<Text>,
    pub stack_protection: Reading<Text>,
    pub control_flow_guard: Reading<Text>,
}

fn policy(process: HANDLE, which: PROCESS_MITIGATION_POLICY) -> Option<u32> {
    let mut flags = 0u32;
    // SAFETY: 這兩種原則的結構就是一個 DWORD 旗標。
    unsafe {
        GetProcessMitigationPolicy(
            process,
            which,
            (&mut flags as *mut u32).cast(),
            size_of::<u32>(),
        )
    }
    .ok()?;
    Some(flags)
}

pub fn stack_protection_text(flags: u32) -> &'static str {
    // 位元 0 啟用、1 稽核、4 嚴格模式（所有模組）。
    match (flags & 1 != 0, flags & 2 != 0, flags & 16 != 0) {
        (true, _, true) => code::ALL_MODULES,
        (true, _, false) => code::COMPATIBLE_MODULES,
        (false, true, _) => code::AUDIT,
        _ => "",
    }
}

pub fn control_flow_text(flags: u32) -> &'static str {
    // 位元 3 XFG、4 XFG 稽核。
    if flags & 8 != 0 {
        code::ENABLED
    } else if flags & 16 != 0 {
        code::AUDIT
    } else {
        ""
    }
}

/// 這幾項要 `PROCESS_QUERY_INFORMATION`，只在查的時候開一下。
pub fn mitigations(key: ProcessKey, is_32_bit: Option<bool>) -> Mitigations {
    let handle = open_process(PROCESS_QUERY_INFORMATION, key.pid);
    // 64 位元程式的 DEP 一定是開的，不用問。
    let always = (is_32_bit == Some(false)).then(|| Reading::Value(Text::from(code::ENABLED)));
    let handle = match handle {
        Ok(handle) if creation_time(handle.0) == Some(key.created) => handle,
        Ok(_) => return Mitigations::default(),
        Err(error) => {
            let why: Reading<Text> = denied(Some(error));
            return Mitigations {
                dep: always.unwrap_or_else(|| why.clone()),
                stack_protection: why.clone(),
                control_flow_guard: why,
            };
        }
    };
    let dep = always.unwrap_or_else(|| {
        let mut flags = 0u32;
        let mut permanent = windows::core::BOOL(0);
        // SAFETY: 兩個都是輸出。
        match unsafe { GetProcessDEPPolicy(handle.0, &mut flags, &mut permanent) } {
            Ok(()) => Reading::Value(
                if flags & 1 != 0 {
                    code::ENABLED
                } else {
                    code::DISABLED
                }
                .into(),
            ),
            Err(_) => Reading::Unsupported,
        }
    });
    let text = |which, describe: fn(u32) -> &'static str| {
        crate::track::reading(policy(handle.0, which).map(|f| Text::from(describe(f))))
    };
    Mitigations {
        dep,
        stack_protection: text(ProcessUserShadowStackPolicy, stack_protection_text),
        control_flow_guard: text(ProcessControlFlowGuardPolicy, control_flow_text),
    }
}

/// 每次取樣都問的小數字。
#[derive(Default)]
pub struct Live {
    /// 收、送累計位元組。
    pub network: Option<u64>,
    /// EcoQoS 開著。
    pub throttled: Reading<bool>,
    /// EcoQoS＋低優先：內建畫葉子的狀態。
    pub efficiency: bool,
    pub user_objects: Reading<u32>,
    pub gdi_objects: Reading<u32>,
}

pub fn live(process: HANDLE) -> Live {
    let network = nt::query::<[u64; 2]>(process, nt::PROCESS_NETWORK_IO_COUNTERS)
        .map(|[received, sent]| received.saturating_add(sent));
    let mut state = PROCESS_POWER_THROTTLING_STATE {
        Version: 1,
        ..Default::default()
    };
    // SAFETY: 大小相符。
    let throttled = unsafe {
        GetProcessInformation(
            process,
            ProcessPowerThrottling,
            (&mut state as *mut PROCESS_POWER_THROTTLING_STATE).cast::<c_void>(),
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
    }
    .ok()
    .map(|()| state.ControlMask & state.StateMask & 1 != 0);
    // SAFETY: 只讀。
    let priority = unsafe { GetPriorityClass(process) };
    // SAFETY: 只讀。GetLastError 必須緊接在回 0 的查詢之後。
    let gui = |which| unsafe {
        SetLastError(WIN32_ERROR(0));
        let value = GetGuiResources(process, which);
        let error = if value == 0 {
            GetLastError()
        } else {
            WIN32_ERROR(0)
        };
        gui_reading(value, error)
    };
    Live {
        network,
        throttled: crate::track::reading(throttled),
        efficiency: throttled == Some(true) && priority == IDLE_PRIORITY_CLASS.0,
        user_objects: gui(GR_USEROBJECTS),
        gdi_objects: gui(GR_GDIOBJECTS),
    }
}

fn gui_reading(value: u32, error: WIN32_ERROR) -> Reading<u32> {
    match (value, error) {
        (0, ERROR_ACCESS_DENIED) => Reading::NeedsAdmin,
        (0, e) if e.0 != 0 => Reading::Unsupported,
        _ => Reading::Value(value),
    }
}

pub fn creation_time(process: HANDLE) -> Option<u64> {
    let mut created = Default::default();
    let (mut exited, mut kernel, mut user) =
        (Default::default(), Default::default(), Default::default());
    // SAFETY: 四個都是輸出。
    unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) }.ok()?;
    let created: windows::Win32::Foundation::FILETIME = created;
    Some(u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mitigation_words() {
        assert_eq!(stack_protection_text(0), "");
        assert_eq!(stack_protection_text(1), code::COMPATIBLE_MODULES);
        assert_eq!(stack_protection_text(17), code::ALL_MODULES);
        assert_eq!(stack_protection_text(2), code::AUDIT);
        assert_eq!(control_flow_text(1), "");
        assert_eq!(control_flow_text(9), code::ENABLED);
    }

    #[test]
    fn device_paths() {
        let devices = Devices(vec![(r"\Device\HarddiskVolume1".into(), "C:".into())]);
        assert_eq!(
            devices
                .to_drive(r"\Device\HarddiskVolume1\a\b.exe")
                .as_deref(),
            Some(r"C:\a\b.exe")
        );
        assert_eq!(devices.to_drive(r"\Device\HarddiskVolume12\a.exe"), None);
    }
    #[test]
    fn failed_creation_check_never_falls_back_to_pid() {
        let key = ProcessKey { pid: 7, created: 9 };
        for time in [None, Some(10)] {
            let (handle, path) = checked_path(
                Ok(()),
                key,
                |_| time,
                |_| panic!("wrong process handle"),
                || panic!("PID query after a failed identity check"),
            );
            assert!(handle.is_none());
            assert_eq!(path, Reading::Unsupported);
        }
    }

    #[test]
    fn gui_zero_and_failure_differ() {
        assert_eq!(gui_reading(0, WIN32_ERROR(0)), Reading::Value(0));
        assert_eq!(gui_reading(0, ERROR_ACCESS_DENIED), Reading::NeedsAdmin);
        assert_eq!(gui_reading(0, WIN32_ERROR(6)), Reading::Unsupported);
    }

    #[test]
    fn unc_and_mapped_drives_route_as_remote() {
        let devices = Devices(vec![(r"\Device\Mup\server\share".into(), "Z:".into())]);
        assert!(devices.remote(r"\\server\share\app.exe"));
        assert!(devices.remote(r"\\?\UNC\server\share\app.exe"));
        assert!(devices.remote(r"z:\app.exe"));
        assert!(!devices.remote(r"C:\app.exe"));
        assert_eq!(
            Devices::default()
                .to_drive(r"\Device\Mup\server\share\app.exe")
                .as_deref(),
            Some(r"\\server\share\app.exe")
        );
    }
}
