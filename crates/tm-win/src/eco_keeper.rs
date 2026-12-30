//! 「在背景時一律使用效率模式」的背景執行緒。判斷在 `tm_core::background_efficiency`；
//! 這裡只找前景視窗、清單上的程式，然後照做。清單空著時不輪詢。

use std::collections::HashSet;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use tm_core::ProcessKey;
use tm_core::action::is_critical_image;
use tm_core::background_efficiency::{Kept, Seen, Step};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Threading::{PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId,
};
use windows::core::BOOL;

use crate::actions::proc;
use crate::query;
use crate::recorder::Recorder;
use crate::sys::{Handle, from_wide, open_process};

/// 多久看一次前景視窗。
const EVERY: Duration = Duration::from_millis(500);

enum Message {
    /// 第三個：照做完要回報（清單清空時呼叫端要等還原）。
    Programs(Vec<String>, bool, Option<Sender<()>>),
    Leave(ProcessKey),
    Stop,
}

pub struct EcoKeeper {
    sender: Sender<Message>,
    thread: Option<JoinHandle<()>>,
}

impl EcoKeeper {
    pub fn start() -> Self {
        let (sender, messages) = channel();
        let thread = std::thread::spawn(move || run(&messages));
        Self {
            sender,
            thread: Some(thread),
        }
    }

    /// `programs` 是執行檔完整路徑。清單是空的時候等還原做完才回來。
    pub fn set(&self, programs: &[String], battery_only: bool) {
        let (done, restored) = channel();
        let done = programs.is_empty().then_some(done);
        let wait = done.is_some();
        let _ = self
            .sender
            .send(Message::Programs(programs.to_vec(), battery_only, done));
        if wait {
            // 執行緒沒了的話傳送端跟著丟掉，不會卡住。
            let _ = restored.recv();
        }
    }

    /// 使用者自己改了這個處理程序：不要改回去。
    pub fn leave(&self, key: ProcessKey) {
        let _ = self.sender.send(Message::Leave(key));
    }

    /// 還原自己開過的，停掉執行緒。
    pub fn stop(&mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = self.sender.send(Message::Stop);
            let _ = thread.join();
        }
    }
}

impl Drop for EcoKeeper {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 兩個以上的視窗只讓一個照清單做。要做的先拿到角色；清單清空時等 `keep`
/// 把自己開過的還原了才放掉，別的視窗不會在還原之前接手。
/// `role` 是 `None`＝沒有別的視窗要讓。回傳現在是不是自己在做。
pub fn keep_as_owner(
    mut role: Option<&mut Recorder>,
    programs: &[String],
    keep: impl FnOnce(&[String]),
) -> bool {
    let wanted = !programs.is_empty();
    let owner = wanted && role.as_mut().is_none_or(|role| role.claim());
    keep(if owner { programs } else { &[] });
    if !wanted && let Some(role) = role {
        role.release();
    }
    owner
}

fn run(messages: &Receiver<Message>) {
    let mut kept = Kept::default();
    let mut programs: HashSet<String> = HashSet::new();
    let mut battery_only = false;
    loop {
        let mut done = None;
        // 沒有事要做就只等訊息。
        let message = if programs.is_empty() && kept.is_empty() {
            messages.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            messages.recv_timeout(EVERY)
        };
        match message {
            Ok(Message::Programs(next, only, reply)) => {
                programs = next.iter().map(|p| p.to_lowercase()).collect();
                battery_only = only;
                done = reply;
            }
            Ok(Message::Leave(key)) => {
                kept.leave(key);
                continue;
            }
            Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let allowed = !battery_only || on_battery();
        for step in kept.plan(&look(&programs), allowed) {
            apply(&mut kept, step);
        }
        if let Some(done) = done {
            let _ = done.send(());
        }
    }
    for step in kept.release() {
        apply(&mut kept, step);
    }
}

fn apply(kept: &mut Kept, step: Step) {
    match step {
        Step::On(key) => {
            let done = proc::priority_of(key).and_then(|before| {
                proc::set_efficiency(key, true, before)?;
                Ok(before)
            });
            match done {
                Ok(before) => kept.applied(key, before),
                // 權限不夠之類：不要每半秒再試。
                Err(_) => kept.leave(key),
            }
        }
        // 還是我們設的樣子才還原。
        Step::Off(key, before) => {
            if proc::efficiency_on(key).unwrap_or(false) {
                let _ = proc::set_efficiency(key, false, before);
            }
        }
    }
}

fn on_battery() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: 輸出有效。
    unsafe { GetSystemPowerStatus(&mut status) }.is_ok() && status.ACLineStatus == 0
}

/// 清單上的程式現在在跑的處理程序。
fn look(programs: &HashSet<String>) -> Vec<Seen> {
    if programs.is_empty() {
        return Vec::new();
    }
    let names: HashSet<&str> = programs
        .iter()
        .filter_map(|p| p.rsplit('\\').next())
        .collect();
    let front = front_pid().and_then(path_of);
    // 工作管理員自己（含另一個視窗）與系統關鍵程式不碰。
    let own = path_of(std::process::id());
    let mut seen = Vec::new();
    for (pid, parent, name) in processes() {
        if !names.contains(name.to_lowercase().as_str()) || is_critical_image(&name) {
            continue;
        }
        let Ok(handle) = open_process(PROCESS_QUERY_LIMITED_INFORMATION, pid) else {
            continue;
        };
        let Some(path) = query::image_path(handle.0, PROCESS_NAME_WIN32) else {
            continue;
        };
        let path = path.to_lowercase();
        let Some(created) = query::creation_time(handle.0) else {
            continue;
        };
        if !programs.contains(&path) || own.as_deref() == Some(path.as_str()) {
            continue;
        }
        let key = ProcessKey { pid, created };
        seen.push(Seen {
            key,
            parent: Some(parent),
            front: front.as_deref() == Some(path.as_str()),
            efficient: proc::eco_on(key).unwrap_or(false),
            intact: proc::efficiency_on(key).unwrap_or(false),
        });
    }
    seen
}

fn path_of(pid: u32) -> Option<String> {
    let handle = open_process(PROCESS_QUERY_LIMITED_INFORMATION, pid).ok()?;
    query::image_path(handle.0, PROCESS_NAME_WIN32).map(|p| p.to_lowercase())
}

/// （PID、父 PID、檔名）。
fn processes() -> Vec<(u32, u32, String)> {
    let mut out = Vec::new();
    // SAFETY: 快照由 Handle 關；結構大小照填。
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let snapshot = Handle(snapshot);
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot.0, &mut entry).is_ok();
        while more {
            out.push((
                entry.th32ProcessID,
                entry.th32ParentProcessID,
                from_wide(&entry.szExeFile),
            ));
            more = Process32NextW(snapshot.0, &mut entry).is_ok();
        }
    }
    out
}

