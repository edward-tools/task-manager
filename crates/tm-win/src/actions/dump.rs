//! 啟動 `tm-dump.exe` 並盯著它。傾印本身只在那個執行檔裡做。

use std::fs::File;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use tm_core::ProcessKey;
use tm_core::action::*;
use tm_core::dump_exit;
use tm_core::i18n::Localized;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    FILE_DISPOSITION_INFO, FILE_NAME_NORMALIZED, FileDispositionInfo,
    GETFINALPATHNAMEBYHANDLE_FLAGS, GetFinalPathNameByHandleW, GetLongPathNameW,
    SetFileInformationByHandle, VOLUME_NAME_DOS,
};
use windows::core::PCWSTR;

use super::proc::Result;
use crate::admin::sha256;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 啟動時記下的 `tm-dump.exe`。平常不開著它，升級才換得掉。
pub struct Dumper {
    path: PathBuf,
    content: Vec<u8>,
    /// 記下的就是出版時的那一個（沒有記雜湊的開發版一律算是）。
    genuine: bool,
}

impl Dumper {
    /// `expected`：出版時 `tm-dump.exe` 的 SHA-256；不符的記下來，之後一律不執行。
    pub fn remember(path: &Path, expected: Option<[u8; 32]>) -> Option<Self> {
        let mut file = File::open(path).ok()?;
        // 路上的捷徑已經解開的路徑，之後啟動的才是記下的那一個。
        let real = final_path(&file).ok()?;
        let mut content = Vec::new();
        file.read_to_end(&mut content).ok()?;
        let genuine = expected
            .is_none_or(|expected| sha256(&content) == Some(expected) && is_itself(path, &real));
        Some(Self {
            path: real,
            content,
            genuine,
        })
    }

    /// 握住、核對、啟動。握到傾印結束（回傳值丟掉）為止：期間別的程式改寫、改名、
    /// 刪除 `tm-dump.exe` 都會被擋（升級也是，安裝程式會失敗退回）。
    pub fn start(&self, key: ProcessKey, path: &str) -> Result<Running> {
        let held = hold_dumper(self)?;
        let mut running = Running::start(&self.path, key, path)?;
        running._held = Some(held);
        Ok(running)
    }
}

/// `path` 這個檔案本身沒有被換成連到別處的捷徑：真正位置＝資料夾的真正位置加檔名。
pub(crate) fn is_itself(path: &Path, real: &Path) -> bool {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return false;
    };
    open_folder(folder)
        .and_then(|f| final_path(&f))
        .is_ok_and(|folder| {
            folder.join(name).to_string_lossy().to_lowercase()
                == real.to_string_lossy().to_lowercase()
        })
}

/// 開資料夾（只為了問它的真正位置）。
pub(crate) fn open_folder(path: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;

    // FILE_FLAG_BACKUP_SEMANTICS：資料夾要帶這個才開得起來。
    std::fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(0x0200_0000)
        .open(path)
}

/// 拿掉 `\\?\` 前綴（Shell 不一定認得）。
pub(crate) fn plain_path(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

/// 問開著的那個控制代碼它實際是哪個檔案（不照路徑再找一次）。
pub(crate) fn final_path(file: &File) -> std::io::Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;

    let mut buffer = vec![0u16; 32_768];
    // SAFETY: 控制代碼在 `file` 活著時有效；長度跟著緩衝區走。
    let length = unsafe {
        GetFinalPathNameByHandleW(
            HANDLE(file.as_raw_handle()),
            &mut buffer,
            GETFINALPATHNAMEBYHANDLE_FLAGS(FILE_NAME_NORMALIZED.0 | VOLUME_NAME_DOS.0),
        )
    } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(std::io::Error::last_os_error());
    }
    Ok(std::ffi::OsString::from_wide(&buffer[..length]).into())
}

pub fn dumper_unopened() -> &'static str {
    tm_core::t!(win::action::dumper_unopened)
}

fn replaced() -> ActionError {
    ActionError::failed(|| dumper_replaced().to_owned())
}

