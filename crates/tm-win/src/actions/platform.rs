//! 會改到這台電腦的東西（服務、啟動項目、工作階段、外殼）都走這個接口，
//! 測試換成假的。真的實作是 [`WindowsPlatform`]。

use std::ffi::c_void;
use std::time::{Duration, Instant};

use tm_core::action::*;
use tm_core::{ProcessKey, ServiceState};
use windows::Management::Deployment::PackageManager;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize, IDispatch, IServiceProvider,
};
use windows::Win32::System::Registry::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Services::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BSTR, HSTRING, Interface, PCWSTR, PWSTR};

use super::proc::{Result, failed, is_code};
use crate::sys::{from_pwstr, wide};

/// 登錄檔的根。`User` 是原本登入的那個使用者（提權用別的帳號時也一樣）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hive {
    User,
    Machine,
}

/// 開程式／文件／網址。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Open {
    pub file: String,
    pub arguments: String,
    pub directory: Option<String>,
    /// 以系統管理員身分。
    pub elevated: bool,
    /// 沿用 TM 自己的權限（系統管理工具、偵錯工具、把檔案總管開回來）。
    pub keep_rights: bool,
    /// 不顯示視窗（測試用）。
    pub hidden: bool,
}

pub trait Platform: Send + Sync {
    fn service_state(&self, name: &str) -> Result<ServiceState>;
    fn service_start(&self, name: &str) -> Result<()>;
    fn service_stop(&self, name: &str) -> Result<()>;
    /// 顯示名稱對應的服務名稱（處理程序底下的服務子列只有顯示名稱）。
    fn service_key_name(&self, _display: &str) -> Option<String> {
        None
    }
    /// 等狀態變化之間的停頓。
    fn pause(&self) {
        std::thread::sleep(Duration::from_millis(200));
    }

    fn registry_read(&self, hive: Hive, path: &str, value: &str) -> Option<Vec<u8>>;
    /// `kind`：`REG_BINARY`、`REG_DWORD`、`REG_QWORD`。
    fn registry_write(
        &self,
        hive: Hive,
        path: &str,
        value: &str,
        kind: u32,
        data: &[u8],
    ) -> Result<()>;

    fn session_user(&self, session: u32) -> Option<String>;
    fn session(&self, session: u32, op: &SessionOp) -> Result<()>;

    fn open(&self, open: &Open) -> Result<()>;
    /// 套件系列裡第一個可以啟動的應用程式（AUMID）。
    fn package_app(&self, _family: &str) -> Option<String> {
        None
    }
    fn select_in_folder(&self, path: &str) -> Result<()>;
    fn properties(&self, path: &str) -> Result<()>;
    /// 目前桌面外殼（檔案總管）的 PID。
    fn shell_pid(&self) -> Option<u32>;
    fn end_shell(&self, key: ProcessKey) -> Result<()>;
    /// 等外殼回來。
    fn wait_shell(&self, limit: Duration) -> bool;
}

struct Service(SC_HANDLE);

