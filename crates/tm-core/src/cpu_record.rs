//! 沒有提權時的歷程 CPU 時間：程式開著的時候自己累加每個應用用掉的秒數。
//!
//! 同一個紀錄檔同時只有一個視窗在記（「記錄者」，鎖在 `tm-win`），其他視窗只讀來顯示，
//! 所以檔案裡只要一直加上新的秒數，不必比對誰算過哪一段。

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH as EPOCH};

use serde::{Deserialize, Serialize};

use crate::elevated::app_key;
use crate::model::{Process, ProcessKey, Snapshot};

/// Unix 紀元相對 FILETIME 紀元的 100 奈秒數。
const UNIX_EPOCH: u64 = 116_444_736_000_000_000;

/// 存檔等鎖的上限；拿到鎖之後就寫完。
const LOCK_LIMIT: Duration = Duration::from_secs(2);
/// 關視窗、關機時最多等多久。
const CLOSE_LIMIT: Duration = Duration::from_secs(1);
/// 讀檔在畫面執行緒上，鎖只等一下下。
const READ_LIMIT: Duration = Duration::from_millis(50);
/// 開程式時的讀檔每次等多久（總共試幾次）。
const LOAD_LIMIT: Duration = Duration::from_millis(250);

/// 記錄者多久寫一次檔、其他視窗多久讀一次（毫秒）。
const SYNC_MS: u64 = 60_000;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    pub name: String,
    /// 執行檔路徑；市集應用程式是套件全名。
    pub path: String,
    pub seconds: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CpuRecord {
    /// 從什麼時候開始記（Unix 毫秒；0＝還沒開始）。
    pub since_ms: u64,
    /// 上次「刪除使用歷程記錄」的時間（Unix 毫秒）；較舊的紀錄不能蓋回來。
    #[serde(default)]
    pub cleared_ms: u64,
    /// 比對鍵（[`app_key`]）→ 累計。
    pub apps: BTreeMap<String, App>,
    /// 還沒寫進檔案的秒數（已經含在 `apps` 裡）。
    #[serde(skip)]
    added: BTreeMap<String, App>,
    /// 開始記之後看過的程序與它上次的累計秒數。
    #[serde(skip)]
    last: HashMap<ProcessKey, u64>,
    /// 開始記的第一筆取樣時間（FILETIME）。
    #[serde(skip)]
    session: u64,
}

/// 一個程序算在哪個應用：套件認套件，其他認完整路徑。
fn identity(process: &Process) -> Option<(String, String)> {
    let traits = &process.info.traits;
    let id = traits
        .package_name
        .get()
        .filter(|name| !name.is_empty())
        .or_else(|| process.info.path.get())?;
    Some((app_key(id), id.to_string()))
}

impl CpuRecord {
    pub fn add(&mut self, snapshot: &Snapshot) {
        if self.since_ms == 0 {
            self.since_ms = snapshot.at_ms;
        }
        if self.session == 0 {
            self.session = UNIX_EPOCH + snapshot.at_ms.saturating_mul(10_000);
        }
        let mut last = HashMap::with_capacity(snapshot.processes.len());
        for process in &snapshot.processes {
            let Some(&now) = process.cpu_seconds.get() else {
                continue;
            };
            let spent = match self.last.get(&process.key) {
                Some(&before) => now.saturating_sub(before),
                // 開始記之後才啟動的，它的秒數全部算進來。
                None if process.key.created >= self.session => now,
                None => 0,
            };
            last.insert(process.key, now);
            // 沒用到 CPU 的不建項目，長開時紀錄才不會一直變大。
            if spent == 0 || process.display_pid().is_none() {
                continue;
            }
            let Some((key, path)) = identity(process) else {
                continue;
            };
            let app = App {
                name: process.info.name.to_string(),
                path,
                seconds: spent,
            };
            count(&mut self.added, &key, &app);
            count(&mut self.apps, &key, &app);
        }
        self.last = last;
    }

    /// 從下一筆取樣開始重新算：那一筆只當基準。
    fn restart(&mut self) {
        self.last.clear();
        self.session = 0;
    }

    /// 「刪除使用歷程記錄」：從現在重新記。
    pub fn clear(&mut self, at_ms: u64) {
        self.apps.clear();
        self.added.clear();
        self.since_ms = 0;
        self.session = 0;
        self.cleared_ms = at_ms;
    }

