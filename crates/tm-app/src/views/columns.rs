//! 兩張程式表（處理程序、詳細資料）的欄位、格子內容與熱度。

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use tm_core::t;

use gpui_kit::SharedString;
use gpui_kit::assets::IconName;
use tm_core::format;
use tm_core::reading::{DASH, sum};
use tm_core::rows::{self, Field, Row, Totals, display, number_text, value};
use tm_core::settings::Settings;
use tm_core::{Category, NetworkSample, ProcessKind, Reading, Snapshot, Status};

use crate::ui::icons::IconCache;
use crate::ui::table::{CellData, CellFn, Column, RowKey, RowMeta};

/// 處理程序頁：順序跟內建工作管理員一樣，`bool` 是預設顯示。
const PROCESS_FIELDS: [(Field, bool); 19] = [
    (Field::Name, true),
    (Field::Kind, false),
    (Field::Status, true),
    (Field::Publisher, false),
    (Field::Signature, false),
    (Field::Pid, false),
    (Field::Image, false),
    (Field::CommandLine, false),
    (Field::Cpu, true),
    (Field::Memory, true),
    (Field::Disk, true),
    (Field::Network, true),
    (Field::Gpu, true),
    (Field::GpuEngine, true),
    (Field::Npu, true),
    (Field::NpuEngine, false),
    (Field::Power, true),
    (Field::PowerTrend, false),
    (Field::Isolation, false),
];

/// 詳細資料「選取欄位」的欄位：內建的 56 欄照對照表的順序，後面是 TM 多的兩欄。
/// 第一欄「名稱」是檔名。
pub const DETAIL_FIELDS: [Field; 58] = [
    Field::Image,
    Field::PackageName,
    Field::Pid,
    Field::Status,
    Field::User,
    Field::SessionId,
    Field::JobObjectId,
    Field::Cpu,
    Field::CpuTime,
    Field::CpuUtility,
    Field::Cycles,
    Field::WorkingSet,
    Field::PeakWorkingSet,
    Field::WorkingSetDelta,
    Field::Memory,
    Field::PrivateWorkingSet,
    Field::SharedWorkingSet,
    Field::Commit,
    Field::PagedPool,
    Field::NonPagedPool,
    Field::PageFaults,
    Field::PageFaultDelta,
    Field::BasePriority,
    Field::Handles,
    Field::Threads,
    Field::UserObjects,
    Field::GdiObjects,
    Field::IoReads,
    Field::IoWrites,
    Field::IoOther,
    Field::IoReadBytes,
    Field::IoWriteBytes,
    Field::IoOtherBytes,
    Field::Path,
    Field::CommandLine,
    Field::OsContext,
    Field::Platform,
    Field::Architecture,
    Field::Elevated,
    Field::Uac,
    Field::Description,
    Field::Dep,
    Field::Enterprise,
    Field::PowerThrottling,
    Field::Gpu,
    Field::GpuEngine,
    Field::GpuDedicated,
    Field::GpuShared,
    Field::StackProtection,
    Field::ControlFlowGuard,
    Field::Dpi,
    Field::Isolation,
    Field::Npu,
    Field::NpuEngine,
    Field::NpuDedicated,
    Field::NpuShared,
    Field::Publisher,
    Field::Signature,
];

const DETAIL_DEFAULT: [Field; 8] = [
    Field::Image,
    Field::Pid,
    Field::Status,
    Field::User,
    Field::Cpu,
    Field::Memory,
    Field::Architecture,
    Field::Description,
];

/// 磁碟欄頭停上去看的說明。
pub(super) fn disk_tip() -> &'static str {
    t!(app::columns::disk_tip)
}

/// 英文欄名比較長：預設欄寬放到標題放得下。中文照原本的寬度。
pub(super) fn fit_width(title: &str, width: f32) -> f32 {
    match tm_core::i18n::lang() {
        tm_core::i18n::Lang::Zh => width,
        tm_core::i18n::Lang::En => width.max((title.chars().count() as f32 * 7. + 24.).min(260.)),
    }
}

