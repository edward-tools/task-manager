//! 「記錄者」：同一個設定資料夾同時只有一個視窗能寫紀錄檔。
//!
//! 拿的是具名互斥物件，看的是「這個名字在不在」而不是誰的執行緒握著它：
//! 最後一個控制代碼關掉（放掉角色、關程式、當掉都算）名字就消失，下一個人拿得到。
//! 要寫紀錄檔的功能共用一個視窗裡的同一個 [`Recorder`]；另外再建一個會拿不到。

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::HSTRING;

use crate::sys::Handle;

pub struct Recorder {
    name: HSTRING,
    held: Option<Handle>,
}

impl Recorder {
    /// `folder`＝設定資料夾。預設的資料夾在使用者自己的目錄下，所以每位使用者各一把。
    pub fn new(folder: &Path) -> Self {
        Self::role(folder, "recorder")
    }

    /// 同一套做法的其他「只能有一個」角色（系統匣圖示）。
    pub fn role(folder: &Path, role: &str) -> Self {
        let full = std::path::absolute(folder).unwrap_or_else(|_| folder.to_path_buf());
        let mut hasher = DefaultHasher::new();
        full.to_string_lossy().to_lowercase().hash(&mut hasher);
        // `Global\`：同一個人的兩個登入工作階段也只能有一個在寫。
        let name = format!(r"Global\TaskManagerTm-{role}-{:016x}", hasher.finish());
        Self {
            name: HSTRING::from(name),
            held: None,
        }
    }

    /// 試著當記錄者；已經是就回 `true`。別人握著（或打不開）回 `false`。
    pub fn claim(&mut self) -> bool {
        if self.held.is_some() {
            return true;
        }
        // SAFETY: 名稱在呼叫期間有效；拿到的控制代碼交給 `Handle` 關。
        let Ok(handle) = (unsafe { CreateMutexW(None, false, &self.name) }) else {
            return false;
        };
        // SAFETY: 緊接著上一個呼叫讀它留下的狀態。
        let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let handle = Handle(handle);
        if !existed {
            self.held = Some(handle);
        }
        !existed
    }

    pub fn release(&mut self) {
        self.held = None;
    }
}
