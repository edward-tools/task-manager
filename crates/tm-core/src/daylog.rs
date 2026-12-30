//! 跨日歷史：每分鐘彙整一筆，存在設定資料夾的 `history\`，保留 30 天。
//!
//! - 一天（UTC）一個檔 `day-<天數>.jsonl`，一行一筆。
//! - 同時只有一個視窗寫：呼叫端告訴 [`Recorder`] 自己是不是記錄者，不是就只讀。
//! - 平均照每次取樣涵蓋的時間加權（取樣有快有慢）。
//! - 累積幾筆才在背景寫一次；睡眠、關機那段沒有取樣就沒有紀錄，不補值。
//! - 讀不懂的檔改名保留（`*.broken-<時間>`），看得懂的行照樣留下。

use std::borrow::Cow;
use std::collections::HashMap;
use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::model::{Process, ProcessKind, Snapshot, Text};
use crate::rate::covered_ms;
use crate::reading::Reading;
use crate::rows::combined_gpu;

pub const MINUTE_MS: u64 = 60_000;
const DAY_MS: u64 = 86_400_000;
/// 保留天數。
pub const KEEP_DAYS: u64 = 30;
/// 全部紀錄檔加起來的上限；超過就從最舊的刪。
pub const SIZE_LIMIT: u64 = 64 * 1024 * 1024;
/// 累積幾分鐘寫一次。
pub const BATCH: usize = 5;
/// 關閉、交接時最多等寫檔多久（關機時不能拖住）。
const CLOSE_WAIT: std::time::Duration = std::time::Duration::from_secs(1);
/// 使用者暫停紀錄的時段，一行一段 `[起,迄]`。
const PAUSES: &str = "pauses.jsonl";
/// 每筆記幾個占最多的程式。
pub const TOP: usize = 3;

/// 占最多的一個程式（同名的合併計算）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Program {
    pub name: String,
    /// CPU 是百分比，記憶體是位元組；這一分鐘的平均。
    pub value: f64,
}

/// 一分鐘的彙整。拿不到的是 `None`，不是 0。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Minute {
    /// 這一分鐘開始的 Unix 毫秒。
    pub at_ms: u64,
    /// 用了幾次取樣。
    pub samples: u32,
    /// 這些取樣涵蓋多長的時間（毫秒）；舊紀錄檔沒有，是 0。
    pub covered_ms: u64,
    pub cpu_percent: Option<f64>,
    pub memory_in_use_bytes: Option<f64>,
    pub disk_read_bytes_per_second: Option<f64>,
    pub disk_write_bytes_per_second: Option<f64>,
    pub network_send_bits_per_second: Option<f64>,
    pub network_receive_bits_per_second: Option<f64>,
    pub gpu_percent: Option<f64>,
    pub top_cpu: Vec<Program>,
    pub top_memory: Vec<Program>,
    /// 磁碟（每秒位元組）、網路（每秒位元）、GPU（百分比）用最多的。
    /// `None`＝那時沒記（舊版的紀錄），或一個程式的數字都讀不到。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_disk: Option<Vec<Program>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_network: Option<Vec<Program>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_gpu: Option<Vec<Program>>,
    /// 這一分鐘的紀錄開始前電腦睡了多久（毫秒）。
    #[serde(skip_serializing_if = "is_zero")]
    pub slept_ms: u64,
    /// 這次開啟後的第一筆：它前面的空白是工作管理員沒開著。
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub started: bool,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

impl Minute {
    /// 加權用的長度；舊紀錄沒寫，當成一整分鐘。
    pub fn duration_ms(&self) -> u64 {
        if self.covered_ms > 0 {
            self.covered_ms
        } else {
            MINUTE_MS
        }
    }
}

#[derive(Default)]
struct Mean {
    sum: f64,
    weight: f64,
}

impl Mean {
    fn add_weighted(&mut self, value: Option<f64>, weight: u64) {
        if let Some(value) = value {
            self.sum += value * weight as f64;
            self.weight += weight as f64;
        }
    }

    fn get(&self) -> Option<f64> {
        (self.weight > 0.0).then_some(self.sum / self.weight)
    }
}

/// 累加這一分鐘的取樣。
#[derive(Default)]
pub struct Aggregator {
    minute: Option<u64>,
    samples: u32,
    covered: u64,
    /// 上一次取樣的時間（跨分鐘沿用）。
    last: Option<u64>,
    /// 這一分鐘裡看到的睡眠時間。
    slept: u64,
    totals: [Mean; 7],
    programs: HashMap<Text, Sums>,
    /// 磁碟、網路、GPU 各自有讀到程式數字的時間：它們平均的分母。
    read: [u64; 3],
}

/// 一個名稱各項的總和；讀不到的是 `None`。
#[derive(Default)]
struct Sums {
    cpu: Option<f64>,
    memory: Option<f64>,
    disk: Option<f64>,
    network: Option<f64>,
    gpu: Option<f64>,
}

/// 把讀得到的加起來；一個都讀不到是 `None`。
fn known(values: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    values
        .flatten()
        .fold(None, |a, b| Some(a.unwrap_or(0.0) + b))
}

fn add(total: &mut Option<f64>, value: Option<f64>) {
    if let Some(value) = value {
        *total.get_or_insert(0.0) += value;
    }
}

impl Aggregator {
    /// 加一次取樣；跨到別的分鐘時回傳上一分鐘的彙整。
    pub fn push(&mut self, snapshot: &Snapshot) -> Option<Minute> {
        let minute = snapshot.at_ms / MINUTE_MS;
        let done = if self.minute.is_some_and(|m| m != minute) {
            self.finish()
        } else {
            None
        };
        self.minute = Some(minute);
        self.samples += 1;
        self.slept += snapshot.slept_ms;
        let weight = covered_ms(
            self.last.replace(snapshot.at_ms),
            snapshot.at_ms,
            snapshot.restarted,
        );
        self.covered += weight;
        let perf = &snapshot.perf;
        let bytes = |r: Reading<u64>| r.get().map(|v| *v as f64);
        let percent = |r: Reading<f32>| r.get().map(|v| f64::from(*v));
        let gpu = perf
            .gpus
            .iter()
            .filter_map(|g| percent(g.utilization))
            .reduce(f64::max);
        let real = || crate::model::counted(&perf.networks, |n| n.is_virtual);
        let values = [
            percent(perf.cpu.total),
            bytes(perf.memory.in_use),
            known(perf.disks.iter().map(|d| bytes(d.read))),
            known(perf.disks.iter().map(|d| bytes(d.write))),
            known(real().map(|n| bytes(n.send_bps))),
            known(real().map(|n| bytes(n.receive_bps))),
            gpu,
        ];
        for (mean, value) in self.totals.iter_mut().zip(values) {
            mean.add_weighted(value, weight);
        }
        // 同名程序的 GPU 照實體引擎合計，再記進這一分鐘。
        let mut graphics: HashMap<Cow<'_, str>, Vec<&Process>> = HashMap::new();
        let mut read = [false; 3];
        for process in &snapshot.processes {
            if process.info.kind != ProcessKind::Normal {
                continue;
            }
            // 用固定的名稱彙總，切語言前後是同一筆。
            let name = crate::i18n::canonical_program(&process.info.name);
            // 多半已經有這個名稱：先找，不必每次取樣都做一份字串。
            if !self.programs.contains_key(name.as_ref()) {
                let key = crate::history::shared(&process.info.name, &name);
                self.programs.insert(key, Sums::default());
            }
            let Some(entry) = self.programs.get_mut(name.as_ref()) else {
                continue;
            };
            let scaled = |value: Option<f64>| value.map(|v| v * weight as f64);
            add(&mut entry.cpu, scaled(percent(process.cpu)));
            add(&mut entry.memory, scaled(bytes(process.memory)));
            add(&mut entry.disk, scaled(bytes(process.disk)));
            add(&mut entry.network, scaled(bytes(process.network)));
            read[0] |= process.disk.get().is_some();
            read[1] |= process.network.get().is_some();
            if let Some(value) = percent(process.gpu) {
                read[2] = true;
                if value > 0.0 {
                    graphics.entry(name).or_default().push(process);
                } else {
                    add(&mut entry.gpu, Some(0.0));
                }
            }
        }
        for (name, list) in graphics {
            let used = combined_gpu(list.into_iter().map(|p| (p.gpu, &*p.gpu_engines)));
            if let Some(entry) = self.programs.get_mut(name.as_ref()) {
                add(&mut entry.gpu, used.get().map(|v| v * weight as f64));
            }
        }
        for (time, found) in self.read.iter_mut().zip(read) {
            *time += if found { weight } else { 0 };
        }
        done
    }