pub fn process_columns() -> Vec<Column> {
    PROCESS_FIELDS
        .iter()
        .map(|&(f, shown)| Column {
            tip: (f == Field::Disk).then_some(disk_tip()),
            ..Column::new(
                f.id(),
                f.title(),
                fit_width(f.title(), f.default_width()),
                f.numeric(),
                shown,
            )
        })
        .collect()
}

pub fn detail_columns() -> Vec<Column> {
    DETAIL_FIELDS
        .iter()
        .map(|&f| {
            let (title, width) = match f {
                Field::Image => (t!(app::columns::name), 220.),
                Field::Memory => (t!(app::columns::memory_private), 190.),
                _ => (f.title(), f.default_width()),
            };
            Column::new(
                f.id(),
                title,
                fit_width(title, width),
                f.numeric(),
                DETAIL_DEFAULT.contains(&f),
            )
        })
        .collect()
}

/// 0 是沒有用量，5 最深。
fn level(value: f64, steps: [f64; 4]) -> u8 {
    if value <= 0.0 {
        0
    } else {
        1 + steps.iter().filter(|s| value >= **s).count() as u8
    }
}

pub(super) fn heat(field: Field, reading: Reading<f64>) -> Option<u8> {
    let steps = match field {
        Field::Cpu | Field::CpuUtility | Field::Gpu | Field::Npu => [0.5, 3.0, 10.0, 30.0],
        Field::Memory => [50.0, 200.0, 800.0, 3000.0].map(|m| m * format::MIB),
        Field::Disk => [0.1, 1.0, 10.0, 50.0].map(|m| m * format::MIB),
        Field::Network => [0.1, 1.0, 10.0, 100.0].map(|m| m * 1_000_000.0),
        _ => return None,
    };
    reading.get().map(|v| level(*v, steps))
}

fn primary_network(snapshot: &Snapshot) -> Option<&NetworkSample> {
    tm_core::counted(&snapshot.perf.networks, |n| n.is_virtual)
        .filter(|n| n.connected)
        .filter_map(|n| match (n.send_bps.get(), n.receive_bps.get()) {
            (Some(&send), Some(&receive)) => Some((u128::from(send) + u128::from(receive), n)),
            (Some(&known), None) | (None, Some(&known)) if known > 0 => {
                Some((u128::from(known), n))
            }
            _ => None,
        })
        .max_by_key(|&(traffic, _)| traffic)
        .map(|(_, network)| network)
}

#[derive(Clone, Copy, Default)]
pub(super) struct ResourceScales {
    pub memory: Option<Reading<f64>>,
    pub disk: Option<Reading<f64>>,
    pub network: Option<Reading<f64>>,
}

impl ResourceScales {
    pub(super) fn new(snapshot: &Snapshot, settings: &Settings) -> Self {
        Self {
            memory: settings.memory_percent.then(|| {
                let total = snapshot.hardware.memory_total;
                if total > 0 {
                    Reading::Value(total as f64)
                } else {
                    Reading::Unsupported
                }
            }),
            disk: settings.disk_percent.then(|| disk_scale(snapshot)),
            network: settings.network_percent.then(|| {
                // 收送速率不一定一樣（Wi-Fi）：拿快的那個當分母，下載才不會超過 100%。
                let link = primary_network(snapshot).and_then(|net| {
                    let d = &net.details;
                    [d.link_bps, d.transmit_link_bps, d.receive_link_bps]
                        .iter()
                        .filter_map(|speed| speed.get().copied())
                        .max()
                });
                match link {
                    Some(speed) if speed > 0 => Reading::Value(speed as f64),
                    _ => Reading::Unsupported,
                }
            }),
        }
    }

    fn for_field(self, field: Field) -> Option<Reading<f64>> {
        match field {
            Field::Memory => self.memory,
            Field::Disk => self.disk,
            Field::Network => self.network,
            _ => None,
        }
    }
}

pub(super) fn resource_percent(value: Reading<f64>, scale: Reading<f64>) -> Reading<f64> {
    if value.get().is_none() {
        return value;
    }
    match scale {
        Reading::Value(total) if total > 0. => value.map(|v| v / total * 100.),
        Reading::Value(0.) if value == Reading::Value(0.) => value,
        Reading::NeedsAdmin => Reading::NeedsAdmin,
        _ => Reading::Unsupported,
    }
}