impl Drop for Service {
    fn drop(&mut self) {
        // SAFETY: 只有這個物件擁有它。
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

fn service_error(what: fn() -> &'static str, error: &windows::core::Error) -> ActionError {
    if is_code(error, ERROR_ACCESS_DENIED) {
        if super::proc::self_elevated() {
            ActionError::Denied
        } else {
            ActionError::NeedsAdmin
        }
    } else if is_code(error, ERROR_SERVICE_DOES_NOT_EXIST) {
        ActionError::failed(|| tm_core::t!(win::service::no_service(what())))
    } else if is_code(error, ERROR_DEPENDENT_SERVICES_RUNNING) {
        ActionError::failed(|| tm_core::t!(win::service::has_dependents(what())))
    } else {
        failed(what, error)
    }
}

fn open_service(name: &str, access: u32) -> Result<Service> {
    let what: fn() -> &'static str = || tm_core::t!(win::service::control_failed);
    let name = wide(name);
    // SAFETY: 字串以 0 結尾；控制代碼由 Service 關閉。
    unsafe {
        let manager = Service(
            OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT)
                .map_err(|e| service_error(what, &e))?,
        );
        OpenServiceW(manager.0, PCWSTR(name.as_ptr()), access)
            .map(Service)
            .map_err(|e| service_error(what, &e))
    }
}

fn state_of(value: SERVICE_STATUS_CURRENT_STATE) -> ServiceState {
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

fn package_app(family: &str) -> Option<String> {
    crate::keep_com_alive();
    // 另開執行緒（多執行緒 COM）查：呼叫端的執行緒不一定初始化過 COM。
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                // 同一系列可能有好幾個封裝，不是每個都有可以啟動的應用程式。
                PackageManager::new()
                    .ok()?
                    .FindPackagesByUserSecurityIdPackageFamilyName(
                        &HSTRING::new(),
                        &HSTRING::from(family),
                    )
                    .ok()?
                    .into_iter()
                    .filter_map(|package| package.GetAppListEntries().ok())
                    .flatten()
                    .filter_map(|entry| entry.AppUserModelId().ok())
                    .map(|id| id.to_string_lossy())
                    .find(|id| !id.is_empty())
            })
            .join()
            .ok()
            .flatten()
    })
}

#[derive(Default)]
pub struct WindowsPlatform {
    /// 有值時，`Hive::User` 指這個 SID（`HKEY_USERS\<SID>`）而不是目前帳號。
    pub user_sid: Option<String>,
}

impl WindowsPlatform {
    fn location(&self, hive: Hive, path: &str) -> (HKEY, String) {
        match (hive, &self.user_sid) {
            (Hive::Machine, _) => (HKEY_LOCAL_MACHINE, path.to_owned()),
            (Hive::User, Some(sid)) => (HKEY_USERS, format!(r"{sid}\{path}")),
            (Hive::User, None) => (HKEY_CURRENT_USER, path.to_owned()),
        }
    }
}

/// 外殼的對話框要單執行緒套間，且對話框開著時執行緒要活著、要處理訊息。
fn on_shell_thread<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    keep: bool,
) -> Result<T> {
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        // SAFETY: 成功才對應地 CoUninitialize。
        let initialized =
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
                .is_ok();
        let _ = send.send(work());
        if keep {
            pump_while_windows();
        }
        if initialized {
            // SAFETY: 與上面的初始化成對。
            unsafe { CoUninitialize() };
        }
    });
    receive
        .recv_timeout(Duration::from_secs(120))
        .map_err(|_| ActionError::failed(|| tm_core::t!(win::system::shell_silent).to_owned()))
}

unsafe extern "system" fn any_visible(window: HWND, state: LPARAM) -> windows::core::BOOL {
    // SAFETY: state 是呼叫期間有效的 &mut bool。
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        if pid == std::process::id() && IsWindowVisible(window).as_bool() {
            let mut class = [0u16; 32];
            GetClassNameW(window, &mut class);
            // 對話框類別：不把自己的主視窗算進來。
            if crate::sys::from_wide(&class) == "#32770" {
                *(state.0 as *mut bool) = true;
                return false.into();
            }
        }
    }
    true.into()
}

