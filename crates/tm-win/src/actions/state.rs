//! 動作與資料來源共用的狀態：讀到的提權資料、歷程的起算時間。

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use tm_core::action::ElevatedStatus;
use tm_core::elevated::ElevatedData;

const SINCE_FILE: &str = "history-since.txt";

#[derive(Default)]
struct Inner {
    data: Option<Arc<ElevatedData>>,
    /// 使用者按過「刪除使用歷程」的時間（FILETIME）。
    since: u64,
    folder: Option<PathBuf>,
}

#[derive(Default)]
pub struct SharedState(Mutex<Inner>);

impl SharedState {
    /// `folder` 給了就讀寫那裡的起算時間。
    pub fn new(folder: Option<PathBuf>) -> Arc<Self> {
        let since = folder
            .as_ref()
            .and_then(|f| std::fs::read_to_string(f.join(SINCE_FILE)).ok())
            .and_then(|t| t.trim().parse().ok())
            .unwrap_or(0);
        Arc::new(Self(Mutex::new(Inner {
            data: None,
            since,
            folder,
        })))
    }

    /// 整個程式共用的那一份（設定資料夾在 `%LOCALAPPDATA%\TaskManagerTm`）。
    pub fn global() -> Arc<Self> {
        static SHARED: OnceLock<Arc<SharedState>> = OnceLock::new();
        SHARED
            .get_or_init(|| {
                Self::new(
                    std::env::var_os("LOCALAPPDATA")
                        .map(|p| PathBuf::from(p).join("TaskManagerTm")),
                )
            })
            .clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn data(&self) -> Option<Arc<ElevatedData>> {
        self.lock().data.clone()
    }

    pub fn set_data(&self, data: ElevatedData) {
        self.lock().data = Some(Arc::new(data));
    }

    pub fn history_since(&self) -> u64 {
        self.lock().since
    }

    pub fn set_history_since(&self, since: u64) -> std::io::Result<()> {
        let mut inner = self.lock();
        if let Some(folder) = &inner.folder {
            std::fs::create_dir_all(folder)?;
            std::fs::write(folder.join(SINCE_FILE), since.to_string())?;
        }
        inner.since = since;
        Ok(())
    }

    pub fn status(&self) -> ElevatedStatus {
        let data = self.data();
        ElevatedStatus {
            loaded: data.is_some(),
            startup_date: data.as_ref().and_then(|d| {
                let recorded = d.boot.as_ref().ok()?.recorded;
                crate::sys::local_time(recorded)
            }),
            startup_error: data
                .as_ref()
                .and_then(|d| d.boot.as_ref().err().map(ToString::to_string)),
        }
    }
}
