//! 超過門檻提醒的判斷（不含畫面）。預設關。
//!
//! - 持續超過門檻 `for_seconds` 秒才算。
//! - 同一件事提醒過就不再提，要降到門檻以下同樣久才重新算。
//! - 睡眠、暫停那段不算時間；拿不到的值不算超過、也不算降下來。

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::{fs, io};

use serde::{Deserialize, Serialize};

use crate::daylog::KEEP_DAYS;
use crate::events::Happened;
use crate::format;
use crate::i18n::{self, Lang};
use crate::model::{ProcessKey, ProcessKind, Snapshot, Text};
use crate::rate::MAX_GAP_MS;

/// 記憶體不足時列出幾個。
pub const TOP: usize = 5;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AlertSettings {
    pub enabled: bool,
    /// 整機 CPU 百分比；`None` 不看。
    pub cpu_percent: Option<f32>,
    /// 整機記憶體使用百分比（記憶體不足）。
    pub memory_percent: Option<f32>,
    /// 單一程式的 CPU 百分比（占整台）。
    pub process_cpu_percent: Option<f32>,
    /// 單一程式的記憶體（位元組）。
    pub process_memory_bytes: Option<u64>,
    /// 任何一個代號剩不到這麼多位元組；`None` 不看。
    pub disk_free_bytes: Option<u64>,
    pub for_seconds: u32,
    /// 不再提醒的程式（執行檔完整路徑，不分大小寫）。
    pub ignored: Vec<String>,
    /// 嚴重事件（藍屏、磁碟與硬體錯誤、程式一直當掉）要不要提醒；跟 `enabled` 各自獨立，
    /// 預設開。規則在 [`crate::serious`]。
    pub serious_events: bool,
    /// 按過「別再提醒」的嚴重事件種類（`crate::serious::Group::key`）。
    pub serious_ignored: Vec<String>,
}

impl AlertSettings {
    pub fn is_ignored(&self, path: &str) -> bool {
        self.ignored
            .iter()
            .any(|p| crate::model::same_path(p, path))
    }
}

/// 過去的提醒：放在歷史資料夾，留的天數跟歷史紀錄一樣。
pub const PAST_FILE: &str = "alerts.jsonl";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Past {
    pub at_ms: u64,
    /// 寫下去當時的中文句子：舊版讀得到。顯示用 [`Past::line`]。
    pub text: String,
    /// 種類與數值；舊版寫的沒有。看不懂的（更新的版本寫的）當沒有，整行照樣留著。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "readable"
    )]
    pub record: Option<Record>,
}

impl Past {
    pub fn new(at_ms: u64, alert: &Alert) -> Self {
        let _zh = i18n::pin(Lang::Zh);
        Self {
            at_ms,
            text: alert.line(),
            record: Some(alert.record.clone()),
        }
    }

    /// 照目前語言；只有 `text` 的舊紀錄原樣顯示。
    pub fn line(&self) -> String {
        self.record
            .as_ref()
            .map_or_else(|| self.text.clone(), Record::line)
    }
}

fn readable<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Record>, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    Ok(serde_json::from_value(value).ok())
}

/// 一則提醒說了什麼（不含句子）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    #[serde(flatten)]
    pub told: Told,
    /// 記憶體不足時占最多的程式：(名稱, 位元組)。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub top: Vec<(String, u64)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Told {
    Cpu {
        percent: f64,
        seconds: u32,
    },
    Memory {
        percent: f64,
        seconds: u32,
    },
    ProcessCpu {
        name: String,
        pid: u32,
        percent: f64,
        seconds: u32,
    },
    ProcessMemory {
        name: String,
        pid: u32,
        bytes: u64,
        seconds: u32,
    },
    Disk {
        letter: String,
        limit: u64,
        free: u64,
        seconds: u64,
    },
    BlueScreen {
        code: u32,
    },
    Unclean,
    DiskError {
        trouble: crate::events::Trouble,
        disk: crate::events::DiskRef,
    },
    Hardware,
    /// 同一個程式短時間內當掉 `count` 次。
    Crashing {
        name: String,
        count: u32,
    },
}

