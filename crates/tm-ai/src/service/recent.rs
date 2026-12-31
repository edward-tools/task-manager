//! 「剛才發生什麼」那幾項：`overview`、`report`，和 `events` 帶的出事存證。

use std::collections::HashMap;

use tm_core::alert::Record;
use tm_core::incident::{self, Incident, Summary};
use tm_core::report;

use super::*;

/// 一份存證：最多幾點、最少併到幾點、最多幾件事、整份最多幾個字（MCP 交得出去）。
const SNAPSHOT_POINTS: usize = 40;
const MIN_POINTS: usize = 8;
const SNAPSHOT_EVENTS: usize = 30;
const SNAPSHOT_CHARS: usize = crate::mcp::CHARS - 4_000;
/// `report` 最多給幾項（新的優先）。
const REPORT_ENTRIES: usize = 300;
/// `overview` 的高峰看多久、逐分鐘的走勢看多久、事件看多久與最多幾件。
const RECENT_MS: u64 = 30 * daylog::MINUTE_MS;
const TREND_MS: u64 = 10 * daylog::MINUTE_MS;
const TREND_POINTS: usize = 10;
const EVENTS_MS: u64 = 24 * 60 * daylog::MINUTE_MS;
const RECENT_EVENTS: usize = 15;
/// 每一項用量列前幾名、合起來最多幾個、命令列最多幾個字。
const TOP: usize = 3;
const BUSIEST: usize = 9;
const COMMAND_CHARS: usize = 200;

/// 畫面上的「為什麼慢」那一行與還列著的提醒。
#[derive(Default)]
pub(super) struct Screen {
    slow: Option<Localized>,
    alerts: Vec<Record>,
}

/// 「月-日 時:分:秒」（本地時間）。
fn stamp(at_ms: u64) -> String {
    local_of(at_ms).map_or_else(
        || "?".to_owned(),
        |t| {
            format!(
                "{:02}-{:02} {:02}:{:02}:{:02}",
                t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
            )
        },
    )
}

fn summary_value(summary: &Summary) -> Value {
    json!({
        "id": summary.id,
        "at_unix_ms": summary.id,
        "reasons": summary.triggers.iter().map(incident::Trigger::text).collect::<Vec<_>>(),
    })
}

/// 一份存證給 AI：放不下就先併點，再少列事件（寫明省略幾件），觸發那一刻的那一點
/// 一定留著。整份一定放得下。
fn incident_value(found: &Incident) -> Value {
    let (mut points, mut events) = (SNAPSHOT_POINTS, SNAPSHOT_EVENTS);
    loop {
        let out = incident_thinned(found, points, events);
        if out.to_string().chars().count() <= SNAPSHOT_CHARS {
            return out;
        }
        if points > MIN_POINTS {
            points = (points * 2 / 3).max(MIN_POINTS);
        } else if events > 0 {
            events = events * 2 / 3;
        } else if points > 1 {
            points = 1;
        } else {
            return trimmed(out);
        }
    }
}

/// 只剩觸發那一點、沒有事件還放不下（原因或程式名稱異常長）：那兩個清單從尾端拿掉。
fn trimmed(mut out: Value) -> Value {
    for key in ["programs", "reasons"] {
        while out.to_string().chars().count() > SNAPSHOT_CHARS {
            let Some(list) = out[key].as_array_mut().filter(|l| !l.is_empty()) else {
                break;
            };
            list.pop();
            out["truncated"] = true.into();
        }
    }
    out
}

/// 最多 `limit` 點：觸發那一點之前、之後各自併。
fn thinned(points: &[Minute], at_ms: u64, limit: usize) -> Vec<Minute> {
    if points.len() <= limit {
        return points.to_vec();
    }
    let Some(at) = (0..points.len()).min_by_key(|&i| points[i].at_ms.abs_diff(at_ms)) else {
        return Vec::new();
    };
    if limit <= 1 {
        return vec![points[at].clone()];
    }
    let (before, after) = (&points[..at], &points[at + 1..]);
    let room = limit.saturating_sub(1).max(2);
    let first = (room * before.len() / (points.len() - 1).max(1)).clamp(1, room - 1);
    let merged = |part: &[Minute], count: usize| {
        let span = match (part.first(), part.last()) {
            (Some(first), Some(last)) => last.at_ms - first.at_ms,
            _ => 0,
        };
        daylog::downsample(part.to_vec(), span / count as u64 + 1, count)
    };
    let mut out = merged(before, first);
    out.push(points[at].clone());
    out.extend(merged(after, room - first));
    out
}

