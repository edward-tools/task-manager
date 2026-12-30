//! 系統紀錄的 CPU 時間：Windows 內建的 `srumapi.dll!SruQueryStatsEx`
//! （內建工作管理員的資料來源），一般權限查得到自己帳號的紀錄。
//!
//! 查詢由系統服務處理，規則跟網路用量（[`crate::app_history`]）一樣：背景執行緒做、
//! 整個程式最多一個未完成的查詢、有人要看才查、結果留 10 分鐘、查不到就退避、
//! 逾時不重送、關程式不等它。

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Instant;

use windows::Win32::Foundation::{FILETIME, HLOCAL, LocalFree, SYSTEMTIME};
use windows::Win32::Security::Authorization::ConvertStringSidToSidW;
use windows::Win32::Security::{EqualSid, PSID};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime};
use windows::core::{HSTRING, PCWSTR, s, w};

use tm_core::AppHistory;

use crate::actions::platform::{Hive, Platform, WindowsPlatform};
use crate::app_history::{Busy, TIMING, Timing, backoff, window_start};
use crate::sys::now_filetime;

const MINUTE: u64 = 600_000_000;
/// 一段查幾天。實測一段最多約 1.2 萬筆，離筆數欄位的上限（65,535）很遠。
const SEGMENT: u64 = 3 * 24 * 60 * MINUTE;

/// 系統紀錄的應用程式型別。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum AppKind {
    Path,
    Service,
    Package,
}

/// 一個應用程式的 CPU 時間。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AppCpu {
    /// 裝置路徑、服務名或套件系列名稱（看 `kind`）。
    pub app: String,
    pub kind: AppKind,
    pub cpu_seconds: u64,
}

/// 系統紀錄的一筆（只留用得到的）。
#[derive(Clone, Debug, PartialEq, Eq)]
struct Record {
    /// 紀錄時間（FILETIME，UTC）。
    at: u64,
    app: String,
    kind: AppKind,
    /// 前景＋背景週期。
    cycles: u64,
}

trait Backend {
    fn cycles_per_second(&mut self) -> Result<u64, String>;
    fn query(&mut self, from: u64, to: u64) -> Result<Vec<Record>, String>;
}

type Factory = dyn Fn() -> Result<Box<dyn Backend>, String> + Send + Sync;

/// 把 `[from, to)` 分段；段與段相接、不重疊。
fn segments(from: u64, to: u64) -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    let mut start = from;
    while start < to {
        let end = start.saturating_add(SEGMENT).min(to);
        out.push((start, end));
        start = end;
    }
    out
}

/// 分段查完並加總。任何一段失敗就整個算失敗，不給少算的數字。
fn collect(
    backend: &mut dyn Backend,
    closed: &AtomicBool,
    from: u64,
    to: u64,
) -> Result<Vec<AppCpu>, String> {
    let per_second = backend.cycles_per_second()?;
    if per_second == 0 {
        return Err(tm_core::t!(win::cpu::no_clock).to_owned());
    }
    let mut cycles: HashMap<(AppKind, String), u64> = HashMap::new();
    for (start, end) in segments(from, to) {
        if closed.load(Ordering::SeqCst) {
            return Err(tm_core::t!(win::cpu::unfinished).to_owned());
        }
        // 前後多查一分鐘再照自己的範圍挑：邊界上的紀錄不會漏掉、也不會算兩次。
        for record in backend.query(start.saturating_sub(MINUTE), end.saturating_add(MINUTE))? {
            if (start..end).contains(&record.at) {
                let sum = cycles.entry((record.kind, record.app)).or_default();
                *sum = sum.saturating_add(record.cycles);
            }
        }
    }
    Ok(cycles
        .into_iter()
        .map(|((kind, app), cycles)| AppCpu {
            app,
            kind,
            cpu_seconds: cycles / per_second,
        })
        .collect())
}

/// 查到的資料。
#[derive(Clone, Debug)]
pub(crate) struct CpuData {
    pub start: u64,
    pub apps: Arc<Vec<AppCpu>>,
    /// 各應用的名稱與種類，跟資料一起在背景查好。
    pub described: Arc<HashMap<String, AppHistory>>,
    /// 有值＝之後重查失敗或逾時，這是上次查到的；要寫在畫面上的原因。
    pub note: Option<String>,
}