/// 網路欄切百分比時拿哪個量去除：分母是實體網卡的連線速率，所以用不含本機迴路的。
/// 有網路量、卻沒有不含迴路的來源時回傳原因，不硬除。
pub(super) fn network_share(
    value: Reading<f64>,
    external: Reading<f64>,
    scale: Reading<f64>,
) -> (Reading<f64>, Option<&'static str>) {
    let (value, why) = match (value, external) {
        (Reading::Value(_), Reading::Value(external)) => (Reading::Value(external), None),
        (Reading::Value(_), _) => (
            Reading::Unsupported,
            Some(t!(app::columns::no_external_total)),
        ),
        (other, _) => (other, None),
    };
    let shown = resource_percent(value, scale);
    (shown, why.or_else(|| shown.reason()))
}

/// 磁碟欄頭的使用中時間：照內建，所有實體磁碟合起來看（取平均）。
fn disk_active(snapshot: &Snapshot) -> Reading<f32> {
    let known: Vec<f32> = snapshot
        .perf
        .disks
        .iter()
        .filter_map(|d| d.active.get().copied())
        .collect();
    if known.is_empty() {
        Reading::Unsupported
    } else {
        Reading::Value(known.iter().sum::<f32>() / known.len() as f32)
    }
}

/// 磁碟欄切百分比時的分母：每列占全部程式傳輸量的比例乘上使用中時間，
/// 各列加起來等於欄頭。
fn disk_scale(snapshot: &Snapshot) -> Reading<f64> {
    let total = sum(snapshot
        .processes
        .iter()
        .filter(|p| p.info.kind != ProcessKind::SystemIdle)
        .map(|p| p.disk.map(|v| v as f64)));
    match disk_active(snapshot) {
        Reading::Value(active) => total.map(|total| {
            // 使用中時間是 0 卻有讀寫（取樣時間差）：分母給 0，
            // 有讀寫的列顯示 —，不寫成 0%。
            if total == 0. || active <= 0. {
                0.
            } else {
                total * 100. / f64::from(active)
            }
        }),
        other => other.map(f64::from),
    }
}

/// 一格的數字（含熱度）。
fn numeric_cell(
    field: Field,
    reading: Reading<f64>,
    percent_of: Option<Reading<f64>>,
    details: bool,
    external: Reading<f64>,
) -> CellData {
    // `hot`：底色深淺看哪個量。
    let (shown, missing, hot) = match percent_of {
        Some(scale) if field == Field::Network => {
            let (shown, why) = network_share(reading, external, scale);
            let hot = match reading {
                Reading::Value(_) => external,
                other => other,
            };
            (shown, why, hot)
        }
        _ => {
            let shown = percent_of.map_or(reading, |scale| resource_percent(reading, scale));
            (shown, shown.reason(), reading)
        }
    };
    let text = if percent_of.is_some() {
        shown.text(|v| format::percent(*v))
    } else {
        number_text(field, shown)
    };
    let bare = !details
        && matches!(
            field,
            Field::Cpu | Field::Gpu | Field::Npu | Field::Disk | Field::Network
        );
    CellData {
        text: if bare { format::bare_zero(text) } else { text }.into(),
        heat: heat(field, hot),
        missing,
        leaf: false,
        check: false,
        note: None,
        warn: None,
    }
}

pub struct ProcessCells {
    pub snapshot: Arc<Snapshot>,
    pub rows: Rc<Vec<Row>>,
    /// 詳細資料頁：第一欄是檔名、狀態寫「執行中」。
    pub details: bool,
    /// 資安提醒的程式（小寫路徑 → 停上去的字）。
    pub flagged: Rc<HashMap<String, SharedString>>,
    pub(super) scales: ResourceScales,
}

fn row_total(row: &Row) -> Option<&Totals> {
    match row {
        Row::Group { totals, .. } | Row::Image { totals, .. } => Some(totals),
        Row::Process { totals, .. } => totals.as_deref(),
        Row::Sub { .. } => None,
    }
}