fn incident_thinned(found: &Incident, limit: usize, most_events: usize) -> Value {
    let mut out = summary_value(&found.summary());
    out["complete"] = found.complete.into();
    let points = thinned(&found.points, found.id, limit);
    out["merged"] = (points.len() < found.points.len()).into();
    out["records"] = found.points.len().into();
    out["points"] = points.iter().map(point_value).collect::<Vec<_>>().into();
    out["programs"] = json!(found.programs);
    out["events_total"] = found.events.len().into();
    // 放不下時留離觸發最近的。
    let mut events: Vec<&incident::Noted> = found.events.iter().collect();
    events.sort_by_key(|e| e.at_ms.abs_diff(found.id));
    events.truncate(most_events);
    events.sort_by_key(|e| e.at_ms);
    out["events_omitted"] = (found.events.len() - events.len()).into();
    out["events"] = events
        .iter()
        .map(|e| {
            json!({
                "at_unix_ms": e.at_ms,
                "category": e.what.category().code(),
                "text": e.what.text(),
            })
        })
        .collect::<Vec<_>>()
        .into();
    out
}

impl Service {
    /// 主程式每次取樣給一次。
    pub fn set_screen(&self, slow: Option<Localized>, alerts: Vec<Record>) {
        *lock(&self.screen) = Screen { slow, alerts };
    }

    /// 存證放在設定資料夾（紀錄檔旁邊）。
    fn incidents(&self) -> Option<PathBuf> {
        Some(incident::folder_in(lock(&self.log).as_deref()?.parent()?))
    }

    /// 事件記錄、AI 動作紀錄、資安變動，跟畫面時間軸同一份。
    pub(super) fn event_data(&self, now: u64) -> tm_core::events::Events {
        let file = lock(&self.log).clone();
        let mut events = self.actions.event_log(file.as_deref(), now);
        tm_core::security::add_to(&mut events, file.as_deref());
        events
    }

    /// 這段時間有哪些存證，新的在前。
    pub(super) fn snapshots_between(&self, from: u64, to: u64) -> Vec<Value> {
        let Some(folder) = self.incidents() else {
            return Vec::new();
        };
        incident::list(&folder)
            .unwrap_or_default()
            .iter()
            .filter(|s| (from..=to).contains(&s.id))
            .map(summary_value)
            .collect()
    }

    pub(super) fn snapshot_content(&self, id: u64) -> Reply {
        let found = match self.incidents() {
            Some(folder) => incident::load(&folder, id).map_err(read_failed)?,
            None => None,
        };
        match found {
            Some(found) => Ok(json!({"snapshot": incident_value(&found)})),
            None => Err(fail(Code::NotFound, t!(ai::reply::no_snapshot(id)))),
        }
    }

    pub(super) fn report(&self, args: &Map<String, Value>) -> Reply {
        let now = now_ms();
        let to = number(args, "to_unix_ms").unwrap_or(now);
        let keep = tm_core::events::KEEP_MS / daylog::MINUTE_MS;
        let minutes = number(args, "minutes").unwrap_or(30).clamp(1, keep);
        let from = number(args, "from_unix_ms")
            .unwrap_or_else(|| to.saturating_sub(minutes * daylog::MINUTE_MS));
        if from >= to {
            return Err(fail(Code::BadRequest, t!(ai::reply::bad_range)));
        }
        let events = self.event_data(now);
        let live = lock(&self.live).clone();
        let mut found = report::load(
            self.history_dir.as_deref(),
            &live,
            &events,
            from,
            to,
            now,
            short_date,
        )
        .map_err(read_failed)?;
        let total = found.entries.len();
        let left_out = total.saturating_sub(REPORT_ENTRIES);
        if left_out > 0 {
            found.entries.drain(..total - REPORT_ENTRIES);
            found
                .notes
                .push(t!(ai::reply::report_cut(total, REPORT_ENTRIES)));
        }
        Ok(json!({
            "from_unix_ms": from,
            "to_unix_ms": to,
            "text": found.to_text(stamp),
            "entries": total,
            "entries_not_listed": left_out,
            "snapshots": self.snapshots_between(from, to),
        }))
    }

