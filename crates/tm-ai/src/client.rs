//! 管道用戶端。連上後先確認對方是同一個使用者的工作管理員，才送要求。

use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, GENERIC_READ, GENERIC_WRITE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_MODE, OPEN_EXISTING, SECURITY_IDENTIFICATION,
    SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Pipes::{GetNamedPipeServerProcessId, WaitNamedPipeW};

use crate::service::{Answer, Ask};
use crate::tools::Code;
use crate::wire::{self, Channel, Failure, Handle};

/// 主程式端最慢的要求（取樣、背景清單、等動作）也在這之內回話。
const ANSWER_WAIT: Duration = Duration::from_secs(35);
/// 服務管道的視窗剛關、另一個還沒接手的空檔：工作管理員開著時再找這麼久。
const HANDOVER_WAIT: Duration = Duration::from_secs(2);
const HANDOVER_POLL: Duration = Duration::from_millis(100);
/// 四個連線都滿時最多再等幾次。
const BUSY_TRIES: u32 = 3;
const BUSY_WAIT_MS: u32 = 1000;

const NOT_RUNNING: &str = "工作管理員 TM 沒有開。使用者打開它、打開「AI 連線」之後才能用。";
const AI_OFF: &str = "工作管理員 TM 開著，但「AI 連線」沒有打開。使用者打開之後才能用。";
const UNTRUSTED: &str = "管道另一端不是目前使用者的工作管理員，沒有送出任何要求。";
const UPDATED: &str = "工作管理員已經更新，請關掉再重新開啟後再試。";
const NO_ANSWER: &str =
    "工作管理員沒有回覆，不確定這個動作有沒有做。先用查詢工具看現在的狀態，再決定要不要重做。";

/// 一條用完可以接著用的連線；斷了下次自動重連。
pub struct Client {
    name: String,
    channel: Option<Channel<'static>>,
    /// 工作管理員有沒有開著；測試可以換掉。
    running: fn() -> bool,
}

fn failed(message: impl Into<String>) -> Answer {
    Answer::error(Code::Failed, message)
}

/// 重送也沒有副作用的（查詢）。
fn repeatable(ask: &Ask) -> bool {
    crate::tools::find(&ask.tool).is_none_or(|t| t.effect == crate::tools::Effect::Look)
}

impl Client {
    /// `None` 用正式名稱。
    pub fn new(name: Option<String>) -> Result<Self, String> {
        let name = match name {
            Some(name) if wire::is_pipe_name(&name) => name,
            Some(name) => return Err(format!("不是本機管道名稱：{name}")),
            None => wire::pipe_name().map_err(|e| format!("查不到目前使用者：{e:?}"))?,
        };
        Ok(Self {
            name,
            channel: None,
            running: task_manager_running,
        })
    }

    /// 測試用：當作工作管理員開著（或沒開）。
    #[doc(hidden)]
    pub fn assume_running(&mut self, running: fn() -> bool) {
        self.running = running;
    }

    pub fn ask(&mut self, ask: &Ask) -> Answer {
        let Ok(request) = serde_json::to_vec(ask) else {
            return failed("要求無法編碼。");
        };
        if request.len() >= wire::REQUEST_LIMIT {
            return Answer::error(Code::BadRequest, "要求太大（超過 64 KB）。");
        }
        let repeatable = repeatable(ask);
        // 會改東西的不能重送，所以不沿用舊連線（它可能已經被伺服器收掉）。
        if !repeatable {
            self.channel = None;
        }
        // 沿用的連線可能已經被伺服器收掉：重連一次再送。
        if let Some(channel) = self.channel.as_mut() {
            match exchange(channel, &request) {
                Ok(answer) => return answer,
                Err(_) => self.channel = None,
            }
        }
        let mut channel = match connect(&self.name, self.running) {
            Ok(channel) => channel,
            Err(answer) => return answer,
        };
        match exchange(&mut channel, &request) {
            Ok(answer) => {
                self.channel = Some(channel);
                answer
            }
            Err(_) if !repeatable => failed(NO_ANSWER),
            Err(Failure::TimedOut) => Answer::error(Code::Busy, "工作管理員超過時間沒有回應。"),
            Err(_) => Answer::error(Code::AiOff, "連線中斷了（「AI 連線」可能剛關掉）。"),
        }
    }
}

fn exchange(channel: &mut Channel, request: &[u8]) -> Result<Answer, Failure> {
    channel.write_line(request, wire::TIMEOUT)?;
    let line = channel.read_line(wire::ANSWER_LIMIT, ANSWER_WAIT)?;
    Ok(serde_json::from_slice(&line).unwrap_or_else(|_| failed("看不懂工作管理員的回覆。")))
}