    /// 目前累積的這一分鐘（關閉程式時用）。
    pub fn finish(&mut self) -> Option<Minute> {
        let minute = self.minute.take()?;
        let samples = std::mem::take(&mut self.samples);
        let covered = std::mem::take(&mut self.covered);
        let totals = std::mem::take(&mut self.totals);
        let programs = std::mem::take(&mut self.programs);
        let [disk_ms, network_ms, gpu_ms] = std::mem::take(&mut self.read);
        let top = |pick: fn(&Sums) -> Option<f64>| {
            let mut list: Vec<Program> = programs
                .iter()
                .filter_map(|(name, sums)| {
                    Some(Program {
                        name: name.to_string(),
                        value: pick(sums)? / covered.max(1) as f64,
                    })
                })
                .filter(|p| p.value > 0.0)
                .collect();
            list.sort_by(|a, b| b.value.total_cmp(&a.value).then(a.name.cmp(&b.name)));
            list.truncate(TOP);
            list
        };
        // 磁碟、網路、GPU：只記真的有在用的，數字取到看得見的位數就好（檔案小很多）；
        // 一個都讀不到是 `None`。
        let busy = |pick: fn(&Sums) -> Option<f64>, digits: f64, time: u64| {
            programs.values().any(|s| pick(s).is_some()).then(|| {
                let mut list: Vec<Program> = programs
                    .iter()
                    .filter_map(|(name, sums)| {
                        let value = pick(sums)? / time.max(1) as f64;
                        Some(Program {
                            name: name.to_string(),
                            value: (value * digits).round() / digits,
                        })
                    })
                    .filter(|p| p.value > 0.0)
                    .collect();
                list.sort_by(|a, b| b.value.total_cmp(&a.value).then(a.name.cmp(&b.name)));
                list.truncate(TOP);
                list
            })
        };
        Some(Minute {
            at_ms: minute * MINUTE_MS,
            samples,
            covered_ms: covered,
            cpu_percent: totals[0].get(),
            memory_in_use_bytes: totals[1].get(),
            disk_read_bytes_per_second: totals[2].get(),
            disk_write_bytes_per_second: totals[3].get(),
            network_send_bits_per_second: totals[4].get(),
            network_receive_bits_per_second: totals[5].get(),
            gpu_percent: totals[6].get(),
            top_cpu: top(|s| s.cpu),
            top_memory: top(|s| s.memory),
            top_disk: busy(|s| s.disk, 1.0, disk_ms),
            top_network: busy(|s| s.network, 1.0, network_ms),
            top_gpu: busy(|s| s.gpu, 10.0, gpu_ms),
            slept_ms: std::mem::take(&mut self.slept),
            started: false,
        })
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// `history` 資料夾裡的紀錄檔：(天數, 路徑)，舊的在前。
fn day_files(folder: &Path) -> io::Result<Vec<(u64, PathBuf)>> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut found: Vec<(u64, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let day = name
                .to_str()?
                .strip_prefix("day-")?
                .strip_suffix(".jsonl")?
                .parse()
                .ok()?;
            Some((day, entry.path()))
        })
        .collect();
    found.sort();
    Ok(found)
}

/// 一個檔裡看得懂的紀錄，以及有沒有看不懂的行。
fn parse(path: &Path) -> io::Result<(Vec<Minute>, bool)> {
    let bytes = fs::read(path)?;
    let mut records = Vec::new();
    let mut broken = false;
    for line in bytes.split(|&b| b == b'\n') {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        match serde_json::from_slice::<Minute>(line) {
            Ok(record) if record.at_ms > 0 => records.push(record),
            _ => broken = true,
        }
    }
    Ok((records, broken))
}

fn lines(records: &[Minute]) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    for record in records {
        serde_json::to_writer(&mut out, record).map_err(io::Error::other)?;
        out.push(b'\n');
    }
    Ok(out)
}

/// 壞檔改名保留，看得懂的行寫回原名。只有記錄者可以叫。
fn repair(path: &Path, records: &[Minute]) -> io::Result<String> {
    let kept = path.with_extension(format!("jsonl.broken-{}", now_ms()));
    fs::rename(path, &kept)?;
    fs::write(path, lines(records)?)?;
    Ok(crate::t!(core::record::history_broken(
        &kept.display().to_string()
    )))
}

/// 記錄者寫檔的一方。
struct Writer {
    folder: PathBuf,
    size_limit: u64,
}

impl Writer {
    /// 接手：讀現有的檔，壞的改名保留。
    fn open(folder: &Path, size_limit: u64, warning: &mut Option<String>) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        // 最新的檔可能有寫到一半的行（上次被強制關掉）。
        for (_, path) in day_files(folder)?.iter().rev() {
            let (records, broken) = parse(path)?;
            if broken {
                *warning = Some(repair(path, &records)?);
            }
            if !records.is_empty() {
                break;
            }
        }
        Ok(Self {
            folder: folder.to_path_buf(),
            size_limit,
        })
    }

    /// 寫成功的才從 `pending` 拿掉，寫不進去的下次再寫。
    fn write(&mut self, pending: &mut Vec<Minute>, now: u64) -> io::Result<()> {
        // 系統時間往回調時照常記；重疊的分鐘由 [`read`] 挑一筆。
        while let Some(day) = pending.first().map(|r| r.at_ms / DAY_MS) {
            let count = pending
                .iter()
                .take_while(|r| r.at_ms / DAY_MS == day)
                .count();
            append(
                &self.folder.join(format!("day-{day}.jsonl")),
                &lines(&pending[..count])?,
            )?;
            pending.drain(..count);
        }
        self.prune(now)
    }

    /// 超過 30 天的、超過大小上限的舊檔刪掉。改名保留的壞檔一樣算。
    fn prune(&self, now: u64) -> io::Result<()> {
        // 過去的提醒跟紀錄一起清；一邊失敗不擋另一邊。
        let past = crate::alert::prune_past(&self.folder, now);
        self.prune_days(now).and(past)
    }

    fn prune_days(&self, now: u64) -> io::Result<()> {
        let oldest = (now / DAY_MS).saturating_sub(KEEP_DAYS);
        let mut files: Vec<(u64, PathBuf, u64)> = fs::read_dir(&self.folder)?
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name();
                let day = name
                    .to_str()?
                    .strip_prefix("day-")?
                    .split('.')
                    .next()?
                    .parse()
                    .ok()?;
                Some((day, entry.path(), entry.metadata().ok()?.len()))
            })
            .collect();
        files.sort();
        let mut total: u64 = files.iter().map(|f| f.2).sum();
        let newest = files.last().map(|f| f.1.clone());
        for (day, path, size) in files {
            let old = day < oldest;
            if !old && (total <= self.size_limit || Some(&path) == newest.as_ref()) {
                continue;
            }
            fs::remove_file(&path)?;
            total -= size;
        }
        Ok(())
    }
}

/// 接在檔尾。上次寫到一半留下的殘行先截掉；這次沒寫完也退回原來的長度。
fn append(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(path)?;
    let mut end = file.seek(SeekFrom::End(0))?;
    if end > 0 {
        let mut last = [0];
        file.seek(SeekFrom::Start(end - 1))?;
        file.read_exact(&mut last)?;
        if last != *b"\n" {
            let mut all = Vec::new();
            file.seek(SeekFrom::Start(0))?;
            file.read_to_end(&mut all)?;
            let start = all.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
            // 只差換行的完整紀錄補上換行留著；殘缺的才截掉。
            if serde_json::from_slice::<Minute>(&all[start..]).is_ok_and(|m| m.at_ms > 0) {
                file.write_all(b"\n")?;
                end += 1;
            } else {
                end = start as u64;
                file.set_len(end)?;
            }
        }
    }
    file.seek(SeekFrom::Start(end))?;
    file.write_all(bytes).inspect_err(|_| {
        let _ = file.set_len(end);
    })
}