    /// 問電腦狀況時一次回答完：AI 原本接著會問的那幾樣都在裡面。
    pub(super) fn overview(&self) -> Reply {
        let snapshot = self.snapshot()?;
        let performance = self.performance()?;
        let security = self.security()?;
        let mut usage = Map::new();
        usage.insert(
            "cpu_percent".into(),
            performance["cpu"]["total_percent"].clone(),
        );
        usage.insert(
            "memory".into(),
            pick(&performance["memory"], &["total_bytes", "in_use_bytes"]),
        );
        let list = |key: &str, keys: &[&str]| -> Vec<Value> {
            performance[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|item| item["connected"] != false)
                .map(|item| pick(item, keys))
                .collect()
        };
        let disks = list(
            "disks",
            &[
                "name",
                "active_percent",
                "response_ms",
                "read_bytes_per_second",
                "write_bytes_per_second",
                "volumes",
            ],
        );
        usage.insert("disks".into(), disks.into());
        let networks = list(
            "networks",
            &["name", "send_bits_per_second", "receive_bits_per_second"],
        );
        usage.insert("networks".into(), networks.into());
        let gpus = list(
            "gpus",
            &["name", "utilization_percent", "temperature_celsius"],
        );
        usage.insert("gpus".into(), gpus.into());
        if !performance["battery"].is_null() {
            usage.insert(
                "battery".into(),
                pick(&performance["battery"], &["percent", "plugged_in"]),
            );
        }

        let busiest = self.busiest(&snapshot);

        let now = now_ms();
        let from = now.saturating_sub(RECENT_MS);
        let live = lock(&self.live).clone();
        let recorded = tm_core::timeline::recorded(self.history_dir.as_deref(), &live, from, now)
            .map_err(read_failed)?;
        let peaks: Vec<Value> = report::peaks(&recorded.records)
            .iter()
            .map(|p| {
                json!({
                    "metric": p.metric.code(),
                    "at_unix_ms": p.at_ms,
                    "text": p.text(),
                })
            })
            .collect();
        let mut records = recorded.records;
        records.retain(|r| r.at_ms >= now.saturating_sub(TREND_MS));
        let trend: Vec<Value> = daylog::downsample(records, daylog::MINUTE_MS, TREND_POINTS)
            .iter()
            .map(|r| {
                let mut point = pick(
                    &point_value(r),
                    &[
                        "at_unix_ms",
                        "cpu_percent",
                        "memory_in_use_bytes",
                        "gpu_percent",
                    ],
                );
                let both = |a: Option<f64>, b: Option<f64>| Some((a? + b?).round());
                point["disk_bytes_per_second"] =
                    both(r.disk_read_bytes_per_second, r.disk_write_bytes_per_second).into();
                point["network_bits_per_second"] = both(
                    r.network_send_bits_per_second,
                    r.network_receive_bits_per_second,
                )
                .into();
                point
            })
            .collect();

        let events = self.event_data(now);
        let rows = events.rows(now.saturating_sub(EVENTS_MS), now, None);
        let listed: Vec<Value> = rows
            .iter()
            .take(RECENT_EVENTS)
            .map(|row| {
                json!({
                    "at_unix_ms": row.last_ms,
                    "category": row.what.category().code(),
                    "text": row.what.text(),
                    "count": row.count,
                })
            })
            .collect();
        let listed_count = listed.len();
        let findings: Vec<Value> = security["findings"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| pick(f, &["title", "fact", "name", "path"]))
            .collect();
        let (slow, alerts) = {
            let screen = lock(&self.screen);
            (
                screen
                    .slow
                    .as_ref()
                    .map(|s| s.pick(i18n::lang()).to_owned()),
                screen.alerts.iter().map(Record::line).collect::<Vec<_>>(),
            )
        };
        let mut out = json!({
            "at_unix_ms": snapshot.at_ms,
            "why_slow": slow.unwrap_or_else(|| t!(ai::reply::not_slow).to_owned()),
            "usage": usage,
            "busiest": busiest,
            "last_10_minutes": trend,
            "peaks_last_30_minutes": peaks,
            "events_last_24_hours": listed,
            "events_total": rows.len(),
            "events_range": t!(ai::reply::events_range(listed_count, rows.len())),
            "security_findings": findings,
            "open_alerts": alerts,
        });
        let mut notes = events.notes(now.saturating_sub(EVENTS_MS), None, short_date);
        notes.extend(recorded.warning);
        if !notes.is_empty() {
            out["notes"] = notes.into();
        }
        Ok(out)
    }