/// 管道不存在的兩種原因。
fn absent(running: bool) -> Answer {
    if running {
        Answer::error(Code::AiOff, AI_OFF)
    } else {
        Answer::error(Code::NotRunning, NOT_RUNNING)
    }
}

fn connect(name: &str, running: fn() -> bool) -> Result<Channel<'static>, Answer> {
    let path = wire::pipe_path(name);
    let mut tries = 0;
    let started = Instant::now();
    let pipe = loop {
        // SAFETY: path 以 0 結尾。SECURITY_IDENTIFICATION 讓對方不能冒用我的身分。
        let opened = unsafe {
            CreateFileW(
                wire::pcwstr(&path),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_MODE(0),
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                None,
            )
        };
        match opened {
            Ok(handle) => break Handle(handle),
            Err(e) if e.code() == ERROR_PIPE_BUSY.to_hresult() && tries < BUSY_TRIES => {
                tries += 1;
                // SAFETY: path 以 0 結尾。
                let _ = unsafe { WaitNamedPipeW(wire::pcwstr(&path), BUSY_WAIT_MS) };
            }
            Err(e)
                if e.code() == ERROR_FILE_NOT_FOUND.to_hresult()
                    && started.elapsed() < HANDOVER_WAIT
                    && running() =>
            {
                thread::sleep(HANDOVER_POLL);
            }
            Err(e) => {
                let code = e.code();
                return Err(if code == ERROR_FILE_NOT_FOUND.to_hresult() {
                    absent(running())
                } else if code == ERROR_PIPE_BUSY.to_hresult() {
                    Answer::error(Code::Busy, "同時連線已達上限，稍後再試。")
                } else if code == ERROR_ACCESS_DENIED.to_hresult() {
                    Answer::error(Code::Denied, "沒有權限連到工作管理員。")
                } else {
                    failed(format!("連不上工作管理員（0x{:08X}）。", code.0))
                });
            }
        }
    };
    // 正式版還要核對對方的程式。測試的伺服器開在測試行程裡。
    let me = (!cfg!(debug_assertions)).then(std::env::current_exe);
    let me = me.transpose().map_err(|_| failed(UNTRUSTED))?;
    verify_server(&pipe, me.as_deref())?;
    Channel::new(pipe, None).map_err(|_| failed("無法建立連線。"))
}

/// 有人先用同樣的名稱開了假的管道時，不把要求交給他。
/// `me` 有給時，對方要是跟它放在一起的 `tm.exe`。
fn verify_server(pipe: &Handle, me: Option<&Path>) -> Result<(), Answer> {
    let untrusted = || failed(UNTRUSTED);
    let mut server = 0;
    // SAFETY: pipe 有效；server 可寫。
    unsafe { GetNamedPipeServerProcessId(pipe.0, &mut server) }.map_err(|_| untrusted())?;
    let theirs = wire::process_sid(server).map_err(|_| untrusted())?;
    let mine = wire::current_sid().map_err(|_| untrusted())?;
    if theirs != mine {
        return Err(untrusted());
    }
    if let Some(me) = me {
        let program = wire::process_path(server).map_err(|_| untrusted())?;
        if !same_file(&program, &me.with_file_name("tm.exe")) {
            return Err(if moved_by_update(server, &program) {
                failed(UPDATED)
            } else {
                untrusted()
            });
        }
    }
    Ok(())
}

/// 升級時開著的 `tm.exe` 會被安裝程式改名移走：行程清單裡還是啟動時的名字，
/// 現在的檔名卻不是了。只用來換訊息，照樣不送要求。
fn moved_by_update(server: u32, program: &Path) -> bool {
    !program
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("tm.exe"))
        && any_process(|id, name| id == server && name.eq_ignore_ascii_case("tm.exe"))
}

/// 兩個寫法指到同一個檔案（短檔名、大小寫、連結都算）。
fn same_file(a: &Path, b: &Path) -> bool {
    matches!(
        (std::fs::canonicalize(a), std::fs::canonicalize(b)),
        (Ok(a), Ok(b)) if a == b
    )
}

/// 有沒有叫 `tm.exe` 的程式在跑（只用來分辨兩種訊息）。
fn task_manager_running() -> bool {
    any_process(|_, name| name.eq_ignore_ascii_case("tm.exe"))
}

