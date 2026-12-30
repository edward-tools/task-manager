//! 主程式端的具名管道伺服器。
//!
//! - DACL 只有目前使用者；`PIPE_REJECT_REMOTE_CLIENTS`。
//! - 第一個執行個體帶 `FILE_FLAG_FIRST_PIPE_INSTANCE`：名稱已經被別人開走就不啟動。
//! - 4 個執行個體、各一條執行緒；丟掉 [`Server`] 就全部關閉（「AI 連線」關掉）。
//! - 同時只有一個視窗服務（具名 mutex）。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tm_core::{i18n, t};

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Pipes::{
    CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Threading::CreateMutexW;

use crate::service::{Answer, Ask, Service};
use crate::tools::Code;
use crate::wire::{self, Channel, Failure, Handle};

/// 同時最多幾個連線。
const CONNECTIONS: u32 = 4;
/// 回過話的連線閒多久收掉，把位置讓出來（用戶端會自己重連）。
const IDLE: Duration = Duration::from_secs(60);

/// 開著的管道。丟掉就關閉、斷掉所有連線，之後什麼都不做。
pub struct Server {
    service: Arc<Service>,
    stopping: Arc<AtomicBool>,
    stop: Arc<Handle>,
    workers: Vec<JoinHandle<()>>,
    /// 「這個名稱有視窗在服務」的記號；管道都關掉之後才放掉。
    _claim: Handle,
}

/// `None`：已經有視窗在服務。行程結束時系統自己放掉。
fn claim(name: &str) -> Result<Option<Handle>, String> {
    let short = name.strip_prefix(wire::PIPE_PREFIX).unwrap_or(name);
    let mutex = wire::pipe_path(&format!(r"Local\{short}"));
    // SAFETY: 名稱以 0 結尾；不取得擁有權，只看它在不在。
    let handle = unsafe { CreateMutexW(None, false, wire::pcwstr(&mutex)) }
        .map_err(|_| t!(win::ai::no_token).to_owned())?;
    // SAFETY: 緊接在 CreateMutexW 之後讀。
    let taken = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let handle = Handle(handle);
    Ok((!taken).then_some(handle))
}

impl Server {
    /// `name` 給 `None` 用正式名稱。回 `Ok(None)`：另一個視窗正在服務。
    pub fn start(service: Arc<Service>, name: Option<&str>) -> Result<Option<Self>, String> {
        let name = match name {
            Some(name) if wire::is_pipe_name(name) => name.to_owned(),
            Some(_) => return Err(t!(win::ai::bad_pipe).to_owned()),
            None => wire::pipe_name().map_err(|_| t!(win::ai::no_user).to_owned())?,
        };
        let Some(claim) = claim(&name)? else {
            return Ok(None);
        };
        let pipes = (0..CONNECTIONS)
            .map(|index| create(&name, index == 0))
            .collect::<Result<Vec<_>, _>>()?;
        let stop = Arc::new(wire::event().map_err(|_| t!(win::ai::no_event).to_owned())?);
        let mut server = Server {
            service,
            stopping: Arc::new(AtomicBool::new(false)),
            stop,
            workers: Vec::new(),
            _claim: claim,
        };
        for pipe in pipes {
            let (service, stopping, stop) = (
                server.service.clone(),
                server.stopping.clone(),
                server.stop.clone(),
            );
            let worker = thread::Builder::new()
                .name("tm-pipe".into())
                .spawn(move || work(&service, &stopping, pipe, &stop))
                .map_err(|_| t!(win::ai::no_thread).to_owned())?;
            server.workers.push(worker);
        }
        Ok(Some(server))
    }

    pub fn service(&self) -> &Arc<Service> {
        &self.service
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
        self.service.stop();
        wire::signal(&self.stop);
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

/// 只讓目前使用者開的一個管道執行個體。
fn create(name: &str, first: bool) -> Result<Handle, String> {
    let sid = wire::current_sid().map_err(|_| t!(win::ai::no_user).to_owned())?;
    // `P`：不繼承任何東西；整個 DACL 只有這一條。
    let sddl = wire::pipe_path(&format!("O:{sid}D:P(A;;GA;;;{sid})"));
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: sddl 以 0 結尾；descriptor 是可寫的變數。
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wire::pcwstr(&sddl),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
    }
    .map_err(|e| t!(win::ai::pipe_security(&e.to_string())))?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };
    let mut open = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED;
    if first {
        open |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    let path = wire::pipe_path(name);
    // SAFETY: path 以 0 結尾；attributes 與 descriptor 在呼叫期間有效。
    let pipe = unsafe {
        CreateNamedPipeW(
            wire::pcwstr(&path),
            open,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            CONNECTIONS,
            wire::REQUEST_LIMIT as u32,
            wire::REQUEST_LIMIT as u32,
            0,
            Some(&attributes),
        )
    };
    let error = windows::core::Error::from_thread();
    // SAFETY: descriptor 是上面配置的，只釋放這一次。
    unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    if pipe.is_invalid() {
        return Err(t!(win::ai::pipe_in_use(&error.to_string())));
    }
    Ok(Handle(pipe))
}

fn work(service: &Service, stopping: &AtomicBool, pipe: Handle, stop: &Handle) {
    let Ok(mut channel) = Channel::new(pipe, Some(stop)) else {
        return;
    };
    while !stopping.load(Ordering::SeqCst) {
        channel.clear();
        match channel.accept() {
            Ok(()) => {
                converse(service, &mut channel);
                disconnect(&channel);
            }
            Err(Failure::Stopped) => break,
            // 用戶端連上又馬上走了。
            Err(_) => {
                disconnect(&channel);
                thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

fn disconnect(channel: &Channel) {
    // SAFETY: handle 由 channel 持有。
    let _ = unsafe { DisconnectNamedPipe(channel.handle()) };
}

fn send(channel: &Channel, answer: &Answer) -> Result<(), Failure> {
    let line = serde_json::to_vec(answer).map_err(|_| Failure::Closed)?;
    channel.write_line(&line, wire::TIMEOUT)
}

/// 一條連線：一問一答，直到對方關掉、太久沒講話或功能關閉。
fn converse(service: &Service, channel: &mut Channel) {
    let mut idle = wire::TIMEOUT;
    loop {
        match channel.read_line(wire::REQUEST_LIMIT, idle) {
            Ok(line) => {
                let answer = match serde_json::from_slice::<Ask>(&line) {
                    Ok(ask) => {
                        // 用 `tm-ai` 說的語言回；沒說的照畫面語言。
                        let _lang = i18n::pin_opt(wire::spoken(&line));
                        service.handle(&ask)
                    }
                    Err(_) => Answer::error(Code::BadRequest, t!(ai::pipe::bad_request)),
                };
                if service.stopped() || send(channel, &answer).is_err() {
                    return;
                }
                idle = IDLE;
            }
            Err(Failure::TooLong) => {
                let answer = Answer::error(Code::BadRequest, t!(ai::pipe::too_large));
                if send(channel, &answer).is_ok() {
                    channel.drain(Duration::from_secs(1));
                }
                return;
            }
            Err(_) => return,
        }
    }
}
