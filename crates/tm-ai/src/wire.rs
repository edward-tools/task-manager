//! 管道兩端共用：名稱、使用者 SID、訊息框（一行一個 JSON）與有期限的讀寫。

use std::time::{Duration, Instant};

use std::path::PathBuf;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_PIPE_CONNECTED,
    ERROR_PIPE_NOT_CONNECTED, HANDLE, HLOCAL, LocalFree, WAIT_OBJECT_0,
};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Pipes::ConnectNamedPipe;
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcessId, INFINITE, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, SetEvent,
    WaitForMultipleObjects,
};
use windows::core::{PCWSTR, PWSTR};

/// 一個要求最多這麼大。
pub const REQUEST_LIMIT: usize = 64 * 1024;
/// 回覆最多 500 筆，命令列再長也放得下。
pub const ANSWER_LIMIT: usize = 64 * 1024 * 1024;
/// 要求的期限。
pub const TIMEOUT: Duration = Duration::from_secs(10);
pub const PIPE_PREFIX: &str = r"\\.\pipe\";

pub type Result<T> = std::result::Result<T, Failure>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// 對方關掉了。
    Closed,
    TimedOut,
    /// 超過大小上限。
    TooLong,
    /// 被要求停止。
    Stopped,
    /// Windows 錯誤碼（HRESULT）。
    Os(i32),
}

impl From<windows::core::Error> for Failure {
    fn from(error: windows::core::Error) -> Self {
        let code = error.code();
        let closed = [ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_NOT_CONNECTED];
        if closed.iter().any(|c| c.to_hresult() == code) {
            Failure::Closed
        } else {
            Failure::Os(code.0)
        }
    }
}

/// 自己關的 handle。
#[derive(Debug)]
pub struct Handle(pub HANDLE);

// SAFETY: 核心物件的 handle 可以跨執行緒使用。
unsafe impl Send for Handle {}
// SAFETY: 同上；核心自己處理同時的呼叫。
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: handle 由這個值獨占，只關這一次。
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// 手動重設的事件。
pub fn event() -> Result<Handle> {
    // SAFETY: 沒有傳名稱與安全屬性。
    Ok(Handle(unsafe { CreateEventW(None, true, false, None) }?))
}

pub fn signal(event: &Handle) {
    // SAFETY: handle 有效。
    let _ = unsafe { SetEvent(event.0) };
}

/// SID 的文字形式。
fn sid_of(process: HANDLE) -> Result<String> {
    let mut token = HANDLE::default();
    // SAFETY: process 有效；token 是可寫的變數。
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }?;
    let token = Handle(token);
    // u64 保證對齊；TOKEN_USER 加最長的 SID 不到 128 位元組。
    let mut buffer = [0u64; 32];
    let mut length = 0;
    // SAFETY: buffer 大小照傳。
    unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            &mut length,
        )
    }?;
    let mut text = PWSTR::null();
    // SAFETY: 上面成功後 buffer 開頭是 TOKEN_USER，SID 指向同一塊緩衝區。
    unsafe {
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        ConvertSidToStringSidW(user.User.Sid, &mut text)?;
    }
    // SAFETY: 成功時是以 0 結尾的字串，用完以 LocalFree 釋放。
    let sid = unsafe {
        let sid = text.to_string();
        LocalFree(Some(HLOCAL(text.0.cast())));
        sid
    };
    sid.map_err(|_| Failure::Closed)
}

/// 某個行程的使用者 SID。
pub fn process_sid(process_id: u32) -> Result<String> {
    // SAFETY: 只要求有限的查詢權限。
    let process =
        Handle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id) }?);
    sid_of(process.0)
}

/// 某個行程的程式檔。
pub fn process_path(process_id: u32) -> Result<PathBuf> {
    // SAFETY: 只要求有限的查詢權限。
    let process =
        Handle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id) }?);
    let mut buffer = vec![0u16; 32_768];
    let mut length = buffer.len() as u32;
    // SAFETY: handle 有效；length 是緩衝區大小，回來是寫了幾個字。
    unsafe {
        QueryFullProcessImageNameW(
            process.0,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
    }?;
    Ok(PathBuf::from(String::from_utf16_lossy(
        &buffer[..length as usize],
    )))
}

