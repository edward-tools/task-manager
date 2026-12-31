//! 出事自動存證（E4）：提醒跳出來、程式當掉、嚴重事件時，把那一刻前後各 2 分鐘的用量、
//! 最忙的 20 個程式與事件存下來。只用規則判斷，不連網路。
//!
//! 一份一個檔（`<時刻>.json`），放在設定資料夾的 `incidents\`：第一行是清單要的摘要，
//! 第二行是內容。最多 [`MAX_COUNT`] 份、[`MAX_AGE_MS`]、合計 [`MAX_BYTES`]，超過丟最舊的。

use std::collections::HashMap;
use std::fs;
use std::io::{self, BufRead as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::alert::{Record, Told};
use crate::daylog::{Minute, Program};
use crate::events::{Events, Happened};
use crate::history::History;
use crate::model::{ProcessKind, Snapshot};
use crate::timeline::live_record;

pub const DIR: &str = "incidents";
pub const MAX_COUNT: usize = 50;
pub const MAX_AGE_MS: u64 = 30 * 24 * 60 * 60 * 1000;
pub const MAX_BYTES: u64 = 20 * 1024 * 1024;
/// 前後各存這麼久。
pub const SPAN_MS: u64 = 2 * 60 * 1000;
/// 最忙的程式存幾個。
pub const TOP: usize = 20;
/// 一份裡最多記幾個觸發原因、幾筆事件（當掉迴圈時不讓檔案一直長大）。
const MAX_TRIGGERS: usize = 10;
const MAX_EVENTS: usize = 100;

/// 存證資料夾（`config` 是設定資料夾）。
pub fn folder_in(config: &Path) -> PathBuf {
    config.join(DIR)
}

/// 為什麼存。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// 提醒跳出來（含嚴重事件提醒）。
    Alert(Record),
    /// 事件本身（程式當掉、沒有回應）。
    Event(Happened),
}

impl Trigger {
    /// 照目前語言的一句。
    pub fn text(&self) -> String {
        match self {
            Self::Alert(record) => record.line(),
            Self::Event(what) => what.text(),
        }
    }
}

/// 清單上的一份。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    /// 識別（也是觸發的時刻，Unix 毫秒）。
    pub id: u64,
    pub triggers: Vec<Trigger>,
}

impl Summary {
    pub fn text(&self) -> String {
        let lines: Vec<String> = self.triggers.iter().map(Trigger::text).collect();
        lines.join("\n")
    }
}

/// 觸發那一刻一個程式（同名合併）的用量；讀不到是 `None`。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Busiest {
    pub name: String,
    /// 同名的程序有幾個。
    pub processes: usize,
    pub cpu_percent: Option<f64>,
    pub memory_bytes: Option<f64>,
    pub disk_bytes_per_second: Option<f64>,
    pub network_bits_per_second: Option<f64>,
}

/// 那段時間的一件事。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Noted {
    pub at_ms: u64,
    pub what: Happened,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Incident {
    pub id: u64,
    pub triggers: Vec<Trigger>,
    /// 前後各 2 分鐘的用量，舊的在前（秒級紀錄）。
    pub points: Vec<Minute>,
    /// 觸發那一刻最忙的程式。
    pub programs: Vec<Busiest>,
    pub events: Vec<Noted>,
    /// 後面那 2 分鐘也收齊了。
    pub complete: bool,
}

impl Incident {
    pub fn summary(&self) -> Summary {
        Summary {
            id: self.id,
            triggers: self.triggers.clone(),
        }
    }
}