enum Message {
    /// 剛成為記錄者：重新讀檔。
    TakeOver,
    Add(Box<Minute>),
    Flush(Sender<()>),
    /// 一段暫停紀錄（起, 迄）。
    Paused(u64, u64),
    #[cfg(test)]
    Stall(std::time::Duration),
}

/// 畫面那一側：每次取樣叫 [`Recorder::push`]，寫檔在自己的執行緒。丟掉時把剩下的寫完。
///
/// 同一個設定資料夾只能有一個記錄者；誰是記錄者由呼叫端決定，這裡不上鎖也不合併。
pub struct Recorder {
    aggregator: Aggregator,
    /// 上一次取樣時是不是記錄者。
    recording: bool,
    /// 還沒寫過任何一筆（下一筆要標「剛開啟」）。
    fresh: bool,
    /// 使用者暫停紀錄中：從什麼時候開始。
    paused_from: Option<u64>,
    /// 上次等寫檔等不到的時刻。
    gave_up: std::cell::Cell<Option<std::time::Instant>>,
    send: Option<Sender<Message>>,
    worker: Option<JoinHandle<()>>,
    warning: Arc<Mutex<Option<String>>>,
}

fn open(folder: &Path, size_limit: u64, problem: &mut Option<String>) -> Option<Writer> {
    Writer::open(folder, size_limit, problem)
        .map_err(|error| {
            *problem = Some(crate::t!(core::record::history_write_failed(
                &error.to_string()
            )))
        })
        .ok()
}

impl Recorder {
    /// `folder` 是 `history` 資料夾本身（[`folder_in`]）。
    pub fn new(folder: PathBuf) -> Self {
        Self::with(folder, BATCH, SIZE_LIMIT)
    }

    fn with(folder: PathBuf, batch: usize, size_limit: u64) -> Self {
        let (send, receive) = mpsc::channel();
        let warning = Arc::new(Mutex::new(None));
        let shared = warning.clone();
        let worker = std::thread::spawn(move || {
            let mut writer: Option<Writer> = None;
            let mut pending: Vec<Minute> = Vec::new();
            loop {
                let message = receive.recv();
                let closed = message.is_err();
                let mut problem = None;
                let (flush, done) = match message {
                    Ok(Message::TakeOver) => {
                        writer = open(&folder, size_limit, &mut problem);
                        (false, None)
                    }
                    Ok(Message::Add(record)) => {
                        // 剛開啟的那一筆馬上寫：圖上的空白原因靠它。
                        let now = record.started;
                        pending.push(*record);
                        (now || pending.len() >= batch, None)
                    }
                    Ok(Message::Flush(done)) => (true, Some(done)),
                    Err(_) => (true, None),
                    Ok(Message::Paused(from, to)) => {
                        if let Err(error) = add_pause(&folder, (from, to), now_ms()) {
                            problem = Some(crate::t!(core::record::history_write_failed(
                                &error.to_string()
                            )));
                        }
                        (false, None)
                    }
                    #[cfg(test)]
                    Ok(Message::Stall(time)) => {
                        std::thread::sleep(time);
                        (false, None)
                    }
                };
                if flush && !pending.is_empty() {
                    if writer.is_none() {
                        writer = open(&folder, size_limit, &mut problem);
                    }
                    if let Some(writer) = &mut writer
                        && let Err(error) = writer.write(&mut pending, now_ms())
                    {
                        problem = Some(crate::t!(core::record::history_write_failed(
                            &error.to_string()
                        )));
                    }
                }
                if problem.is_some() {
                    *shared.lock().unwrap_or_else(PoisonError::into_inner) = problem;
                }
                if let Some(done) = done {
                    let _ = done.send(());
                }
                if closed {
                    return;
                }
            }
        });
        Self {
            aggregator: Aggregator::default(),
            recording: false,
            fresh: true,
            paused_from: None,
            gave_up: Default::default(),
            send: Some(send),
            worker: Some(worker),
            warning,
        }
    }

    /// `recording`：這個視窗現在是不是記錄者。不是就什麼都不累計、不寫。
    pub fn push(&mut self, snapshot: &Snapshot, recording: bool) {
        let Some(send) = &self.send else { return };
        let was = std::mem::replace(&mut self.recording, recording);
        if !recording {
            if was {
                // 之前當記錄者時累積的寫掉；沒滿一分鐘的不要了。
                self.aggregator = Aggregator::default();
                let _ = send.send(Message::Flush(mpsc::channel().0));
            }
            return;
        }
        if !was {
            let _ = send.send(Message::TakeOver);
        }
        if let Some(record) = self.aggregator.push(snapshot) {
            self.add(record);
        }
    }

    /// 使用者暫停紀錄。
    pub fn paused_from(&self) -> Option<u64> {
        self.paused_from
    }

    pub fn pause(&mut self, at_ms: u64) {
        if self.recording || self.fresh {
            self.paused_from.get_or_insert(at_ms);
        }
        self.hand_over();
    }

    /// 暫停結束（恢復紀錄，或程式要關了）：記下這一段。沒在暫停就沒事。
    pub fn resume(&mut self, at_ms: u64) {
        if let Some(from) = self.paused_from.take()
            && from < at_ms
            && let Some(send) = &self.send
        {
            let _ = send.send(Message::Paused(from, at_ms));
        }
    }

    fn add(&mut self, mut record: Minute) {
        record.started = std::mem::take(&mut self.fresh);
        if let Some(send) = &self.send {
            let _ = send.send(Message::Add(Box::new(record)));
        }
    }

    /// 連同還沒滿一分鐘的那一筆寫完才返回（程式要關了）。
    pub fn flush(&mut self) {
        if let Some(record) = self.aggregator.finish() {
            self.add(record);
        }
        self.wait_written();
    }

    /// 交接（關視窗、暫停、重新開啟）：只寫完整的分鐘，未滿一分鐘的不要；
    /// 下次再當記錄者會重新讀檔。
    pub fn hand_over(&mut self) {
        self.aggregator = Aggregator::default();
        self.recording = false;
        self.wait_written();
    }

    /// 等背景把手上的寫完，最多 [`CLOSE_WAIT`]；回傳有沒有等到。
    fn wait_written(&self) -> bool {
        let Some(send) = &self.send else { return false };
        let (done, wait) = mpsc::channel();
        // 剛剛才等不到的不再等第二次：關機時幾個地方都會來叫。
        let stuck = self
            .gave_up
            .get()
            .is_some_and(|at| at.elapsed() < CLOSE_WAIT * 3);
        let limit = if stuck {
            Default::default()
        } else {
            CLOSE_WAIT
        };
        let written = send.send(Message::Flush(done)).is_ok() && wait.recv_timeout(limit).is_ok();
        if !stuck {
            self.gave_up.set((!written).then(std::time::Instant::now));
        }
        written
    }

    /// 要告訴使用者的話（壞檔、寫不進去），拿走就清掉。
    pub fn take_warning(&self) -> Option<String> {
        self.warning
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if let Some(record) = self.aggregator.finish() {
            self.add(record);
        }
        self.resume(now_ms());
        let written = self.wait_written();
        self.send = None;
        // 寫檔卡住就不等了，讓它自己結束；關視窗不可以被卡住。
        if let (true, Some(worker)) = (written, self.worker.take()) {
            let _ = worker.join();
        }
    }
}

/// 設定資料夾裡放跨日歷史的地方。
pub fn folder_in(config: &Path) -> PathBuf {
    config.join("history")
}

