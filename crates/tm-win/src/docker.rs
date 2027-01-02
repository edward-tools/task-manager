//! 連接埠旁邊寫出 Docker 容器名稱：只問本機管道 `docker_engine` 一件事
//! （`GET /containers/json`，唯讀）。查不到就什麼都不寫。

use std::io;
use std::net::IpAddr;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tm_core::Connection;
use windows::Win32::Foundation::{ERROR_IO_PENDING, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_OVERLAPPED, ReadFile, WriteFile};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

use crate::sys::Handle;

const PIPE: &str = r"\\.\pipe\docker_engine";
/// 10 秒內不重查。
const FRESH: Duration = Duration::from_secs(10);
/// 最多等這麼久。
pub const TIMEOUT: Duration = Duration::from_secs(2);
/// 回覆最多收這麼多。
const LIMIT: usize = 4 << 20;

/// 這個執行檔是不是 Docker 自己在幫容器聽連接埠的程式。
pub fn is_docker_program(image: &str) -> bool {
    [
        "com.docker.backend.exe",
        "wslrelay.exe",
        "vpnkit.exe",
        "docker-proxy.exe",
    ]
    .iter()
    .any(|name| image.eq_ignore_ascii_case(name))
}

/// 一個對外開的連接埠。
#[derive(Clone, Debug, PartialEq, Eq)]
struct Published {
    ip: Option<IpAddr>,
    port: u16,
    udp: bool,
    name: String,
}

fn parse(body: &[u8]) -> Vec<Published> {
    let Ok(serde_json::Value::Array(containers)) = serde_json::from_slice(body) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for container in &containers {
        let Some(name) = container["Names"][0].as_str() else {
            continue;
        };
        let name = name.trim_start_matches('/');
        for port in container["Ports"].as_array().into_iter().flatten() {
            let Some(public) = port["PublicPort"]
                .as_u64()
                .and_then(|p| u16::try_from(p).ok())
            else {
                continue;
            };
            found.push(Published {
                ip: port["IP"].as_str().and_then(|ip| ip.parse().ok()),
                port: public,
                udp: port["Type"].as_str() == Some("udp"),
                name: name.to_owned(),
            });
        }
    }
    found
}

/// 通訊埠號碼與 TCP／UDP 要一樣；位址完全一樣的優先（不同容器可以在不同位址開同一個埠），
/// 不然要只有一個容器開這個埠。`wslrelay` 聽的位址常常跟 Docker 報的不一樣。
fn name_of<'a>(list: &'a [Published], connection: &Connection) -> Option<&'a str> {
    let udp = connection.protocol.starts_with("UDP");
    let address: Option<IpAddr> = connection.local_address.parse().ok();
    let same = || {
        list.iter()
            .filter(move |p| p.port == connection.local_port && p.udp == udp)
    };
    if let Some(exact) = same().find(|p| p.ip.is_some() && p.ip == address) {
        return Some(&exact.name);
    }
    let first = same().next()?;
    same()
        .all(|p| p.name == first.name)
        .then_some(first.name.as_str())
}