/// 最忙的 [`TOP`] 個程式：CPU、記憶體、磁碟、網路輪流各取下一名，湊滿為止。
pub fn busiest(snapshot: &Snapshot) -> Vec<Busiest> {
    let mut by_name: HashMap<&str, Busiest> = HashMap::new();
    for process in &snapshot.processes {
        if process.info.kind != ProcessKind::Normal {
            continue;
        }
        let entry = by_name
            .entry(&process.info.name)
            .or_insert_with(|| Busiest {
                name: process.info.name.to_string(),
                processes: 0,
                cpu_percent: None,
                memory_bytes: None,
                disk_bytes_per_second: None,
                network_bits_per_second: None,
            });
        entry.processes += 1;
        let add = |total: &mut Option<f64>, value: Option<f64>| {
            if let Some(value) = value {
                *total = Some(total.unwrap_or(0.0) + value);
            }
        };
        add(
            &mut entry.cpu_percent,
            process.cpu.get().map(|v| f64::from(*v)),
        );
        add(
            &mut entry.memory_bytes,
            process.memory.get().map(|v| *v as f64),
        );
        add(
            &mut entry.disk_bytes_per_second,
            process.disk.get().map(|v| *v as f64),
        );
        add(
            &mut entry.network_bits_per_second,
            process.network.get().map(|v| *v as f64),
        );
    }
    let all: Vec<Busiest> = by_name.into_values().collect();
    type Read = fn(&Busiest) -> Option<f64>;
    let reads: [Read; 4] = [
        |b| b.cpu_percent,
        |b| b.memory_bytes,
        |b| b.disk_bytes_per_second,
        |b| b.network_bits_per_second,
    ];
    let ranked: Vec<Vec<usize>> = reads
        .iter()
        .map(|read| {
            let mut order: Vec<usize> = (0..all.len())
                .filter(|&i| read(&all[i]).is_some_and(|v| v > 0.0))
                .collect();
            order.sort_by(|&a, &b| {
                read(&all[b])
                    .unwrap_or(0.0)
                    .total_cmp(&read(&all[a]).unwrap_or(0.0))
                    .then_with(|| all[a].name.cmp(&all[b].name))
            });
            order
        })
        .collect();
    let mut chosen: Vec<usize> = Vec::new();
    for rank in 0..all.len() {
        for order in &ranked {
            if chosen.len() < TOP
                && let Some(&i) = order.get(rank)
                && !chosen.contains(&i)
            {
                chosen.push(i);
            }
        }
    }
    chosen.into_iter().map(|i| all[i].clone()).collect()
}

/// 記憶體裡 `at_ms` 前後各 2 分鐘的用量。
pub fn around(history: &History, at_ms: u64) -> Vec<Minute> {
    let from = at_ms.saturating_sub(SPAN_MS);
    let to = at_ms.saturating_add(SPAN_MS);
    history
        .points()
        .filter(|p| (from..=to).contains(&p.at_ms))
        .map(live_record)
        .collect()
}

/// 正在收的那一份：觸發時先存一次（TM 馬上被關也留得下前半），2 分鐘後補齊再存。
#[derive(Default)]
pub struct Capture {
    open: Option<Incident>,
}

impl Capture {
    /// 有要存的原因。回要寫下的內容；2 分鐘內的其他原因併進同一份。
    pub fn trigger(
        &mut self,
        triggers: Vec<Trigger>,
        now_ms: u64,
        history: &History,
        snapshot: &Snapshot,
    ) -> Option<Incident> {
        if triggers.is_empty() {
            return None;
        }
        let open = self.open.get_or_insert_with(|| Incident {
            id: now_ms,
            triggers: Vec::new(),
            points: Vec::new(),
            programs: busiest(snapshot),
            events: Vec::new(),
            complete: false,
        });
        let before = open.triggers.len();
        for trigger in triggers {
            // 同一件事的提醒與事件寫出來是同一句：只記一次。
            let text = trigger.text();
            if open.triggers.len() < MAX_TRIGGERS && !open.triggers.iter().any(|t| t.text() == text)
            {
                open.triggers.push(trigger);
            }
        }
        if open.triggers.len() == before && !open.points.is_empty() {
            return None;
        }
        open.points = around(history, open.id);
        Some(open.clone())
    }

    /// 正在收的那一份什麼時候可以補齊。
    pub fn due_at(&self) -> Option<u64> {
        Some(self.open.as_ref()?.id.saturating_add(SPAN_MS))
    }

    /// 補齊正在收的那一份；`events` 是最近讀到的事件。
    pub fn finish(&mut self, history: &History, events: &Events) -> Option<Incident> {
        let mut done = self.open.take()?;
        let points = around(history, done.id);
        if !points.is_empty() {
            done.points = points;
        }
        let from = done.id.saturating_sub(SPAN_MS);
        let to = done.id.saturating_add(SPAN_MS);
        done.events = events
            .events
            .iter()
            .filter(|e| (from..=to).contains(&e.at_ms))
            .take(MAX_EVENTS)
            .map(|e| Noted {
                at_ms: e.at_ms,
                what: e.what.clone(),
            })
            .collect();
        done.complete = true;
        Some(done)
    }
}

fn file_of(folder: &Path, id: u64) -> PathBuf {
    folder.join(format!("{id}.json"))
}

/// 資料夾裡的存證：(時刻, 路徑, 大小)，新的在前。別的檔案不算、也不動。
fn files(folder: &Path) -> io::Result<Vec<(u64, PathBuf, u64)>> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let mut found: Vec<(u64, PathBuf, u64)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let id = name.strip_suffix(".json")?.parse().ok()?;
            Some((id, entry.path(), entry.metadata().ok()?.len()))
        })
        .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    Ok(found)
}