pub fn current_sid() -> Result<String> {
    // SAFETY: 沒有參數。
    process_sid(unsafe { GetCurrentProcessId() })
}

/// 正式的管道名稱：每個使用者一個。
pub fn pipe_name() -> Result<String> {
    Ok(format!("{PIPE_PREFIX}TaskManagerTm.AI.{}", current_sid()?))
}

/// 只接受本機管道名稱：不讓任何人把要求寫進一般檔案。
pub fn is_pipe_name(name: &str) -> bool {
    name.strip_prefix(PIPE_PREFIX).is_some_and(|rest| {
        !rest.is_empty() && rest != "." && rest != ".." && !rest.contains(['\\', '/', '\0'])
    })
}

/// 一端管道（要用 `FILE_FLAG_OVERLAPPED` 開）。
pub struct Channel<'a> {
    pipe: Handle,
    event: Handle,
    /// 有的話，它一亮就放棄等待。
    stop: Option<&'a Handle>,
    received: Vec<u8>,
}

impl<'a> Channel<'a> {
    pub fn new(pipe: Handle, stop: Option<&'a Handle>) -> Result<Self> {
        Ok(Self {
            pipe,
            event: event()?,
            stop,
            received: Vec::new(),
        })
    }

    pub fn handle(&self) -> HANDLE {
        self.pipe.0
    }

    /// 丟掉上一條連線剩下的資料。
    pub fn clear(&mut self) {
        self.received.clear();
    }

    /// 開始一個重疊 I/O 並等它完成；逾時或停止就取消，確定結束了才返回。
    fn run(
        &self,
        wait: Option<Duration>,
        start: impl FnOnce(*mut OVERLAPPED) -> windows::core::Result<()>,
    ) -> Result<u32> {
        let mut overlapped = OVERLAPPED {
            hEvent: self.event.0,
            ..OVERLAPPED::default()
        };
        let pending = ERROR_IO_PENDING.to_hresult();
        match start(&mut overlapped) {
            Ok(()) => {}
            Err(e) if e.code() == pending => {}
            Err(e) => return Err(e.into()),
        }
        let mut handles = vec![self.event.0];
        handles.extend(self.stop.map(|s| s.0));
        let milliseconds = wait.map_or(INFINITE, |d| {
            u32::try_from(d.as_millis()).unwrap_or(INFINITE - 1)
        });
        // SAFETY: 事件 handle 在呼叫期間有效。
        let waited = unsafe { WaitForMultipleObjects(&handles, false, milliseconds) };
        let finished = waited == WAIT_OBJECT_0;
        if !finished {
            // SAFETY: 取消這個 handle 上的這一個要求。
            let _ = unsafe { CancelIoEx(self.pipe.0, Some(&overlapped)) };
        }
        let mut count = 0;
        // SAFETY: 等到核心不再使用 overlapped 與緩衝區才返回。
        let result = unsafe { GetOverlappedResult(self.pipe.0, &overlapped, &mut count, true) };
        if !finished {
            let stopped = waited.0 == WAIT_OBJECT_0.0 + 1;
            return Err(if stopped {
                Failure::Stopped
            } else {
                Failure::TimedOut
            });
        }
        result?;
        Ok(count)
    }

    /// 伺服器端：等用戶端連上來。
    pub fn accept(&self) -> Result<()> {
        // SAFETY: overlapped 由 run 保證活到完成。
        let connected = self.run(None, |overlapped| unsafe {
            ConnectNamedPipe(self.pipe.0, Some(overlapped))
        });
        match connected {
            // 建好到呼叫之間就連上了。
            Err(Failure::Os(code)) if code == ERROR_PIPE_CONNECTED.to_hresult().0 => Ok(()),
            other => other.map(drop),
        }
    }