    /// 換成檔案裡的那一份（[`CpuRecord::save`] 寫下去的、或剛讀到的），
    /// 手上還沒寫進去的秒數留著下次存。有別的視窗刪除過歷程就一起丟掉。
    pub fn absorb(&mut self, written: CpuRecord) {
        // 寫出或讀到之後才按了刪除：舊的那一份不要了。
        if written.cleared_ms < self.cleared_ms {
            return;
        }
        if written.cleared_ms > self.cleared_ms {
            self.added.clear();
            self.cleared_ms = written.cleared_ms;
        }
        for (key, sent) in &written.added {
            if let Some(left) = self.added.get_mut(key) {
                left.seconds = left.seconds.saturating_sub(sent.seconds);
                if left.seconds == 0 {
                    self.added.remove(key);
                }
            }
        }
        self.apps = written.apps;
        self.since_ms = written.since_ms;
        for (key, app) in &self.added {
            count(&mut self.apps, key, app);
        }
    }

    /// 讀紀錄檔。第二個值是要告訴使用者的話。讀不出來時照樣可以記，
    /// 存檔會先讀一次，讀不到就不寫，不會蓋掉原檔。
    pub fn load(file: &Path) -> (CpuRecord, Option<String>) {
        let mut tries = 0;
        loop {
            match locked_read(file, LOAD_LIMIT) {
                Ok(found) => return found,
                // 撞到別的程式正在用：等一下再試。
                Err(_) if tries < 4 => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(error) => {
                    let message = crate::t!(core::record::cpu_unreadable(&error.to_string()));
                    return (CpuRecord::default(), Some(message));
                }
            }
        }
    }

    /// 把還沒寫的秒數加進檔案；回傳寫下去的那一份（交給 [`CpuRecord::absorb`]）。
    /// 沒有新東西就不寫。等鎖最多 [`LOCK_LIMIT`]。
    pub fn save(&self, file: &Path) -> io::Result<CpuRecord> {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        let _lock = lock(file, LOCK_LIMIT)?;
        let mut disk = read(file)?.0;
        let deleted_here = disk.cleared_ms < self.cleared_ms;
        // 檔案比較晚刪除過：以它為準，手上的不寫。
        if disk.cleared_ms <= self.cleared_ms && (deleted_here || self.unsaved()) {
            if deleted_here {
                disk.clear(self.cleared_ms);
            }
            for (key, app) in &self.added {
                count(&mut disk.apps, key, app);
            }
            if self.since_ms > 0 && (disk.since_ms == 0 || self.since_ms < disk.since_ms) {
                disk.since_ms = self.since_ms;
            }
            write(file, &disk)?;
        }
        disk.added = self.added.clone();
        Ok(disk)
    }

    /// 有沒有還沒寫進檔案的秒數。
    pub fn unsaved(&self) -> bool {
        !self.added.is_empty()
    }

    /// 這個歷程項目記到的秒數；`id` 是套件代號或執行檔路徑。
    pub fn seconds(&self, id: &str) -> Option<u64> {
        self.apps.get(&app_key(id)).map(|app| app.seconds)
    }
}

fn count(apps: &mut BTreeMap<String, App>, key: &str, more: &App) {
    match apps.get_mut(key) {
        Some(app) => app.seconds = app.seconds.saturating_add(more.seconds),
        None => {
            apps.insert(key.to_owned(), more.clone());
        }
    }
}

/// 先寫暫存檔再改名；失敗就把暫存檔刪掉。
fn write(file: &Path, record: &CpuRecord) -> io::Result<()> {
    let bytes = serde_json::to_vec(record)?;
    let temp = file.with_extension(format!("{}.tmp", std::process::id()));
    let done = fs::write(&temp, bytes).and_then(|()| fs::rename(&temp, file));
    if done.is_err() {
        let _ = fs::remove_file(&temp);
    }
    done
}

/// 讀跟寫用的同一把鎖；放掉回傳值就解開。`limit` 是最多等多久。
fn lock(file: &Path, limit: Duration) -> io::Result<fs::File> {
    let lock = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(file.with_extension("lock"))?;
    let start = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(TryLockError::WouldBlock) if start.elapsed() < limit => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(TryLockError::WouldBlock) => {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    crate::t!(core::record::busy),
                ));
            }
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
}