fn unopened(error: std::io::Error) -> ActionError {
    match error.kind() {
        std::io::ErrorKind::NotFound => replaced(),
        _ => ActionError::failed(|| dumper_unopened().to_owned()),
    }
}

/// 握住 `tm-dump.exe` 並核對還是啟動時的那一個。回傳的檔案要握到傾印結束。
fn hold_dumper(dumper: &Dumper) -> Result<File> {
    use std::os::windows::fs::OpenOptionsExt;

    // 只讓別人讀（啟動它也算讀）。
    const FILE_SHARE_READ: u32 = 1;
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&dumper.path)
        .map_err(unopened)?;
    check_held(held, dumper)
}

/// 握住之後路上的資料夾就改不了名，也就換不成捷徑。所以只要握到的檔案本身就在
/// 記下的路徑上，之後照那個路徑啟動的一定是它。開檔時路徑被導到別處的，這裡擋下。
fn check_held(mut held: File, dumper: &Dumper) -> Result<File> {
    if final_path(&held).map_err(unopened)? != dumper.path {
        return Err(replaced());
    }
    let mut content = Vec::new();
    held.read_to_end(&mut content).map_err(unopened)?;
    if content != dumper.content {
        return Err(replaced());
    }
    if !dumper.genuine {
        return Err(ActionError::failed(|| dumper_mismatch().to_owned()));
    }
    Ok(held)
}

pub fn dumper_mismatch() -> &'static str {
    tm_core::t!(win::action::dumper_mismatch)
}

pub fn dumper_replaced() -> &'static str {
    tm_core::t!(win::action::dumper_replaced)
}

/// 刪掉開著的這個檔案（控制代碼要有 DELETE 權限）；最後一個控制代碼關掉時消失。
/// 不照路徑找：路上的資料夾換過也不會刪到別處的同名檔案。
fn delete_open_file(file: &File) {
    use std::os::windows::io::AsRawHandle;

    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: 控制代碼在 `file` 活著時有效；結構大小照型別。
    let _ = unsafe {
        SetFileInformationByHandle(
            HANDLE(file.as_raw_handle()),
            FileDispositionInfo,
            std::ptr::from_ref(&info).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    };
}

/// 使用者選的路徑照字面該在哪裡：磁碟代號或共用資料夾問它的真正位置（對應的
/// 網路磁碟、`subst`），後面的資料夾照字面接上，短檔名換成長的。
fn literal_location(path: &Path) -> std::io::Result<PathBuf> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};

    let full = std::path::absolute(path)?;
    let wide: Vec<u16> = full.as_os_str().encode_wide().chain([0]).collect();
    let mut long = vec![0u16; 32_768];
    // SAFETY: 輸入以 0 結尾；長度跟著緩衝區走。
    let length = unsafe { GetLongPathNameW(PCWSTR(wide.as_ptr()), Some(&mut long)) } as usize;
    let full = match length {
        0 => full,
        n if n < long.len() => PathBuf::from(std::ffi::OsString::from_wide(&long[..n])),
        _ => full,
    };
    let root: PathBuf = full
        .components()
        .take_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
        .collect();
    let rest = full.strip_prefix(&root).map_err(std::io::Error::other)?;
    Ok(final_path(&open_folder(&root)?)?.join(rest))
}