/// 行程清單（編號、啟動時的檔名）裡有沒有符合的。
fn any_process(found: impl Fn(u32, &str) -> bool) -> bool {
    // SAFETY: 只要清單。
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return false;
    };
    let snapshot = Handle(snapshot);
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: entry 的大小已填。
    let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) }.is_ok();
    while more {
        let end = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
        let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
        if found(entry.th32ProcessID, &name) {
            return true;
        }
        // SAFETY: 同上。
        more = unsafe { Process32NextW(snapshot.0, &mut entry) }.is_ok();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAKE_PIPE: &str = "TM_AI_FAKE_PIPE";

    /// 扮另一個行程裡的工作管理員：開一條管道，等人把它停掉。下面的測試才會跑它。
    #[test]
    #[ignore]
    fn fake_task_manager() {
        use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
        use windows::Win32::System::Pipes::{CreateNamedPipeW, PIPE_TYPE_BYTE};

        let Ok(name) = std::env::var(FAKE_PIPE) else {
            return;
        };
        let path = wire::pipe_path(&name);
        // SAFETY: path 以 0 結尾。
        let pipe = unsafe {
            CreateNamedPipeW(
                wire::pcwstr(&path),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE,
                1,
                4096,
                4096,
                0,
                None,
            )
        };
        assert!(!pipe.is_invalid());
        thread::sleep(Duration::from_secs(60));
    }

    /// 真的連上另一個行程開的管道：放在一起的 `tm.exe` 收；升級把它改名移走後講要重開；
    /// 別的資料夾的 `tm.exe` 照舊不認。
    #[test]
    fn a_task_manager_moved_by_an_update_is_told_apart_from_a_stranger() {
        let base = std::env::temp_dir().join(format!("tm-ai-moved-{}", std::process::id()));
        let [install, elsewhere] = ["install", "elsewhere"].map(|name| base.join(name));
        std::fs::create_dir_all(&install).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        let start = |folder: &Path| {
            let program = folder.join("tm.exe");
            std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
            let name = format!(
                "{}TaskManagerTm.test.{}.{}",
                wire::PIPE_PREFIX,
                std::process::id(),
                folder.file_name().unwrap().to_string_lossy()
            );
            let child = std::process::Command::new(&program)
                .args(["--exact", "client::tests::fake_task_manager", "--ignored"])
                .env(FAKE_PIPE, &name)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            (child, name)
        };
        let answer = |name: &str| {
            let until = Instant::now() + Duration::from_secs(10);
            let pipe = loop {
                let path = wire::pipe_path(name);
                // SAFETY: path 以 0 結尾。
                let opened = unsafe {
                    CreateFileW(
                        wire::pcwstr(&path),
                        GENERIC_READ.0 | GENERIC_WRITE.0,
                        FILE_SHARE_MODE(0),
                        None,
                        OPEN_EXISTING,
                        SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                        None,
                    )
                };
                match opened {
                    Ok(handle) => break Handle(handle),
                    Err(e) => assert!(Instant::now() < until, "{e}"),
                }
                thread::sleep(Duration::from_millis(50));
            };
            match verify_server(&pipe, Some(&install.join("tm-ai.exe"))) {
                Ok(()) => None,
                Err(Answer::Error { message, .. }) => Some(message),
                Err(other) => panic!("{other:?}"),
            }
        };

        let (mut old, name) = start(&install);
        let running = answer(&name);
        let _ = old.kill();
        let _ = old.wait();

        let (mut old, name) = start(&install);
        thread::sleep(Duration::from_millis(500));
        std::fs::rename(install.join("tm.exe"), install.join("1a2b.rbf")).unwrap();
        std::fs::write(install.join("tm.exe"), b"new version").unwrap();
        let moved = answer(&name);
        let _ = old.kill();
        let _ = old.wait();

        let (mut stranger, name) = start(&elsewhere);
        let other = answer(&name);
        let _ = stranger.kill();
        let _ = stranger.wait();

        std::fs::remove_dir_all(base).unwrap();
        assert_eq!(running, None);
        assert_eq!(moved.as_deref(), Some(UPDATED));
        assert_eq!(other.as_deref(), Some(UNTRUSTED));
    }

    #[test]
    fn the_two_reasons_are_told_apart_and_actions_are_not_resent() {
        let code = |answer: Answer| match answer {
            Answer::Error { code, .. } => code,
            other => panic!("{other:?}"),
        };
        assert_eq!(code(absent(false)), Code::NotRunning);
        assert_eq!(code(absent(true)), Code::AiOff);
        let ask = |tool: &str| Ask {
            tool: tool.to_owned(),
            args: Default::default(),
        };
        assert!(repeatable(&ask("processes")));
        assert!(repeatable(&ask("job")));
        for act in [
            "end_process",
            "set_priority",
            "service_control",
            "startup_set",
        ] {
            assert!(!repeatable(&ask(act)), "{act}");
        }
    }
}