    /// 讀一行（不含換行）。`idle`：第一個位元組最多等多久；收到之後整行限 [`TIMEOUT`]。
    pub fn read_line(&mut self, limit: usize, idle: Duration) -> Result<Vec<u8>> {
        let mut deadline = None;
        let mut checked = 0;
        loop {
            if let Some(end) = self.received[checked..].iter().position(|&b| b == b'\n') {
                let end = checked + end;
                if end >= limit {
                    return Err(Failure::TooLong);
                }
                let rest = self.received.split_off(end + 1);
                let mut line = std::mem::replace(&mut self.received, rest);
                line.pop();
                return Ok(line);
            }
            checked = self.received.len();
            if checked >= limit {
                return Err(Failure::TooLong);
            }
            if checked > 0 {
                deadline.get_or_insert_with(|| Instant::now() + TIMEOUT);
            }
            let wait = deadline.map_or(idle, |d| d.saturating_duration_since(Instant::now()));
            let mut chunk = vec![0u8; 8 * 1024];
            // SAFETY: chunk 與 overlapped 由 run 保證活到完成。
            let count = self.run(Some(wait), |overlapped| unsafe {
                ReadFile(self.pipe.0, Some(&mut chunk), None, Some(overlapped))
            })?;
            if count == 0 {
                return Err(Failure::Closed);
            }
            self.received.extend_from_slice(&chunk[..count as usize]);
        }
    }

    /// 寫一行（自動補換行）。
    pub fn write_line(&self, line: &[u8], wait: Duration) -> Result<()> {
        let mut data = line.to_vec();
        data.push(b'\n');
        let deadline = Instant::now() + wait;
        let mut sent = 0;
        while sent < data.len() {
            let left = deadline.saturating_duration_since(Instant::now());
            // SAFETY: data 與 overlapped 由 run 保證活到完成。
            let count = self.run(Some(left), |overlapped| unsafe {
                WriteFile(self.pipe.0, Some(&data[sent..]), None, Some(overlapped))
            })?;
            if count == 0 {
                return Err(Failure::Closed);
            }
            sent += count as usize;
        }
        Ok(())
    }

    /// 等對方把回覆讀走並關掉（或期限到），收到的全部丟掉。
    /// 用在伺服器主動結束連線前，免得回覆跟著連線一起被丟掉。
    pub fn drain(&mut self, wait: Duration) {
        self.received.clear();
        let deadline = Instant::now() + wait;
        let mut chunk = vec![0u8; 8 * 1024];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            // SAFETY: chunk 與 overlapped 由 run 保證活到完成。
            let read = self.run(Some(left), |overlapped| unsafe {
                ReadFile(self.pipe.0, Some(&mut chunk), None, Some(overlapped))
            });
            if left.is_zero() || !matches!(read, Ok(count) if count > 0) {
                return;
            }
        }
    }
}

/// 以 0 結尾的 UTF-16。
pub fn pipe_path(name: &str) -> Vec<u16> {
    name.encode_utf16().chain(Some(0)).collect()
}

/// 以 0 結尾的 UTF-16 指標。
pub fn pcwstr(text: &[u16]) -> PCWSTR {
    PCWSTR(text.as_ptr())
}

/// 要求裡 `tm-ai` 說的語言（`lang`）。舊版沒有這一欄，看不懂的也當沒說。
pub fn spoken(line: &[u8]) -> Option<tm_core::i18n::Lang> {
    #[derive(serde::Deserialize)]
    struct Spoken {
        lang: Option<tm_core::i18n::Lang>,
    }
    serde_json::from_slice::<Spoken>(line).ok()?.lang
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_pipe_names_are_accepted() {
        assert!(is_pipe_name(r"\\.\pipe\abc.S-1-5"));
        for bad in [
            r"C:\a",
            r"\\.\pipe\",
            r"\\.\pipe\..",
            r"\\.\pipe\..\C:\a",
            r"\\.\pipe\a/b",
            r"\\nas\pipe\a",
            r"\\.\PhysicalDrive0",
        ] {
            assert!(!is_pipe_name(bad), "{bad}");
        }
    }

    #[test]
    fn the_pipe_name_carries_the_user_sid() {
        let name = pipe_name().unwrap();
        assert!(
            name.starts_with(r"\\.\pipe\TaskManagerTm.AI.S-1-"),
            "{name}"
        );
        assert!(is_pipe_name(&name));
    }
}
