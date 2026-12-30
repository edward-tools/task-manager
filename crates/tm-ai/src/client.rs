//! 管道用戶端。連上後先確認對方是同一個使用者的工作管理員，才送要求。

use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use tm_core::{i18n, t};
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
            Some(name) => return Err(t!(ai::pipe::not_local(&name))),
            None => wire::pipe_name().map_err(|e| t!(ai::pipe::no_user(&format!("{e:?}"))))?,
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
        let Ok(request) = encode(ask) else {
            return failed(t!(ai::pipe::cant_encode));
        };
        if request.len() >= wire::REQUEST_LIMIT {
            return Answer::error(Code::BadRequest, t!(ai::pipe::too_large));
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
            Err(_) if !repeatable => failed(t!(ai::pipe::no_answer)),
            Err(Failure::TimedOut) => Answer::error(Code::Busy, t!(ai::pipe::timed_out)),
            Err(_) => Answer::error(Code::AiOff, t!(ai::pipe::disconnected)),
        }
    }
}

/// 要求加上這邊用的語言，主程式照它回。
fn encode(ask: &Ask) -> serde_json::Result<Vec<u8>> {
    let mut value = serde_json::to_value(ask)?;
    value["lang"] = serde_json::to_value(i18n::lang())?;
    serde_json::to_vec(&value)
}

fn exchange(channel: &mut Channel, request: &[u8]) -> Result<Answer, Failure> {
    channel.write_line(request, wire::TIMEOUT)?;
    let line = channel.read_line(wire::ANSWER_LIMIT, ANSWER_WAIT)?;
    Ok(serde_json::from_slice(&line).unwrap_or_else(|_| failed(t!(ai::pipe::bad_answer))))
}

/// 管道不存在的兩種原因。
fn absent(running: bool) -> Answer {
    if running {
        Answer::error(Code::AiOff, t!(ai::pipe::ai_off))
    } else {
        Answer::error(Code::NotRunning, t!(ai::pipe::not_running))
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
                    Answer::error(Code::Busy, t!(ai::pipe::too_many))
                } else if code == ERROR_ACCESS_DENIED.to_hresult() {
                    Answer::error(Code::Denied, t!(ai::pipe::denied))
                } else {
                    failed(t!(ai::pipe::cant_connect(code.0)))
                });
            }
        }
    };
    // 正式版還要核對對方的程式。測試的伺服器開在測試行程裡。
    let me = (!cfg!(debug_assertions)).then(std::env::current_exe);
    let me = me
        .transpose()
        .map_err(|_| failed(t!(ai::pipe::untrusted)))?;
    verify_server(&pipe, me.as_deref())?;
    Channel::new(pipe, None).map_err(|_| failed(t!(ai::pipe::no_channel)))
}

/// 有人先用同樣的名稱開了假的管道時，不把要求交給他。
/// `me` 有給時，對方要是跟它放在一起的 `tm.exe`。
fn verify_server(pipe: &Handle, me: Option<&Path>) -> Result<(), Answer> {
    let untrusted = || failed(t!(ai::pipe::untrusted));
    let mut server = 0;
    // SAFETY: pipe 有效；server 可寫。
    unsafe { GetNamedPipeServerProcessId(pipe.0, &mut server) }.map_err(|_| untrusted())?;
    let theirs = wire::process_sid(server).map_err(|_| untrusted())?;
    let mine = wire::current_sid().map_err(|_| untrusted())?;
    if theirs != mine {
        return Err(untrusted());
    }
    if let Some(me) = me {
        let program = wire::process_path(server).ok();
        let expected = me.with_file_name("tm.exe");
        if !program.as_deref().is_some_and(|p| same_file(p, &expected)) {
            let listed_as_tm =
                any_process(|id, name| id == server && name.eq_ignore_ascii_case("tm.exe"));
            return Err(if moved_by_update(program.as_deref(), listed_as_tm) {
                failed(t!(ai::pipe::updated))
            } else {
                untrusted()
            });
        }
    }
    Ok(())
}

/// 升級時開著的 `tm.exe` 會被安裝程式移走：行程清單裡還是啟動時的名字，檔案卻改了名；
/// 也可能查不到行程路徑（`program` 是 `None`，實測升級後會這樣）。
/// 只用來換訊息，照樣不送要求；呼叫前已核對過是同一個使用者。
fn moved_by_update(program: Option<&Path>, listed_as_tm: bool) -> bool {
    let still_named_tm = program
        .and_then(Path::file_name)
        .is_some_and(|name| name.eq_ignore_ascii_case("tm.exe"));
    listed_as_tm && !still_named_tm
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

    #[test]
    fn only_a_moved_or_deleted_tm_exe_counts_as_updated() {
        let tm = Path::new(r"C:\Apps\TM\tm.exe");
        let moved = Path::new(r"C:\Config.Msi\1a2b.rbf");
        // 路徑查不到，行程清單裡是 tm.exe。
        assert!(moved_by_update(None, true));
        assert!(moved_by_update(Some(moved), true));
        // 查得到而且還叫 tm.exe：別處的程式，不算升級。
        assert!(!moved_by_update(Some(tm), true));
        // 行程清單裡不是 tm.exe：不管路徑如何都不算。
        assert!(!moved_by_update(None, false));
        assert!(!moved_by_update(Some(moved), false));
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
        assert_eq!(moved.as_deref(), Some(t!(ai::pipe::updated)));
        assert_eq!(other.as_deref(), Some(t!(ai::pipe::untrusted)));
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