fn pump_while_windows() {
    let started = Instant::now();
    loop {
        let mut message = MSG::default();
        // SAFETY: 標準訊息迴圈。
        unsafe {
            MsgWaitForMultipleObjects(None, false, 500, QS_ALLINPUT);
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        let mut open = false;
        // SAFETY: 回呼只在這次呼叫裡使用 open。
        unsafe {
            let _ = EnumWindows(Some(any_visible), LPARAM(&mut open as *mut bool as isize));
        }
        if !open && started.elapsed() > Duration::from_secs(10) {
            return;
        }
    }
}

impl Platform for WindowsPlatform {
    fn service_key_name(&self, display: &str) -> Option<String> {
        let display = wide(display);
        let mut buffer = [0u16; 257];
        let mut length = buffer.len() as u32;
        // SAFETY: 字串以 0 結尾、緩衝區長度如實給；控制代碼由 Service 關閉。
        unsafe {
            let manager =
                Service(OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT).ok()?);
            GetServiceKeyNameW(
                manager.0,
                PCWSTR(display.as_ptr()),
                Some(PWSTR(buffer.as_mut_ptr())),
                &mut length,
            )
            .ok()?;
        }
        buffer.get(..length as usize).map(String::from_utf16_lossy)
    }

    fn service_state(&self, name: &str) -> Result<ServiceState> {
        let service = open_service(name, SERVICE_QUERY_STATUS)?;
        let mut status = SERVICE_STATUS::default();
        // SAFETY: status 是輸出。
        unsafe { QueryServiceStatus(service.0, &mut status) }
            .map_err(|e| service_error(|| tm_core::t!(win::service::state_unreadable), &e))?;
        Ok(state_of(status.dwCurrentState))
    }

    fn service_start(&self, name: &str) -> Result<()> {
        let service = open_service(name, SERVICE_START)?;
        // SAFETY: 不帶參數。
        match unsafe { StartServiceW(service.0, None) } {
            Err(e) if !is_code(&e, ERROR_SERVICE_ALREADY_RUNNING) => Err(service_error(
                || tm_core::t!(win::service::start_failed),
                &e,
            )),
            _ => Ok(()),
        }
    }

    fn service_stop(&self, name: &str) -> Result<()> {
        let service = open_service(name, SERVICE_STOP)?;
        let mut status = SERVICE_STATUS::default();
        // SAFETY: status 是輸出。
        match unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &mut status) } {
            Err(e) if !is_code(&e, ERROR_SERVICE_NOT_ACTIVE) => {
                Err(service_error(|| tm_core::t!(win::service::stop_failed), &e))
            }
            _ => Ok(()),
        }
    }

    fn registry_read(&self, hive: Hive, path: &str, value: &str) -> Option<Vec<u8>> {
        let (root, path) = self.location(hive, path);
        crate::sys::Key::open(root, &path, KEY_WOW64_64KEY)?
            .value(value)
            .map(|(_, data)| data)
    }

    fn registry_write(
        &self,
        hive: Hive,
        path: &str,
        value: &str,
        kind: u32,
        data: &[u8],
    ) -> Result<()> {
        let (root, path) = self.location(hive, path);
        let (path, value) = (wide(&path), wide(value));
        let mut key = HKEY::default();
        let what: fn() -> &'static str = || tm_core::t!(win::system::startup_write_failed);
        let check = |code: WIN32_ERROR| match code {
            ERROR_SUCCESS => Ok(()),
            ERROR_ACCESS_DENIED if !super::proc::self_elevated() => Err(ActionError::NeedsAdmin),
            ERROR_ACCESS_DENIED => Err(ActionError::Denied),
            other => Err(failed(what, &other.to_hresult().into())),
        };
        // SAFETY: 字串以 0 結尾；開到的機碼馬上寫完就關。
        unsafe {
            check(RegCreateKeyExW(
                root,
                PCWSTR(path.as_ptr()),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE | KEY_WOW64_64KEY,
                None,
                &mut key,
                None,
            ))?;
            let result = RegSetValueExW(
                key,
                PCWSTR(value.as_ptr()),
                None,
                REG_VALUE_TYPE(kind),
                Some(data),
            );
            let _ = RegCloseKey(key);
            check(result)
        }
    }

    fn session_user(&self, session: u32) -> Option<String> {
        let mut buffer = PWSTR::null();
        let mut size = 0u32;
        // SAFETY: 成功時用 WTSFreeMemory 釋放。
        unsafe {
            WTSQuerySessionInformationW(None, session, WTSUserName, &mut buffer, &mut size).ok()?;
            let name = from_pwstr(buffer);
            WTSFreeMemory(buffer.0.cast());
            Some(name)
        }
    }

    fn session(&self, session: u32, op: &SessionOp) -> Result<()> {
        let what: fn() -> &'static str = match op {
            SessionOp::Disconnect => || tm_core::t!(win::system::disconnect_failed),
            SessionOp::Logoff => || tm_core::t!(win::system::sign_out_failed),
            SessionOp::Message { .. } => || tm_core::t!(win::system::message_failed),
            SessionOp::Connect { .. } => || tm_core::t!(win::system::connect_failed),
        };
        // SAFETY: 字串在呼叫期間有效。
        let result = unsafe {
            match op {
                SessionOp::Disconnect => WTSDisconnectSession(None, session, false),
                SessionOp::Logoff => WTSLogoffSession(None, session, false),
                SessionOp::Message { title, body } => {
                    let (title, body) = (wide(title), wide(body));
                    let mut response = MESSAGEBOX_RESULT::default();
                    WTSSendMessageW(
                        None,
                        session,
                        PCWSTR(title.as_ptr()),
                        (title.len() as u32 - 1) * 2,
                        PCWSTR(body.as_ptr()),
                        (body.len() as u32 - 1) * 2,
                        MB_OK | MB_ICONINFORMATION,
                        0,
                        &mut response,
                        false,
                    )
                }
                SessionOp::Connect { password } => {
                    let mut current = 0u32;
                    let _ = windows::Win32::System::RemoteDesktop::ProcessIdToSessionId(
                        std::process::id(),
                        &mut current,
                    );
                    let mut password = wide(password);
                    let result =
                        WTSConnectSessionW(session, current, PCWSTR(password.as_ptr()), true);
                    password.fill(0);
                    std::hint::black_box(&password);
                    result
                }
            }
        };
        result.map_err(|e| {
            if is_code(&e, ERROR_ACCESS_DENIED) && !super::proc::self_elevated() {
                ActionError::NeedsAdmin
            } else if is_code(&e, ERROR_LOGON_FAILURE) {
                ActionError::failed(|| tm_core::t!(win::system::wrong_password(what())))
            } else {
                failed(what, &e)
            }
        })
    }

    fn open(&self, open: &Open) -> Result<()> {
        let open = open.clone();
        on_shell_thread(
            move || {
                launch(
                    &open,
                    super::proc::self_elevated(),
                    |open| shell_execute(open, None).map(drop),
                    shell_execute_as_user,
                )
            },
            false,
        )?
    }

    fn package_app(&self, family: &str) -> Option<String> {
        package_app(family)
    }

    fn select_in_folder(&self, path: &str) -> Result<()> {
        let path = wide(path);
        on_shell_thread(
            move || {
                // SAFETY: 取得的 PIDL 用 CoTaskMemFree 釋放。
                unsafe {
                    let mut item = std::ptr::null_mut();
                    SHParseDisplayName(PCWSTR(path.as_ptr()), None, &mut item, 0, None)
                        .map_err(|e| failed(|| tm_core::t!(win::system::file_not_found), &e))?;
                    let result = SHOpenFolderAndSelectItems(item, None, 0)
                        .map_err(|e| failed(|| tm_core::t!(win::system::open_location_failed), &e));
                    CoTaskMemFree(Some(item as *const c_void));
                    result
                }
            },
            false,
        )?
    }

    fn properties(&self, path: &str) -> Result<()> {
        let path = wide(path);
        on_shell_thread(
            move || {
                // SAFETY: 字串在呼叫期間有效。
                let shown =
                    unsafe { SHObjectProperties(None, SHOP_FILEPATH, PCWSTR(path.as_ptr()), None) };
                if shown.as_bool() {
                    Ok(())
                } else {
                    Err(ActionError::failed(|| {
                        tm_core::t!(win::system::properties_failed).to_owned()
                    }))
                }
            },
            true,
        )?
    }

    fn shell_pid(&self) -> Option<u32> {
        // SAFETY: 唯讀查詢。
        unsafe {
            let window = GetShellWindow();
            if window.is_invalid() {
                return None;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(window, Some(&mut pid));
            (pid != 0).then_some(pid)
        }
    }

    fn end_shell(&self, key: ProcessKey) -> Result<()> {
        super::proc::end(key).map(drop)
    }

    fn wait_shell(&self, limit: Duration) -> bool {
        let started = Instant::now();
        loop {
            if self.shell_pid().is_some() {
                return true;
            }
            if started.elapsed() >= limit {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// TM 是系統管理員、而這次沒要求用系統管理員開：交給檔案總管開，新程式才是
/// 原登入者的一般權限（直接開會跟著 TM 變高權限）。
fn launch(
    open: &Open,
    self_elevated: bool,
    direct: impl FnOnce(&Open) -> Result<()>,
    through_shell: impl FnOnce(&Open) -> Result<()>,
) -> Result<()> {
    if self_elevated && !open.elevated && !open.keep_rights {
        through_shell(open)
    } else {
        direct(open)
    }
}

/// 可以確定沒有這個檔案：磁碟看得到，原路徑與加上 `.exe` 都不存在。
/// 看不到的磁碟（系統管理員看不到使用者掛的網路磁碟機）不算，交給檔案總管。
fn surely_missing(file: &str) -> bool {
    let path = std::path::Path::new(file);
    path.is_absolute()
        && path.ancestors().last().is_some_and(|root| root.exists())
        && !path.exists()
        && !std::path::Path::new(&format!("{file}.exe")).exists()
}

/// 請檔案總管代開。要在 [`on_shell_thread`] 上呼叫。拿不到檔案總管就回錯誤，
/// 不改用 TM 自己的權限開。
fn shell_execute_as_user(open: &Open) -> Result<()> {
    // 檔案總管那邊不會把「找不到」回報回來，完整路徑先自己看。
    if surely_missing(&open.file) {
        return Err(shell_error(&open.file, &ERROR_FILE_NOT_FOUND.into()));
    }
    through_explorer(open).map_err(|error| {
        ActionError::failed(|| {
            tm_core::t!(win::system::no_shell(&open.file, error.code().0 as u32))
        })
    })
}

/// 桌面視窗 → 它的資料夾檢視 → 檔案總管行程裡的 `IShellDispatch2`。
fn through_explorer(open: &Open) -> windows::core::Result<()> {
    // SAFETY: 都是 COM 呼叫；參數在呼叫期間有效。
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let mut window = 0;
        let desktop = windows.FindWindowSW(
            &VARIANT::from(CSIDL_DESKTOP as i32),
            &VARIANT::default(),
            SWC_DESKTOP,
            &mut window,
            SWFO_NEEDDISPATCH,
        )?;
        let browser: IShellBrowser = desktop
            .cast::<IServiceProvider>()?
            .QueryService(&SID_STopLevelBrowser)?;
        let view = browser.QueryActiveShellView()?;
        let folder: IDispatch = view.GetItemObject(SVGIO_BACKGROUND)?;
        let shell: IShellDispatch2 = folder
            .cast::<IShellFolderViewDual>()?
            .Application()?
            .cast()?;
        // 讓開出來的視窗可以排到前面；不行也照開。
        let mut explorer = 0;
        GetWindowThreadProcessId(HWND(window as isize as *mut c_void), Some(&mut explorer));
        let _ = AllowSetForegroundWindow(explorer);
        let directory = open
            .directory
            .as_deref()
            .map_or_else(VARIANT::default, |d| VARIANT::from(BSTR::from(d)));
        let show = if open.hidden { SW_HIDE } else { SW_SHOWNORMAL };
        shell.ShellExecute(
            &BSTR::from(open.file.as_str()),
            &VARIANT::from(BSTR::from(open.arguments.as_str())),
            &directory,
            &VARIANT::default(),
            &VARIANT::from(show.0),
        )
    }
}

/// `ShellExecuteExW`。`wait_handle` 給了就回傳啟動的程序控制代碼。
pub fn shell_execute(open: &Open, class_mask: Option<u32>) -> Result<HANDLE> {
    let file = wide(&open.file);
    let arguments = wide(&open.arguments);
    let directory = open.directory.as_deref().map(wide);
    let verb = wide("runas");
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI | class_mask.unwrap_or(0),
        lpVerb: if open.elevated {
            PCWSTR(verb.as_ptr())
        } else {
            PCWSTR::null()
        },
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        lpDirectory: directory
            .as_ref()
            .map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
        nShow: if open.hidden {
            SW_HIDE.0
        } else {
            SW_SHOWNORMAL.0
        },
        ..Default::default()
    };
    // SAFETY: 字串在呼叫期間有效。
    match unsafe { ShellExecuteExW(&mut info) } {
        Ok(()) => Ok(info.hProcess),
        Err(error) => Err(shell_error(&open.file, &error)),
    }
}

/// 在確認視窗按「否」是 `ERROR_CANCELLED`。
pub fn shell_error(file: &str, error: &windows::core::Error) -> ActionError {
    if is_code(error, ERROR_CANCELLED) {
        ActionError::Cancelled
    } else if is_code(error, ERROR_FILE_NOT_FOUND) || is_code(error, ERROR_PATH_NOT_FOUND) {
        ActionError::failed(|| tm_core::t!(win::system::run_not_found(file)))
    } else {
        failed(|| tm_core::t!(win::system::open_failed), error)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn route(open: Open, self_elevated: bool) -> &'static str {
        let taken = Cell::new("");
        launch(
            &open,
            self_elevated,
            |_| {
                taken.set("自己開");
                Ok(())
            },
            |_| {
                taken.set("交給檔案總管");
                Ok(())
            },
        )
        .unwrap();
        taken.get()
    }

    #[test]
    fn an_elevated_tm_hands_ordinary_launches_to_explorer() {
        assert_eq!(route(Open::default(), true), "交給檔案總管");
        assert_eq!(route(Open::default(), false), "自己開");
        for (elevated, keep_rights) in [(true, false), (false, true)] {
            let open = Open {
                elevated,
                keep_rights,
                ..Open::default()
            };
            assert_eq!(route(open, true), "自己開");
        }
    }

    #[test]
    fn a_missing_file_is_reported_without_asking_explorer() {
        let open = Open {
            file: r"C:\tm-test-no-such-folder\nothing.exe".to_owned(),
            ..Open::default()
        };
        let error = shell_execute_as_user(&open).unwrap_err();
        assert!(error.message().contains("找不到"), "{error:?}");
    }

    #[test]
    fn only_files_that_surely_do_not_exist_are_reported_missing() {
        assert!(surely_missing(r"C:\tm-test-no-such-folder\nothing"));
        // 省略 .exe 一樣開得起來。
        assert!(!surely_missing(r"C:\Windows\notepad"));
        assert!(!surely_missing(r"C:\Windows\notepad.exe"));
        // 看不到的磁碟（使用者掛的網路磁碟機）交給檔案總管判斷。
        let unseen = ('D'..='Z')
            .rev()
            .find(|d| !std::path::Path::new(&format!("{d}:\\")).exists())
            .unwrap();
        assert!(!surely_missing(&format!(r"{unseen}:\tools\a.exe")));
        assert!(!surely_missing("notepad"));
    }

    /// 真的請檔案總管開一次：隱藏執行自己寫的小指令檔，看它有沒有留下記號。
    #[test]
    fn explorer_really_starts_our_own_script() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/testdata")
            .join(format!("shell-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mark = folder.join("mark.txt");
        let script = folder.join("mark.vbs");
        std::fs::write(
            &script,
            "CreateObject(\"Scripting.FileSystemObject\")\
             .CreateTextFile(WScript.Arguments(0)).Write \"ok\"",
        )
        .unwrap();
        let open = Open {
            file: super::super::system_ops::system_file("wscript.exe"),
            arguments: format!(
                "//B //Nologo \"{}\" \"{}\"",
                script.display(),
                mark.display()
            ),
            hidden: true,
            ..Open::default()
        };
        on_shell_thread(move || shell_execute_as_user(&open), false)
            .unwrap()
            .unwrap();
        let started = Instant::now();
        while std::fs::read_to_string(&mark).ok().as_deref() != Some("ok") {
            assert!(started.elapsed() < Duration::from_secs(10), "沒有跑起來");
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
}

#[cfg(test)]
mod package_tests {
    /// 只查、不開啟。
    #[test]
    #[ignore = "要有安裝 Windows 終端機"]
    fn real_package_lookup() {
        // 查詢不分大小寫（動作傳進來的是小寫）。
        let found = super::package_app("microsoft.windowsterminal_8wekyb3d8bbwe");
        println!("{found:?}");
        assert!(found.is_some_and(|id| id.contains('!')));
    }
}