/// 畫面要的：查到的資料；還沒有資料時是要寫在畫面上的原因。
pub(crate) type CpuView = Result<CpuData, String>;

type Outcome = Result<(Vec<AppCpu>, HashMap<String, AppHistory>), String>;
type Shown = (u64, Arc<Vec<AppCpu>>, Arc<HashMap<String, AppHistory>>);

#[derive(Default)]
struct Round {
    /// 沒人要看了：不再查下一段。
    closed: AtomicBool,
    done: Mutex<Option<(Outcome, Instant)>>,
}

struct Running {
    round: Arc<Round>,
    start: u64,
    since: u64,
    began: Instant,
}

pub(crate) struct CpuHistory {
    make: Arc<Factory>,
    gate: Arc<AtomicBool>,
    timing: Timing,
    /// 使用者按過「刪除使用歷程」的時間（FILETIME）。
    since: u64,
    running: Option<Running>,
    shown: Option<Shown>,
    error: Option<String>,
    next_at: Option<Instant>,
    failures: u32,
}

impl CpuHistory {
    /// 建立時不查；第一次有人要看才查。
    pub fn new() -> Self {
        static GATE: LazyLock<Arc<AtomicBool>> = LazyLock::new(Arc::default);
        Self::with_backend(
            TIMING,
            GATE.clone(),
            Arc::new(|| Srum::open().map(|srum| Box::new(srum) as Box<dyn Backend>)),
        )
    }

    fn with_backend(timing: Timing, gate: Arc<AtomicBool>, make: Arc<Factory>) -> Self {
        Self {
            make,
            gate,
            timing,
            since: 0,
            running: None,
            shown: None,
            error: None,
            next_at: None,
            failures: 0,
        }
    }

    fn start(&mut self, now: Instant) {
        if self
            .gate
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let busy = Busy(self.gate.clone());
        let end = now_filetime();
        let start = window_start(self.since, end);
        let round = Arc::new(Round::default());
        let (make, shared) = (self.make.clone(), round.clone());
        // 不保留 JoinHandle：關程式時不等它。
        let spawned = std::thread::Builder::new()
            .name("cpu-history".to_owned())
            .spawn(move || {
                let _busy = busy;
                let outcome = make().and_then(|mut backend| {
                    let apps = collect(&mut *backend, &shared.closed, start, end + MINUTE)?;
                    let described = crate::describe_cpu(&apps);
                    Ok((apps, described))
                });
                *shared.done.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some((outcome, Instant::now()));
            });
        if spawned.is_ok() {
            self.running = Some(Running {
                round,
                start,
                since: self.since,
                began: now,
            });
        }
    }

    /// `since`：使用者刪除過歷程的時間，之前的不算。
    pub fn get(&mut self, since: u64) -> CpuView {
        if since != self.since {
            // 起點變了：舊內容不能用。查不到的退避照舊。
            self.since = since;
            self.shown = None;
            if self.failures == 0 {
                self.error = None;
                self.next_at = None;
            }
        }
        self.get_at(Instant::now())
    }

    fn get_at(&mut self, now: Instant) -> CpuView {
        if let Some(running) = &self.running {
            let done = running
                .round
                .done
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            if let Some((outcome, finished)) = done {
                let stale = running.since != self.since;
                let start = running.start;
                self.running = None;
                match outcome {
                    Ok((apps, described)) => {
                        self.failures = 0;
                        self.error = None;
                        // 刪除歷程之前送的查詢：結果丟掉，馬上再查一次。
                        self.next_at = (!stale).then(|| finished + self.timing.ttl);
                        if !stale {
                            self.shown = Some((start, Arc::new(apps), Arc::new(described)));
                        }
                    }
                    Err(why) => {
                        self.failures += 1;
                        self.next_at = Some(finished + backoff(self.failures, self.timing));
                        self.error = Some(why);
                    }
                }
            }
        }
        if self.running.is_none() && self.next_at.is_none_or(|at| now >= at) {
            self.start(now);
        }
        let problem = self.problem(now);
        if let Some((start, apps, described)) = &self.shown {
            return Ok(CpuData {
                start: *start,
                apps: apps.clone(),
                described: described.clone(),
                note: problem.map(|why| tm_core::t!(win::cpu::stale(&why))),
            });
        }
        Err(problem.unwrap_or_else(|| tm_core::t!(win::cpu::loading).to_owned()))
    }