/// 前景視窗的主人。市集應用的外框是別的程式的，要找裡面那個子視窗。
fn front_pid() -> Option<u32> {
    // SAFETY: 只讀視窗資訊。
    unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        if class_of(window) == "ApplicationFrameWindow" {
            let mut inner = 0u32;
            let _ = EnumChildWindows(
                Some(window),
                Some(core_window),
                LPARAM((&mut inner as *mut u32) as isize),
            );
            if inner != 0 {
                pid = inner;
            }
        }
        (pid != 0).then_some(pid)
    }
}

fn class_of(window: HWND) -> String {
    let mut name = [0u16; 64];
    // SAFETY: 長度照緩衝。
    unsafe { GetClassNameW(window, &mut name) };
    from_wide(&name)
}

unsafe extern "system" fn core_window(window: HWND, found: LPARAM) -> BOOL {
    if class_of(window) != "Windows.UI.Core.CoreWindow" {
        return true.into();
    }
    // SAFETY: `found` 是 `front_pid` 給的 u32，列舉期間有效。
    unsafe { GetWindowThreadProcessId(window, Some(found.0 as *mut u32)) };
    false.into()
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    fn wait(what: impl Fn() -> bool) -> bool {
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            if what() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    /// 只動測試自己開的程式：用自己複製的 ping，路徑跟別人的不一樣。
    #[test]
    fn a_listed_program_in_the_background_is_slowed_and_restored() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target")
            .canonicalize()
            .unwrap()
            .join("test-eco");
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("tm-test-eco.exe");
        let system = std::env::var("SystemRoot").unwrap();
        std::fs::copy(format!(r"{system}\System32\PING.EXE"), &program).unwrap();
        let mut child = std::process::Command::new(&program)
            .args(["-n", "60", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let path = path_of(child.id()).unwrap();
        let handle = open_process(PROCESS_QUERY_LIMITED_INFORMATION, child.id()).unwrap();
        let key = ProcessKey {
            pid: child.id(),
            created: query::creation_time(handle.0).unwrap(),
        };
        let slowed = || proc::efficiency_on(key).unwrap();
        // 測試可能被低優先權執行，子程序跟著：比開之前的值。
        let before = proc::priority_of(key).unwrap();

        let mut keeper = EcoKeeper::start();
        keeper.set(std::slice::from_ref(&path), false);
        assert!(wait(slowed), "背景沒有開效率模式");
        // 取消勾選：還原。
        keeper.set(&[], false);
        assert!(wait(|| !slowed()), "取消後沒有還原");
        assert_eq!(proc::priority_of(key).unwrap(), before);
        // 結束時還原。
        keeper.set(&[path], false);
        assert!(wait(slowed));
        keeper.stop();
        assert!(!slowed());
        assert_eq!(proc::priority_of(key).unwrap(), before);

        // 兩個擁有者交接。
        let mut first = Recorder::role(&folder, "efficiency");
        let mut second = Recorder::role(&folder, "efficiency");
        let one = EcoKeeper::start();
        let mut two = EcoKeeper::start();
        let list = [path_of(child.id()).unwrap()];
        let turn = |keeper: &EcoKeeper, role: &mut Recorder, list: &[String]| {
            keep_as_owner(Some(role), list, |programs| keeper.set(programs, false))
        };
        assert!(turn(&one, &mut first, &list));
        assert!(wait(slowed));
        assert!(!turn(&two, &mut second, &list), "第二個不可以同時做");
        // 第一個清掉清單：回來時已經還原，第二個才接得到。
        assert!(!turn(&one, &mut first, &[]));
        assert!(!slowed(), "放掉角色前沒有還原完");
        assert!(turn(&two, &mut second, &list));
        assert!(wait(slowed), "接手的沒有開效率模式");
        // 結束：先停（還原）再放角色。
        two.stop();
        second.release();
        assert!(!slowed());
        assert_eq!(proc::priority_of(key).unwrap(), before);

        child.kill().unwrap();
        child.wait().unwrap();
        let _ = std::fs::remove_dir_all(folder);
    }
}