/// 只建新檔（不覆蓋既有檔案），並確認真的建在使用者選的地方。
fn create_dump(path: &Path) -> Result<File> {
    use std::os::windows::fs::OpenOptionsExt;

    // GENERIC_READ | GENERIC_WRITE | DELETE：清半成品要用這個控制代碼刪。
    const ACCESS: u32 = 0x8000_0000 | 0x4000_0000 | 0x0001_0000;
    let create_failed = |e: std::io::Error| {
        ActionError::failed(|| tm_core::t!(win::dump::create_failed(&e.to_string())))
    };
    let file = std::fs::OpenOptions::new()
        .write(true)
        .access_mode(ACCESS)
        .create_new(true)
        .open(path)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => {
                ActionError::failed(|| tm_core::t!(win::action::file_exists).to_owned())
            }
            std::io::ErrorKind::PermissionDenied => {
                if super::proc::self_elevated() {
                    ActionError::Denied
                } else {
                    ActionError::NeedsAdmin
                }
            }
            std::io::ErrorKind::StorageFull => {
                ActionError::failed(|| tm_core::t!(win::action::disk_full).to_owned())
            }
            _ => create_failed(e),
        })?;
    let checked = final_path(&file).and_then(|real| Ok((real, literal_location(path)?)));
    let error = match checked {
        Ok((real, chosen))
            if real.to_string_lossy().to_lowercase() == chosen.to_string_lossy().to_lowercase() =>
        {
            return Ok(file);
        }
        Ok((real, _)) => {
            let real = plain_path(&real).display().to_string();
            ActionError::failed(|| tm_core::t!(win::action::dump_moved(&real)))
        }
        Err(error) => create_failed(error),
    };
    delete_open_file(&file);
    Err(error)
}

/// 正在寫的傾印。丟掉時不中斷（tm 關掉也讓它寫完，失敗它自己會清）。
pub struct Running {
    child: Child,
    path: PathBuf,
    /// 建檔時的控制代碼：`tm-dump.exe` 寫的就是它，沒寫完也用它刪。結束後放掉。
    file: Option<File>,
    /// 核對過的 `tm-dump.exe`，握到丟掉為止。
    _held: Option<File>,
}

impl Running {
    pub fn start(dumper: &Path, key: ProcessKey, path: &str) -> Result<Self> {
        let path = PathBuf::from(path);
        if !path.is_absolute() {
            return Err(ActionError::failed(|| {
                tm_core::t!(win::action::choose_full_path).to_owned()
            }));
        }
        // 不覆蓋既有檔案：之後清半成品時才不會刪到別人的。
        if path.exists() {
            return Err(ActionError::failed(|| {
                tm_core::t!(win::action::file_exists).to_owned()
            }));
        }
        // 檔案在這裡建好，`tm-dump.exe` 從標準輸出拿到它：它被強制結束也清得掉。
        let file = create_dump(&path)?;
        let started = file.try_clone().and_then(|out| {
            Command::new(dumper)
                .args(["--pid", &key.pid.to_string()])
                .args(["--created", &key.created.to_string()])
                .arg("--out")
                .arg(&path)
                .args(["--into", "stdout"])
                .env("TM_DUMP_BOTH", "1")
                .stdout(Stdio::from(out))
                .stderr(Stdio::piped())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
        });
        let child = started.map_err(|e| {
            delete_open_file(&file);
            ActionError::failed(|| tm_core::t!(win::action::dumper_start_failed(&e.to_string())))
        })?;
        Ok(Self {
            child,
            path,
            file: Some(file),
            _held: None,
        })
    }

    pub fn written(&self) -> u64 {
        self.file
            .as_ref()
            .and_then(|file| file.metadata().ok())
            .map_or(0, |m| m.len())
    }

    /// 結束了就回傳結果；失敗時確定半成品不在。
    pub fn poll(&mut self) -> Option<Result<Done>> {
        let status = match self.child.try_wait() {
            Ok(None) => return None,
            Ok(Some(status)) => status,
            Err(e) => {
                return Some(Err(ActionError::failed(|| {
                    tm_core::t!(win::action::dumper_wait_failed(&e.to_string()))
                })));
            }
        };
        if status.success() {
            let bytes = self.written();
            self.file = None;
            return Some(Ok(Done::Dumped {
                path: self.path.to_string_lossy().into_owned(),
                bytes,
            }));
        }
        let mut why = String::new();
        if let Some(mut stderr) = self.child.stderr.take() {
            let _ = stderr.read_to_string(&mut why);
        }
        let error = exit_error(status.code(), why.trim());
        // 被強制結束（當掉、取消）時它沒機會自己清。
        self.discard();
        Some(Err(error))
    }

