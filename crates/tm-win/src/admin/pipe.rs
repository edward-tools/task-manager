//! 具名管道：`tm` 是伺服端（只給一條連線、不收遠端），`tm-admin` 連上來。
//! 框架＝u32 長度（小端）＋ JSON。

use std::io::{self, Read, Write};

use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForMultipleObjects};
use windows::core::PCWSTR;

use crate::sys::{Handle, wide};

pub const PREFIX: &str = r"\\.\pipe\tm-admin-";
/// 一則訊息的上限。
const LIMIT: u32 = 32 << 20;

pub fn write_frame(out: &mut impl Write, data: &[u8]) -> io::Result<()> {
    let length = u32::try_from(data.len())
        .ok()
        .filter(|&n| n <= LIMIT)
        .ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, tm_core::t!(win::admin::too_big))
        })?;
    out.write_all(&length.to_le_bytes())?;
    out.write_all(data)?;
    out.flush()
}

pub fn read_frame(input: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut length = [0u8; 4];
    input.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length);
    if length > LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            tm_core::t!(win::admin::too_big),
        ));
    }
    let mut data = vec![0; length as usize];
    input.read_exact(&mut data)?;
    Ok(data)
}

/// 猜不到的管道名稱。
pub fn random_name() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    // SAFETY: 緩衝長度由 slice 給。
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .map_err(io::Error::other)?;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!("{PREFIX}{}-{hex}", std::process::id()))
}

fn event() -> io::Result<Handle> {
    // SAFETY: 手動重設、一開始沒有訊號。
    unsafe { CreateEventW(None, true, false, PCWSTR::null()) }
        .map(Handle)
        .map_err(io::Error::other)
}

pub struct PipeServer {
    pipe: Handle,
    event: Handle,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Accepted {
    Connected,
    /// 要啟動的那個程序先結束了。
    ClientExited,
    TimedOut,
}

impl PipeServer {
    /// 只准 Administrators、SYSTEM 讀寫（提權的小程式，不論是不是同一個帳號，都在
    /// Administrators 裡）。`user_sid` 只給不提權的測試與檢查程式。
    ///
    /// 自己這一端的控制代碼是建立時拿到的，不受這張清單限制。`OW` 那一項是拿掉
    /// 「擁有者本來就能改權限」，不然同一個使用者的別的程式可以自己加進來。
    pub fn create(name: &str, user_sid: Option<&str>) -> io::Result<Self> {
        let user = user_sid.map_or_else(String::new, |sid| format!("(A;;GRGW;;;{sid})"));
        let sddl = wide(&format!(
            "D:P{user}(A;;GRGW;;;BA)(A;;GRGW;;;SY)(A;;RC;;;OW)"
        ));
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: 字串以 0 結尾；描述元用 LocalFree 釋放。
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(sddl.as_ptr()),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
        }
        .map_err(io::Error::other)?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        let name = wide(name);
        // SAFETY: 字串與安全屬性在呼叫期間有效。
        let pipe = unsafe {
            CreateNamedPipeW(
                PCWSTR(name.as_ptr()),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                64 << 10,
                64 << 10,
                0,
                Some(&attributes),
            )
        };
        let failed = windows::core::Error::from_thread();
        // SAFETY: 上面配的描述元。
        unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
        if pipe.is_invalid() {
            return Err(io::Error::other(failed));
        }
        Ok(Self {
            pipe: Handle(pipe),
            event: event()?,
        })
    }

