//! 「整理剛才發生什麼」（E3）：一段時間的用量高峰與最忙的程式、Windows 事件、更新與
//! 安裝、AI 動作、提醒，照時間排。只寫那時發生了什麼，不寫因果；不含命令列。

use std::io;
use std::path::Path;

use crate::alert::{self, Past};
use crate::daylog::{Minute, Program};
use crate::events::{AiApp, Category, Events, Happened};
use crate::history::History;
use crate::{format, i18n, t, timeline};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric {
    Cpu,
    Memory,
    Disk,
    Network,
    Gpu,
}

impl Metric {
    pub const ALL: [Self; 5] = [
        Self::Cpu,
        Self::Memory,
        Self::Disk,
        Self::Network,
        Self::Gpu,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Memory => "memory",
            Self::Disk => "disk",
            Self::Network => "network",
            Self::Gpu => "gpu",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Cpu => t!(events::report::cpu),
            Self::Memory => t!(events::report::memory),
            Self::Disk => t!(events::report::disk),
            Self::Network => t!(events::report::network),
            Self::Gpu => t!(events::report::gpu),
        }
    }

    /// 這筆紀錄的數值：百分比、位元組、每秒位元組（讀寫合計）、每秒位元（收送合計）。
    pub fn value(self, record: &Minute) -> Option<f64> {
        let both = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or(0.0) + b.unwrap_or(0.0)),
        };
        match self {
            Self::Cpu => record.cpu_percent,
            Self::Memory => record.memory_in_use_bytes,
            Self::Disk => both(
                record.disk_read_bytes_per_second,
                record.disk_write_bytes_per_second,
            ),
            Self::Network => both(
                record.network_send_bits_per_second,
                record.network_receive_bits_per_second,
            ),
            Self::Gpu => record.gpu_percent,
        }
    }

    pub fn programs(self, record: &Minute) -> &[Program] {
        match self {
            Self::Cpu => &record.top_cpu,
            Self::Memory => &record.top_memory,
            Self::Disk => record.top_disk.as_deref().unwrap_or_default(),
            Self::Network => record.top_network.as_deref().unwrap_or_default(),
            Self::Gpu => record.top_gpu.as_deref().unwrap_or_default(),
        }
    }

    pub fn show(self, value: f64) -> String {
        match self {
            Self::Cpu | Self::Gpu => format::percent(value),
            Self::Memory => format::bytes(value as u64),
            Self::Disk => format::disk_rate(value),
            Self::Network => format::network_rate(value),
        }
    }
}

/// 某一項用量在這段時間的最高點。
#[derive(Clone, Debug, PartialEq)]
pub struct Peak {
    pub metric: Metric,
    pub at_ms: u64,
    pub value: f64,
    /// 那一刻用這一項最多的程式。
    pub programs: Vec<Program>,
}

impl Peak {
    pub fn text(&self) -> String {
        let programs: Vec<String> = self
            .programs
            .iter()
            .map(|p| {
                format!(
                    "{} {}",
                    i18n::relabel_program(&p.name),
                    self.metric.show(p.value)
                )
            })
            .collect();
        t!(events::report::peak(
            self.metric.label(),
            &self.metric.show(self.value),
            &programs
        ))
    }
}