    pub fn cancel(&mut self) {
        // 已經寫好的留著；還在跑的中斷，中斷的與剛好失敗的都是半成品。
        let finished = match self.child.try_wait() {
            Ok(Some(status)) => status.success(),
            _ => {
                let _ = self.child.kill();
                let _ = self.child.wait();
                false
            }
        };
        if !finished {
            self.discard();
        }
    }

    fn discard(&mut self) {
        if let Some(file) = self.file.take() {
            delete_open_file(&file);
        }
    }
}

fn exit_error(code: Option<i32>, why: &str) -> ActionError {
    match code {
        Some(dump_exit::GONE) => ActionError::Gone,
        Some(dump_exit::REPLACED) => ActionError::Replaced,
        Some(dump_exit::ACCESS) => {
            if super::proc::self_elevated() {
                ActionError::Denied
            } else {
                ActionError::NeedsAdmin
            }
        }
        Some(dump_exit::DISK_FULL) => {
            ActionError::failed(|| tm_core::t!(win::action::disk_full).to_owned())
        }
        _ if why.is_empty() => {
            ActionError::failed(|| tm_core::t!(win::action::dumper_crashed).to_owned())
        }
        // tm-dump 回兩種語言，中間用 U+001F 隔開。
        _ => ActionError::Failed(match why.split_once('\u{1f}') {
            Some((zh, en)) => Localized {
                zh: zh.to_owned(),
                en: en.to_owned(),
            },
            None => why.into(),
        }),
    }
}