fn locked_read(file: &Path, limit: Duration) -> io::Result<(CpuRecord, Option<String>)> {
    // 資料夾還沒建：一定沒有紀錄，不必為了讀去建它。
    if !file.parent().is_some_and(Path::is_dir) {
        return read(file);
    }
    let _lock = lock(file, limit)?;
    read(file)
}

/// 畫面手上的那一份紀錄加上寫檔。是不是記錄者由呼叫端給（一個布林值）：
/// 是的話累計並寫檔，不是的話只讀檔顯示。
#[derive(Default)]
pub struct CpuKeeper {
    record: CpuRecord,
    /// `None`：只記在記憶體裡。
    file: Option<PathBuf>,
    recording: bool,
    /// 上次寫檔或讀檔那一筆取樣的時間。
    synced_ms: u64,
    /// 正在背景寫的那一次。
    writing: Option<JoinHandle<io::Result<CpuRecord>>>,
}

impl CpuKeeper {
    /// 第二個值是要告訴使用者的話。
    pub fn new(file: Option<PathBuf>) -> (Self, Option<String>) {
        let (record, warning) = file
            .as_deref()
            .map_or_else(Default::default, CpuRecord::load);
        let keeper = Self {
            record,
            file,
            ..Self::default()
        };
        (keeper, warning)
    }

    pub fn record(&self) -> &CpuRecord {
        &self.record
    }

    /// 一筆取樣。第一個值＝該寫檔了（呼叫 [`CpuKeeper::start_write`]）；
    /// 第二個值是要告訴使用者的話。
    pub fn sample(&mut self, snapshot: &Snapshot, recorder: bool) -> (bool, Option<String>) {
        let mut warning = None;
        // 剛接手：重新讀檔，從這一筆開始算。
        if recorder && !self.recording {
            warning = self.reload();
            self.record.restart();
            self.synced_ms = snapshot.at_ms;
        }
        self.recording = recorder;
        if recorder {
            self.record.add(snapshot);
        }
        if snapshot.at_ms.saturating_sub(self.synced_ms) < SYNC_MS {
            return (false, warning);
        }
        self.synced_ms = snapshot.at_ms;
        if recorder {
            (self.file.is_some() && self.record.unsaved(), warning)
        } else {
            // 讀不到就先留著舊的，下次再讀。
            (false, self.reload())
        }
    }

    fn reload(&mut self) -> Option<String> {
        let (found, warning) = locked_read(self.file.as_deref()?, READ_LIMIT).ok()?;
        self.record.absorb(found);
        warning
    }

    /// 在背景寫檔；寫完（成功與否）呼叫 `done`，之後用 [`CpuKeeper::finish_write`] 收結果。
    pub fn start_write(&mut self, done: impl FnOnce() + Send + 'static) {
        let Some(file) = self.file.clone() else {
            return;
        };
        if self.writing.is_some() {
            return;
        }
        let record = self.record.clone();
        self.writing = Some(std::thread::spawn(move || {
            let written = record.save(&file);
            done();
            written
        }));
    }

    /// 等背景那一次寫完並收下結果；沒有在寫就什麼都不做。
    pub fn finish_write(&mut self) -> io::Result<()> {
        let Some(writing) = self.writing.take() else {
            return Ok(());
        };
        let written = writing
            .join()
            .map_err(|_| io::Error::other(crate::t!(core::record::write_interrupted)))??;
        self.record.absorb(written);
        Ok(())
    }

    fn save_now(&mut self) -> io::Result<()> {
        if let Some(file) = &self.file {
            let written = self.record.save(file)?;
            self.record.absorb(written);
        }
        Ok(())
    }

    /// 不再當記錄者（關視窗、重新開啟）：等進行中的寫檔，再補存。
    /// 回來之後呼叫端才可以放掉鎖。
    ///
    /// 等寫檔、等鎖合起來最多 [`CLOSE_LIMIT`]，關機時不拖住。
    pub fn hand_over(&mut self) -> io::Result<()> {
        self.recording = false;
        let deadline = Instant::now() + CLOSE_LIMIT;
        let waited = self.wait_write(deadline);
        // 等不到就不再等第二次，關視窗不被卡住。
        if waited
            .as_ref()
            .is_err_and(|e| e.kind() == io::ErrorKind::TimedOut)
            || !self.record.unsaved()
        {
            return waited;
        }
        self.start_write(|| {});
        self.wait_write(deadline)
    }