    /// CPU、記憶體、磁碟、網路、GPU 各前幾名（同名合併），每個都帶全部用量與它最忙的
    /// 那個程序是什麼。
    fn busiest(&self, snapshot: &Snapshot) -> Vec<Value> {
        const METRICS: [&str; 5] = ["cpu", "memory", "disk", "network", "gpu"];
        let read = |p: &Process| -> [Option<f64>; 5] {
            [
                p.cpu.get().map(|v| f64::from(*v)),
                p.memory.get().map(|v| *v as f64),
                p.disk.get().map(|v| *v as f64),
                p.network.get().map(|v| *v as f64),
                p.gpu.get().map(|v| f64::from(*v)),
            ]
        };
        let mut groups: HashMap<&str, ([f64; 5], Vec<&Process>)> = HashMap::new();
        for p in snapshot.processes.iter().filter(|p| real(p)) {
            if p.info.kind != ProcessKind::Normal {
                continue;
            }
            let group = groups.entry(&p.info.name).or_default();
            for (sum, value) in group.0.iter_mut().zip(read(p)) {
                *sum += value.unwrap_or(0.0);
            }
            group.1.push(p);
        }
        // 各項的前幾名，名次交錯排：每一項的第一名都在前面。
        let ranked: Vec<Vec<&str>> = (0..METRICS.len())
            .map(|metric| {
                let mut order: Vec<(&str, f64)> = groups
                    .iter()
                    .map(|(name, group)| (*name, group.0[metric]))
                    .filter(|(_, value)| *value >= 0.05)
                    .collect();
                order.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
                order.into_iter().take(TOP).map(|(name, _)| name).collect()
            })
            .collect();
        let mut chosen: Vec<&str> = Vec::new();
        for place in 0..TOP {
            for list in &ranked {
                if let Some(name) = list.get(place)
                    && !chosen.contains(name)
                {
                    chosen.push(name);
                }
            }
        }
        let shared = self.allowed().commands;
        chosen
            .into_iter()
            .take(BUSIEST)
            .filter_map(|name| {
                let (sums, processes) = &groups[name];
                let biggest = processes.iter().max_by(|a, b| {
                    let key = |p: &Process| {
                        let [cpu, memory, ..] = read(p);
                        (cpu.unwrap_or(0.0), memory.unwrap_or(0.0))
                    };
                    let (a, b) = (key(a), key(b));
                    a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
                })?;
                let info = &biggest.info;
                let command = redacted(&info.command_line)
                    .map(|c| c.chars().take(COMMAND_CHARS).collect::<String>().into());
                let mut row = Row::default();
                row.set("name", i18n::relabel_program(name))
                    .set("processes", processes.len());
                let keys = [
                    "cpu_percent",
                    "memory_bytes",
                    "disk_bytes_per_second",
                    "network_bits_per_second",
                    "gpu_percent",
                ];
                for (key, sum) in keys.into_iter().zip(sums) {
                    row.set(key, (sum * 10.0).round() / 10.0);
                }
                let top_in: Vec<&str> = METRICS
                    .iter()
                    .zip(&ranked)
                    .filter(|(_, list)| list.contains(&name))
                    .map(|(metric, _)| *metric)
                    .collect();
                row.set("top_in", top_in)
                    .set("pid", biggest.key.pid)
                    .set("created_filetime", biggest.key.created.to_string())
                    .read("signature", &info.signature.map(signature_name))
                    .text("publisher", &info.publisher)
                    .text("path", &info.path)
                    .text("command_line", &command)
                    .text("user", &info.user);
                if !shared {
                    row.missing("command_line", t!(win::ai::not_shared));
                }
                Some(row.done())
            })
            .collect()
    }
}

/// 只留這幾欄。
fn pick(from: &Value, keys: &[&str]) -> Value {
    keys.iter()
        .filter_map(|key| Some(((*key).to_owned(), from.get(key)?.clone())))
        .collect::<Map<String, Value>>()
        .into()
}