impl Record {
    /// 不含占最多的程式的那一句。
    pub fn text(&self) -> String {
        match &self.told {
            Told::Cpu { percent, seconds } => {
                crate::t!(core::alert::cpu(&format::percent(*percent), *seconds))
            }
            Told::Memory { percent, seconds } => {
                crate::t!(core::alert::memory(&format::percent(*percent), *seconds))
            }
            Told::ProcessCpu {
                name,
                pid,
                percent,
                seconds,
            } => crate::t!(core::alert::process_cpu(
                &i18n::relabel_program(name),
                *pid,
                &format::percent(*percent),
                *seconds
            )),
            Told::ProcessMemory {
                name,
                pid,
                bytes,
                seconds,
            } => crate::t!(core::alert::process_memory(
                &i18n::relabel_program(name),
                *pid,
                &format::bytes(*bytes),
                *seconds
            )),
            Told::Disk {
                letter,
                limit,
                free,
                seconds,
            } => crate::t!(core::alert::disk(
                letter,
                &format::bytes(*limit),
                &format::bytes(*free),
                *seconds
            )),
            Told::BlueScreen { code } => Happened::Crash { code: Some(*code) }.text(),
            Told::Unclean => Happened::Crash { code: None }.text(),
            Told::DiskError { trouble, disk } => Happened::Disk {
                trouble: *trouble,
                disk: disk.clone(),
            }
            .text(),
            Told::Hardware => Happened::Hardware.text(),
            Told::Crashing { name, count } => {
                crate::t!(core::alert::crashing(&i18n::relabel_program(name), *count))
            }
        }
    }

    /// 記憶體不足時連占最多的程式一起寫。
    pub fn line(&self) -> String {
        let text = self.text();
        if self.top.is_empty() {
            return text;
        }
        let top: Vec<String> = self
            .top
            .iter()
            .map(|(name, bytes)| {
                format!("{} {}", i18n::relabel_program(name), format::bytes(*bytes))
            })
            .collect();
        crate::t!(core::alert::top(&text, &top))
    }
}

/// 過去的提醒最多留幾則。
pub const MAX_PAST: usize = 2000;

/// 丟掉過期的，再只留最新的 [`MAX_PAST`] 則（清單由舊到新）。
pub fn trim_past(past: &mut Vec<Past>, now_ms: u64) {
    past.retain(|p| now_ms.saturating_sub(p.at_ms) <= KEEP_DAYS * 24 * 60 * 60 * 1000);
    past.drain(..past.len().saturating_sub(MAX_PAST));
}

/// 由舊到新。讀不懂的行跳過；沒有檔案是空的。
pub fn read_past(folder: &Path, now_ms: u64) -> io::Result<Vec<Past>> {
    let text = match fs::read(folder.join(PAST_FILE)) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    let mut past: Vec<Past> = text
        .lines()
        .filter_map(|line| serde_json::from_str::<Past>(line).ok())
        .collect();
    trim_past(&mut past, now_ms);
    Ok(past)
}

/// 加在後面，過期的順便丟掉。先寫暫存檔再換上去；讀不出來就不覆寫。
pub fn add_past(folder: &Path, new: &[Past], now_ms: u64) -> io::Result<()> {
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut all = read_past(folder, now_ms)?;
    all.extend_from_slice(new);
    trim_past(&mut all, now_ms);
    write_past(folder, &all)
}

/// 畫面加提醒與背景清舊資料不能同時改寫。
static WRITING: Mutex<()> = Mutex::new(());

/// 檔案裡有過期或超過則數的才重寫。
pub fn prune_past(folder: &Path, now_ms: u64) -> io::Result<()> {
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let lines = match fs::read(folder.join(PAST_FILE)) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).lines().count(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let kept = read_past(folder, now_ms)?;
    if kept.len() < lines {
        write_past(folder, &kept)?;
    }
    Ok(())
}

fn write_past(folder: &Path, all: &[Past]) -> io::Result<()> {
    let mut text = String::new();
    for past in all {
        text.push_str(&serde_json::to_string(past).map_err(io::Error::other)?);
        text.push('\n');
    }
    fs::create_dir_all(folder)?;
    let temp = folder.join(format!("{PAST_FILE}.{}.tmp", std::process::id()));
    fs::write(&temp, text)?;
    fs::rename(&temp, folder.join(PAST_FILE))
}