    /// 等重疊 I/O 完成；`other` 先有訊號就取消。回傳傳了幾個位元組。
    fn finish(
        &self,
        overlapped: &OVERLAPPED,
        started: windows::core::Result<()>,
        other: Option<HANDLE>,
        limit_ms: u32,
    ) -> io::Result<Result<u32, Accepted>> {
        match started {
            Ok(()) => {}
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
                let handles: Vec<HANDLE> = std::iter::once(self.event.0).chain(other).collect();
                // SAFETY: 控制代碼都有效。
                let waited = unsafe { WaitForMultipleObjects(&handles, false, limit_ms) };
                if waited != WAIT_OBJECT_0 {
                    let mut ignored = 0;
                    // SAFETY: 取消後等它真的收掉，overlapped 才能離開。
                    unsafe {
                        let _ = CancelIoEx(self.pipe.0, Some(overlapped));
                        let _ = GetOverlappedResult(self.pipe.0, overlapped, &mut ignored, true);
                    }
                    return Ok(Err(if waited == WAIT_TIMEOUT {
                        Accepted::TimedOut
                    } else {
                        Accepted::ClientExited
                    }));
                }
            }
            Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => return Ok(Ok(0)),
            Err(e) => return Err(io::Error::other(e)),
        }
        let mut done = 0;
        // SAFETY: 這個 overlapped 的操作已經完成。
        unsafe { GetOverlappedResult(self.pipe.0, overlapped, &mut done, true) }
            .map_err(io::Error::other)?;
        Ok(Ok(done))
    }

    fn overlapped(&self) -> OVERLAPPED {
        OVERLAPPED {
            hEvent: self.event.0,
            ..Default::default()
        }
    }

    /// 等一條連線。`client` 是剛啟動的程序，它結束就不用等了。
    pub fn accept(&self, client: HANDLE, limit_ms: u32) -> io::Result<Accepted> {
        let mut overlapped = self.overlapped();
        // SAFETY: overlapped 活到操作完成（finish 會等）。
        let started = unsafe { ConnectNamedPipe(self.pipe.0, Some(&mut overlapped)) };
        Ok(
            match self.finish(&overlapped, started, Some(client), limit_ms)? {
                Ok(_) => Accepted::Connected,
                Err(why) => why,
            },
        )
    }

    pub fn client_pid(&self) -> Option<u32> {
        let mut pid = 0;
        // SAFETY: pid 是輸出。
        unsafe { GetNamedPipeClientProcessId(self.pipe.0, &mut pid) }
            .ok()
            .map(|()| pid)
    }

    pub fn disconnect(&self) {
        // SAFETY: 自己的管道。
        unsafe {
            let _ = DisconnectNamedPipe(self.pipe.0);
        }
    }
}

impl Read for PipeServer {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut overlapped = self.overlapped();
        // SAFETY: 緩衝與 overlapped 活到操作完成。
        let started = unsafe { ReadFile(self.pipe.0, Some(buffer), None, Some(&mut overlapped)) };
        match self.finish(&overlapped, started, None, INFINITE)? {
            Ok(n) => Ok(n as usize),
            Err(_) => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }
}

impl Write for PipeServer {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let mut overlapped = self.overlapped();
        // SAFETY: 緩衝與 overlapped 活到操作完成。
        let started = unsafe { WriteFile(self.pipe.0, Some(buffer), None, Some(&mut overlapped)) };
        match self.finish(&overlapped, started, None, INFINITE)? {
            Ok(n) => Ok(n as usize),
            Err(_) => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// 客戶端（`tm-admin`）：不讓假的伺服端冒用我們的身分。回傳檔案與伺服端的 PID。
pub fn connect(name: &str) -> io::Result<(std::fs::File, u32)> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;

    if !name.starts_with(PREFIX) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            tm_core::t!(win::admin::bad_pipe_name),
        ));
    }
    // SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION（std 會自己加前者）
    const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;
    // 別的程式搶先連上時管道是忙的；`tm` 會把它切掉，等一下再連。
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let file = loop {
        let opened = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(name);
        match opened {
            Err(e)
                if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32)
                    && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            other => break other?,
        }
    };
    let mut pid = 0;
    // SAFETY: pid 是輸出。
    unsafe { GetNamedPipeServerProcessId(HANDLE(file.as_raw_handle()), &mut pid) }
        .map_err(io::Error::other)?;
    Ok((file, pid))
}