    fn wait_write(&mut self, deadline: Instant) -> io::Result<()> {
        while self.writing.as_ref().is_some_and(|w| !w.is_finished()) {
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    crate::t!(core::record::write_unfinished),
                ));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.finish_write()
    }

    /// 「刪除使用歷程記錄」：記錄者或不是都直接寫進檔案。
    pub fn clear(&mut self, at_ms: u64) -> io::Result<()> {
        // 先收掉進行中的寫檔；它失敗沒關係，反正要刪了。
        let _ = self.finish_write();
        self.record.clear(at_ms);
        self.save_now()
    }
}

/// 沒有檔案是空紀錄；內容壞掉就改名保留。
fn read(file: &Path) -> io::Result<(CpuRecord, Option<String>)> {
    let bytes = match fs::read(file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok((CpuRecord::default(), None));
        }
        Err(error) => return Err(error),
    };
    if let Ok(record) = serde_json::from_slice(&bytes) {
        return Ok((record, None));
    }
    let stamp = SystemTime::now()
        .duration_since(EPOCH)
        .map_or(0, |d| d.as_millis());
    let kept: PathBuf = file.with_extension(format!("broken-{stamp}.json"));
    fs::rename(file, &kept)?;
    let message = crate::t!(core::record::cpu_broken(&kept.display().to_string()));
    Ok((CpuRecord::default(), Some(message)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::Reading;
    use crate::rows::tests::process;

    fn sample(at_ms: u64, processes: &[(u32, u64, u64)]) -> Snapshot {
        Snapshot {
            at_ms,
            processes: processes
                .iter()
                .map(|&(pid, created, seconds)| {
                    let mut p = process(pid, created, None, "a");
                    p.cpu_seconds = Reading::Value(seconds);
                    p
                })
                .collect(),
            ..Snapshot::default()
        }
    }

    #[test]
    fn counts_only_what_happened_while_watching() {
        let mut record = CpuRecord::default();
        // 本來就在跑的：之前的 100 秒不算。
        record.add(&sample(1000, &[(1, 5, 100)]));
        assert_eq!(record.seconds(r"c:\demo\A.exe"), None);
        assert!(record.apps.is_empty());
        record.add(&sample(2000, &[(1, 5, 103)]));
        assert_eq!(record.seconds(r"C:\demo\a.exe"), Some(3));
        // 之後才啟動的：全部算。
        let new = UNIX_EPOCH + 2_500 * 10_000;
        record.add(&sample(3000, &[(1, 5, 103), (2, new, 4)]));
        assert_eq!(record.seconds(r"C:\demo\a.exe"), Some(7));
        assert_eq!(record.since_ms, 1000);
        record.clear(3500);
        assert_eq!(record.seconds(r"C:\demo\a.exe"), None);
        record.add(&sample(4000, &[(1, 5, 110)]));
        assert_eq!(record.since_ms, 4000);
        assert_eq!(record.seconds(r"C:\demo\a.exe"), Some(7));
    }

    fn scratch(name: &str) -> PathBuf {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/testdata")
            .join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    const A: &str = r"C:\demo\a.exe";

    fn keeper(file: &Path) -> CpuKeeper {
        CpuKeeper::new(Some(file.to_path_buf())).0
    }

    /// 程式本身最多等 [`CLOSE_LIMIT`] 就放手；測試的機器很忙時寫檔可能超過，再等。
    /// 只重試「等太久」，別的錯照樣失敗。
    fn hand_over(keeper: &mut CpuKeeper) {
        let start = Instant::now();
        loop {
            match keeper.hand_over() {
                Ok(()) => return,
                Err(error)
                    if error.kind() == io::ErrorKind::TimedOut
                        && start.elapsed() < Duration::from_secs(60) => {}
                Err(error) => panic!("{error}"),
            }
        }
    }

    fn saved(file: &Path) -> Option<u64> {
        CpuRecord::load(file).0.seconds(A)
    }

    /// 兩個物件輪流當記錄者：總秒數不多不少，不是記錄者的不累計也不寫。
    #[test]
    fn keepers_take_turns_without_losing_or_doubling() {
        let folder = scratch("record-turns");
        let file = folder.join("cpu-history.json");
        let mut first = keeper(&file);
        let mut second = keeper(&file);
        first.sample(&sample(1000, &[(1, 5, 0)]), true);
        second.sample(&sample(1000, &[(1, 5, 0)]), false);
        first.sample(&sample(2000, &[(1, 5, 30)]), true);
        second.sample(&sample(2500, &[(1, 5, 35)]), false);
        hand_over(&mut second);
        assert!(!file.exists(), "不是記錄者的不寫");
        hand_over(&mut first);
        assert_eq!(saved(&file), Some(30));
        // 接手：第一筆只當基準。
        second.sample(&sample(3000, &[(1, 5, 35)]), true);
        second.sample(&sample(4000, &[(1, 5, 45)]), true);
        // 滿一分鐘背景寫一次。
        let (due, _) = second.sample(&sample(63_000, &[(1, 5, 46)]), true);
        assert!(due);
        second.start_write(|| {});
        second.sample(&sample(64_000, &[(1, 5, 50)]), true);
        hand_over(&mut second);
        assert_eq!(saved(&file), Some(45));
        // 再換回第一個：它手上的舊數字不影響檔案。
        first.sample(&sample(65_000, &[(1, 5, 50)]), true);
        assert_eq!(first.record().seconds(A), Some(45));
        first.sample(&sample(66_000, &[(1, 5, 52)]), true);
        hand_over(&mut first);
        assert_eq!(saved(&file), Some(47));
        fs::remove_dir_all(&folder).unwrap();
    }

    /// 關的時候背景還在寫：等它寫完，同一段不會寫兩次。
    #[test]
    fn handing_over_waits_for_the_write_in_progress() {
        let folder = scratch("record-inflight");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("cpu-history.json");
        let mut keeper = keeper(&file);
        keeper.sample(&sample(1000, &[(1, 5, 0)]), true);
        keeper.sample(&sample(2000, &[(1, 5, 30)]), true);
        let held = fs::File::create(file.with_extension("lock")).unwrap();
        held.lock().unwrap();
        keeper.start_write(|| {});
        keeper.sample(&sample(3000, &[(1, 5, 37)]), true);
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        hand_over(&mut keeper);
        release.join().unwrap();
        assert_eq!(saved(&file), Some(37));
        fs::remove_dir_all(&folder).unwrap();
    }

    /// 別的視窗刪除過歷程：記錄者手上的舊數字不能蓋回來。
    #[test]
    fn a_deletion_by_another_window_is_not_undone() {
        let folder = scratch("record-deleted");
        let file = folder.join("cpu-history.json");
        let mut recorder = keeper(&file);
        recorder.sample(&sample(1000, &[(1, 5, 0)]), true);
        recorder.sample(&sample(2000, &[(1, 5, 30)]), true);
        recorder.start_write(|| {});
        recorder.finish_write().unwrap();
        recorder.sample(&sample(3000, &[(1, 5, 40)]), true);
        keeper(&file).clear(5000).unwrap();
        assert_eq!(saved(&file), None);
        hand_over(&mut recorder);
        assert_eq!(saved(&file), None);
        assert_eq!(recorder.record().seconds(A), None);
        fs::remove_dir_all(&folder).unwrap();
    }

    /// 開始時讀不到原檔：不可以蓋掉它，之後讀得到了只加上新的秒數。
    #[test]
    fn an_unreadable_file_is_added_to_not_replaced() {
        let folder = scratch("record-unreadable");
        let file = folder.join("cpu-history.json");
        fs::create_dir_all(&file).unwrap();
        let (mut record, warning) = CpuKeeper::new(Some(file.clone()));
        assert!(warning.is_some());
        record.sample(&sample(1000, &[(1, 5, 0)]), true);
        record.sample(&sample(2000, &[(1, 5, 7)]), true);
        assert!(record.hand_over().is_err());
        fs::remove_dir(&file).unwrap();
        watched(30).save(&file).unwrap();
        hand_over(&mut record);
        assert_eq!(saved(&file), Some(37));
        fs::remove_dir_all(&folder).unwrap();
    }

    /// 舊版的檔案（多一個 `counted` 欄位）照樣讀得進來。
    #[test]
    fn an_old_file_with_marks_still_loads() {
        let folder = scratch("record-old");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("cpu-history.json");
        let old = r#"{"since_ms":7,"cleared_ms":3,"apps":{"c:\\demo\\a.exe":{"name":"a","path":"C:\\demo\\a.exe","seconds":9}},"counted":[{"pid":1,"created":5,"from":0,"to":9,"at_ms":8}]}"#;
        fs::write(&file, old).unwrap();
        let (record, warning) = CpuRecord::load(&file);
        assert_eq!(warning, None);
        assert_eq!((record.since_ms, record.cleared_ms), (7, 3));
        assert_eq!(record.seconds(A), Some(9));
        fs::remove_dir_all(&folder).unwrap();
    }

    /// 讀檔跟寫檔用同一把鎖：另一個視窗正在寫的時候要等它寫完。
    #[test]
    fn loading_waits_for_the_writer() {
        let folder = scratch("record-lock");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("cpu-history.json");
        let lock = fs::File::create(file.with_extension("lock")).unwrap();
        lock.lock().unwrap();
        let reading = std::thread::spawn({
            let file = file.clone();
            move || {
                CpuRecord::load(&file);
            }
        });
        std::thread::sleep(std::time::Duration::from_millis(200));
        let waited = !reading.is_finished();
        drop(lock);
        reading.join().unwrap();
        fs::remove_dir_all(&folder).unwrap();
        assert!(waited);
    }

    #[test]
    fn saved_form_keeps_totals_and_date() {
        let mut record = CpuRecord::default();
        record.add(&sample(1000, &[(1, 5, 1)]));
        record.add(&sample(2000, &[(1, 5, 3)]));
        let text = serde_json::to_string(&record).unwrap();
        let mut again: CpuRecord = serde_json::from_str(&text).unwrap();
        assert_eq!(again.seconds(r"C:\demo\a.exe"), Some(2));
        // 重開後第一筆只當基準。
        again.add(&sample(9000, &[(1, 5, 50)]));
        assert_eq!(again.seconds(r"C:\demo\a.exe"), Some(2));
        assert_eq!(again.since_ms, 1000);
    }

    fn watched(seconds: u64) -> CpuRecord {
        let mut record = CpuRecord::default();
        record.add(&sample(1000, &[(1, 5, 0)]));
        record.add(&sample(2000, &[(1, 5, seconds)]));
        record
    }

    /// 寫不進去（改名失敗）不可以留下暫存檔。
    #[cfg(windows)]
    #[test]
    fn a_failed_save_leaves_no_temporary_file() {
        use std::os::windows::fs::OpenOptionsExt;

        let folder = scratch("record-temp");
        let file = folder.join("cpu-history.json");
        watched(3).save(&file).unwrap();
        // 只准別人讀：改名蓋不過去。
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&file)
            .unwrap();
        assert!(watched(9).save(&file).is_err());
        drop(held);
        let left: Vec<_> = fs::read_dir(&folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        fs::remove_dir_all(&folder).unwrap();
    }

    /// 畫面執行緒上的重讀不可以一直等鎖：等不到就沿用舊的，下次再讀。
    #[test]
    fn rereading_does_not_freeze_while_the_lock_is_held() {
        let folder = scratch("record-reread");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("cpu-history.json");
        watched(3).save(&file).unwrap();
        let mut reader = keeper(&file);
        watched(4).save(&file).unwrap();
        let held = fs::File::create(file.with_extension("lock")).unwrap();
        held.lock().unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(3));
            drop(held);
        });
        let start = std::time::Instant::now();
        reader.sample(&sample(100_000, &[]), false);
        let took = start.elapsed();
        assert_eq!(reader.record().seconds(A), Some(3), "沿用舊值");
        release.join().unwrap();
        // 鎖 3 秒後才放：比它早回來就是沒有一直等（忙的機器上多留一點）。
        assert!(took < Duration::from_millis(2500), "{took:?}");
        reader.sample(&sample(200_000, &[]), false);
        assert_eq!(reader.record().seconds(A), Some(7));
        fs::remove_dir_all(&folder).unwrap();
    }

    /// 存檔等鎖有上限，不會一直卡住。
    #[test]
    fn saving_gives_up_when_the_lock_is_held() {
        let folder = scratch("record-held");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("cpu-history.json");
        let lock = fs::File::create(file.with_extension("lock")).unwrap();
        lock.lock().unwrap();
        let saving = std::thread::spawn({
            let file = file.clone();
            move || watched(3).save(&file).map(|_| ())
        });
        std::thread::sleep(Duration::from_secs(3));
        let gave_up = saving.is_finished();
        drop(lock);
        let result = saving.join().unwrap();
        fs::remove_dir_all(&folder).unwrap();
        assert!(gave_up && result.is_err());
    }
}