    fn timed_out(&self, now: Instant) -> bool {
        self.running
            .as_ref()
            .is_some_and(|r| now.saturating_duration_since(r.began) >= self.timing.limit)
    }

    /// 最近一次查詢逾時或失敗的說明。
    fn problem(&self, now: Instant) -> Option<String> {
        if self.timed_out(now) {
            return Some(tm_core::t!(win::cpu::slow).to_owned());
        }
        let why = self.error.as_ref()?;
        let minutes = self.next_at.map_or(1, |at| {
            at.saturating_duration_since(now)
                .as_secs()
                .div_ceil(60)
                .max(1)
        });
        Some(tm_core::t!(win::cpu::failed(why, minutes)))
    }

    /// 第一個結果（資料、失敗或逾時）還沒到。[`Self::get`] 之後問。
    pub fn pending(&self) -> bool {
        self.shown.is_none() && self.error.is_none() && !self.timed_out(Instant::now())
    }
}

impl Drop for CpuHistory {
    fn drop(&mut self) {
        if let Some(running) = &self.running {
            running.round.closed.store(true, Ordering::SeqCst);
        }
    }
}

// ---------- 真的 Windows 介面 ----------

/// `SruQueryStatsEx` 的 CPU 類別與旗標。
const PROVIDER_CPU: u32 = 1;
const FLAGS: u32 = 1;
const APP_PATH: i32 = 0;
const APP_SERVICE: i32 = 1;
const APP_PACKAGE: i32 = 2;
const TYPE_U64: i32 = 1;
const COLUMN_FOREGROUND: u16 = 0;
const COLUMN_BACKGROUND: u16 = 1;
const MAX_COLUMNS: i16 = 64;

#[repr(C)]
#[derive(Clone, Copy)]
struct Binary {
    length: u32,
    data: *const u8,
}

#[repr(C)]
union Value {
    number: u64,
    #[allow(dead_code)] // 只用來讓大小對上。
    binary: Binary,
}

#[repr(C)]
struct RawColumn {
    id: u16,
    kind: i32,
    value: Value,
}

#[repr(C)]
struct RawRecord {
    time: SYSTEMTIME,
    app_type: i32,
    app_name: *const u16,
    sid_size: usize,
    sid: *const c_void,
    column_count: i16,
    columns: *const RawColumn,
}

#[repr(C)]
struct RecordSet {
    /// 高位元沒有初始化，只能讀 16 位元。
    count: u16,
    records: *const RawRecord,
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<RawColumn>() == 24 && size_of::<RawRecord>() == 64);

type Query = unsafe extern "system" fn(
    u32,
    *const SYSTEMTIME,
    *const SYSTEMTIME,
    u32,
    *const c_void,
    *mut *mut RecordSet,
) -> u32;
type Free = unsafe extern "system" fn(*mut RecordSet);

/// 套件完整名稱「名稱_版本_架構_資源_發行者」取系列名稱，不同版本併在一起。
fn family(full: String) -> String {
    let parts: Vec<&str> = full.split('_').collect();
    match parts.as_slice() {
        [name, _, _, _, publisher] => format!("{name}_{publisher}"),
        _ => full,
    }
}

fn filetime(time: &SYSTEMTIME) -> Option<u64> {
    let mut out = FILETIME::default();
    // SAFETY: 輸入與輸出都是完整的結構。
    unsafe { SystemTimeToFileTime(time, &mut out) }.ok()?;
    Some(u64::from(out.dwHighDateTime) << 32 | u64::from(out.dwLowDateTime))
}

fn systemtime(at: u64) -> Result<SYSTEMTIME, String> {
    let time = FILETIME {
        dwLowDateTime: at as u32,
        dwHighDateTime: (at >> 32) as u32,
    };
    let mut out = SYSTEMTIME::default();
    // SAFETY: 輸入與輸出都是完整的結構。
    unsafe { FileTimeToSystemTime(&time, &mut out) }
        .map_err(|e| tm_core::t!(win::cpu::time_failed(&e.to_string())))?;
    Ok(out)
}