/// 盯到寫完（或取消）。
pub fn watch(mut running: Running, written: &AtomicU64, cancel: &Arc<AtomicBool>) -> Result<Done> {
    loop {
        if cancel.load(Ordering::Relaxed) {
            running.cancel();
            return Err(ActionError::Cancelled);
        }
        written.store(running.written(), Ordering::Relaxed);
        if let Some(result) = running.poll() {
            return result;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 扮 `tm-dump.exe` 的批次檔（寫一半就失敗）。
    fn failing_dumper(folder: &Path) -> PathBuf {
        let path = folder.join("fails.cmd");
        std::fs::write(&path, "@echo half\r\n@exit /b 1\r\n").unwrap();
        path
    }

    fn finish(mut running: Running) -> Result<Done> {
        loop {
            if let Some(result) = running.poll() {
                return result;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    const NOBODY: ProcessKey = ProcessKey { pid: 4, created: 1 };

    /// 寫到一半失敗：半成品用建檔時的控制代碼刪掉。
    #[test]
    fn a_failed_dump_leaves_nothing() {
        let (folder, _) = dumper_folder("partial");
        let out = folder.join("out.dmp");
        let running = Running::start(&failing_dumper(&folder), NOBODY, &out.to_string_lossy());
        assert!(finish(running.unwrap()).is_err());
        assert!(!out.exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// 選的資料夾是連到別處的捷徑：不寫，別處原有的同名檔案也不動。
    #[test]
    fn a_folder_that_leads_elsewhere_is_refused() {
        let (folder, _) = dumper_folder("elsewhere");
        let [target, link] = ["target", "link"].map(|name| folder.join(name));
        std::fs::create_dir(&target).unwrap();
        junction(&link, &target);
        let dumper = failing_dumper(&folder);
        let start = |out: &Path| Running::start(&dumper, NOBODY, &out.to_string_lossy());

        let refused = start(&link.join("new.dmp"));
        assert!(
            matches!(&refused, Err(ActionError::Failed(m)) if m.zh.contains("連到別處")),
            "{:?}",
            refused.err()
        );
        assert!(!target.join("new.dmp").exists());

        std::fs::write(target.join("old.dmp"), b"mine").unwrap();
        assert!(start(&link.join("old.dmp")).is_err());
        assert_eq!(std::fs::read(target.join("old.dmp")).unwrap(), b"mine");
        std::fs::remove_dir(link).unwrap();
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// 大小寫、`/`、`..`、短檔名是同一個地方，照常寫。
    #[test]
    fn the_same_folder_spelled_differently_is_accepted() {
        let (folder, _) = dumper_folder("spelled");
        std::fs::create_dir_all(folder.join("A Long Folder Name")).unwrap();
        let text = folder.to_string_lossy().to_uppercase().replace('\\', "/");
        let file = create_dump(Path::new(&format!(
            "{text}/a long folder name/../A LONG FOLDER NAME/x.dmp"
        )));
        assert!(file.is_ok(), "{:?}", file.err());
        drop(file);
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// 每個測試自己的資料夾，裡面放一支扮 `tm-dump.exe` 的程式（這支測試執行檔）。
    fn dumper_folder(name: &str) -> (PathBuf, PathBuf) {
        let folder = std::env::temp_dir().join(format!("tm-dumper-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("tm-dump.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &path).unwrap();
        (folder, path)
    }

    fn runs(path: &Path) -> bool {
        std::process::Command::new(path)
            .arg("--list")
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap()
            .success()
    }

    /// 平常不占用：升級時改得了名、換得掉，資料夾也改得了名。
    #[test]
    fn the_idle_dumper_can_be_renamed_and_replaced() {
        let (folder, path) = dumper_folder("idle");
        let dumper = Dumper::remember(&path, None).unwrap();
        std::fs::rename(&path, folder.join("old.exe")).unwrap();
        std::fs::write(&path, b"new").unwrap();
        std::fs::remove_file(&path).unwrap();
        let moved = folder.with_extension("moved");
        std::fs::rename(&folder, &moved).unwrap();
        drop(dumper);
        std::fs::remove_dir_all(moved).unwrap();
    }

    /// 提權後要執行的傾印程式放在使用者寫得到的資料夾：傾印期間握住它就換不掉，
    /// 而且照樣能啟動。
    #[test]
    fn the_held_dumper_cannot_be_replaced_but_still_runs() {
        let (folder, path) = dumper_folder("held");
        let dumper = Dumper::remember(&path, None).unwrap();

        let held = hold_dumper(&dumper).unwrap();
        let written = std::fs::OpenOptions::new().write(true).open(&path).is_ok();
        let renamed = std::fs::rename(&path, folder.join("old.exe")).is_ok();
        let removed = !renamed && std::fs::remove_file(&path).is_ok();
        let folder_renamed = std::fs::rename(&folder, folder.with_extension("moved")).is_ok();
        assert_eq!(
            [written, renamed, removed, folder_renamed],
            [false; 4],
            "[改寫, 改名, 刪除, 資料夾改名]"
        );
        assert!(runs(&dumper.path));

        drop(held);
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// 內容換過（例如剛升級完）、檔案不見、路上換成捷徑，都不執行。
    #[test]
    fn a_replaced_dumper_is_refused() {
        let (folder, path) = dumper_folder("replaced");
        let dumper = Dumper::remember(&path, None).unwrap();
        let refused = |dumper: &Dumper| matches!(hold_dumper(dumper), Err(ActionError::Failed(m)) if &*m == dumper_replaced());
        assert!(hold_dumper(&dumper).is_ok());

        // 長度一樣、只差一個位元組。
        let mut other = std::fs::read(&path).unwrap();
        *other.last_mut().unwrap() ^= 1;
        std::fs::write(&path, &other).unwrap();
        assert!(refused(&dumper), "內容換過");

        std::fs::remove_file(&path).unwrap();
        assert!(refused(&dumper), "檔案不見");

        // 資料夾搬走，原地換成指向它的目錄連接點：內容一樣也不認。
        std::fs::write(&path, &dumper.content).unwrap();
        let moved = folder.with_extension("moved");
        std::fs::rename(&folder, &moved).unwrap();
        let linked = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&folder, &moved])
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(linked.success());
        assert!(refused(&dumper), "路上換成捷徑");

        std::fs::remove_dir(folder).unwrap();
        std::fs::remove_dir_all(moved).unwrap();
    }

    fn junction(link: &Path, target: &Path) {
        let linked = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([link, target])
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(linked.success());
    }

    /// `base\outer\inner\tm-dump.exe`：握住期間每一層上層資料夾都改不了名。
    #[test]
    fn no_folder_above_a_held_dumper_can_be_renamed() {
        let (base, seed) = dumper_folder("above");
        let inner = base.join(r"outer\inner");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::rename(seed, inner.join("tm-dump.exe")).unwrap();
        let dumper = Dumper::remember(&inner.join("tm-dump.exe"), None).unwrap();
        let held = hold_dumper(&dumper).unwrap();
        for folder in [inner.as_path(), &base.join("outer"), &base] {
            let moved = folder.with_extension("moved");
            assert!(std::fs::rename(folder, moved).is_err(), "{folder:?}");
        }
        drop(held);
        std::fs::remove_dir_all(base).unwrap();
    }

    /// 開檔那一刻路徑被連接點導到一份內容相同的檔案，核對前又換回原樣：
    /// 照路徑再查一次看不出來，問握住的控制代碼才看得出來。
    #[test]
    fn a_file_opened_through_a_swapped_path_is_refused() {
        let (base, seed) = dumper_folder("redirect");
        let [real, decoy, parked] = ["real", "decoy", "parked"].map(|name| base.join(name));
        for folder in [&real, &decoy] {
            std::fs::create_dir(folder).unwrap();
            std::fs::copy(&seed, folder.join("tm-dump.exe")).unwrap();
        }
        let dumper = Dumper::remember(&real.join("tm-dump.exe"), None).unwrap();

        std::fs::rename(&real, &parked).unwrap();
        junction(&real, &decoy);
        let opened = File::open(&dumper.path).unwrap();
        std::fs::remove_dir(&real).unwrap();
        std::fs::rename(&parked, &real).unwrap();

        assert_eq!(std::fs::canonicalize(&dumper.path).unwrap(), dumper.path);
        assert!(matches!(
            check_held(opened, &dumper),
            Err(ActionError::Failed(m)) if &*m == dumper_replaced()
        ));
        std::fs::remove_dir_all(base).unwrap();
    }

    /// 另一個執行緒一直把資料夾換成連接點再換回來：握得成的，路徑指的一定是握住的那一份。
    #[test]
    fn whatever_is_held_stays_at_the_path_while_junctions_swap() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::{Duration, Instant};

        let (base, seed) = dumper_folder("swap");
        let [real, decoy, parked, link] =
            ["real", "decoy", "parked", "link"].map(|name| base.join(name));
        for folder in [&real, &decoy] {
            std::fs::create_dir(folder).unwrap();
            std::fs::copy(&seed, folder.join("tm-dump.exe")).unwrap();
        }
        junction(&link, &decoy);
        let dumper = Dumper::remember(&real.join("tm-dump.exe"), None).unwrap();
        let stop = AtomicBool::new(false);
        let (mut held_times, mut refused_times) = (0, 0);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let retry = |from: &Path, to: &Path| {
                    while std::fs::rename(from, to).is_err() {
                        std::thread::yield_now();
                    }
                };
                let pause = || std::thread::sleep(Duration::from_millis(3));
                while !stop.load(Ordering::Relaxed) {
                    // 握住的時候這一步會失敗。
                    if std::fs::rename(&real, &parked).is_ok() {
                        retry(&link, &real);
                        pause();
                        retry(&real, &link);
                        retry(&parked, &real);
                    }
                    pause();
                }
            });
            let until = Instant::now() + Duration::from_secs(20);
            while (held_times < 20 || refused_times < 20) && Instant::now() < until {
                match hold_dumper(&dumper) {
                    Ok(held) => {
                        held_times += 1;
                        std::thread::sleep(Duration::from_millis(5));
                        let at_path = File::open(&dumper.path).unwrap();
                        assert_eq!(final_path(&at_path).unwrap(), dumper.path);
                        assert_eq!(final_path(&held).unwrap(), dumper.path);
                    }
                    Err(_) => refused_times += 1,
                }
            }
            stop.store(true, Ordering::Relaxed);
        });
        assert!(
            held_times >= 20 && refused_times >= 20,
            "握住 {held_times} 次、拒絕 {refused_times} 次"
        );
        std::fs::remove_dir(link).unwrap();
        std::fs::remove_dir_all(base).unwrap();
    }
}