/// 寫下一份（同一個 `id` 蓋掉），順手丟掉超過上限的。
pub fn save(folder: &Path, incident: &Incident, now_ms: u64) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let mut bytes = serde_json::to_vec(&incident.summary()).map_err(io::Error::other)?;
    bytes.push(b'\n');
    bytes.extend(serde_json::to_vec(incident).map_err(io::Error::other)?);
    bytes.push(b'\n');
    let temp = folder.join(format!("{}.{}.tmp", incident.id, std::process::id()));
    let written =
        fs::write(&temp, bytes).and_then(|()| fs::rename(&temp, file_of(folder, incident.id)));
    if written.is_err() {
        // 寫一半的不留。
        let _ = fs::remove_file(&temp);
    }
    prune(folder, now_ms)?;
    written
}

/// 寫到一半留下的暫存檔（`時刻.pid.tmp`）：(路徑, 大小)。
fn leftovers(folder: &Path) -> io::Result<Vec<(PathBuf, u64)>> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    Ok(entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let (id, pid) = name.strip_suffix(".tmp")?.split_once('.')?;
            id.parse::<u64>().ok()?;
            pid.parse::<u32>().ok()?;
            Some((entry.path(), entry.metadata().ok()?.len()))
        })
        .collect())
}

/// 超過份數、天數、大小的丟掉（最舊的先丟）。
pub fn prune(folder: &Path, now_ms: u64) -> io::Result<()> {
    let mut total = 0;
    for (path, size) in leftovers(folder)? {
        // 刪不掉的照樣算進大小上限。
        if fs::remove_file(path).is_err() {
            total += size;
        }
    }
    for (index, (id, path, size)) in files(folder)?.into_iter().enumerate() {
        total += size;
        if index >= MAX_COUNT || now_ms.saturating_sub(id) > MAX_AGE_MS || total > MAX_BYTES {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

/// 清單，新的在前。讀不懂的檔跳過。只讀每個檔的第一行。
pub fn list(folder: &Path) -> io::Result<Vec<Summary>> {
    Ok(files(folder)?
        .into_iter()
        .filter_map(|(_, path, _)| {
            let mut first = String::new();
            io::BufReader::new(fs::File::open(path).ok()?)
                .read_line(&mut first)
                .ok()?;
            serde_json::from_str(&first).ok()
        })
        .collect())
}

/// 打開一份；沒有（清掉了、太舊丟了）是 `None`。
pub fn load(folder: &Path, id: u64) -> io::Result<Option<Incident>> {
    let text = match fs::read_to_string(file_of(folder, id)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        text => text?,
    };
    let body = text.lines().nth(1).unwrap_or_default();
    serde_json::from_str(body)
        .map(Some)
        .map_err(io::Error::other)
}

/// 全部清掉。
pub fn clear(folder: &Path) -> io::Result<()> {
    for (path, _) in leftovers(folder)? {
        fs::remove_file(path)?;
    }
    for (_, path, _) in files(folder)? {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// 示範畫面與測試用的兩份。
pub fn demo(now_ms: u64) -> Vec<Incident> {
    let make = |ago_minutes: u64, trigger: Trigger, what: Happened| {
        let id = now_ms.saturating_sub(ago_minutes * 60_000);
        let points = (0..240)
            .map(|second| Minute {
                at_ms: (id + second * 1000).saturating_sub(SPAN_MS),
                samples: 1,
                covered_ms: 1000,
                cpu_percent: Some(if (100..150).contains(&second) {
                    96.0
                } else {
                    12.0
                }),
                memory_in_use_bytes: Some(9.0e9),
                top_cpu: vec![Program {
                    name: "video-export.exe".into(),
                    value: if (100..150).contains(&second) {
                        88.0
                    } else {
                        4.0
                    },
                }],
                ..Minute::default()
            })
            .collect();
        Incident {
            id,
            triggers: vec![trigger],
            points,
            programs: vec![
                Busiest {
                    name: "video-export.exe".into(),
                    processes: 1,
                    cpu_percent: Some(88.0),
                    memory_bytes: Some(2.4e9),
                    disk_bytes_per_second: Some(3.0e7),
                    network_bits_per_second: None,
                },
                Busiest {
                    name: "browser.exe".into(),
                    processes: 12,
                    cpu_percent: Some(5.0),
                    memory_bytes: Some(3.1e9),
                    disk_bytes_per_second: Some(0.0),
                    network_bits_per_second: Some(2.0e6),
                },
            ],
            events: vec![Noted { at_ms: id, what }],
            complete: true,
        }
    };
    let cpu = Record {
        told: Told::Cpu {
            percent: 96.0,
            seconds: 60,
        },
        top: Vec::new(),
    };
    let crash = Happened::ProgramCrash("photo-editor.exe".into());
    vec![
        make(12, Trigger::Event(crash.clone()), crash),
        make(150, Trigger::Alert(cpu), Happened::Display),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 60 * 60 * 1000;

    fn folder(name: &str) -> PathBuf {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/testdata")
            .join(format!("incident-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    fn one(id: u64) -> Incident {
        Incident {
            id,
            ..demo(id)[0].clone()
        }
    }

    #[test]
    fn saved_incidents_are_listed_newest_first_and_read_back() {
        let folder = folder("read");
        let now = 100 * DAY;
        for (n, incident) in demo(now).iter().enumerate() {
            save(&folder, incident, now).unwrap();
            assert_eq!(list(&folder).unwrap().len(), n + 1);
        }
        fs::write(folder.join("notes.txt"), "mine").unwrap();
        let found = list(&folder).unwrap();
        assert!(found[0].id > found[1].id);
        let read = load(&folder, found[0].id).unwrap().unwrap();
        assert_eq!(read, demo(now)[0]);
        assert_eq!(load(&folder, 5).unwrap(), None);
        clear(&folder).unwrap();
        assert!(list(&folder).unwrap().is_empty());
        assert!(folder.join("notes.txt").is_file());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn old_extra_and_oversized_ones_are_dropped_oldest_first() {
        let folder = folder("limits");
        let now = 100 * DAY;
        save(&folder, &one(now - 31 * DAY), now).unwrap();
        assert!(list(&folder).unwrap().is_empty(), "超過 30 天");
        for n in 0..MAX_COUNT as u64 + 3 {
            save(&folder, &one(now - 1000 + n), now).unwrap();
        }
        let found = list(&folder).unwrap();
        assert_eq!(found.len(), MAX_COUNT);
        assert_eq!(found[0].id, now - 1000 + MAX_COUNT as u64 + 2);
        // 大小：塞一個大檔，它比較舊的那些超過合計上限。
        fs::write(
            folder.join(format!("{}.json", now - 990)),
            vec![b'x'; MAX_BYTES as usize],
        )
        .unwrap();
        prune(&folder, now).unwrap();
        let total: u64 = files(&folder).unwrap().iter().map(|f| f.2).sum();
        assert!(total <= MAX_BYTES);
        assert!(files(&folder).unwrap().iter().all(|f| f.0 > now - 990));
        fs::remove_dir_all(folder).unwrap();
    }
}

#[cfg(test)]
mod cleanup {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/testdata")
            .join(format!("incident-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn leftovers_and_old_ones_go_even_without_a_new_one() {
        let folder = folder("sweep");
        let now = 100 * MAX_AGE_MS;
        let old = demo(now - MAX_AGE_MS - 60 * 60 * 1000).remove(0);
        let new = demo(now).remove(0);
        save(&folder, &old, old.id).unwrap();
        save(&folder, &new, old.id).unwrap();
        fs::write(folder.join("5.77.tmp"), "half").unwrap();
        fs::write(folder.join("keep.tmp"), "not ours").unwrap();
        prune(&folder, now).unwrap();
        assert_eq!(list(&folder).unwrap().len(), 1);
        assert!(!folder.join("5.77.tmp").exists() && folder.join("keep.tmp").exists());
        fs::write(folder.join("6.77.tmp"), "half").unwrap();
        clear(&folder).unwrap();
        assert!(list(&folder).unwrap().is_empty() && !folder.join("6.77.tmp").exists());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_failed_write_leaves_no_temporary_file() {
        let folder = folder("fail");
        let one = demo(MAX_AGE_MS).remove(0);
        // 目的地是個資料夾：改名會失敗。
        fs::create_dir_all(file_of(&folder, one.id)).unwrap();
        assert!(save(&folder, &one, one.id).is_err());
        assert!(leftovers(&folder).unwrap().is_empty());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn one_happening_is_one_reason() {
        let what = Happened::Crash { code: None };
        let alert = Record {
            told: Told::Unclean,
            top: Vec::new(),
        };
        let mut capture = Capture::default();
        let saved = capture
            .trigger(
                vec![Trigger::Event(what), Trigger::Alert(alert)],
                1_000_000,
                &History::default(),
                &Snapshot::default(),
            )
            .unwrap();
        assert_eq!(saved.triggers.len(), 1);
    }
}