impl Default for AlertSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            cpu_percent: Some(90.0),
            memory_percent: Some(90.0),
            process_cpu_percent: Some(80.0),
            process_memory_bytes: None,
            disk_free_bytes: None,
            for_seconds: 60,
            ignored: Vec::new(),
            serious_events: true,
            serious_ignored: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Cpu,
    Memory,
    ProcessCpu(ProcessKey),
    ProcessMemory(ProcessKey),
    /// 代號的字母與它在第幾顆磁碟。
    Disk(char, u32),
    /// 嚴重事件的一種（`crate::serious::Group` 的雜湊）。
    Serious(u64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Alert {
    pub kind: Kind,
    /// 檢查當時的語言；之後要重新組句子用 `record`。
    pub text: String,
    pub record: Record,
    /// 單一程式的提醒：那個程式的執行檔路徑（讀不到是 `None`）。
    pub path: Option<Text>,
    /// 記憶體不足時占最多的程式：(名稱, 位元組)，同名合併。
    pub top: Vec<(Text, u64)>,
}

impl Alert {
    fn new(kind: Kind, told: Told, path: Option<Text>, top: Vec<(Text, u64)>) -> Self {
        let record = Record {
            told,
            top: top.iter().map(|(n, b)| (n.to_string(), *b)).collect(),
        };
        Self {
            kind,
            text: record.text(),
            record,
            path,
            top,
        }
    }

    /// 照目前語言的一整句（含占最多的程式）。
    pub fn line(&self) -> String {
        self.record.line()
    }
}

#[derive(Default)]
struct State {
    over_since: Option<u64>,
    under_since: Option<u64>,
    told: bool,
}

impl State {
    /// 回傳這一刻要不要提醒。
    fn update(&mut self, over: bool, now: u64, needed: u64) -> bool {
        if over {
            self.under_since = None;
            let since = *self.over_since.get_or_insert(now);
            if !self.told && now - since >= needed {
                self.told = true;
                return true;
            }
        } else {
            self.over_since = None;
            if self.told {
                let since = *self.under_since.get_or_insert(now);
                if now - since >= needed {
                    self.told = false;
                    self.under_since = None;
                }
            }
        }
        false
    }

    /// 時間中斷或讀不到：重新起算，提醒過的狀態保留。
    fn pause(&mut self) {
        self.over_since = None;
        self.under_since = None;
    }
}

#[derive(Default)]
pub struct Watcher {
    states: HashMap<Kind, State>,
    /// 每個磁碟區上次算過的是第幾次查到的。
    disk_reads: HashMap<Kind, u64>,
    last_ms: Option<u64>,
}

impl Watcher {
    /// 中間停過（暫停更新）：持續時間重新起算。
    pub fn interrupt(&mut self) {
        self.states.values_mut().for_each(State::pause);
        self.last_ms = None;
    }

    pub fn check(&mut self, settings: &AlertSettings, snapshot: &Snapshot) -> Vec<Alert> {
        if !settings.enabled {
            self.states.clear();
            self.last_ms = None;
            return Vec::new();
        }
        let now = snapshot.at_ms;
        let gap = snapshot.restarted
            || self
                .last_ms
                .is_some_and(|last| now < last || now - last > MAX_GAP_MS);
        self.last_ms = Some(now);
        if gap {
            self.states.values_mut().for_each(State::pause);
        }
        let needed = u64::from(settings.for_seconds) * 1000;
        let seconds = settings.for_seconds;
        let mut alerts = Vec::new();
        let mut judge = |states: &mut HashMap<Kind, State>,
                         kind: Kind,
                         value: Option<f64>,
                         limit: f64,
                         alert: &dyn Fn(f64) -> Alert| {
            let state = states.entry(kind).or_default();
            match value {
                Some(value) => {
                    if state.update(value >= limit, now, needed) {
                        alerts.push(alert(value));
                    }
                }
                None => state.pause(),
            }
        };
        let perf = &snapshot.perf;
        if let Some(limit) = settings.cpu_percent {
            let value = perf.cpu.total.get().map(|v| f64::from(*v));
            judge(
                &mut self.states,
                Kind::Cpu,
                value,
                f64::from(limit),
                &|value| {
                    Alert::new(
                        Kind::Cpu,
                        Told::Cpu {
                            percent: value,
                            seconds,
                        },
                        None,
                        Vec::new(),
                    )
                },
            );
        }
        if let Some(limit) = settings.memory_percent {
            let total = snapshot.hardware.memory_total;
            let value = perf
                .memory
                .in_use
                .get()
                .filter(|_| total > 0)
                .map(|used| *used as f64 / total as f64 * 100.0);
            judge(
                &mut self.states,
                Kind::Memory,
                value,
                f64::from(limit),
                &|value| {
                    Alert::new(
                        Kind::Memory,
                        Told::Memory {
                            percent: value,
                            seconds,
                        },
                        None,
                        biggest(snapshot),
                    )
                },
            );
        }
        for process in &snapshot.processes {
            if process.info.kind != ProcessKind::Normal {
                continue;
            }
            let name = &process.info.name;
            let pid = process.key.pid;
            let path = process.info.path.get();
            if path.is_some_and(|p| settings.is_ignored(p)) {
                self.states.remove(&Kind::ProcessCpu(process.key));
                self.states.remove(&Kind::ProcessMemory(process.key));
                continue;
            }
            if let Some(limit) = settings.process_cpu_percent {
                let kind = Kind::ProcessCpu(process.key);
                let value = process.cpu.get().map(|v| f64::from(*v));
                judge(&mut self.states, kind, value, f64::from(limit), &|value| {
                    Alert::new(
                        kind,
                        Told::ProcessCpu {
                            name: name.to_string(),
                            pid,
                            percent: value,
                            seconds,
                        },
                        path.cloned(),
                        Vec::new(),
                    )
                });
            }
            if let Some(limit) = settings.process_memory_bytes {
                let kind = Kind::ProcessMemory(process.key);
                let value = process.memory.get().map(|v| *v as f64);
                judge(&mut self.states, kind, value, limit as f64, &|value| {
                    Alert::new(
                        kind,
                        Told::ProcessMemory {
                            name: name.to_string(),
                            pid,
                            bytes: value as u64,
                            seconds,
                        },
                        path.cloned(),
                        Vec::new(),
                    )
                });
            }
        }
        // 剩餘空間隔一陣子才查：只算真的重新查到的，至少連續兩次都低於門檻，
        // 提醒裡寫兩次之間實際隔了多久。
        if let Some(limit) = settings.disk_free_bytes {
            for disk in &perf.disks {
                for volume in disk.volumes.iter().filter(|v| !v.locked) {
                    let Some(letter) = volume.letter.chars().next() else {
                        continue;
                    };
                    let kind = Kind::Disk(letter, disk.disk_number);
                    if self.disk_reads.insert(kind, disk.space_reads) == Some(disk.space_reads) {
                        continue;
                    }
                    let state = self.states.entry(kind).or_default();
                    if state.update(volume.free <= limit, now, needed.max(1)) {
                        let seconds = state.over_since.map_or(0, |since| (now - since) / 1000);
                        alerts.push(Alert::new(
                            kind,
                            Told::Disk {
                                letter: volume.letter.to_string(),
                                limit,
                                free: volume.free,
                                seconds,
                            },
                            None,
                            Vec::new(),
                        ));
                    }
                }
            }
        }
        // 結束的程式、關掉的項目都不留狀態。
        let alive: std::collections::HashSet<ProcessKey> =
            snapshot.processes.iter().map(|p| p.key).collect();
        self.states.retain(|kind, _| match kind {
            Kind::Cpu => settings.cpu_percent.is_some(),
            Kind::Memory => settings.memory_percent.is_some(),
            Kind::Disk(..) => settings.disk_free_bytes.is_some(),
            Kind::Serious(_) => true,
            Kind::ProcessCpu(key) => settings.process_cpu_percent.is_some() && alive.contains(key),
            Kind::ProcessMemory(key) => {
                settings.process_memory_bytes.is_some() && alive.contains(key)
            }
        });
        alerts
    }
}

/// 占記憶體最多的程式（同名合併）。
fn biggest(snapshot: &Snapshot) -> Vec<(Text, u64)> {
    let mut totals: HashMap<Text, u64> = HashMap::new();
    for process in &snapshot.processes {
        if process.info.kind == ProcessKind::Normal
            && let Some(bytes) = process.memory.get()
        {
            *totals.entry(process.info.name.clone()).or_default() += bytes;
        }
    }
    let mut list: Vec<(Text, u64)> = totals.into_iter().collect();
    list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    list.truncate(TOP);
    list
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::reading::Reading;
    use crate::rows::tests::process;

    fn snapshot(second: u64, cpu: Reading<f32>, used: u64) -> Snapshot {
        let mut perf = crate::PerfSample::default();
        perf.cpu.total = cpu;
        perf.memory.in_use = Reading::Value(used);
        let hardware = crate::Hardware {
            memory_total: 1000,
            ..Default::default()
        };
        let mut a = process(1, 1, None, "a");
        let mut b = process(2, 1, None, "a");
        let mut c = process(3, 1, None, "c");
        (a.memory, b.memory, c.memory) = (
            Reading::Value(300),
            Reading::Value(300),
            Reading::Value(400),
        );
        Snapshot {
            at_ms: second * 1000,
            processes: vec![a, b, c],
            perf: Arc::new(perf),
            hardware: Arc::new(hardware),
            ..Snapshot::default()
        }
    }

    fn on() -> AlertSettings {
        AlertSettings {
            enabled: true,
            for_seconds: 10,
            process_cpu_percent: None,
            ..AlertSettings::default()
        }
    }

    fn run(
        watcher: &mut Watcher,
        seconds: std::ops::RangeInclusive<u64>,
        cpu: f32,
    ) -> Vec<(u64, Kind)> {
        seconds
            .flat_map(|s| {
                watcher
                    .check(&on(), &snapshot(s, Reading::Value(cpu), 0))
                    .into_iter()
                    .map(move |a| (s, a.kind))
            })
            .collect()
    }

    /// 舊版寫的紀錄只有句子：照原樣顯示，換語言也一樣。
    #[test]
    fn an_old_record_is_shown_as_written() {
        let _en = i18n::pin(Lang::En);
        let old: Past =
            serde_json::from_str(r#"{"at_ms":1,"text":"CPU 使用率 95%，已超過 30 秒"}"#).unwrap();
        assert_eq!(old.record, None);
        assert_eq!(old.line(), "CPU 使用率 95%，已超過 30 秒");
        // 看不懂的種類（更新的版本寫的）：整行照樣留著。
        let newer: Past = serde_json::from_str(
            r#"{"at_ms":2,"text":"新的提醒","record":{"kind":"from_the_future"}}"#,
        )
        .unwrap();
        assert_eq!(newer.record, None);
        assert_eq!(newer.line(), "新的提醒");
    }

    /// 新紀錄：檔案裡的句子是中文（舊版讀得到），顯示照目前語言。
    #[test]
    fn a_new_record_follows_the_language() {
        let alert = {
            let _en = i18n::pin(Lang::En);
            Alert::new(
                Kind::Memory,
                Told::Memory {
                    percent: 95.0,
                    seconds: 30,
                },
                None,
                vec![("服務主機".into(), 1024 * 1024)],
            )
        };
        let _en = i18n::pin(Lang::En);
        let past = Past::new(1, &alert);
        assert!(past.text.starts_with("記憶體不足"), "{}", past.text);
        assert!(past.text.contains("占最多：服務主機"), "{}", past.text);
        let read: Past = serde_json::from_str(&serde_json::to_string(&past).unwrap()).unwrap();
        assert_eq!(read, past);
        assert!(read.line().starts_with("Low memory"), "{}", read.line());
        assert!(read.line().contains("Service Host"), "{}", read.line());
        let _zh = i18n::pin(Lang::Zh);
        assert_eq!(read.line(), past.text);
    }

    #[test]
    fn off_by_default() {
        let mut watcher = Watcher::default();
        let settings = AlertSettings::default();
        assert!(!settings.enabled);
        for s in 0..200 {
            let full = snapshot(s, Reading::Value(100.0), 1000);
            assert!(watcher.check(&settings, &full).is_empty());
        }
    }

    #[test]
    fn ignored_programs_are_not_reported_whatever_the_case_of_the_path() {
        let mut shot = snapshot(0, Reading::Value(0.0), 0);
        let mut info = (*shot.processes[0].info).clone();
        info.path = Reading::Value(r"C:\Apps\Busy.exe".into());
        shot.processes[0].info = Arc::new(info);
        shot.processes[0].cpu = Reading::Value(99.0);
        let mut settings = AlertSettings {
            process_cpu_percent: Some(50.0),
            for_seconds: 0,
            ..on()
        };
        let told = Watcher::default().check(&settings, &shot);
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].path.as_deref(), Some(r"C:\Apps\Busy.exe"));
        settings.ignored = vec![r"c:\apps\busy.EXE".into()];
        assert!(Watcher::default().check(&settings, &shot).is_empty());
        // 舊的設定檔沒有這一欄。
        let old: AlertSettings = serde_json::from_str(r#"{"enabled":true}"#).unwrap();
        assert!(old.ignored.is_empty());
    }

    #[test]
    fn past_alerts_are_kept_for_as_long_as_the_history() {
        let folder = std::env::temp_dir().join(format!("tm-past-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let day = 24 * 60 * 60 * 1000;
        let past = |at_ms, text: &str| Past {
            record: None,
            at_ms,
            text: text.into(),
        };
        assert!(read_past(&folder, day).unwrap().is_empty());
        add_past(&folder, &[past(day, "舊的")], day).unwrap();
        fs::OpenOptions::new()
            .append(true)
            .open(folder.join(PAST_FILE))
            .and_then(|mut f| io::Write::write_all(&mut f, "壞掉的行\n".as_bytes()))
            .unwrap();
        add_past(&folder, &[past(2 * day, "新的")], 2 * day).unwrap();
        let all = read_past(&folder, 2 * day).unwrap();
        assert_eq!(all, [past(day, "舊的"), past(2 * day, "新的")]);
        let later = (KEEP_DAYS + 2) * day;
        assert_eq!(read_past(&folder, later).unwrap(), [past(2 * day, "新的")]);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_volume_running_out_of_space_is_reported_once() {
        let settings = AlertSettings {
            cpu_percent: None,
            memory_percent: None,
            disk_free_bytes: Some(1000),
            ..on()
        };
        let low = |second: u64, free: u64| {
            let mut shot = snapshot(second, Reading::Value(0.0), 0);
            let mut perf = (*shot.perf).clone();
            perf.disks = vec![crate::DiskSample {
                disk_number: 0,
                name: "磁碟 0 (C:)".into(),
                model: "".into(),
                kind: Reading::Unsupported,
                capacity: Reading::Unsupported,
                active: Reading::Unsupported,
                read: Reading::Unsupported,
                write: Reading::Unsupported,
                response_ms: Reading::Unsupported,
                formatted: Reading::Unsupported,
                system_disk: Reading::Unsupported,
                page_file: Reading::Unsupported,
                temperature_c: Reading::Unsupported,
                id: None,
                asleep: false,
                space_reads: second,
                volumes: vec![crate::Volume {
                    locked: false,
                    letter: "C:".into(),
                    free,
                    total: 100_000,
                }],
            }];
            shot.perf = Arc::new(perf);
            shot
        };
        // 同一個舊數字看再久也不算；第二次真的查到還是低才提醒，時間寫實際的。
        let mut watcher = Watcher::default();
        let read = |second: u64, reads: u64| {
            let mut shot = low(second, 500);
            Arc::make_mut(&mut shot.perf).disks[0].space_reads = reads;
            shot
        };
        for second in 0..30 {
            assert!(watcher.check(&settings, &read(second, 1)).is_empty());
        }
        let told = watcher.check(&settings, &read(30, 2));
        assert!(told[0].text.ends_with("已超過 30 秒"), "{}", told[0].text);

        let mut watcher = Watcher::default();
        for second in 0..=20 {
            assert!(watcher.check(&settings, &low(second, 5000)).is_empty());
        }
        let told: Vec<Alert> = (21..=60)
            .flat_map(|s| watcher.check(&settings, &low(s, 500)))
            .collect();
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].kind, Kind::Disk('C', 0));
        assert!(told[0].text.contains("磁碟 C: 剩不到"), "{}", told[0].text);
    }

    #[test]
    fn once_after_lasting_and_again_only_after_it_clears() {
        let mut watcher = Watcher::default();
        assert_eq!(run(&mut watcher, 0..=60, 95.0), [(10, Kind::Cpu)]);
        // 掉下去一下又回來：不重複提醒。
        assert!(run(&mut watcher, 61..=65, 10.0).is_empty());
        assert!(run(&mut watcher, 66..=90, 95.0).is_empty());
        // 降下去夠久，再超過才算新的一次。
        assert!(run(&mut watcher, 91..=102, 10.0).is_empty());
        assert_eq!(run(&mut watcher, 103..=130, 95.0), [(113, Kind::Cpu)]);
    }

    #[test]
    fn a_short_spike_a_gap_and_unknown_values_do_not_count() {
        let mut watcher = Watcher::default();
        assert!(run(&mut watcher, 0..=8, 95.0).is_empty());
        assert!(run(&mut watcher, 9..=9, 1.0).is_empty());
        assert!(run(&mut watcher, 10..=19, 95.0).is_empty());
        // 睡了一小時：睡著的時間不算。
        assert!(run(&mut watcher, 3600..=3605, 95.0).is_empty());
        let unknown = snapshot(3606, Reading::Unsupported, 0);
        assert!(watcher.check(&on(), &unknown).is_empty());
        assert_eq!(run(&mut watcher, 3607..=3630, 95.0), [(3617, Kind::Cpu)]);
    }

    /// 單一項目關掉再打開：從頭算，不沿用舊的起算時間與「提醒過了」。
    #[test]
    fn turning_one_limit_off_forgets_its_state() {
        let mut watcher = Watcher::default();
        let off = AlertSettings {
            cpu_percent: None,
            ..on()
        };
        let full = |s| snapshot(s, Reading::Value(95.0), 0);
        // 還沒滿 10 秒就關掉，過一陣子再開：不可以第一秒就叫。
        assert!(run(&mut watcher, 0..=5, 95.0).is_empty());
        for s in 6..=20 {
            assert!(watcher.check(&off, &full(s)).is_empty());
        }
        assert_eq!(run(&mut watcher, 21..=40, 95.0), [(31, Kind::Cpu)]);
        // 提醒過之後關掉再開：還超過的話要再提醒。
        assert!(watcher.check(&off, &full(41)).is_empty());
        assert_eq!(run(&mut watcher, 42..=60, 95.0), [(52, Kind::Cpu)]);
    }

    #[test]
    fn low_memory_lists_the_biggest_programs() {
        let mut watcher = Watcher::default();
        let alerts: Vec<Alert> = (0..=20)
            .flat_map(|s| watcher.check(&on(), &snapshot(s, Reading::Value(1.0), 950)))
            .collect();
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].kind, Kind::Memory);
        assert!(alerts[0].text.contains("95.0%"), "{}", alerts[0].text);
        let top: Vec<(&str, u64)> = alerts[0].top.iter().map(|t| (&*t.0, t.1)).collect();
        assert_eq!(top, [("a", 600), ("c", 400)]);
    }

    #[test]
    fn one_program_over_its_limit() {
        let mut watcher = Watcher::default();
        let settings = AlertSettings {
            cpu_percent: None,
            memory_percent: None,
            process_memory_bytes: Some(350),
            for_seconds: 5,
            ..on()
        };
        let alerts: Vec<Alert> = (0..=20)
            .flat_map(|s| watcher.check(&settings, &snapshot(s, Reading::Value(1.0), 0)))
            .collect();
        assert_eq!(alerts.len(), 1);
        assert_eq!(
            alerts[0].kind,
            Kind::ProcessMemory(ProcessKey { pid: 3, created: 1 })
        );
        assert!(alerts[0].text.starts_with("c（PID 3）"));
    }
}