/// 開始一個重疊 I/O 並等到 `deadline`；到期就取消，等它真的收掉才回來。
fn finish(
    pipe: HANDLE,
    event: HANDLE,
    deadline: Instant,
    start: impl FnOnce(*mut OVERLAPPED) -> windows::core::Result<()>,
) -> io::Result<usize> {
    let mut overlapped = OVERLAPPED {
        hEvent: event,
        ..Default::default()
    };
    let mut done = 0;
    match start(&mut overlapped) {
        Ok(()) => {}
        Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
            let left = deadline.saturating_duration_since(Instant::now());
            // SAFETY: 控制代碼有效。
            if unsafe { WaitForSingleObject(event, left.as_millis() as u32) } != WAIT_OBJECT_0 {
                // SAFETY: 取消後等它收掉，overlapped 與緩衝區才能離開。
                unsafe {
                    let _ = CancelIoEx(pipe, Some(&overlapped));
                    let _ = GetOverlappedResult(pipe, &overlapped, &mut done, true);
                }
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
        Err(e) => return Err(io::Error::other(e)),
    }
    // SAFETY: 這個操作已經完成（或馬上完成）。
    unsafe { GetOverlappedResult(pipe, &overlapped, &mut done, true) }.map_err(io::Error::other)?;
    Ok(done as usize)
}

/// 送一次查詢；整個過程最多 [`TIMEOUT`]，回來時控制代碼一定放掉了。
fn query(pipe: &str) -> io::Result<Vec<Published>> {
    // 只給「識別」等級：對方不能冒用我的身分（std 會自己加 SECURITY_SQOS_PRESENT）。
    const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;
    let deadline = Instant::now() + TIMEOUT;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(FILE_FLAG_OVERLAPPED.0)
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(pipe)?;
    let handle = HANDLE(file.as_raw_handle());
    // SAFETY: 沒有名稱的手動重設事件。
    let event = Handle(unsafe { CreateEventW(None, true, false, None) }?);
    let request = b"GET /containers/json HTTP/1.0\r\nHost: docker\r\n\r\n";
    finish(handle, event.0, deadline, |o| {
        // SAFETY: 緩衝區與 overlapped 活到操作完成（finish 會等）。
        unsafe { WriteFile(handle, Some(request), None, Some(o)) }
    })?;
    let mut reply = Vec::new();
    let mut chunk = vec![0; 16 * 1024];
    while reply.len() < LIMIT {
        let room = chunk.len().min(LIMIT - reply.len());
        let read = finish(handle, event.0, deadline, |o| {
            // SAFETY: 同上。
            unsafe { ReadFile(handle, Some(&mut chunk[..room]), None, Some(o)) }
        });
        match read {
            // 對方送完就關；管道關掉在 Windows 是錯誤，收到的照用。
            Ok(0) => break,
            Ok(n) => reply.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == io::ErrorKind::TimedOut => return Err(e),
            Err(_) => break,
        }
    }
    Ok(body(&reply).map(parse).unwrap_or_default())
}

fn body(reply: &[u8]) -> Option<&[u8]> {
    let end = reply.windows(4).position(|w| w == b"\r\n\r\n")?;
    let status = reply.split(|&b| b == b'\r').next()?;
    status
        .windows(5)
        .any(|w| w == b" 200 ")
        .then(|| &reply[end + 4..])
}

#[derive(Default)]
struct State {
    /// 上次查完的時間。
    at: Option<Instant>,
    list: Option<Arc<Vec<Published>>>,
    /// 查詢中（同時只有一條）。
    since: Option<Instant>,
}

struct Cache {
    state: Mutex<State>,
    done: Condvar,
}

impl Cache {
    const fn new() -> Self {
        Self {
            state: Mutex::new(State {
                at: None,
                list: None,
                since: None,
            }),
            done: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 手上的清單；舊了就在背景重查，最多等 `wait`。
    fn get(&'static self, pipe: &'static str, wait: Duration) -> Arc<Vec<Published>> {
        let mut state = self.lock();
        if state.at.is_none_or(|at| at.elapsed() >= FRESH) && state.since.is_none() {
            state.since = Some(Instant::now());
            let started = std::thread::Builder::new()
                .name("docker".into())
                .spawn(move || {
                    let list = query(pipe).unwrap_or_default();
                    let mut state = self.lock();
                    state.list = Some(Arc::new(list));
                    state.at = Some(Instant::now());
                    state.since = None;
                    self.done.notify_all();
                });
            if started.is_err() {
                state.since = None;
            }
        }
        let until = Instant::now() + wait;
        while let Some(since) = state.since {
            let left = until
                .min(since + TIMEOUT)
                .saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            state = self
                .done
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        // 查詢卡住超過時限：舊的名稱不再可信。
        if state.since.is_some_and(|at| at.elapsed() >= TIMEOUT) {
            return Arc::default();
        }
        state.list.clone().unwrap_or_default()
    }
}

static CACHE: Cache = Cache::new();

/// 給 Docker 在聽的連接埠填上容器名稱。沒有這種連接埠就完全不查。
/// `wait` 是最多等查詢多久；零＝不等，用手上的。
pub fn annotate(
    items: &mut [Connection],
    owned_by_docker: impl Fn(&Connection) -> bool,
    wait: Duration,
) {
    let listening = |c: &Connection| c.remote.is_none() && owned_by_docker(c);
    if !items.iter().any(listening) {
        return;
    }
    let list = CACHE.get(PIPE, wait);
    for connection in items {
        if connection.remote.is_none() && owned_by_docker(connection) {
            connection.container = name_of(&list, connection).map(Into::into);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::os::windows::io::FromRawHandle;
    use windows::Win32::Storage::FileSystem::{FlushFileBuffers, PIPE_ACCESS_DUPLEX};
    use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_TYPE_BYTE};
    use windows::core::HSTRING;

    const BODY: &str = r#"[{"Names":["/shop-db"],"Ports":[{"IP":"0.0.0.0","PrivatePort":5432,"PublicPort":5432,"Type":"tcp"},{"IP":"::","PrivatePort":5432,"PublicPort":5432,"Type":"tcp"}]},{"Names":["/web"],"Ports":[{"IP":"127.0.0.2","PrivatePort":80,"PublicPort":8080,"Type":"tcp"},{"PrivatePort":9,"Type":"tcp"}]},{"Names":["/other"],"Ports":[{"IP":"127.0.0.3","PrivatePort":80,"PublicPort":8080,"Type":"tcp"}]}]"#;

    fn socket(protocol: &str, address: &str, port: u16) -> Connection {
        Connection {
            protocol: protocol.into(),
            local_address: address.into(),
            local_port: port,
            remote: None,
            state: "".into(),
            pid: 1,
            process_key: None,
            container: None,
        }
    }

    #[test]
    fn ports_are_matched_by_number_protocol_and_address() {
        let reply = format!("HTTP/1.0 200 OK\r\nServer: x\r\n\r\n{BODY}");
        let list = parse(body(reply.as_bytes()).unwrap());
        let name = |p, a, port| name_of(&list, &socket(p, a, port)).map(str::to_owned);
        assert_eq!(name("TCPv6", "::1", 5432).as_deref(), Some("shop-db"));
        assert_eq!(name("UDP", "0.0.0.0", 5432), None);
        assert_eq!(name("TCP", "127.0.0.3", 8080).as_deref(), Some("other"));
        // 兩個容器開同一個埠、位址又對不上：不猜。
        assert_eq!(name("TCP", "127.0.0.1", 8080), None);
        assert!(body(b"HTTP/1.0 500 no\r\n\r\n[]").is_none());
        assert!(parse(b"not json").is_empty());
    }

    /// 假的管道：接了卻一直不回。2 秒就取消、放掉控制代碼，下一次還查得到。
    #[test]
    fn a_silent_pipe_is_cancelled_and_can_be_asked_again() {
        static SILENT: Cache = Cache::new();
        let name: &'static str =
            Box::leak(format!(r"\\.\pipe\tm-test-docker-{}", std::process::id()).into_boxed_str());
        let create = || {
            // SAFETY: 名稱以 0 結尾；只有自己這支測試用。
            let server = unsafe {
                CreateNamedPipeW(
                    &HSTRING::from(name),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE,
                    2,
                    4096,
                    4096,
                    0,
                    None,
                )
            };
            assert!(!server.is_invalid());
            // SAFETY: 自己開的，交給 File 關。
            unsafe { std::fs::File::from_raw_handle(server.0) }
        };
        let mut silent = create();
        let start = Instant::now();
        assert!(SILENT.get(name, Duration::from_secs(10)).is_empty());
        // 等待以毫秒計、捨去零頭，會早一點點醒。
        let waited = start.elapsed();
        let early = Duration::from_millis(20);
        assert!(
            waited >= TIMEOUT - early && waited < TIMEOUT * 2,
            "{waited:?}"
        );
        let cancelled = Instant::now();
        while SILENT.lock().since.is_some() {
            assert!(
                cancelled.elapsed() < Duration::from_secs(1),
                "查詢的那條要結束"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        // 讀得到查詢，接著就是斷線：對方放掉控制代碼了。
        let mut sent = [0; 256];
        assert!(silent.read(&mut sent).unwrap() > 0);
        assert!(!matches!(silent.read(&mut sent), Ok(n) if n > 0));
        drop(silent);

        let mut server = create();
        let answer = std::thread::spawn(move || {
            let mut sent = [0; 256];
            // SAFETY: 控制代碼有效；已經有人連上時回錯誤，照樣能讀。
            let _ = unsafe { ConnectNamedPipe(HANDLE(server.as_raw_handle()), None) };
            let _ = server.read(&mut sent).unwrap();
            let reply = format!("HTTP/1.0 200 OK\r\n\r\n{BODY}");
            server.write_all(reply.as_bytes()).unwrap();
            // SAFETY: 等對方讀完。
            let _ = unsafe { FlushFileBuffers(HANDLE(server.as_raw_handle())) };
        });
        // 不等十秒：直接當作舊了。
        SILENT.lock().at = None;
        assert_eq!(SILENT.get(name, TIMEOUT).len(), 4);
        answer.join().unwrap();
    }

    /// 沒有 Docker（管道不存在）：空的，不報錯。
    #[test]
    fn no_pipe_means_no_names() {
        static ABSENT: Cache = Cache::new();
        assert!(
            ABSENT
                .get(r"\\.\pipe\tm-test-no-docker", TIMEOUT)
                .is_empty()
        );
    }

    /// 這台的 Docker 實際回什麼（只讀）。
    #[test]
    #[ignore = "需要本機的 Docker"]
    fn reads_the_local_docker() {
        let start = Instant::now();
        let list = query(PIPE).unwrap();
        println!("{} ms", start.elapsed().as_millis());
        for p in list {
            println!("{:?} {} udp={} {}", p.ip, p.port, p.udp, p.name);
        }
    }
}