/// 程序底下第 `slot` 個子項：先是視窗，再是服務。回傳（名稱, 是不是服務）。
/// 回傳（認人用的名稱, 畫面上的字, 是不是服務）；服務的兩個名稱不同。
pub fn sub_item(
    process: &tm_core::Process,
    slot: u16,
) -> Option<(&tm_core::Text, &tm_core::Text, bool)> {
    let slot = usize::from(slot);
    match process.windows.get(slot) {
        Some(title) => Some((title, title, false)),
        None => process
            .services
            .get(slot - process.windows.len())
            .map(|s| (&s.0, &s.1, true)),
    }
}

pub(super) fn process_row_alive(snapshot: &Snapshot, key: &RowKey) -> bool {
    let processes = &snapshot.processes;
    match key {
        RowKey::Process(key) => processes.iter().any(|p| p.key == *key),
        RowKey::Image(image) => processes
            .iter()
            .filter(|p| rows::image_key(&p.info.image) == *image)
            .nth(1)
            .is_some(),
        RowKey::Group(category) => processes.iter().any(|p| p.info.category == *category),
        RowKey::Sub(key, service, name, occurrence) => {
            processes.iter().find(|p| p.key == *key).is_some_and(|p| {
                if *service {
                    p.services.iter().any(|s| s.0 == *name)
                } else {
                    p.windows
                        .iter()
                        .filter(|n| *n == name)
                        .nth(*occurrence)
                        .is_some()
                }
            })
        }
        _ => false,
    }
}

impl ProcessCells {
    fn warning(&self, process: &tm_core::Process) -> Option<SharedString> {
        if self.flagged.is_empty() {
            return None;
        }
        let path = process.info.path.get()?.to_lowercase();
        self.flagged.get(&path).cloned()
    }

    fn cell(&self, row: usize, column: &'static str) -> CellData {
        let Some(row) = self.rows.get(row) else {
            return CellData::default();
        };
        let Some(field) = Field::from_id(column) else {
            return CellData::default();
        };
        let percent = self.scales.for_field(field);
        match row {
            Row::Group {
                category,
                count,
                totals,
                efficient,
                ..
            } => match totals.get(field) {
                _ if field == Field::Name => {
                    CellData::text(format!("{} ({count})", category.label()))
                }
                _ if field == Field::Status => CellData {
                    leaf: *efficient,
                    ..CellData::default()
                },
                Some(total) if field != Field::Threads => numeric_cell(
                    field,
                    total,
                    percent,
                    self.details,
                    totals.network_external(),
                ),
                _ => CellData::default(),
            },
            Row::Image {
                members, totals, ..
            } => {
                let processes = members.iter().map(|&i| &self.snapshot.processes[i]);
                if field == Field::Image {
                    let first = &self.snapshot.processes[members[0]];
                    CellData {
                        warn: members
                            .iter()
                            .find_map(|&i| self.warning(&self.snapshot.processes[i])),
                        ..CellData::text(format!("{} ({})", first.info.image, members.len()))
                    }
                } else if let Some(total) = totals.get(field) {
                    numeric_cell(
                        field,
                        total,
                        percent,
                        self.details,
                        totals.network_external(),
                    )
                } else if field == Field::Power {
                    let first = &self.snapshot.processes[members[0]];
                    CellData::text(display(first, field, Some(totals)))
                } else {
                    // 整組都驗證過才打勾。
                    let check = field == Field::Publisher
                        && members
                            .iter()
                            .all(|&i| verified(&self.snapshot.processes[i]));
                    rows::shared_text(processes, field).map_or_else(CellData::default, |text| {
                        CellData {
                            check,
                            missing: (text == DASH)
                                .then(|| {
                                    missing_reason(&self.snapshot.processes[members[0]], field)
                                })
                                .flatten(),
                            text: text.into(),
                            ..CellData::default()
                        }
                    })
                }
            }
            Row::Sub { index, slot, .. } => {
                let process = &self.snapshot.processes[*index];
                match sub_item(process, *slot) {
                    Some((_, text, _)) if matches!(field, Field::Name | Field::Image) => {
                        CellData::text(text.to_string())
                    }
                    _ => CellData::default(),
                }
            }
            Row::Process {
                index,
                descendants,
                efficient,
                ..
            } => {
                let process = &self.snapshot.processes[*index];
                if matches!(field, Field::Name | Field::Image) {
                    let mut name = if field == Field::Name {
                        process.info.display_name().into_owned()
                    } else {
                        display(process, field, None)
                    };
                    let platform = process.info.traits.platform.get();
                    if platform.is_some_and(|p| **p == *tm_core::i18n::code::BITS32) {
                        name.push_str(" *32");
                    }
                    if field == Field::Name && *descendants > 0 {
                        name = format!("{name} ({})", descendants + 1);
                    }
                    return CellData {
                        note: process_note(process),
                        warn: self.warning(process),
                        ..CellData::text(name)
                    };
                }
                if field == Field::Status && !self.details {
                    // 處理程序頁只標不正常的狀態。
                    return CellData {
                        leaf: *efficient,
                        ..CellData::text(match process.status {
                            Status::Running => "",
                            other => other.label(),
                        })
                    };
                }
                if let Some(totals) = row_total(row)
                    && let Some(total) = totals.get(field)
                {
                    let external = totals.network_external();
                    return numeric_cell(field, total, percent, self.details, external);
                }
                if field.numeric() {
                    let reading = rows::number(value(process, field));
                    let external = process.counters.network_external.map(|v| v as f64);
                    return numeric_cell(field, reading, percent, self.details, external);
                }
                // 合併了子程序的列，電源用量與趨勢要用整組的值（跟排序一致）。
                let total =
                    row_total(row).filter(|_| matches!(field, Field::Power | Field::PowerTrend));
                let text = display(process, field, total);
                CellData {
                    missing: (text == DASH)
                        .then(|| missing_reason(process, field))
                        .flatten(),
                    check: field == Field::Publisher && verified(process),
                    text: text.into(),
                    heat: None,
                    leaf: false,
                    note: None,
                    warn: None,
                }
            }
        }
    }

