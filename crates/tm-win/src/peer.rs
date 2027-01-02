//! 找檔案總管 FM、叫它開所在資料夾並選好。
//! 只列舉行程、讀版本資訊、啟動它；不動任何檔案與別的行程。

use std::path::{Path, PathBuf};
use std::process::Command;

use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use crate::sys::{Handle, from_wide};

/// FM 主程式的檔名：新的在前（1.8.1 起改名），舊的也認。
const PROGRAMS: [&str; 2] = ["FileManagerFm.exe", "fm.exe"];
/// 安裝版的資料夾（跟 FM 的 `mkmsi` 一樣）。
const FOLDER: &str = "FileManagerFm";
const PRODUCT: &str = "檔案總管 FM";
const OLDEST: (u16, u16, u16) = (1, 6, 0);

/// 先看正在執行的，再看安裝版；版本資訊不對的當沒有。會列舉行程、讀檔，要在背景叫。
pub fn find_file_manager() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    usable_file_manager(file_manager_candidates(running_programs, local))
}

/// 要看的位置，照先後：正在執行的（新檔名先）、安裝位置（新檔名先）。
pub fn file_manager_candidates(
    running: impl Fn(&str) -> Vec<PathBuf>,
    local_app_data: Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = PROGRAMS.iter().flat_map(|name| running(name)).collect();
    if let Some(local) = local_app_data {
        let folder = local.join("Programs").join(FOLDER);
        found.extend(PROGRAMS.map(|name| folder.join(name)));
    }
    found
}

/// 第一個版本合用的。
pub fn usable_file_manager(candidates: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    candidates.into_iter().find(|file| accepted(file))
}

fn accepted(file: &Path) -> bool {
    file.to_str()
        .and_then(crate::files::product_version)
        .is_some_and(|(product, version)| product == PRODUCT && version >= OLDEST)
}

/// 同一個使用者、同一個登入工作階段裡叫這個名字的行程的程式檔。
pub fn running_programs(name: &str) -> Vec<PathBuf> {
    // SAFETY: 沒有指標參數。
    let me = unsafe { GetCurrentProcessId() };
    let (Some(mine), session) = (user_of(me), session_of(me)) else {
        return Vec::new();
    };
    // SAFETY: 回傳的控制代碼交給 Handle 關閉。
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return Vec::new();
    };
    let snapshot = Handle(snapshot);
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut found = Vec::new();
    // SAFETY: entry 的大小已填。
    let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) }.is_ok();
    while more {
        let id = entry.th32ProcessID;
        if from_wide(&entry.szExeFile).eq_ignore_ascii_case(name)
            && session_of(id) == session
            && user_of(id).as_deref() == Some(mine.as_str())
            && let Some(file) = program_of(id)
        {
            found.push(PathBuf::from(file));
        }
        // SAFETY: 同上。
        more = unsafe { Process32NextW(snapshot.0, &mut entry) }.is_ok();
    }
    found
}

pub(crate) fn session_of(process: u32) -> Option<u32> {
    let mut session = 0;
    // SAFETY: session 可寫。
    unsafe { ProcessIdToSessionId(process, &mut session) }
        .ok()
        .map(|()| session)
}

fn open_limited(process: u32) -> Option<Handle> {
    // SAFETY: 回傳的控制代碼交給 Handle 關閉。
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) }
        .ok()
        .map(Handle)
}

fn program_of(process: u32) -> Option<String> {
    crate::query::image_path(open_limited(process)?.0, PROCESS_NAME_WIN32)
}

/// 這個行程的使用者（SID 文字）；讀不到是 `None`。
pub(crate) fn user_of(process: u32) -> Option<String> {
    let process = open_limited(process)?;
    let mut token = Default::default();
    // SAFETY: token 可寫。
    unsafe { OpenProcessToken(process.0, TOKEN_QUERY, &mut token) }.ok()?;
    let token = Handle(token);
    // u64 保證對齊；TOKEN_USER 加最長的 SID 不到 128 位元組。
    let mut buffer = [0u64; 32];
    let mut returned = 0;
    // SAFETY: 緩衝大小如下。
    unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            &mut returned,
        )
    }
    .ok()?;
    // SAFETY: 呼叫成功，緩衝開頭是 TOKEN_USER，SID 指向同一塊緩衝區。
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    crate::query::sid_string(user.User.Sid)
}

/// `FileManagerFm.exe --select <完整路徑>`：參數一個一個傳。
pub(crate) fn select_in_file_manager(manager: &str, path: &str) -> std::io::Result<()> {
    let child = Command::new(manager).arg("--select").arg(path).spawn()?;
    // 讓它（或它轉交的那個）能到最前面。
    // SAFETY: 只傳行程編號。
    let _ = unsafe { AllowSetForegroundWindow(child.id()) };
    Ok(())
}

/// 要經過檔案總管（TM 是系統管理員身分時）只能給一整串參數：照 C 執行階段的規則加引號。
pub fn file_manager_arguments(path: &str) -> String {
    let mut out = String::from("--select \"");
    let mut slashes = 0;
    for c in path.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', slashes + 1));
                slashes = 0;
            }
            _ => slashes = 0,
        }
        out.push(c);
    }
    // 結尾的反斜線（磁碟根目錄）要加倍，不然會把引號吃掉。
    out.extend(std::iter::repeat_n('\\', slashes));
    out.push('"');
    out
}