/// 讀出 `user` 的紀錄。指標、欄數、欄位型別都檢查過才讀。
///
/// # Safety
/// `set` 裡非空的指標要指向筆數、欄數所說大小的資料，名稱以 0 結尾。
unsafe fn parse(set: &RecordSet, user: PSID) -> Result<Vec<Record>, String> {
    let count = usize::from(set.count);
    if count == 0 {
        return Ok(Vec::new());
    }
    if set.records.is_null() {
        return Err(tm_core::t!(win::cpu::bad_format).to_owned());
    }
    // SAFETY: 呼叫端保證；筆數是上面那個。
    let records = unsafe { std::slice::from_raw_parts(set.records, count) };
    let mut out = Vec::new();
    let mut unreadable = 0;
    for record in records {
        // 只算目前使用者的（用系統管理員身分開時可能拿到別人的）。
        // SAFETY: 兩個都是 SID；空指標先擋掉。
        if record.sid.is_null() || unsafe { EqualSid(PSID(record.sid.cast_mut()), user) }.is_err() {
            continue;
        }
        let kind = match record.app_type {
            APP_PATH => Some(AppKind::Path),
            APP_SERVICE => Some(AppKind::Service),
            APP_PACKAGE => Some(AppKind::Package),
            _ => None,
        };
        let Some(kind) = kind else {
            unreadable += 1;
            continue;
        };
        if record.app_name.is_null()
            || record.columns.is_null()
            || !(0..=MAX_COLUMNS).contains(&record.column_count)
        {
            unreadable += 1;
            continue;
        }
        // SAFETY: 指標非空、欄數在範圍內。
        let columns =
            unsafe { std::slice::from_raw_parts(record.columns, record.column_count as usize) };
        let number = |id| {
            columns
                .iter()
                .find(|c| c.id == id && c.kind == TYPE_U64)
                // SAFETY: 型別是 u64 才讀。
                .map(|c| unsafe { c.value.number })
        };
        let (Some(front), Some(back), Some(at)) = (
            number(COLUMN_FOREGROUND),
            number(COLUMN_BACKGROUND),
            filetime(&record.time),
        ) else {
            unreadable += 1;
            continue;
        };
        // SAFETY: 非空、以 0 結尾。
        let Ok(mut app) = (unsafe { PCWSTR(record.app_name).to_string() }) else {
            unreadable += 1;
            continue;
        };
        if app.is_empty() {
            continue;
        }
        if kind == AppKind::Package {
            app = family(app);
        }
        out.push(Record {
            at,
            app,
            kind,
            cycles: front.saturating_add(back),
        });
    }
    // 一筆都看不懂：格式變了，不要當成「沒用 CPU」。
    if out.is_empty() && unreadable > 0 {
        return Err(tm_core::t!(win::cpu::bad_format).to_owned());
    }
    Ok(out)
}

/// 查到的紀錄集；離開就用 `SruFreeRecordSet` 釋放。
struct Owned(*mut RecordSet, Free);

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: 由 SruQueryStatsEx 配置，只釋放一次。
            unsafe { (self.1)(self.0) };
        }
    }
}

struct Sid(PSID);

impl Sid {
    fn current_user() -> Result<Self, String> {
        let fail = || tm_core::t!(win::cpu::unknown_user).to_owned();
        let text = crate::admin::current_user_sid().map_err(|_| fail())?;
        let mut sid = PSID::default();
        // SAFETY: 字串在呼叫期間有效；結果用 LocalFree 釋放。
        unsafe { ConvertStringSidToSidW(&HSTRING::from(text), &mut sid) }.map_err(|_| fail())?;
        Ok(Self(sid))
    }
}

impl Drop for Sid {
    fn drop(&mut self) {
        // SAFETY: ConvertStringSidToSidW 配置的。
        unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

/// 這個執行緒的 COM。
struct Com;

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: 跟成功的 CoInitializeEx 成對。
        unsafe { CoUninitialize() };
    }
}

struct Srum {
    query: Query,
    free: Free,
    user: Sid,
    /// 放最後：最後才收掉。
    _com: Com,
}