/// 各項用量的最高點；整段都是 0 或讀不到的那一項沒有。
pub fn peaks(records: &[Minute]) -> Vec<Peak> {
    Metric::ALL
        .into_iter()
        .filter_map(|metric| {
            let (record, value) = records
                .iter()
                .filter_map(|r| Some((r, metric.value(r)?)))
                // 一樣高取最早的。
                .fold(None, |best: Option<(&Minute, f64)>, next| match best {
                    Some(best) if best.1 >= next.1 => Some(best),
                    _ => Some(next),
                })?;
            (value > 0.0).then(|| Peak {
                metric,
                at_ms: record.at_ms,
                value,
                programs: metric.programs(record).to_vec(),
            })
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Peak(Metric),
    /// Windows 事件、更新與安裝、AI 動作、資安變動，照它的類別分。
    Event(Category),
    Alert,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub at_ms: u64,
    pub kind: Kind,
    pub text: String,
    /// AI 動作是哪個程式的、共用編號。
    pub app: Option<AiApp>,
    pub task: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub from_ms: u64,
    pub to_ms: u64,
    /// 舊的在前。
    pub entries: Vec<Entry>,
    /// 哪些資料讀不到、只剩一部分。
    pub notes: Vec<String>,
}

impl Report {
    /// 純文字（存檔、複製用）。`stamp` 把時刻寫成當地時間。
    pub fn to_text(&self, stamp: impl Fn(u64) -> String) -> String {
        let mut out = t!(events::report::title(
            &stamp(self.from_ms),
            &stamp(self.to_ms)
        ));
        out.push('\n');
        if self.entries.is_empty() {
            out.push_str(t!(events::report::nothing));
            out.push('\n');
        }
        for entry in &self.entries {
            // 事件名稱裡的換行不讓它假裝成另一行。
            let text = entry.text.replace(['\r', '\n'], " ");
            out.push_str(&format!("{}  {text}\n", stamp(entry.at_ms)));
        }
        out.push('\n');
        out.push_str(t!(events::list::remark));
        out.push('\n');
        for note in &self.notes {
            out.push_str(note);
            out.push('\n');
        }
        out
    }
}

/// 用手上的資料組一份。`records` 是那段時間的用量、`alerts` 可以含範圍外的。
pub fn build(
    records: &[Minute],
    events: &Events,
    alerts: &[Past],
    from_ms: u64,
    to_ms: u64,
    mut notes: Vec<String>,
) -> Report {
    let entry = |at_ms, kind, text| Entry {
        at_ms,
        kind,
        text,
        app: None,
        task: None,
    };
    let mut entries: Vec<Entry> = peaks(records)
        .iter()
        .map(|p| entry(p.at_ms, Kind::Peak(p.metric), p.text()))
        .collect();
    for row in events.rows(from_ms, to_ms, None) {
        let mut text = row.what.text();
        if row.count > 1 {
            text = t!(events::report::repeated(&text, row.count));
        }
        let mut one = entry(row.first_ms, Kind::Event(row.what.category()), text);
        if let Happened::Ai(action) = row.what {
            one.app = Some(action.app);
            one.task = action.task;
        }
        entries.push(one);
    }
    entries.extend(
        alerts
            .iter()
            .filter(|a| (from_ms..=to_ms).contains(&a.at_ms))
            .map(|a| entry(a.at_ms, Kind::Alert, t!(events::report::alert(&a.line())))),
    );
    entries.sort_by_key(|e| e.at_ms);
    if records.is_empty() {
        notes.insert(0, t!(events::report::no_usage).to_owned());
    }
    Report {
        from_ms,
        to_ms,
        entries,
        notes,
    }
}

/// 讀歷史資料夾的用量與過去的提醒再組。`live` 是記憶體裡最近 30 分鐘，`events` 是讀好的
/// 事件（資安變動要先 `tm_core::security::add_to`），`now_ms` 用來丟掉過期的提醒。
/// `date` 把時刻寫成日期。
pub fn load(
    folder: Option<&Path>,
    live: &History,
    events: &Events,
    from_ms: u64,
    to_ms: u64,
    now_ms: u64,
    date: impl Fn(u64) -> String,
) -> io::Result<Report> {
    let recorded = timeline::recorded(folder, live, from_ms, to_ms)?;
    let mut notes = events.notes(from_ms, None, date);
    notes.extend(recorded.warning);
    let alerts = match folder.map(|folder| alert::read_past(folder, now_ms)) {
        Some(Ok(past)) => past,
        Some(Err(error)) => {
            notes.push(t!(events::report::alerts_unreadable(&error.to_string())));
            Vec::new()
        }
        None => Vec::new(),
    };
    Ok(build(
        &recorded.records,
        events,
        &alerts,
        from_ms,
        to_ms,
        notes,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alert::{Record, Told};

    #[test]
    fn peaks_events_and_alerts_are_listed_by_time() {
        let _zh = i18n::pin(i18n::Lang::Zh);
        let now = 100 * 24 * 60 * 60 * 1000;
        let minute = |ago: u64, cpu: f64| Minute {
            at_ms: now - ago * 60_000,
            samples: 1,
            cpu_percent: Some(cpu),
            top_cpu: vec![Program {
                name: "a.exe".into(),
                value: cpu - 1.0,
            }],
            ..Minute::default()
        };
        let records = [minute(20, 40.0), minute(15, 93.0), minute(10, 93.0)];
        let events = crate::events::demo(now, false);
        let past = Past {
            at_ms: now - 25 * 60_000,
            text: String::new(),
            record: Some(Record {
                told: Told::Unclean,
                top: Vec::new(),
            }),
        };
        let report = build(
            &records,
            &events,
            &[past],
            now - 30 * 60_000,
            now,
            Vec::new(),
        );
        let at: Vec<u64> = report.entries.iter().map(|e| e.at_ms).collect();
        assert!(at.windows(2).all(|w| w[0] <= w[1]));
        let kinds: Vec<Kind> = report.entries.iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            [
                Kind::Alert,
                Kind::Event(Category::Ai),
                Kind::Peak(Metric::Cpu),
                Kind::Event(Category::Program),
            ]
        );
        assert!(
            report.entries[2].text.contains("93.0%"),
            "{}",
            report.entries[2].text
        );
        assert!(report.entries[2].text.contains("a.exe 92.0%"));
        let text = report.to_text(|at| format!("t{at}"));
        assert!(text.contains("photo-editor.exe"), "{text}");
        let empty = build(&[], &Events::default(), &[], 0, 1, Vec::new());
        assert!(empty.entries.is_empty() && !empty.notes.is_empty());
    }
}