    pub fn into_fn(self) -> CellFn {
        Rc::new(move |row, column| self.cell(row, column))
    }
}

fn verified(process: &tm_core::Process) -> bool {
    process.info.signature == Reading::Value(tm_core::Signature::Verified)
}

/// 特殊列的說明。
fn process_note(process: &tm_core::Process) -> Option<SharedString> {
    if process.info.kind == ProcessKind::ShortLived {
        Some(t!(app::columns::short_lived_note).into())
    } else if matches!(
        &*process.info.image,
        "Memory Compression" | "MemCompression"
    ) {
        Some(t!(app::columns::compression_note).into())
    } else {
        None
    }
}

fn missing_reason(process: &tm_core::Process, field: Field) -> Option<&'static str> {
    match field {
        Field::Power => process.power.reason(),
        Field::PowerTrend => process.power_trend.reason(),
        Field::BasePriority => process.counters.base_priority.reason(),
        _ => value(process, field).reason(),
    }
}

/// 沒有自己圖示的程序用的通用圖示。
pub(super) fn fallback_icon(category: Category) -> IconName {
    match category {
        Category::App => IconName::AppWindow,
        Category::Background => IconName::Box,
        Category::Windows => IconName::LayoutGrid,
    }
}

/// 表格需要的列資訊。
pub fn metas(snapshot: &Snapshot, rows: &[Row], icons: &mut IconCache) -> Vec<RowMeta> {
    let mut process_row = |index: usize, key, depth, expander| {
        let info = &snapshot.processes[index].info;
        RowMeta {
            key,
            depth,
            expander,
            group: false,
            icon: Some(fallback_icon(info.category)),
            image: icons.get(&info.icon),
        }
    };
    rows.iter()
        .map(|row| match row {
            Row::Group {
                category, expanded, ..
            } => RowMeta {
                key: RowKey::Group(*category),
                depth: 0,
                expander: Some(*expanded),
                group: true,
                icon: None,
                image: None,
            },
            Row::Image {
                key,
                members,
                expanded,
                ..
            } => process_row(members[0], RowKey::Image(key.clone()), 0, Some(*expanded)),
            Row::Sub { index, depth, slot } => {
                let process = &snapshot.processes[*index];
                let (name, _, service) = sub_item(process, *slot).expect("existing sub row");
                // 服務名稱不會重複；視窗標題會，要數是第幾個。
                let occurrence = if service {
                    0
                } else {
                    process.windows[..usize::from(*slot)]
                        .iter()
                        .filter(|n| *n == name)
                        .count()
                };
                let key = RowKey::Sub(process.key, service, name.clone(), occurrence);
                let mut meta = process_row(*index, key, *depth, None);
                if service {
                    meta.icon = Some(IconName::Puzzle);
                    meta.image = None;
                }
                meta
            }
            Row::Process {
                index,
                depth,
                expandable,
                expanded,
                ..
            } => {
                let key = RowKey::Process(snapshot.processes[*index].key);
                process_row(*index, key, *depth, expandable.then_some(*expanded))
            }
        })
        .collect()
}