impl Srum {
    fn open() -> Result<Self, String> {
        // SAFETY: 這個執行緒自己的 COM。
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .map_err(|e| tm_core::t!(win::cpu::com_failed(&e.to_string())))?;
        let com = Com;
        // 只從 System32 載入；載入後留著不卸載。
        // SAFETY: 固定的 DLL 名稱。
        let module =
            unsafe { LoadLibraryExW(w!("srumapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
                .map_err(|_| tm_core::t!(win::cpu::no_srum).to_owned())?;
        // SAFETY: 模組有效、名稱以 0 結尾。
        let (query, free) = unsafe {
            (
                GetProcAddress(module, s!("SruQueryStatsEx")),
                GetProcAddress(module, s!("SruFreeRecordSet")),
            )
        };
        let (Some(query), Some(free)) = (query, free) else {
            return Err(tm_core::t!(win::cpu::old_srum).to_owned());
        };
        // SAFETY: 兩個函式的參數如型別所寫（沒有公開標頭，照實測）。
        let (query, free) = unsafe {
            (
                std::mem::transmute::<unsafe extern "system" fn() -> isize, Query>(query),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, Free>(free),
            )
        };
        Ok(Self {
            query,
            free,
            user: Sid::current_user()?,
            _com: com,
        })
    }
}

impl Backend for Srum {
    fn cycles_per_second(&mut self) -> Result<u64, String> {
        // 處理器標稱時脈。
        Ok(WindowsPlatform::default()
            .registry_read(
                Hive::Machine,
                r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
                "~MHz",
            )
            .and_then(|d| Some(u32::from_le_bytes(d.get(..4)?.try_into().ok()?)))
            .map_or(0, |mhz| u64::from(mhz) * 1_000_000))
    }

    fn query(&mut self, from: u64, to: u64) -> Result<Vec<Record>, String> {
        let (from, to) = (systemtime(from)?, systemtime(to)?);
        let mut set = std::ptr::null_mut();
        // SAFETY: 兩個時間與輸出指標在呼叫期間有效。
        let code =
            unsafe { (self.query)(PROVIDER_CPU, &from, &to, FLAGS, std::ptr::null(), &mut set) };
        if code != 0 {
            return Err(tm_core::t!(win::cpu::windows_error(code)));
        }
        // 成功才擁有（失敗時指標的內容不能信）。
        let set = Owned(set, self.free);
        // 成功但沒給紀錄集：這段沒有資料。
        // SAFETY: 成功時系統給的紀錄集，`set` 還沒釋放。
        match unsafe { set.0.as_ref() } {
            Some(found) => unsafe { parse(found, self.user.0) },
            None => Ok(Vec::new()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    use super::*;

    const DAY: u64 = 24 * 60 * MINUTE;

    #[derive(Default)]
    struct Fake {
        records: Mutex<Vec<Record>>,
        asked: Mutex<Vec<(u64, u64)>>,
        fail: AtomicBool,
        stuck: AtomicBool,
        sent: AtomicUsize,
    }

    struct FakeBackend(Arc<Fake>);

    impl Backend for FakeBackend {
        fn cycles_per_second(&mut self) -> Result<u64, String> {
            Ok(10)
        }
        fn query(&mut self, from: u64, to: u64) -> Result<Vec<Record>, String> {
            self.0.sent.fetch_add(1, Ordering::SeqCst);
            self.0.asked.lock().unwrap().push((from, to));
            while self.0.stuck.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
            if self.0.fail.load(Ordering::SeqCst) {
                return Err("壞了".to_owned());
            }
            // 跟系統一樣，兩端都含。
            Ok(self
                .0
                .records
                .lock()
                .unwrap()
                .iter()
                .filter(|r| (from..=to).contains(&r.at))
                .cloned()
                .collect())
        }
    }

    fn record(at: u64, app: &str, cycles: u64) -> Record {
        Record {
            at,
            app: app.to_owned(),
            kind: AppKind::Path,
            cycles,
        }
    }

    fn history(fake: &Arc<Fake>, limit_ms: u64, gate: &Arc<AtomicBool>) -> CpuHistory {
        let fake = fake.clone();
        CpuHistory::with_backend(
            Timing {
                limit: Duration::from_millis(limit_ms),
                ..TIMING
            },
            gate.clone(),
            Arc::new(move || Ok(Box::new(FakeBackend(fake.clone())) as Box<dyn Backend>)),
        )
    }

    fn until(mut done: impl FnMut() -> bool) {
        let began = Instant::now();
        while !done() {
            assert!(began.elapsed() < Duration::from_secs(5), "等不到");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// 等這一輪結束並收下結果。
    fn settle(history: &mut CpuHistory, since: u64) -> CpuView {
        let mut out = None;
        until(|| {
            let answer = history.get(since);
            if history.running.is_none() {
                out = Some(answer);
            }
            out.is_some()
        });
        out.unwrap()
    }

    fn minutes(n: u64) -> Instant {
        Instant::now() + Duration::from_secs(n * 60)
    }

    fn seconds(view: &CpuView, app: &str) -> Option<u64> {
        let apps = &view.as_ref().ok()?.apps;
        apps.iter().find(|a| a.app == app).map(|a| a.cpu_seconds)
    }

    #[test]
    fn thirty_days_are_split_without_gaps_or_overlap() {
        let found = segments(1_000, 1_000 + 30 * DAY + MINUTE);
        assert_eq!(found.len(), 11);
        assert_eq!(found[0].0, 1_000);
        assert_eq!(found.last().unwrap().1, 1_000 + 30 * DAY + MINUTE);
        assert!(found.windows(2).all(|w| w[0].1 == w[1].0));
        assert!(found.iter().all(|(a, b)| b - a <= SEGMENT));
        assert!(segments(5, 5).is_empty());
    }

    #[test]
    fn records_on_a_boundary_are_counted_once_and_older_ones_not_at_all() {
        let from = 100 * DAY;
        let fake = Arc::new(Fake::default());
        *fake.records.lock().unwrap() = vec![
            record(from - 1, "a", 1_000_000),
            record(from, "a", 10),
            record(from + SEGMENT, "a", 20),
            record(from + 2 * SEGMENT - 1, "a", 30),
            record(from + 2 * SEGMENT, "b", 45),
        ];
        let found = collect(
            &mut FakeBackend(fake.clone()),
            &AtomicBool::new(false),
            from,
            from + 3 * SEGMENT,
        )
        .unwrap();
        let of = |app| found.iter().find(|a| a.app == app).map(|a| a.cpu_seconds);
        assert_eq!((of("a"), of("b")), (Some(6), Some(4)));
        assert_eq!(fake.asked.lock().unwrap().len(), 3);
    }

    #[test]
    fn parsing_checks_owner_type_columns_and_keeps_the_app_type() {
        let user = Sid::current_user().unwrap();
        let wide = |t: &str| -> Vec<u16> { t.encode_utf16().chain([0]).collect() };
        let names = [wide(r"\device\a\x.exe"), wide("Name_1.0_x64__pub")];
        let column = |id, kind, number| RawColumn {
            id,
            kind,
            value: Value { number },
        };
        let good = [column(0, TYPE_U64, 3), column(1, TYPE_U64, 4)];
        let wrong_type = [column(0, 0, 3), column(1, TYPE_U64, 4)];
        let time = systemtime(100 * DAY).unwrap();
        let make = |app_type, name: &[u16], sid: *const c_void, columns: &[RawColumn]| RawRecord {
            time,
            app_type,
            app_name: name.as_ptr(),
            sid_size: 0,
            sid,
            column_count: columns.len() as i16,
            columns: columns.as_ptr(),
        };
        let mine = user.0.0.cast_const();
        // 系統帳號 S-1-5-18。
        let system: [u32; 3] = [0x0000_0101, 0x0500_0000, 18];
        let mut records = vec![
            make(APP_PATH, &names[0], mine, &good),
            make(APP_PACKAGE, &names[1], mine, &good),
            make(APP_PATH, &names[0], system.as_ptr().cast(), &good),
            make(APP_PATH, &names[0], std::ptr::null(), &good),
            make(APP_PATH, &names[0], mine, &wrong_type),
            make(7, &names[0], mine, &good),
        ];
        let mut bad = make(APP_PATH, &names[0], mine, &good);
        bad.columns = std::ptr::null();
        records.push(bad);
        let set = RecordSet {
            count: records.len() as u16,
            records: records.as_ptr(),
        };
        // SAFETY: 上面的指標都指到活著的資料。
        let found = unsafe { parse(&set, user.0) }.unwrap();
        assert_eq!(
            found,
            [
                record(100 * DAY, r"\device\a\x.exe", 7),
                Record {
                    kind: AppKind::Package,
                    ..record(100 * DAY, "Name_pub", 7)
                },
            ]
        );

        // 全部都看不懂：是錯誤，不是「沒有用量」。
        let set = RecordSet {
            count: 1,
            records: &records[4],
        };
        // SAFETY: 同上。
        assert!(unsafe { parse(&set, user.0) }.is_err());
        let set = RecordSet {
            count: 1,
            records: std::ptr::null(),
        };
        // SAFETY: 空指標要自己擋掉。
        assert!(unsafe { parse(&set, user.0) }.is_err());
    }

    #[test]
    fn creating_it_asks_nothing_and_the_result_is_kept_for_ten_minutes() {
        let fake = Arc::new(Fake::default());
        *fake.records.lock().unwrap() = vec![record(now_filetime() - DAY, "a", 100)];
        let mut history = history(&fake, 5_000, &Arc::default());
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(fake.sent.load(Ordering::SeqCst), 0);
        assert!(history.get(0).unwrap_err().contains("讀取中"));
        let view = settle(&mut history, 0);
        assert_eq!(seconds(&view, "a"), Some(10));
        // 沒刪過：最近 30 天。名稱與種類跟資料一起交出來。
        let view = view.unwrap();
        assert!(view.described.contains_key("a"));
        let start = view.start;
        assert!(now_filetime() - start - 30 * DAY < MINUTE);
        let sent = fake.sent.load(Ordering::SeqCst);
        history.get_at(minutes(9)).unwrap();
        assert!(history.running.is_none());
        history.get_at(minutes(11)).unwrap();
        until(|| fake.sent.load(Ordering::SeqCst) > sent);
    }

    #[test]
    fn a_failure_says_why_and_backs_off() {
        let fake = Arc::new(Fake::default());
        fake.fail.store(true, Ordering::SeqCst);
        let mut history = history(&fake, 5_000, &Arc::default());
        history.get(0).unwrap_err();
        let why = settle(&mut history, 0).unwrap_err();
        assert!(
            why.contains("壞了") && why.contains("約 10 分鐘後再試"),
            "{why}"
        );
        history.get_at(minutes(9)).unwrap_err();
        assert!(history.running.is_none());
        history.get_at(minutes(11)).unwrap_err();
        assert!(settle(&mut history, 0).unwrap_err().contains("約 20 分鐘"));
        assert_eq!(fake.sent.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_failed_or_stuck_requery_keeps_the_data_and_says_why() {
        let fake = Arc::new(Fake::default());
        *fake.records.lock().unwrap() = vec![record(now_filetime() - DAY, "a", 100)];
        let mut history = history(&fake, 5_000, &Arc::default());
        history.get(0).unwrap_err();
        assert!(history.pending());
        assert_eq!(settle(&mut history, 0).unwrap().note, None);
        assert!(!history.pending());

        fake.fail.store(true, Ordering::SeqCst);
        history.get_at(minutes(11)).unwrap();
        until(|| history.get_at(minutes(11)).unwrap().note.is_some());
        let view = history.get_at(minutes(11));
        assert_eq!(seconds(&view, "a"), Some(10));
        let note = view.unwrap().note.unwrap();
        assert!(
            note.contains("壞了") && note.ends_with("目前顯示的是上次查到的資料。"),
            "{note}"
        );
        assert!(!history.pending());

        fake.fail.store(false, Ordering::SeqCst);
        fake.stuck.store(true, Ordering::SeqCst);
        history.get_at(minutes(60)).unwrap();
        let note = history.get_at(minutes(61)).unwrap().note.unwrap();
        assert!(
            note.contains("逾時") && note.ends_with("目前顯示的是上次查到的資料。"),
            "{note}"
        );
        fake.stuck.store(false, Ordering::SeqCst);
    }

    #[test]
    fn a_first_query_that_times_out_or_fails_is_no_longer_pending() {
        let fake = Arc::new(Fake::default());
        fake.stuck.store(true, Ordering::SeqCst);
        let mut stuck = history(&fake, 30, &Arc::default());
        stuck.get(0).unwrap_err();
        assert!(stuck.pending());
        until(|| stuck.get(0).unwrap_err().contains("逾時"));
        assert!(!stuck.pending());
        fake.stuck.store(false, Ordering::SeqCst);

        let fake = Arc::new(Fake::default());
        fake.fail.store(true, Ordering::SeqCst);
        let mut failed = history(&fake, 5_000, &Arc::default());
        failed.get(0).unwrap_err();
        settle(&mut failed, 0).unwrap_err();
        assert!(!failed.pending());
    }

    #[test]
    fn a_missing_library_is_a_reason_not_a_crash() {
        let mut history = CpuHistory::with_backend(
            TIMING,
            Arc::default(),
            Arc::new(|| Err(tm_core::t!(win::cpu::no_srum).to_owned())),
        );
        history.get(0).unwrap_err();
        assert!(
            settle(&mut history, 0)
                .unwrap_err()
                .contains("沒有 srumapi.dll")
        );
    }

    #[test]
    fn only_one_query_is_ever_unfinished_and_closing_does_not_wait() {
        let fake = Arc::new(Fake::default());
        fake.stuck.store(true, Ordering::SeqCst);
        let gate: Arc<AtomicBool> = Arc::default();
        let mut first = history(&fake, 30, &gate);
        first.get(0).unwrap_err();
        until(|| first.get(0).unwrap_err().contains("逾時"));
        let mut second = history(&fake, 30, &gate);
        for hours in 1..50 {
            first.get_at(minutes(hours * 60)).unwrap_err();
            second.get_at(minutes(hours * 60)).unwrap_err();
        }
        assert_eq!(fake.sent.load(Ordering::SeqCst), 1);
        let began = Instant::now();
        drop(first);
        assert!(began.elapsed() < Duration::from_millis(200));
        assert!(gate.load(Ordering::SeqCst));
        fake.stuck.store(false, Ordering::SeqCst);
        until(|| !gate.load(Ordering::SeqCst));
        // 關掉之後不再查下一段。
        assert_eq!(fake.sent.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_query_sent_before_the_history_was_deleted_is_not_used() {
        let fake = Arc::new(Fake::default());
        *fake.records.lock().unwrap() = vec![record(now_filetime() - DAY, "a", 100)];
        let mut history = history(&fake, 5_000, &Arc::default());
        history.get(0).unwrap_err();
        settle(&mut history, 0).unwrap();
        // 刪除歷程：舊內容立刻不能用，新的查詢只算之後的。
        let since = now_filetime();
        history.get(since).unwrap_err();
        assert_eq!(seconds(&settle(&mut history, since), "a"), None);

        // 查詢途中刪除：那一輪的結果丟掉，再查一次。
        fake.stuck.store(true, Ordering::SeqCst);
        let mut history = self::history(&fake, 5_000, &Arc::default());
        history.get(0).unwrap_err();
        history.get(since).unwrap_err();
        fake.stuck.store(false, Ordering::SeqCst);
        let mut answers = Vec::new();
        until(|| {
            let view = history.get(since);
            let done = view.is_ok() && history.running.is_none();
            answers.push(view);
            done
        });
        assert!(answers.iter().all(|v| seconds(v, "a").is_none()));
        assert_eq!(answers.last().unwrap().as_ref().unwrap().start, since);
    }

    /// 真的查一次系統（只印筆數、秒數、時間範圍，不印程式名稱）。
    #[test]
    #[ignore = "會查真的系統紀錄"]
    fn real_query() {
        let mut srum = Srum::open().unwrap();
        let end = now_filetime() + MINUTE;
        for days in [1, 30] {
            let began = Instant::now();
            let (mut counts, mut all) = (Vec::new(), Vec::new());
            for (from, to) in segments(end - days * DAY, end) {
                let mut records = srum.query(from - MINUTE, to + MINUTE).unwrap();
                records.retain(|r| (from..to).contains(&r.at));
                counts.push(records.len());
                all.append(&mut records);
            }
            let first = all.iter().map(|r| r.at).min().unwrap_or(end);
            let last = all.iter().map(|r| r.at).max().unwrap_or(end);
            let cycles: u64 = all.iter().map(|r| r.cycles).sum();
            let per_second = srum.cycles_per_second().unwrap();
            println!(
                "{days} 天：{} 筆 {:.1} 秒，各段 {counts:?}，最早 {:.2} 天前、最晚 {:.2} 天前，\
                 CPU 合計 {} 秒，服務名含底線 {} 筆",
                all.len(),
                began.elapsed().as_secs_f64(),
                (end - first) as f64 / DAY as f64,
                (end - last) as f64 / DAY as f64,
                cycles / per_second,
                all.iter()
                    .filter(|r| !r.app.contains('\\')
                        && r.app.contains('_')
                        && !r.app.contains("__"))
                    .count(),
            );
        }
    }
}