/// 讀進來的程式名稱一律換成固定的那一份（顯示時才換語言）；同一張清單裡
/// 因此變成同名的兩筆加在一起。只改記憶體裡的，檔案不動。
fn canonical(record: &mut Minute) {
    let lists = [
        Some(&mut record.top_cpu),
        Some(&mut record.top_memory),
        record.top_disk.as_mut(),
        record.top_network.as_mut(),
        record.top_gpu.as_mut(),
    ];
    for list in lists.into_iter().flatten() {
        let mut merged = false;
        for at in (0..list.len()).rev() {
            let name = crate::i18n::canonical_program(&list[at].name).into_owned();
            list[at].name = name;
            if let Some(first) = list[..at]
                .iter()
                .position(|p| crate::i18n::canonical_program(&p.name) == list[at].name.as_str())
            {
                let extra = list.remove(at).value;
                list[first].value += extra;
                merged = true;
            }
        }
        if merged {
            list.sort_by(|a, b| b.value.total_cmp(&a.value).then(a.name.cmp(&b.name)));
        }
    }
}

/// `from_ms..=to_ms` 的紀錄（舊的在前），以及要告訴使用者的話。
/// 同一分鐘有好幾筆（交接、系統時間往回調）只回一筆：取樣次數多的，一樣多取後寫的。
/// 只讀，不改任何檔案：壞檔由寫的那一方改名保留。
pub fn read(folder: &Path, from_ms: u64, to_ms: u64) -> io::Result<(Vec<Minute>, Option<String>)> {
    let mut records = Vec::new();
    let mut warning = None;
    for (day, path) in day_files(folder)? {
        if day < from_ms / DAY_MS || day > to_ms / DAY_MS {
            continue;
        }
        let (found, broken) = match parse(&path) {
            Ok(found) => found,
            // 剛好被清掉。
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if broken {
            warning = Some(crate::t!(core::record::history_skipped(
                &path.display().to_string()
            )));
        }
        records.extend(
            found
                .into_iter()
                .filter(|r| (from_ms..=to_ms).contains(&r.at_ms)),
        );
    }
    // 穩定排序：同一分鐘的維持寫入順序。
    records.sort_by_key(|r| r.at_ms);
    records.dedup_by(|later, kept| {
        let same = later.at_ms == kept.at_ms;
        let length = |r: &Minute| (r.duration_ms(), r.samples);
        if same && length(later) >= length(kept) {
            std::mem::swap(later, kept);
        }
        same
    });
    for record in &mut records {
        canonical(record);
    }
    Ok((records, warning))
}

/// `before_ms` 之前的最後一筆紀錄；圖的左邊那段空白靠它分原因。
pub fn last_before(folder: &Path, before_ms: u64) -> io::Result<Option<Minute>> {
    for (day, path) in day_files(folder)?.into_iter().rev() {
        if day > before_ms / DAY_MS {
            continue;
        }
        let records = match parse(&path) {
            Ok((records, _)) => records,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        let found = records
            .into_iter()
            .filter(|r| r.at_ms < before_ms)
            .max_by_key(|r| r.at_ms);
        if let Some(mut found) = found {
            canonical(&mut found);
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// 暫停紀錄的時段（起, 迄）；沒有檔、看不懂的行就略過。
pub fn pauses(folder: &Path) -> Vec<(u64, u64)> {
    read_pauses(folder).unwrap_or_default()
}

fn read_pauses(folder: &Path) -> io::Result<Vec<(u64, u64)>> {
    let text = match fs::read(folder.join(PAUSES)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        found => found?,
    };
    Ok(String::from_utf8_lossy(&text)
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect())
}

fn add_pause(folder: &Path, span: (u64, u64), now: u64) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    // 舊的讀不到（被別的程式占用）就不寫，不能只留下新的這一段。
    let mut all = read_pauses(folder)?;
    all.push(span);
    all.retain(|s| s.1 >= now.saturating_sub(KEEP_DAYS * DAY_MS));
    let text: String = all.iter().map(|(a, b)| format!("[{a},{b}]\n")).collect();
    // 先寫暫存檔再換名：寫到一半程式結束了，原本那些暫停紀錄還在。
    let temp = folder.join(format!("{PAUSES}.{}.tmp", std::process::id()));
    fs::write(&temp, text)?;
    fs::rename(&temp, folder.join(PAUSES))
}

/// 最早一筆紀錄的時間；沒有紀錄是 `None`。
pub fn first_at(folder: &Path) -> io::Result<Option<u64>> {
    for (_, path) in day_files(folder)? {
        let records = match parse(&path) {
            Ok((records, _)) => records,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if let Some(first) = records.iter().map(|r| r.at_ms).min() {
            return Ok(Some(first));
        }
    }
    Ok(None)
}

/// 超過 `limit` 筆時，同一段 `bucket_ms` 裡的併成一筆（照各筆涵蓋的時間加權平均；
/// 占最多的程式也是，沒進前幾名的時段算 0，所以是下限）。
/// 照時間分段，沒有紀錄的那段不會被前後的值填起來。
pub fn downsample(records: Vec<Minute>, bucket_ms: u64, limit: usize) -> Vec<Minute> {
    if records.len() <= limit {
        return records;
    }
    let bucket = bucket_ms.max(1);
    let start = records[0].at_ms;
    let slot = |r: &Minute| (r.at_ms.saturating_sub(start) / bucket).min(limit as u64 - 1);
    records
        .chunk_by(|a, b| slot(a) == slot(b))
        .map(merge)
        .collect()
}

/// 總和除以時間，由大到小取前 [`TOP`] 個。
fn ranked(sums: HashMap<&str, f64>, covered: f64) -> Vec<Program> {
    let mut list: Vec<Program> = sums
        .into_iter()
        .map(|(name, sum)| Program {
            name: name.to_owned(),
            value: sum / covered,
        })
        .collect();
    list.sort_by(|a, b| b.value.total_cmp(&a.value).then(a.name.cmp(&b.name)));
    list.truncate(TOP);
    list
}

pub(crate) fn merge(group: &[Minute]) -> Minute {
    let mean = |pick: fn(&Minute) -> Option<f64>| {
        let mut mean = Mean::default();
        for record in group {
            mean.add_weighted(pick(record), record.duration_ms());
        }
        mean.get()
    };
    // 除以跟整台平均相同的時間；整台完全沒有讀值時才用全部。
    let top = |whole: fn(&Minute) -> Option<f64>, pick: fn(&Minute) -> &[Program]| {
        let mut sums: HashMap<&str, f64> = HashMap::new();
        let mut covered = 0.0;
        let unknown = group.iter().all(|r| whole(r).is_none());
        for record in group.iter().filter(|r| unknown || whole(r).is_some()) {
            let weight = record.duration_ms() as f64;
            covered += weight;
            for program in pick(record) {
                *sums.entry(&program.name).or_default() += program.value * weight;
            }
        }
        ranked(sums, covered)
    };
    // 沒記過這一項的紀錄不算進分母；整段都沒記就維持「沒記」。
    let recorded = |pick: fn(&Minute) -> Option<&Vec<Program>>| {
        let have: Vec<(&Minute, &[Program])> = group
            .iter()
            .filter_map(|r| Some((r, pick(r)?.as_slice())))
            .collect();
        (!have.is_empty()).then(|| {
            let mut sums: HashMap<&str, f64> = HashMap::new();
            let mut covered = 0.0;
            for (record, list) in &have {
                let weight = record.duration_ms() as f64;
                covered += weight;
                for program in *list {
                    *sums.entry(&program.name).or_default() += program.value * weight;
                }
            }
            ranked(sums, covered)
        })
    };
    Minute {
        at_ms: group[0].at_ms,
        samples: group.iter().map(|r| r.samples).sum(),
        covered_ms: group.iter().map(Minute::duration_ms).sum(),
        cpu_percent: mean(|r| r.cpu_percent),
        memory_in_use_bytes: mean(|r| r.memory_in_use_bytes),
        disk_read_bytes_per_second: mean(|r| r.disk_read_bytes_per_second),
        disk_write_bytes_per_second: mean(|r| r.disk_write_bytes_per_second),
        network_send_bits_per_second: mean(|r| r.network_send_bits_per_second),
        network_receive_bits_per_second: mean(|r| r.network_receive_bits_per_second),
        gpu_percent: mean(|r| r.gpu_percent),
        top_cpu: top(|r| r.cpu_percent, |r| &r.top_cpu),
        top_memory: top(|r| r.memory_in_use_bytes, |r| &r.top_memory),
        top_disk: recorded(|r| r.top_disk.as_ref()),
        top_network: recorded(|r| r.top_network.as_ref()),
        top_gpu: recorded(|r| r.top_gpu.as_ref()),
        slept_ms: group.iter().map(|r| r.slept_ms).sum(),
        started: group.iter().any(|r| r.started),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rows::tests::process;

    fn folder(name: &str) -> PathBuf {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/testdata")
            .join(format!("daylog-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    /// 丟掉記錄者，並等它把手上的全寫完：程式本身關閉時最多等 [`CLOSE_WAIT`]，
    /// 測試的機器很忙時一秒可能不夠。
    fn close(mut recorder: Recorder) {
        let worker = recorder.worker.take().unwrap();
        drop(recorder);
        worker.join().unwrap();
    }

    /// 等背景做完已經交給它的事，不限時間。
    fn written(recorder: &Recorder) {
        let (done, wait) = mpsc::channel();
        recorder
            .send
            .as_ref()
            .unwrap()
            .send(Message::Flush(done))
            .unwrap();
        wait.recv().unwrap();
    }

    /// 兩個叫 a 的、一個叫 b 的；CPU 總使用率是 `cpu`。
    fn snapshot(at_ms: u64, cpu: Reading<f32>) -> Snapshot {
        let mut processes = vec![
            process(1, 1, None, "a"),
            process(2, 1, None, "a"),
            process(3, 1, None, "b"),
        ];
        for (p, (cpu, memory)) in processes
            .iter_mut()
            .zip([(10.0, 100), (20.0, 200), (5.0, 900)])
        {
            p.cpu = Reading::Value(cpu);
            p.memory = Reading::Value(memory);
        }
        let mut perf = crate::PerfSample::default();
        perf.cpu.total = cpu;
        Snapshot {
            at_ms,
            processes,
            perf: Arc::new(perf),
            ..Snapshot::default()
        }
    }

    fn record(at_ms: u64) -> Minute {
        Minute {
            at_ms,
            samples: 1,
            ..Minute::default()
        }
    }

    const BASE: u64 = 20_000 * DAY_MS;

    #[test]
    fn a_whole_record_without_its_newline_is_kept() {
        let folder = folder("no-newline");
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("day-1.jsonl");
        let minute = |at_ms| Minute {
            at_ms,
            samples: 1,
            ..Minute::default()
        };
        let mut first = lines(&[minute(MINUTE_MS)]).unwrap();
        first.pop();
        fs::write(&path, first).unwrap();
        append(&path, &lines(&[minute(2 * MINUTE_MS)]).unwrap()).unwrap();
        let (records, broken) = parse(&path).unwrap();
        assert!(!broken);
        assert_eq!(records, [minute(MINUTE_MS), minute(2 * MINUTE_MS)]);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn old_days_are_removed_even_when_the_alert_file_cannot_be_cleaned() {
        let folder = folder("prune-both");
        fs::create_dir_all(folder.join(crate::alert::PAST_FILE)).unwrap();
        let old = folder.join("day-1.jsonl");
        fs::write(&old, b"").unwrap();
        let writer = Writer {
            folder: folder.clone(),
            size_limit: SIZE_LIMIT,
        };
        assert!(writer.prune(now_ms()).is_err());
        assert!(!old.exists());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_failed_write_is_kept_and_a_half_line_is_cut_before_adding() {
        let folder = folder("half-line");
        fs::create_dir_all(&folder).unwrap();
        let mut writer = Writer {
            folder: folder.clone(),
            size_limit: SIZE_LIMIT,
        };
        let now = now_ms() / MINUTE_MS * MINUTE_MS;
        let minute = |at_ms| Minute {
            at_ms,
            samples: 1,
            ..Minute::default()
        };
        let path = folder.join(format!("day-{}.jsonl", now / DAY_MS));
        // 檔案的位置被資料夾占住：寫不進去。
        fs::create_dir(&path).unwrap();
        let mut pending = vec![minute(now)];
        assert!(writer.write(&mut pending, now).is_err());
        assert_eq!(pending.len(), 1);
        fs::remove_dir(&path).unwrap();
        // 上次寫到一半的殘行。
        fs::write(&path, b"{\"at_ms\":12").unwrap();
        writer.write(&mut pending, now).unwrap();
        assert!(pending.is_empty());
        let (records, broken) = parse(&path).unwrap();
        assert!(!broken);
        assert_eq!(records, [minute(now)]);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_rate_that_cannot_be_read_yet_does_not_lower_the_average() {
        let mut aggregator = Aggregator::default();
        let mut sample = |second: u64, disk: Reading<u64>| {
            let mut process = crate::rows::tests::process(1, 1, None, "a");
            process.disk = disk;
            let snapshot = Snapshot {
                at_ms: MINUTE_MS + second * 1000,
                processes: vec![process],
                ..Snapshot::default()
            };
            aggregator.push(&snapshot);
        };
        sample(0, Reading::Loading);
        sample(1, Reading::Value(100));
        sample(2, Reading::Value(100));
        let top = aggregator.finish().unwrap().top_disk.unwrap();
        assert_eq!(top[0].value, 100.0);
    }

    #[test]
    fn a_minute_averages_known_values_and_merges_programs_by_name() {
        let mut all = Aggregator::default();
        assert_eq!(all.push(&snapshot(BASE, Reading::Value(10.0))), None);
        assert_eq!(all.push(&snapshot(BASE + 1000, Reading::Unsupported)), None);
        assert_eq!(all.push(&snapshot(BASE + 2000, Reading::Value(30.0))), None);
        let done = all
            .push(&snapshot(BASE + MINUTE_MS, Reading::Value(1.0)))
            .unwrap();
        assert_eq!((done.at_ms, done.samples), (BASE, 3));
        assert_eq!(done.cpu_percent, Some(20.0));
        // 拿不到的不是 0。
        assert_eq!(done.memory_in_use_bytes, None);
        assert_eq!(done.disk_read_bytes_per_second, None);
        assert_eq!(done.top_cpu[0].name, "a");
        assert_eq!(done.top_cpu[0].value, 30.0);
        assert_eq!(done.top_memory[0].name, "b");
        assert_eq!(done.top_memory[0].value, 900.0);
        // 睡了十分鐘：中間不補值。
        let next = all
            .push(&snapshot(BASE + 11 * MINUTE_MS, Reading::Value(1.0)))
            .unwrap();
        assert_eq!(next.at_ms, BASE + MINUTE_MS);
        assert_eq!(all.finish().unwrap().at_ms, BASE + 11 * MINUTE_MS);
        assert_eq!(all.finish(), None);
    }

    #[test]
    fn writes_in_batches_and_the_rest_on_drop() {
        let folder = folder("batch");
        let now = now_ms() / MINUTE_MS * MINUTE_MS - 10 * MINUTE_MS;
        let mut recorder = Recorder::with(folder.clone(), 3, SIZE_LIMIT);
        for minute in 0..3 {
            recorder.push(
                &snapshot(now + minute * MINUTE_MS, Reading::Value(1.0)),
                true,
            );
        }
        // 完成兩分鐘：剛開啟的那一筆馬上寫，第二筆等湊滿。
        // 背景自己寫：忙的時候慢一點，等到看得到為止。
        let start = std::time::Instant::now();
        while read(&folder, 0, u64::MAX).map_or(true, |found| found.0.is_empty())
            && start.elapsed() < std::time::Duration::from_secs(30)
        {
            std::thread::yield_now();
        }
        assert_eq!(read(&folder, 0, u64::MAX).unwrap().0.len(), 1);
        close(recorder);
        let (records, warning) = read(&folder, 0, u64::MAX).unwrap();
        assert_eq!(records.len(), 3);
        assert_eq!(warning, None);
        assert_eq!(
            read(&folder, now + MINUTE_MS, now + MINUTE_MS)
                .unwrap()
                .0
                .len(),
            1
        );
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn only_the_recorder_writes_and_a_takeover_starts_from_then() {
        let folder = folder("role");
        let now = now_ms() / MINUTE_MS * MINUTE_MS - 20 * MINUTE_MS;
        let at = |minute: u64| snapshot(now + minute * MINUTE_MS, Reading::Value(1.0));
        let times = |folder: &Path| -> Vec<u64> {
            let records = read(folder, 0, u64::MAX).unwrap().0;
            records
                .iter()
                .map(|r| (r.at_ms - now) / MINUTE_MS)
                .collect()
        };
        // 不是記錄者：連資料夾都不建。
        let mut other = Recorder::with(folder.clone(), 1, SIZE_LIMIT);
        other.push(&at(0), false);
        other.push(&at(1), false);
        other.flush();
        assert!(!folder.exists());
        let mut first = Recorder::with(folder.clone(), 1, SIZE_LIMIT);
        first.push(&at(0), true);
        first.push(&at(1), true);
        close(first);
        other.push(&at(3), false);
        // 接手：第 1 分鐘檔案裡已經有了，不寫第二次；沒當記錄者的那段不補。
        other.push(&at(1), true);
        other.push(&at(5), true);
        close(other);
        assert_eq!(times(&folder), [0, 1, 5]);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn old_days_and_oversize_are_removed() {
        let folder = folder("prune");
        let now = BASE + 100 * DAY_MS;
        let mut warning = None;
        let mut writer = Writer::open(&folder, SIZE_LIMIT, &mut warning).unwrap();
        let days = |folder: &Path| -> Vec<u64> {
            day_files(folder).unwrap().iter().map(|f| f.0).collect()
        };
        let day = now / DAY_MS;
        writer
            .write(
                &mut vec![
                    record((day - 31) * DAY_MS),
                    record((day - 30) * DAY_MS),
                    record(now),
                ],
                now,
            )
            .unwrap();
        assert_eq!(days(&folder), [day - 30, day]);
        writer.size_limit = 1;
        writer
            .write(&mut vec![record(now + MINUTE_MS)], now)
            .unwrap();
        // 超過上限：舊的刪掉，正在寫的那一天留著。
        assert_eq!(days(&folder), [day]);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_broken_file_is_renamed_kept_and_reported() {
        let folder = folder("broken");
        fs::create_dir_all(&folder).unwrap();
        let now = now_ms() / MINUTE_MS * MINUTE_MS - 10 * MINUTE_MS;
        let path = folder.join(format!("day-{}.jsonl", now / DAY_MS));
        let mut content = lines(&[record(now)]).unwrap();
        content.extend_from_slice(b"{\"at_ms\":12");
        fs::write(&path, &content).unwrap();
        // 只讀不改，但要說。
        let (records, warning) = read(&folder, 0, u64::MAX).unwrap();
        assert_eq!(records.len(), 1);
        assert!(warning.is_some());
        assert_eq!(fs::read(&path).unwrap(), content);
        let mut recorder = Recorder::with(folder.clone(), 1, SIZE_LIMIT);
        recorder.push(&snapshot(now + MINUTE_MS, Reading::Value(1.0)), true);
        recorder.flush();
        written(&recorder);
        assert!(recorder.take_warning().unwrap().contains("broken-"));
        let (records, warning) = read(&folder, 0, u64::MAX).unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(warning, None);
        let kept = fs::read_dir(&folder)
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_string_lossy().contains(".broken-"))
            .unwrap();
        assert_eq!(fs::read(kept.path()).unwrap(), content);
        close(recorder);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn downsampling_averages_the_total_and_the_programs() {
        let records: Vec<Minute> = (0..10)
            .map(|i| Minute {
                cpu_percent: (i % 2 == 0).then_some(f64::from(i)),
                top_cpu: vec![Program {
                    name: "a".into(),
                    value: f64::from(i),
                }],
                ..record(BASE + u64::from(i as u32) * MINUTE_MS)
            })
            .collect();
        assert_eq!(downsample(records.clone(), MINUTE_MS, 20), records);
        let small = downsample(records.clone(), 5 * MINUTE_MS, 2);
        assert_eq!(small.len(), 2);
        assert_eq!(small[0].cpu_percent, Some(2.0));
        assert_eq!(small[0].top_cpu[0].value, 2.0);
        assert_eq!(small[1].at_ms, BASE + 5 * MINUTE_MS);
        assert_eq!(small[1].memory_in_use_bytes, None);
        // 中間沒有紀錄的時段不會併出一個點。
        let mut gap = records;
        gap.retain(|r| r.at_ms < BASE + 2 * MINUTE_MS || r.at_ms >= BASE + 8 * MINUTE_MS);
        let merged = downsample(gap, 2 * MINUTE_MS, 3);
        let times: Vec<u64> = merged.iter().map(|r| r.at_ms - BASE).collect();
        assert_eq!(times, [0, 8 * MINUTE_MS]);
    }

    #[test]
    fn records_keep_coming_after_the_clock_goes_back() {
        let folder = folder("clock-back");
        let now = now_ms() / MINUTE_MS * MINUTE_MS - 30 * MINUTE_MS;
        let at = |minute: u64| snapshot(now + minute * MINUTE_MS, Reading::Value(1.0));
        let mut recorder = Recorder::with(folder.clone(), 1, SIZE_LIMIT);
        recorder.push(&at(20), true);
        recorder.push(&at(21), true);
        // 往回調 10 分鐘。
        recorder.push(&at(11), true);
        recorder.push(&at(12), true);
        close(recorder);
        let records = read(&folder, 0, u64::MAX).unwrap().0;
        let times: Vec<u64> = records
            .iter()
            .map(|r| (r.at_ms - now) / MINUTE_MS)
            .collect();
        assert_eq!(times, [11, 12, 20, 21]);
        fs::remove_dir_all(&folder).unwrap();
    }

    /// 時間重疊時同一分鐘可能有兩筆：取樣次數多的那筆算數，一樣多取後寫的。
    #[test]
    fn one_record_per_minute_is_returned() {
        let folder = folder("overlap");
        fs::create_dir_all(&folder).unwrap();
        let with = |at_ms, samples, cpu| Minute {
            samples,
            cpu_percent: Some(cpu),
            ..record(at_ms)
        };
        let content = lines(&[
            with(BASE, 60, 1.0),
            with(BASE + MINUTE_MS, 5, 2.0),
            with(BASE, 3, 3.0),
            with(BASE + MINUTE_MS, 5, 4.0),
        ])
        .unwrap();
        fs::write(folder.join(format!("day-{}.jsonl", BASE / DAY_MS)), content).unwrap();
        let records = read(&folder, 0, u64::MAX).unwrap().0;
        let cpu: Vec<_> = records.iter().map(|r| r.cpu_percent.unwrap()).collect();
        assert_eq!(cpu, [1.0, 4.0]);
        fs::remove_dir_all(&folder).unwrap();
    }

    /// 交接只寫完整的分鐘；之後同一分鐘的紀錄照樣寫得進去，再接手一定重讀檔。
    #[test]
    fn handing_over_writes_whole_minutes_only_and_rereads_on_return() {
        let folder = folder("handover");
        let now = now_ms() / MINUTE_MS * MINUTE_MS - 10 * MINUTE_MS;
        let at = |ms: u64| snapshot(now + ms, Reading::Value(1.0));
        let mut recorder = Recorder::with(folder.clone(), 5, SIZE_LIMIT);
        recorder.push(&at(0), true);
        recorder.push(&at(MINUTE_MS), true);
        recorder.hand_over();
        written(&recorder);
        let records = read(&folder, 0, u64::MAX).unwrap().0;
        assert_eq!(records.len(), 1, "未滿一分鐘的不寫");
        let path = folder.join(format!("day-{}.jsonl", now / DAY_MS));
        let mut content = fs::read(&path).unwrap();
        content.extend_from_slice(b"{broken");
        fs::write(&path, content).unwrap();
        recorder.push(&at(MINUTE_MS + 1000), true);
        recorder.push(&at(2 * MINUTE_MS), true);
        recorder.hand_over();
        written(&recorder);
        assert!(recorder.take_warning().is_some(), "再接手沒有重讀");
        let records = read(&folder, 0, u64::MAX).unwrap().0;
        assert_eq!(records.len(), 2);
        assert_eq!(records[1].at_ms, now + MINUTE_MS);
        close(recorder);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn pauses_that_cannot_be_read_are_not_replaced() {
        let folder = folder("pauses-unreadable");
        let file = folder.join(PAUSES);
        fs::create_dir_all(&folder).unwrap();
        fs::write(&file, "[1,2]\n").unwrap();
        // 別的程式獨占著：這一段不寫，舊的留著。
        let held =
            std::os::windows::fs::OpenOptionsExt::share_mode(fs::OpenOptions::new().read(true), 0)
                .open(&file)
                .unwrap();
        assert!(add_pause(&folder, (3, 4), 5).is_err());
        drop(held);
        assert_eq!(pauses(&folder), [(1, 2)]);
        add_pause(&folder, (3, 4), 5).unwrap();
        assert_eq!(pauses(&folder), [(1, 2), (3, 4)]);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn pauses_are_written_when_resumed_or_closed() {
        let folder = folder("pauses");
        let now = now_ms() / MINUTE_MS * MINUTE_MS - 100 * MINUTE_MS;
        let at = |ms: u64| snapshot(now + ms, Reading::Value(1.0));
        let mut recorder = Recorder::with(folder.clone(), 5, SIZE_LIMIT);
        // 開了不到一分鐘就暫停再恢復：只記暫停那一段。
        recorder.push(&at(0), true);
        recorder.pause(now + 1000);
        recorder.push(&at(2000), true);
        recorder.resume(now + 5 * MINUTE_MS);
        recorder.push(&at(5 * MINUTE_MS), true);
        recorder.push(&at(6 * MINUTE_MS), true);
        // 暫停著直接關掉。
        recorder.pause(now + 7 * MINUTE_MS);
        close(recorder);
        let spans = pauses(&folder);
        assert_eq!(spans[0], (now + 1000, now + 5 * MINUTE_MS));
        assert_eq!(spans[1].0, now + 7 * MINUTE_MS);
        assert!(spans[1].1 > spans[1].0);
        let records = read(&folder, 0, u64::MAX).unwrap().0;
        assert!(records[0].started);
        let last = last_before(&folder, now + 6 * MINUTE_MS).unwrap().unwrap();
        assert!(last.at_ms < now + 6 * MINUTE_MS);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_stuck_writer_does_not_hold_up_closing() {
        let folder = folder("stuck");
        let recorder = Recorder::new(folder);
        recorder
            .send
            .as_ref()
            .unwrap()
            .send(Message::Stall(std::time::Duration::from_secs(20)))
            .unwrap();
        let start = std::time::Instant::now();
        drop(recorder);
        assert!(start.elapsed() < std::time::Duration::from_secs(4));
    }

    #[test]
    fn downsampling_weighs_by_the_covered_time() {
        let with = |at_ms, samples: u32, cpu| Minute {
            samples,
            covered_ms: u64::from(samples) * 1000,
            cpu_percent: Some(cpu),
            ..record(at_ms)
        };
        let merged = downsample(
            vec![with(BASE, 60, 1.0), with(BASE + 1000, 1, 62.0)],
            MINUTE_MS,
            1,
        );
        assert_eq!(merged[0].cpu_percent, Some(2.0));
        assert_eq!(merged[0].samples, 61);
    }

    /// 只忙一下的程式，併起來不可以比整台高。
    #[test]
    fn a_short_burst_does_not_exceed_the_whole_machine() {
        let with = |at_ms, seconds: u64, cpu, programs: &[(&str, f64)]| Minute {
            covered_ms: seconds * 1000,
            cpu_percent: Some(cpu),
            memory_in_use_bytes: Some(1000.0),
            top_cpu: programs
                .iter()
                .map(|&(name, value)| Program {
                    name: name.into(),
                    value,
                })
                .collect(),
            top_memory: vec![Program {
                name: "steady".into(),
                value: 100.0,
            }],
            ..record(at_ms)
        };
        let merged = merge(&[
            with(BASE, 10, 40.0, &[("burst", 30.0), ("steady", 2.0)]),
            with(BASE + 10_000, 30, 4.0, &[("steady", 2.0)]),
        ]);
        assert_eq!(merged.cpu_percent, Some(13.0));
        let cpu: Vec<_> = merged
            .top_cpu
            .iter()
            .map(|p| (p.name.as_str(), p.value))
            .collect();
        assert_eq!(cpu, [("burst", 7.5), ("steady", 2.0)]);
        assert_eq!(merged.top_memory[0].value, 100.0);
        // 整台讀不到（計數器壞掉）時，程式的照樣留著。
        let blind = Minute {
            cpu_percent: None,
            ..with(BASE, 10, 0.0, &[("burst", 30.0)])
        };
        assert_eq!(merge(&[blind.clone(), blind]).top_cpu[0].value, 30.0);
    }

    fn cpu_at(at_ms: u64, cpu: f32) -> Snapshot {
        let mut perf = crate::model::PerfSample::default();
        perf.cpu.total = Reading::Value(cpu);
        Snapshot {
            at_ms,
            perf: Arc::new(perf),
            ..Snapshot::default()
        }
    }

    /// 每分鐘紀錄：`(起, 迄, 間隔, CPU)` 一段段餵進去。
    fn minutes(parts: &[(u64, u64, u64, f32)]) -> Vec<Minute> {
        let mut aggregator = Aggregator::default();
        let mut records = Vec::new();
        for &(from, to, step, cpu) in parts {
            let mut at = from + step;
            while at <= to {
                records.extend(aggregator.push(&cpu_at(at - 1, cpu)));
                at += step;
            }
        }
        records.extend(aggregator.finish());
        records
    }

    #[test]
    fn slow_and_fast_sampling_weigh_by_the_time_they_cover() {
        const M: u64 = MINUTE_MS;
        let base = 1_000 * M;
        // 最小化 4 秒一筆 10%，展開 1 秒一筆 90%，各一分鐘。
        let records = minutes(&[
            (base, base + M, 4_000, 10.0),
            (base + M, base + 2 * M, 1_000, 90.0),
        ]);
        let merged = downsample(records, 2 * M, 1);
        let cpu = merged[0].cpu_percent.unwrap();
        assert!((cpu - 50.0).abs() < 2.0, "{cpu}");
        // 同一分鐘裡混著高速（0.5 秒）與 4 秒。
        let half = M / 2;
        let one = minutes(&[
            (base, base + half, 4_000, 10.0),
            (base + half, base + M, 500, 90.0),
        ]);
        let cpu = one[0].cpu_percent.unwrap();
        assert!((cpu - 50.0).abs() < 8.0, "{cpu}");
        // 中間沒取樣的空白不算進任何一邊。
        let gap = minutes(&[
            (base, base + 10_000, 1_000, 10.0),
            (base + 50_000, base + M, 1_000, 90.0),
        ]);
        let cpu = gap[0].cpu_percent.unwrap();
        assert!((cpu - 50.0).abs() < 1.0, "{cpu}");
    }

    #[test]
    fn records_written_without_a_duration_still_read() {
        let folder = folder("old-format");
        fs::create_dir_all(&folder).unwrap();
        let day = 100 * DAY_MS;
        let line = format!("{{\"at_ms\":{day},\"samples\":15,\"cpu_percent\":10.0}}\n");
        fs::write(folder.join("day-100.jsonl"), line).unwrap();
        let (mut records, warning) = read(&folder, day, day + MINUTE_MS).unwrap();
        assert_eq!(warning, None);
        assert_eq!(records[0].cpu_percent, Some(10.0));
        // 舊紀錄沒寫長度，當成一整分鐘。
        records.push(Minute {
            at_ms: day + MINUTE_MS,
            samples: 60,
            cpu_percent: Some(90.0),
            ..Minute::default()
        });
        let merged = downsample(records, 2 * MINUTE_MS, 1);
        assert_eq!(merged[0].cpu_percent, Some(50.0));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_vpn_is_not_counted_twice() {
        let wire = |id: u64, is_virtual| crate::NetworkSample {
            interface_id: id,
            name: "".into(),
            adapter: "".into(),
            send_bps: Reading::Value(1000),
            receive_bps: Reading::Value(5000),
            ssid: Reading::Unsupported,
            signal_percent: Reading::Unsupported,
            ipv4: Reading::Unsupported,
            ipv6: Reading::Unsupported,
            connected: true,
            connection_type: Reading::Unsupported,
            dns_name: Reading::Unsupported,
            domain_name: Reading::Unsupported,
            device_name: Reading::Unsupported,
            provider: Reading::Unsupported,
            details: crate::NetworkDetails::default(),
            is_virtual,
        };
        // Wi-Fi 加上走在它上面的 VPN：只算一次。
        let mut shot = snapshot(BASE, Reading::Value(1.0));
        std::sync::Arc::make_mut(&mut shot.perf).networks = vec![wire(1, false), wire(2, true)];
        let mut all = Aggregator::default();
        all.push(&shot);
        let record = all.finish().unwrap();
        assert_eq!(record.network_send_bits_per_second, Some(1000.0));
        assert_eq!(record.network_receive_bits_per_second, Some(5000.0));
    }

    fn busy_snapshot(at_ms: u64, seed: u64) -> Snapshot {
        const NAMES: [&str; 6] = [
            "Antimalware Service Executable",
            "Microsoft Edge WebView2",
            "Google Chrome",
            "Visual Studio Code",
            "服務主機: 本機系統（網路受限）",
            "Windows 檔案總管",
        ];
        let processes = (0..12u64)
            .map(|i| {
                let mut p = process(i as u32 + 1, 1, None, NAMES[(i as usize) % NAMES.len()]);
                let v = seed * 7919 + i * 104_729;
                p.cpu = Reading::Value((v % 997) as f32 / 37.0);
                p.memory = Reading::Value(v * 1_234_567 % 3_000_000_000);
                p.disk = Reading::Value(v * 7_654_321 % 90_000_000);
                p.network = Reading::Value(v * 1_111_111 % 800_000_000);
                p.gpu = Reading::Value((v % 911) as f32 / 13.0);
                let engine = crate::GpuEngineId {
                    adapter: 1,
                    physical: 0,
                    engine: (i % 2) as u32,
                };
                p.gpu_engines = [(engine, (v % 911) as f32 / 13.0)].into();
                p
            })
            .collect();
        Snapshot {
            at_ms,
            processes,
            ..Snapshot::default()
        }
    }

    #[test]
    fn disk_network_and_gpu_programs_are_recorded_and_old_records_still_read() {
        let mut all = Aggregator::default();
        all.push(&busy_snapshot(BASE, 3));
        let done = all.finish().unwrap();
        for list in [&done.top_disk, &done.top_network, &done.top_gpu] {
            let list = list.as_ref().unwrap();
            assert_eq!(list.len(), TOP);
            assert!(list.windows(2).all(|w| w[0].value >= w[1].value));
        }
        // 讀不到任何程式的數字＝沒記，不是 0。
        let mut blind = snapshot(BASE, Reading::Value(1.0));
        for p in &mut blind.processes {
            p.disk = Reading::NeedsAdmin;
            p.network = Reading::Unsupported;
        }
        let mut all = Aggregator::default();
        all.push(&blind);
        let blind = all.finish().unwrap();
        assert_eq!((blind.top_disk, blind.top_network), (None, None));
        // 有讀到但沒人在用是空清單。
        let mut quiet = snapshot(BASE, Reading::Value(1.0));
        for p in &mut quiet.processes {
            p.disk = Reading::Value(0);
        }
        let mut all = Aggregator::default();
        all.push(&quiet);
        assert_eq!(all.finish().unwrap().top_disk, Some(Vec::new()));
        // 舊版寫的行沒有這三欄。
        let old: Minute = serde_json::from_str(
            r#"{"at_ms":60000,"samples":1,"cpu_percent":2.0,"top_cpu":[{"name":"a","value":2.0}]}"#,
        )
        .unwrap();
        assert_eq!(old.top_disk, None);
        assert_eq!(merge(&[old.clone(), old.clone()]).top_gpu, None);
        // 併在一起時，沒記的那幾筆不當成 0。
        let merged = merge(&[old, done.clone()]);
        assert_eq!(merged.top_disk, done.top_disk);
        let line = serde_json::to_string(&done).unwrap();
        let back: Minute = serde_json::from_str(&line).unwrap();
        assert_eq!(back.top_disk, done.top_disk);
        assert_eq!(back.top_network, done.top_network);
        assert_eq!(back.top_gpu, done.top_gpu);
    }

    /// 一天的紀錄多大：30 天要放得進大小上限。
    #[test]
    fn a_month_of_busy_records_fits_the_size_limit() {
        let mut all = Aggregator::default();
        let mut day = Vec::new();
        for minute in 0..=1440u64 {
            let at = BASE + minute * MINUTE_MS;
            day.extend(all.push(&busy_snapshot(at, minute + 1)));
            day.extend(all.push(&busy_snapshot(at + 30_000, minute + 9)));
        }
        day.truncate(1440);
        let new = lines(&day).unwrap().len();
        let old: Vec<Minute> = day
            .iter()
            .map(|r| Minute {
                top_disk: None,
                top_network: None,
                top_gpu: None,
                ..r.clone()
            })
            .collect();
        let old = lines(&old).unwrap().len();
        println!("一天：舊欄位 {old} 位元組，加上磁碟、網路、GPU {new} 位元組");
        assert!((new as u64) * KEEP_DAYS < SIZE_LIMIT, "{new}");
    }

    /// 切語言前後的服務主機是同一筆；存的是 1.1.2 本來就寫的那個名稱。
    #[test]
    fn service_host_is_one_program_in_both_languages() {
        let _en = crate::i18n::pin(crate::i18n::Lang::En);
        let mut sample = snapshot(1000, Reading::Value(10.0));
        sample.processes = vec![
            process(1, 1, None, "服務主機"),
            process(2, 1, None, "Service Host"),
        ];
        for p in &mut sample.processes {
            p.cpu = Reading::Value(10.0);
        }
        let mut aggregator = Aggregator::default();
        aggregator.push(&sample);
        let done = aggregator.finish().unwrap();
        assert_eq!(done.top_cpu.len(), 1, "{:?}", done.top_cpu);
        assert_eq!(done.top_cpu[0].name, "服務主機");
    }

    /// 舊紀錄讀得進來、照固定名稱併在一起，檔案一個位元組都不改。
    #[test]
    fn old_chinese_records_merge_with_new_ones_and_stay_unchanged() {
        let folder = folder("language");
        fs::create_dir_all(&folder).unwrap();
        let mut old = record(DAY_MS + MINUTE_MS);
        old.top_cpu = vec![
            Program {
                name: "服務主機".to_owned(),
                value: 2.0,
            },
            Program {
                name: "Service Host".to_owned(),
                value: 3.0,
            },
        ];
        let path = folder.join("day-1.jsonl");
        fs::write(&path, lines(std::slice::from_ref(&old)).unwrap()).unwrap();
        let before = fs::read(&path).unwrap();
        for lang in [crate::i18n::Lang::Zh, crate::i18n::Lang::En] {
            let _pin = crate::i18n::pin(lang);
            let (found, warning) = read(&folder, 0, 2 * DAY_MS).unwrap();
            assert_eq!(warning, None);
            assert_eq!(found[0].top_cpu.len(), 1);
            assert_eq!(found[0].top_cpu[0].name, "服務主機");
            assert_eq!(found[0].top_cpu[0].value, 5.0);
        }
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}