/// 欄位標題上面的整欄總計百分比。
pub fn summaries(snapshot: &Snapshot) -> Vec<(&'static str, SharedString)> {
    let perf = &snapshot.perf;
    let whole =
        |reading: Reading<f32>| -> SharedString { reading.text(|v| format!("{v:.0}%")).into() };
    let highest = |values: Vec<Reading<f32>>| {
        values
            .into_iter()
            .filter_map(|r| r.get().copied())
            .reduce(f32::max)
            .map_or(Reading::Unsupported, Reading::Value)
    };
    let total = snapshot.hardware.memory_total;
    let memory = match perf.memory.in_use {
        Reading::Value(used) if total > 0 => {
            Reading::Value((used as f64 / total as f64 * 100.0) as f32)
        }
        _ => Reading::Unsupported,
    };
    vec![
        ("cpu", whole(perf.cpu.total)),
        ("memory", whole(memory)),
        ("disk", whole(disk_active(snapshot))),
        (
            "network",
            whole(
                primary_network(snapshot)
                    .map_or(Reading::Unsupported, |network| network.details.utilization),
            ),
        ),
        (
            "gpu",
            whole(highest(perf.gpus.iter().map(|g| g.utilization).collect())),
        ),
        (
            "npu",
            whole(highest(perf.npus.iter().map(|g| g.utilization).collect())),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::{ResourceScales, disk_active, disk_scale};
    use crate::demo::DemoSource;
    use tm_core::settings::Settings;
    use tm_core::{Reading, Source};

    #[test]
    fn disk_header_averages_all_disks_and_idle_time_is_not_shown_as_zero_share() {
        let mut snapshot = DemoSource::new(20).snapshot(1000);
        let mut disk = snapshot.perf.disks[0].clone();
        disk.active = Reading::Value(90.);
        let perf = std::sync::Arc::make_mut(&mut snapshot.perf);
        perf.disks = vec![disk.clone(), disk.clone()];
        perf.disks[1].active = Reading::Value(10.);
        assert_eq!(disk_active(&snapshot), Reading::Value(50.));
        for d in &mut std::sync::Arc::make_mut(&mut snapshot.perf).disks {
            d.active = Reading::Value(0.);
        }
        // 有讀寫但使用中時間是 0：分母是 0，有讀寫的列顯示 —。
        for p in &mut snapshot.processes {
            p.disk = Reading::Value(1000);
        }
        assert_eq!(disk_scale(&snapshot), Reading::Value(0.));
    }

    #[test]
    fn network_percent_uses_the_faster_link_direction() {
        let mut snapshot = DemoSource::new(20).snapshot(1000);
        let perf = std::sync::Arc::make_mut(&mut snapshot.perf);
        perf.networks.truncate(1);
        let details = &mut perf.networks[0].details;
        details.link_bps = Reading::Value(100);
        details.transmit_link_bps = Reading::Value(100);
        details.receive_link_bps = Reading::Value(1000);
        let settings = Settings {
            network_percent: true,
            ..Settings::default()
        };
        let scale = |snapshot: &tm_core::Snapshot| ResourceScales::new(snapshot, &settings).network;
        assert_eq!(scale(&snapshot), Some(Reading::Value(1000.0)));
    }
}
