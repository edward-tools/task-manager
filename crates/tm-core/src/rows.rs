//! 程式清單要畫哪些列：欄位取值、排序、分組、樹狀合計、搜尋、展開收合。

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use crate::format;
use crate::model::{Category, GpuEngineId, PowerLevel, Process, ProcessKey, ProcessKind, Text};
use crate::power;
use crate::reading::{DASH, Reading, sum, sum_known};
use crate::search::Query;

macro_rules! fields {
    ($($variant:ident => $id:literal, $key:ident, $numeric:literal, $width:literal;)*) => {
        /// 程式清單的欄位。
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Field { $($variant),* }

        impl Field {
            pub const ALL: &'static [Field] = &[$(Self::$variant),*];

            /// 存進設定檔的名字。
            pub fn id(self) -> &'static str {
                match self { $(Self::$variant => $id),* }
            }

            pub fn title(self) -> &'static str {
                match self { $(Self::$variant => crate::t!(core::field::$key)),* }
            }

            /// 靠右對齊、第一次排序由大到小。
            pub fn numeric(self) -> bool {
                match self { $(Self::$variant => $numeric),* }
            }

            pub fn default_width(self) -> f32 {
                match self { $(Self::$variant => $width as f32),* }
            }

            pub fn from_id(id: &str) -> Option<Self> {
                match id { $($id => Some(Self::$variant),)* _ => None }
            }
        }
    };
}

fields! {
    Name => "name", name, false, 280;
    Kind => "kind", kind, false, 120;
    Status => "status", status, false, 80;
    Publisher => "publisher", publisher, false, 150;
    Signature => "signature", signature, false, 90;
    Image => "image", image, false, 160;
    PackageName => "package", package, false, 180;
    Pid => "pid", pid, true, 68;
    User => "user", user, false, 110;
    SessionId => "session", session, true, 116;
    JobObjectId => "job", job, true, 116;
    Cpu => "cpu", cpu, true, 72;
    CpuTime => "cputime", cputime, true, 90;
    CpuUtility => "cpuutility", cpuutility, true, 104;
    Cycles => "cycles", cycles, true, 120;
    WorkingSet => "workingset", workingset, true, 116;
    PeakWorkingSet => "peakws", peakws, true, 140;
    WorkingSetDelta => "wsdelta", wsdelta, true, 140;
    Memory => "memory", memory, true, 104;
    PrivateWorkingSet => "privatews", privatews, true, 140;
    SharedWorkingSet => "sharedws", sharedws, true, 140;
    Commit => "commit", commit, true, 104;
    PagedPool => "pagedpool", pagedpool, true, 92;
    NonPagedPool => "nonpagedpool", nonpagedpool, true, 100;
    PageFaults => "pagefaults", pagefaults, true, 92;
    PageFaultDelta => "pfdelta", pfdelta, true, 108;
    BasePriority => "priority", priority, false, 108;
    Handles => "handles", handles, true, 80;
    Threads => "threads", threads, true, 72;
    UserObjects => "userobjects", userobjects, true, 96;
    GdiObjects => "gdiobjects", gdiobjects, true, 84;
    IoReads => "ioreads", ioreads, true, 108;
    IoWrites => "iowrites", iowrites, true, 108;
    IoOther => "ioother", ioother, true, 112;
    IoReadBytes => "ioreadbytes", ioreadbytes, true, 120;
    IoWriteBytes => "iowritebytes", iowritebytes, true, 120;
    IoOtherBytes => "iootherbytes", iootherbytes, true, 124;
    Path => "path", path, false, 320;
    CommandLine => "cmdline", cmdline, false, 320;
    OsContext => "oscontext", oscontext, false, 120;
    Platform => "platform", platform, false, 72;
    Architecture => "arch", arch, false, 64;
    Elevated => "elevated", elevated, false, 92;
    Uac => "uac", uac, false, 88;
    Description => "description", description, false, 220;
    Dep => "dep", dep, false, 108;
    Enterprise => "enterprise", enterprise, false, 88;
    PowerThrottling => "throttling", throttling, false, 84;
    Disk => "disk", disk, true, 92;
    Network => "network", network, true, 92;
    Gpu => "gpu", gpu, true, 68;
    GpuEngine => "gpuengine", gpuengine, false, 156;
    GpuDedicated => "gpudedicated", gpudedicated, true, 128;
    GpuShared => "gpushared", gpushared, true, 128;
    StackProtection => "stackprotection", stackprotection, false, 136;
    ControlFlowGuard => "cfg", cfg, false, 136;
    Dpi => "dpi", dpi, false, 120;
    Isolation => "isolation", isolation, false, 100;
    Npu => "npu", npu, true, 68;
    NpuEngine => "npuengine", npuengine, false, 156;
    NpuDedicated => "npudedicated", npudedicated, true, 128;
    NpuShared => "npushared", npushared, true, 128;
    Power => "power", power, false, 112;
    PowerTrend => "powertrend", powertrend, false, 136;
    Efficiency => "efficiency", efficiency, false, 84;
}

/// 可以相加的欄位。尖峰與共用工作集加起來沒有意義，不在裡面。
const SUMMED: [Field; 31] = [
    Field::Cpu,
    Field::CpuUtility,
    Field::CpuTime,
    Field::Cycles,
    Field::Memory,
    Field::WorkingSet,
    Field::WorkingSetDelta,
    Field::PrivateWorkingSet,
    Field::Commit,
    Field::PagedPool,
    Field::NonPagedPool,
    Field::PageFaults,
    Field::PageFaultDelta,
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
    Field::Disk,
    Field::Network,
    Field::Gpu,
    Field::GpuDedicated,
    Field::GpuShared,
    Field::Npu,
    Field::NpuDedicated,
    Field::NpuShared,
];

/// 依檔名合併的那一列，這幾欄全部一樣才顯示。
const SHARED_TEXT: [Field; 6] = [
    Field::Publisher,
    Field::Signature,
    Field::User,
    Field::Status,
    Field::Architecture,
    Field::Description,
];

/// 合併用的鑰匙：檔名不分大小寫。
pub fn image_key(image: &str) -> Text {
    image.to_lowercase().into()
}

/// 一格的內容，排序與顯示用同一份。
#[derive(Clone, Debug, PartialEq)]
pub enum Value<'a> {
    Number(f64),
    Integer(i128),
    Text(&'a str),
}

impl Value<'_> {
    fn number(self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(n),
            Self::Integer(n) => Some(n as f64),
            Self::Text(_) => None,
        }
    }
}

pub fn value(process: &Process, field: Field) -> Reading<Value<'_>> {
    use Field::*;
    let info = &process.info;
    let traits = &info.traits;
    let c = &process.counters;
    fn text(reading: &Reading<Text>) -> Reading<Value<'_>> {
        reading.as_ref().map(|t| Value::Text(t))
    }
    // TM 自己查出來的值存的是代號，這裡取字：畫面、排序、匯出 CSV 共用。
    fn coded(reading: &Reading<Text>) -> Reading<Value<'_>> {
        reading
            .as_ref()
            .map(|t| Value::Text(crate::i18n::code_text(t)))
    }
    fn fixed<'a>(t: &'a str) -> Reading<Value<'a>> {
        Reading::Value(Value::Text(t))
    }
    let count = |r: Reading<u64>| r.map(|v| Value::Integer(i128::from(v)));
    let small = |r: Reading<u32>| r.map(|v| Value::Integer(i128::from(v)));
    let share = |r: Reading<f32>| r.map(|v| Value::Number(f64::from(v)));
    let yes_no = |r: Reading<bool>, yes: &'static str, no: &'static str| {
        r.map(|v| Value::Text(if v { yes } else { no }))
    };
    match field {
        Name => fixed(&info.name),
        Image => fixed(&info.image),
        Kind => fixed(info.category.kind()),
        Status => fixed(process.status.label()),
        Publisher => text(&info.publisher),
        Signature => info.signature.map(|s| Value::Text(s.label())),
        Description => text(&info.description),
        Path => text(&info.path),
        CommandLine => text(&info.command_line),
        User => text(&info.user),
        Architecture => text(&info.architecture),
        PackageName => text(&traits.package_name),
        SessionId => small(traits.session_id),
        JobObjectId => small(traits.job_object_id),
        OsContext => text(&traits.os_context),
        Platform => coded(&traits.platform),
        Elevated => yes_no(
            traits.elevated,
            crate::t!(core::cell::yes),
            crate::t!(core::cell::no),
        ),
        Uac => coded(&traits.uac_virtualization),
        Dep => coded(&traits.data_execution_prevention),
        Enterprise => text(&traits.enterprise_context),
        StackProtection => coded(&traits.stack_protection),
        ControlFlowGuard => coded(&traits.control_flow_guard),
        Dpi => coded(&traits.dpi_awareness),
        Isolation => text(&traits.isolation),
        GpuEngine => text(&process.gpu_engine),
        NpuEngine => text(&process.npu_engine),
        Pid => small(
            process
                .display_pid()
                .map_or(Reading::Unsupported, Reading::Value),
        ),
        Cpu => share(process.cpu),
        CpuUtility => share(c.cpu_utility),
        CpuTime => count(process.cpu_seconds),
        Cycles => count(c.cycles),
        Memory => count(process.memory),
        WorkingSet => count(process.working_set),
        PeakWorkingSet => count(c.peak_working_set),
        WorkingSetDelta => c.working_set_delta.map(|v| Value::Integer(i128::from(v))),
        PrivateWorkingSet => count(c.private_working_set),
        SharedWorkingSet => count(c.shared_working_set),
        Commit => count(process.commit),
        PagedPool => count(c.paged_pool),
        NonPagedPool => count(c.nonpaged_pool),
        PageFaults => count(c.page_faults),
        PageFaultDelta => count(c.page_fault_delta),
        // 排序照等級，顯示由 `display` 換成字。
        BasePriority => c.base_priority.map(|p| Value::Integer(i128::from(p as u8))),
        Handles => small(process.handles),
        Threads => small(process.threads),
        UserObjects => small(c.user_objects),
        GdiObjects => small(c.gdi_objects),
        IoReads => count(c.io_reads),
        IoWrites => count(c.io_writes),
        IoOther => count(c.io_other),
        IoReadBytes => count(c.io_read_bytes),
        IoWriteBytes => count(c.io_write_bytes),
        IoOtherBytes => count(c.io_other_bytes),
        PowerThrottling => yes_no(
            c.power_throttling,
            crate::t!(core::cell::enabled),
            crate::t!(core::cell::disabled),
        ),
        Disk => count(process.disk),
        Network => count(process.network),
        Gpu => share(process.gpu),
        GpuDedicated => count(c.gpu_dedicated),
        GpuShared => count(c.gpu_shared),
        Npu => share(process.npu),
        NpuDedicated => count(c.npu_dedicated),
        NpuShared => count(c.npu_shared),
        Power => process.power.map(|l| Value::Integer(i128::from(l as u8))),
        PowerTrend => process
            .power_trend
            .map(|l| Value::Integer(i128::from(l as u8))),
        Efficiency => fixed(if process.efficiency {
            crate::t!(core::cell::on)
        } else {
            ""
        }),
    }
}

/// 畫面上的字。拿不到回 `—`。`total` 有值時（群組合計）用它取代。
pub fn display(process: &Process, field: Field, total: Option<&Totals>) -> String {
    use Field::*;
    if let Some(total) = total.and_then(|t| t.get(field)) {
        return number_text(field, total);
    }
    if field == Field::Power
        && let Some(total) = total
    {
        return group_power(total).text(|l| l.label().to_owned());
    }
    if field == Field::PowerTrend
        && let Some(total) = total
    {
        return total.trend().text(|l| l.label().to_owned());
    }
    let level = |l: &crate::model::PowerLevel| l.label().to_owned();
    match field {
        Power => return process.power.text(level),
        PowerTrend => return process.power_trend.text(level),
        BasePriority => {
            return process
                .counters
                .base_priority
                .text(|p| p.label().to_owned());
        }
        _ => {}
    }
    match value(process, field) {
        Reading::Value(Value::Text(text)) => text.to_owned(),
        Reading::Value(number) => number_text(
            field,
            number.number().map_or(Reading::Unsupported, Reading::Value),
        ),
        _ => DASH.to_owned(),
    }
}

pub fn number_text(field: Field, reading: Reading<f64>) -> String {
    use Field::*;
    reading.text(|&v| match field {
        Cpu | CpuUtility | Gpu | Npu => format::percent(v),
        Memory | WorkingSet | PeakWorkingSet | PrivateWorkingSet | SharedWorkingSet | Commit
        | GpuDedicated | GpuShared | NpuDedicated | NpuShared => format::megabytes(v),
        WorkingSetDelta if v < 0.0 => format!("-{}", format::megabytes(-v)),
        WorkingSetDelta => format::megabytes(v),
        PagedPool | NonPagedPool | IoReadBytes | IoWriteBytes | IoOtherBytes => {
            format::bytes(v as u64)
        }
        Disk => format::disk_rate(v),
        Network => format::network_rate(v),
        CpuTime => format::duration(v as u64),
        Pid | SessionId | JobObjectId => format!("{}", v as u64),
        _ => format::grouped(v as u64),
    })
}

/// 一列加上所有子孫的合計。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Totals(
    [Reading<f64>; SUMMED.len()],
    Reading<PowerLevel>,
    Reading<f64>,
);

impl Totals {
    pub fn get(&self, field: Field) -> Option<Reading<f64>> {
        SUMMED.iter().position(|f| *f == field).map(|i| self.0[i])
    }

    /// 不含本機迴路的網路合計（百分比用）。
    pub fn network_external(&self) -> Reading<f64> {
        self.2
    }

    /// 整組的電源用量趨勢。
    pub fn trend(&self) -> Reading<PowerLevel> {
        self.1
    }
}

fn total_of<'a>(processes: impl Iterator<Item = &'a Process>, field: Field) -> Reading<Value<'a>> {
    // 閒置時間不算進合計。
    let processes = processes.filter(|p| p.info.kind != ProcessKind::SystemIdle);
    if field == Field::Gpu {
        return combined_gpu(processes.map(|p| (p.gpu, &*p.gpu_engines))).map(Value::Number);
    }
    let values = processes.map(|p| value(p, field));
    if field == Field::Npu {
        sum(values.map(number)).map(|v| Value::Number(v.min(100.)))
    } else if matches!(field, Field::Cpu | Field::CpuUtility) {
        sum(values.map(number)).map(Value::Number)
    } else {
        sum_known(values.map(|reading| match reading {
            Reading::Value(Value::Integer(n)) => Reading::Value(n),
            Reading::NeedsAdmin => Reading::NeedsAdmin,
            Reading::Loading => Reading::Loading,
            _ => Reading::Unsupported,
        }))
        .map(Value::Integer)
    }
}

/// 好幾個程序合起來的 GPU：同一個實體引擎的相加，取最忙的那個，不超過 100。
pub fn combined_gpu<'a>(
    processes: impl Iterator<Item = (Reading<f32>, &'a [(GpuEngineId, f32)])>,
) -> Reading<f64> {
    let mut engines = HashMap::new();
    let known = sum(processes.map(|(gpu, used)| match gpu {
        Reading::Value(0.) => Reading::Value(0.),
        Reading::Value(_) if !used.is_empty() => {
            for &(id, usage) in used {
                *engines.entry(id).or_insert(0.0_f64) += f64::from(usage);
            }
            Reading::Value(0.)
        }
        Reading::Value(_) => Reading::Unsupported,
        other => other.map(f64::from),
    }));
    engines.into_values().reduce(f64::max).map_or_else(
        || known.map(|v| v.min(100.)),
        |peak| Reading::Value(peak.min(100.)),
    )
}

pub fn number(reading: Reading<Value<'_>>) -> Reading<f64> {
    match reading {
        Reading::Value(value) => value.number().map_or(Reading::Unsupported, Reading::Value),
        other => other.map(|_| 0.0),
    }
}

/// 一組程序某一欄的合計；GPU 照各實體引擎合計取最大，GPU、NPU 不超過 100。
pub fn combined<'a>(processes: impl Iterator<Item = &'a Process>, field: Field) -> Reading<f64> {
    number(total_of(processes, field))
}

/// 一組程序合起來的電源用量等級：用合計的 CPU、GPU、磁碟重新算。
pub fn group_power(totals: &Totals) -> Reading<PowerLevel> {
    let get = |field| totals.get(field).and_then(|r| r.get().copied());
    // 跟單一程序一樣：GPU、NPU 取大的那個。
    let busiest = [get(Field::Gpu), get(Field::Npu)]
        .into_iter()
        .flatten()
        .reduce(f64::max);
    power::score(
        get(Field::Cpu).map(|v| v as f32),
        busiest.map(|v| v as f32),
        get(Field::Disk).map(|v| v as u64),
    )
    .map_or(Reading::Unsupported, |score| {
        Reading::Value(power::level(score))
    })
}

pub fn totals<'a>(processes: impl Iterator<Item = &'a Process> + Clone) -> Totals {
    let sums = std::array::from_fn(|i| number(total_of(processes.clone(), SUMMED[i])));
    let external = sum(processes
        .clone()
        .filter(|p| p.info.kind != ProcessKind::SystemIdle)
        .map(|p| p.counters.network_external.map(|v| v as f64)));
    Totals(sums, group_trend(processes), external)
}

/// 整組的趨勢：有趨勢的各程序分數相加再分級；一個都沒有就是不支援。
fn group_trend<'a>(processes: impl Iterator<Item = &'a Process>) -> Reading<PowerLevel> {
    processes
        .filter(|p| p.info.kind != ProcessKind::SystemIdle && p.power_trend.get().is_some())
        .map(|p| p.power_trend_score)
        .reduce(|a, b| a + b)
        .map_or(Reading::Unsupported, |score| {
            Reading::Value(power::level(score))
        })
}

/// 每一個的畫面字都一樣就回那個字；不是這幾欄、或有不同回 `None`。
pub fn shared_text<'a>(
    mut processes: impl Iterator<Item = &'a Process>,
    field: Field,
) -> Option<String> {
    if !SHARED_TEXT.contains(&field) {
        return None;
    }
    let first = display(processes.next()?, field, None);
    processes
        .all(|p| display(p, field, None) == first)
        .then_some(first)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sort {
    pub field: Field,
    pub descending: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Self {
            field: Field::Name,
            descending: false,
        }
    }
}

/// 拿不到的不管升冪降冪都排最後。
pub fn compare(a: &Reading<Value<'_>>, b: &Reading<Value<'_>>, descending: bool) -> Ordering {
    let order = match (a, b) {
        (Reading::Value(a), Reading::Value(b)) => match (a, b) {
            (Value::Number(a), Value::Number(b)) => a.total_cmp(b),
            (Value::Text(a), Value::Text(b)) => compare_text(a, b),
            (Value::Integer(a), Value::Integer(b)) => a.cmp(b),
            (Value::Text(_), _) => Ordering::Greater,
            (_, Value::Text(_)) => Ordering::Less,
            (Value::Number(a), Value::Integer(b)) => a.total_cmp(&(*b as f64)),
            (Value::Integer(a), Value::Number(b)) => (*a as f64).total_cmp(b),
        },
        (Reading::Value(_), _) => return Ordering::Less,
        (_, Reading::Value(_)) => return Ordering::Greater,
        _ => Ordering::Equal,
    };
    if descending { order.reverse() } else { order }
}

/// 不分大小寫，不配置記憶體。
pub fn compare_text(a: &str, b: &str) -> Ordering {
    a.chars()
        .flat_map(char::to_lowercase)
        .cmp(b.chars().flat_map(char::to_lowercase))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// 應用程式／背景／Windows 分組，同名子程序收在一起（內建的樣子）。
    #[default]
    Grouped,
    /// 完整的父子樹。
    Tree,
    /// 不分層（詳細資料取消合併時）。
    Flat,
    /// 同一個檔名合成一列（詳細資料的預設）。
    ByImage,
}

/// 展開收合的狀態。
#[derive(Clone, Debug, Default)]
pub struct Expansion {
    pub collapsed_groups: HashSet<Category>,
    /// 使用者按過的列：分組模式代表「展開」，樹狀模式代表「收合」。
    pub toggled: HashSet<ProcessKey>,
    /// 依檔名合併時展開的那些（[`image_key`]）。認檔名，程式增減也不會跳掉。
    pub open_images: HashSet<Text>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Group {
        category: Category,
        count: usize,
        expanded: bool,
        /// 收起來而裡面有程序在效率模式。
        efficient: bool,
        totals: Box<Totals>,
    },
    /// 同一個檔名合成的一列（兩個以上才有）。
    Image {
        key: Text,
        /// `processes` 裡的位置，順序與展開後一樣。
        members: Vec<usize>,
        expanded: bool,
        totals: Box<Totals>,
    },
    /// 程序底下的一個視窗或服務。
    Sub {
        /// 所屬程序在 `processes` 裡的位置。
        index: usize,
        depth: u16,
        /// 先數視窗再數服務。
        slot: u16,
    },
    Process {
        /// `processes` 裡的位置。
        index: usize,
        depth: u16,
        /// 子孫數量。
        descendants: usize,
        /// 有箭頭：有子孫，或（分組模式）有視窗、服務。
        expandable: bool,
        expanded: bool,
        /// 自己在效率模式；收起來時，裡面任何一個在也算。
        efficient: bool,
        /// 有子孫時顯示的合計。
        totals: Option<Box<Totals>>,
    },
}

pub struct View<'a> {
    pub mode: Mode,
    pub sort: Sort,
    pub query: &'a Query,
    pub expansion: &'a Expansion,
    /// 滑鼠停在清單上時：照上一次的順序排，新的排最後。
    pub frozen: Option<&'a HashMap<ProcessKey, usize>>,
    /// 同上，依檔名合併時最外層列的順序。
    pub frozen_images: Option<&'a HashMap<Text, usize>>,
    /// 網路欄切百分比：照不含本機迴路的量排，跟顯示的數字一致。
    pub network_percent: bool,
    /// 釘住的執行檔路徑（小寫）：排最上面。
    pub pinned: &'a [String],
}

impl View<'_> {
    /// 每個程序是不是釘住的；排序前算一次。
    fn pins(&self, processes: &[Process]) -> Vec<bool> {
        processes
            .iter()
            .map(|process| {
                !self.pinned.is_empty()
                    && process.info.path.get().is_some_and(|path| {
                        self.pinned.iter().any(|p| crate::model::same_path(p, path))
                    })
            })
            .collect()
    }
}

/// 每個程式的父程式位置。父的建立時間不能比子的晚（PID 重用）。
pub fn parents(processes: &[Process]) -> Vec<Option<usize>> {
    let by_pid: HashMap<u32, usize> = processes
        .iter()
        .enumerate()
        .map(|(i, p)| (p.key.pid, i))
        .collect();
    let mut parents: Vec<Option<usize>> = processes
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let parent = *by_pid.get(&p.info.parent_pid?)?;
            (parent != i && processes[parent].key.created <= p.key.created).then_some(parent)
        })
        .collect();
    // 建立時間相同時仍可能繞成圈：走太久就切斷。
    for start in 0..parents.len() {
        let mut seen = HashSet::from([start]);
        let mut at = start;
        while let Some(next) = parents[at] {
            if !seen.insert(next) {
                parents[at] = None;
                break;
            }
            at = next;
        }
    }
    parents
}

struct Builder<'a> {
    processes: &'a [Process],
    view: &'a View<'a>,
    children: Vec<Vec<usize>>,
    visible: Vec<bool>,
    pinned: Vec<bool>,
    rows: Vec<Row>,
}

impl Builder<'_> {
    fn subtree(&self, index: usize, out: &mut Vec<usize>) {
        out.push(index);
        for &child in &self.children[index] {
            self.subtree(child, out);
        }
    }

    /// 排一組兄弟。合計只在要用時算一次。
    fn ordered(&self, mut items: Vec<usize>) -> Vec<(usize, Vec<usize>)> {
        let sort = self.view.sort;
        let mut keyed: Vec<(usize, Vec<usize>, Reading<Value<'_>>)> = items
            .drain(..)
            .filter(|&i| self.visible[i])
            .map(|i| {
                let mut members = Vec::new();
                self.subtree(i, &mut members);
                let own = value(&self.processes[i], sort.field);
                let key = if self.view.network_percent && sort.field == Field::Network {
                    external_network(self.processes, &members)
                } else if members.len() > 1
                    && matches!(sort.field, Field::Power | Field::PowerTrend)
                {
                    let all = totals(members.iter().map(|&m| &self.processes[m]));
                    let level = match sort.field {
                        Field::Power => group_power(&all),
                        _ => all.trend(),
                    };
                    level.map(|l| Value::Integer(i128::from(l as u8)))
                } else if members.len() > 1 && SUMMED.contains(&sort.field) {
                    total_of(members.iter().map(|&m| &self.processes[m]), sort.field)
                } else {
                    own
                };
                (i, members, key)
            })
            .collect();
        keyed.sort_by(|a, b| {
            let (pa, pb) = (&self.processes[a.0], &self.processes[b.0]);
            let tie =
                || compare_text(&pa.info.name, &pb.info.name).then_with(|| pa.key.cmp(&pb.key));
            let pinned = self.pinned[b.0].cmp(&self.pinned[a.0]);
            pinned.then_with(|| match self.view.frozen {
                Some(rank) => {
                    let at = |k| rank.get(k).copied().unwrap_or(usize::MAX);
                    at(&pa.key).cmp(&at(&pb.key)).then_with(tie)
                }
                None => compare(&a.2, &b.2, sort.descending).then_with(tie),
            })
        });
        keyed.into_iter().map(|(i, m, _)| (i, m)).collect()
    }

    fn push(&mut self, index: usize, members: Vec<usize>, depth: u16) {
        let descendants = members.len() - 1;
        let process = &self.processes[index];
        let toggled = self.view.expansion.toggled.contains(&process.key);
        // 視窗與服務只在分組畫面列。
        let subs = match self.view.mode {
            Mode::Grouped => process.windows.len() + process.services.len(),
            _ => 0,
        };
        // 搜尋中子程序一律展開，才看得到符合的。
        let open_children = descendants > 0
            && (!self.view.query.is_empty()
                || match self.view.mode {
                    Mode::Grouped => toggled,
                    _ => !toggled,
                });
        let open_subs = subs > 0 && toggled;
        let totals = (descendants > 0)
            .then(|| Box::new(totals(members.iter().map(|&m| &self.processes[m]))));
        let efficient = if open_children {
            process.efficiency
        } else {
            members.iter().any(|&m| self.processes[m].efficiency)
        };
        self.rows.push(Row::Process {
            index,
            depth,
            descendants,
            expandable: descendants > 0 || subs > 0,
            expanded: open_children || open_subs,
            efficient,
            totals,
        });
        if open_subs {
            for slot in 0..subs {
                self.rows.push(Row::Sub {
                    index,
                    depth: depth + 1,
                    slot: slot as u16,
                });
            }
        }
        if open_children {
            let children = self.children[index].clone();
            for (child, members) in self.ordered(children) {
                self.push(child, members, depth + 1);
            }
        }
    }
}

/// 網路欄切百分比時的排序值：不含本機迴路的量。算不出百分比的歸在沒有值那一群。
fn external_network<'a>(processes: &[Process], members: &[usize]) -> Reading<Value<'a>> {
    let (total, external) = if let [only] = *members {
        let p = &processes[only];
        (
            p.network.map(|v| v as f64),
            p.counters.network_external.map(|v| v as f64),
        )
    } else {
        let all = totals(members.iter().map(|&m| &processes[m]));
        (
            all.get(Field::Network).unwrap_or_default(),
            all.network_external(),
        )
    };
    match (total, external) {
        (Reading::Value(_), Reading::Value(v)) => Reading::Value(Value::Number(v)),
        _ => Reading::Unsupported,
    }
}

/// 依檔名合併：各組照合計排，組內再照同一欄排。
fn build_by_image<'a>(processes: &'a [Process], view: &View<'_>) -> Vec<Row> {
    let sort = view.sort;
    let mut at = HashMap::new();
    let mut groups: Vec<(Text, Vec<usize>)> = Vec::new();
    for (index, process) in processes.iter().enumerate() {
        if !view.query.is_empty() && !view.query.matches(process) {
            continue;
        }
        let key = image_key(&process.info.image);
        let slot = *at.entry(key.clone()).or_insert_with(|| {
            groups.push((key, Vec::new()));
            groups.len() - 1
        });
        groups[slot].1.push(index);
    }
    let tie = |a: &Process, b: &Process| {
        compare_text(&a.info.image, &b.info.image).then_with(|| a.key.cmp(&b.key))
    };
    let pinned = view.pins(processes);
    for (_, members) in &mut groups {
        members.sort_by(|&a, &b| {
            let first = pinned[b].cmp(&pinned[a]);
            let (a, b) = (&processes[a], &processes[b]);
            first.then_with(|| match view.frozen {
                Some(rank) => {
                    let at = |k| rank.get(k).copied().unwrap_or(usize::MAX);
                    at(&a.key).cmp(&at(&b.key)).then_with(|| tie(a, b))
                }
                None => {
                    let key = |p: &'a Process| {
                        if view.network_percent && sort.field == Field::Network {
                            external_network(std::slice::from_ref(p), &[0])
                        } else {
                            value(p, sort.field)
                        }
                    };
                    compare(&key(a), &key(b), sort.descending).then_with(|| tie(a, b))
                }
            })
        });
    }
    let mut keyed: Vec<(Text, Vec<usize>, Reading<Value<'_>>)> = groups
        .into_iter()
        .map(|(key, members)| {
            // 不能相加的欄：用組內排第一個的值。
            let first = value(&processes[members[0]], sort.field);
            let order = if view.network_percent && sort.field == Field::Network {
                external_network(processes, &members)
            } else if members.len() > 1 && sort.field == Field::Power {
                let all = totals(members.iter().map(|&m| &processes[m]));
                group_power(&all).map(|l| Value::Integer(i128::from(l as u8)))
            } else if members.len() > 1 && SUMMED.contains(&sort.field) {
                total_of(members.iter().map(|&m| &processes[m]), sort.field)
            } else {
                first
            };
            (key, members, order)
        })
        .collect();
    keyed.sort_by(|a, b| {
        let tie = || tie(&processes[a.1[0]], &processes[b.1[0]]);
        // 組內釘住的排第一個，看第一個就知道這組有沒有。
        let first = pinned[b.1[0]].cmp(&pinned[a.1[0]]);
        first.then_with(|| match view.frozen_images {
            Some(rank) => {
                let at = |k| rank.get(k).copied().unwrap_or(usize::MAX);
                at(&a.0).cmp(&at(&b.0)).then_with(tie)
            }
            None => compare(&a.2, &b.2, sort.descending).then_with(tie),
        })
    });
    let mut rows = Vec::with_capacity(keyed.len());
    for (key, members, _) in keyed {
        let process = |index| Row::Process {
            index,
            depth: 0,
            descendants: 0,
            expandable: false,
            expanded: false,
            efficient: processes[index].efficiency,
            totals: None,
        };
        if let [only] = members[..] {
            rows.push(process(only));
            continue;
        }
        let expanded = !view.query.is_empty() || view.expansion.open_images.contains(&key);
        let children: Vec<Row> = if expanded {
            members
                .iter()
                .map(|&index| Row::Process {
                    index,
                    depth: 1,
                    descendants: 0,
                    expandable: false,
                    expanded: false,
                    efficient: processes[index].efficiency,
                    totals: None,
                })
                .collect()
        } else {
            Vec::new()
        };
        rows.push(Row::Image {
            key,
            totals: Box::new(totals(members.iter().map(|&m| &processes[m]))),
            members,
            expanded,
        });
        rows.extend(children);
    }
    rows
}

pub fn build(processes: &[Process], view: &View<'_>) -> Vec<Row> {
    if view.mode == Mode::ByImage {
        return build_by_image(processes, view);
    }
    let count = processes.len();
    let mut parent = match view.mode {
        Mode::Flat => vec![None; count],
        _ => parents(processes),
    };
    if view.mode == Mode::Grouped {
        // 只把同名、同類的子程序收進去。
        for (i, slot) in parent.iter_mut().enumerate() {
            let same = slot.is_some_and(|p| {
                let (a, b) = (&processes[i].info, &processes[p].info);
                a.category == b.category && a.image == b.image
            });
            if !same {
                *slot = None;
            }
        }
    }
    // 處理程序頁（分組、樹狀）照內建不列系統閒置處理程序。
    let skipped = |i: usize| {
        matches!(view.mode, Mode::Grouped | Mode::Tree)
            && processes[i].info.kind == ProcessKind::SystemIdle
    };
    for slot in &mut parent {
        if slot.is_some_and(skipped) {
            *slot = None;
        }
    }
    let mut children = vec![Vec::new(); count];
    for (i, p) in parent.iter().enumerate() {
        if let Some(p) = *p {
            children[p].push(i);
        }
    }
    // 搜尋：符合的加上它的祖先。
    let mut visible = vec![view.query.is_empty(); count];
    if !view.query.is_empty() {
        for (i, process) in processes.iter().enumerate() {
            if view.query.matches(process) {
                let mut at = Some(i);
                while let Some(n) = at {
                    if visible[n] {
                        break;
                    }
                    visible[n] = true;
                    at = parent[n];
                }
            }
        }
    }
    let roots: Vec<usize> = (0..count)
        .filter(|&i| parent[i].is_none() && !skipped(i))
        .collect();
    // 子程序釘住的，它所在的那一組也要排上面：往祖先一路標過去。
    let mut pinned = view.pins(processes);
    for i in 0..count {
        if !pinned[i] {
            continue;
        }
        let mut at = parent[i];
        while let Some(n) = at {
            if std::mem::replace(&mut pinned[n], true) {
                break;
            }
            at = parent[n];
        }
    }
    let mut builder = Builder {
        processes,
        view,
        children,
        visible,
        pinned,
        rows: Vec::with_capacity(count + 3),
    };
    if view.mode == Mode::Grouped {
        // 釘住的不分類，排在所有分類上面。
        let (top, roots): (Vec<usize>, Vec<usize>) =
            roots.into_iter().partition(|&i| builder.pinned[i]);
        for (index, members) in builder.ordered(top) {
            builder.push(index, members, 0);
        }
        for category in Category::ALL {
            let members: Vec<usize> = roots
                .iter()
                .copied()
                .filter(|&i| processes[i].info.category == category)
                .collect();
            let ordered = builder.ordered(members);
            if ordered.is_empty() {
                continue;
            }
            let expanded =
                !view.query.is_empty() || !view.expansion.collapsed_groups.contains(&category);
            let all = ordered.iter().flat_map(|(_, m)| m.iter());
            builder.rows.push(Row::Group {
                category,
                count: ordered.len(),
                expanded,
                efficient: !expanded
                    && ordered
                        .iter()
                        .flat_map(|(_, m)| m)
                        .any(|&i| processes[i].efficiency),
                totals: Box::new(totals(all.map(|&i| &processes[i]))),
            });
            if expanded {
                for (index, members) in ordered {
                    builder.push(index, members, 0);
                }
            }
        }
    } else {
        for (index, members) in builder.ordered(roots) {
            builder.push(index, members, 0);
        }
    }
    builder.rows
}

#[cfg(test)]
mod group_tests {
    use super::{Field, combined, group_power, totals};
    use crate::model::PowerLevel;
    use crate::reading::Reading;

    #[test]
    fn group_power_and_npu_come_from_the_whole_group() {
        let mut list = vec![
            super::tests::process(1, 1, None, "a.exe"),
            super::tests::process(2, 2, None, "a.exe"),
        ];
        for p in &mut list {
            p.cpu = Reading::Value(6.);
            p.gpu = Reading::Unsupported;
            p.gpu_engines = [].into();
            p.disk = Reading::Unsupported;
            p.npu = Reading::Unsupported;
        }
        let all = totals(list.iter());
        let one = totals(list.iter().take(1));
        assert!(
            group_power(&all).get().copied() > group_power(&one).get().copied(),
            "{:?}",
            group_power(&all)
        );
        assert_ne!(group_power(&all), Reading::Value(PowerLevel::VeryLow));
        for p in &mut list {
            p.npu = Reading::Value(70.);
        }
        assert_eq!(combined(list.iter(), Field::Npu), Reading::Value(100.));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::model::{ProcessInfo, Status};

    #[test]
    fn a_pinned_child_brings_its_group_to_the_top_in_every_arrangement() {
        let mut list = vec![
            process(1, 1, None, "a"),
            process(2, 2, None, "z"),
            process(3, 3, Some(2), "z"),
        ];
        list[2].info = Arc::new(ProcessInfo {
            path: Reading::Value(r"C:\demo\child.exe".into()),
            ..(*list[2].info).clone()
        });
        let pinned = [r"c:\demo\child.exe".to_owned()];
        for mode in [Mode::Grouped, Mode::Tree, Mode::Flat, Mode::ByImage] {
            let rows = build(
                &list,
                &View {
                    mode,
                    sort: Sort::default(),
                    query: &Query::default(),
                    expansion: &Expansion::default(),
                    frozen: None,
                    frozen_images: None,
                    network_percent: false,
                    pinned: &pinned,
                },
            );
            // 分組與樹狀：父程序那一組在最上面；平面是子程序自己；依檔名是那一組。
            let first = rows
                .iter()
                .find(|row| !matches!(row, Row::Group { .. }))
                .unwrap();
            match (mode, first) {
                (Mode::Grouped | Mode::Tree, Row::Process { index, .. }) => {
                    assert_eq!(list[*index].key.pid, 2, "{mode:?}");
                }
                (Mode::Flat, Row::Process { index, .. }) => assert_eq!(list[*index].key.pid, 3),
                (Mode::ByImage, Row::Image { members, .. }) => {
                    assert_eq!(list[members[0]].key.pid, 3);
                }
                _ => panic!("{mode:?}"),
            }
        }
    }

    #[test]
    fn grouped_gpu_totals_sum_each_physical_engine_before_taking_max() {
        use crate::GpuEngineId;

        let compute = GpuEngineId {
            adapter: 1,
            physical: 0,
            engine: 0,
        };
        let copy = GpuEngineId {
            engine: 1,
            ..compute
        };
        let other_gpu = GpuEngineId {
            adapter: 2,
            ..compute
        };
        let mut a = process(1, 1, None, "app");
        let mut b = process(2, 1, None, "app");
        a.gpu = Reading::Value(55.);
        b.gpu = Reading::Value(50.);
        a.gpu_engines = Arc::from([(copy, 55.), (compute, 35.)]);
        b.gpu_engines = Arc::from([(other_gpu, 50.), (compute, 30.)]);
        assert_eq!(
            super::totals([&a, &b].into_iter()).get(Field::Gpu),
            Some(Reading::Value(65.))
        );
    }

    pub(crate) fn process(pid: u32, created: u64, parent: Option<u32>, name: &str) -> Process {
        let image = if name == "記事本" {
            "notepad.exe".to_owned()
        } else {
            format!("{name}.exe")
        };
        Process {
            key: ProcessKey { pid, created },
            info: Arc::new(ProcessInfo {
                kind: Default::default(),
                name: name.into(),
                image: image.into(),
                category: Category::Background,
                parent_pid: parent,
                publisher: Reading::Unsupported,
                signature: Reading::Unsupported,
                description: Reading::Unsupported,
                path: Reading::Value(r"C:\demo\a.exe".into()),
                command_line: Reading::NeedsAdmin,
                user: Reading::Value("demo".into()),
                architecture: Reading::Value("x64".into()),
                role: None,
                icon: Reading::Unsupported,
                traits: Default::default(),
            }),
            status: Status::Running,
            efficiency: false,
            cpu: Reading::Value(1.0),
            cpu_seconds: Reading::Value(1),
            memory: Reading::Value(100),
            working_set: Reading::Value(100),
            commit: Reading::Value(100),
            disk: Reading::Value(0),
            network: Reading::NeedsAdmin,
            gpu: Reading::Unsupported,
            gpu_engine: Reading::Unsupported,
            gpu_engines: Arc::from([]),
            npu: Reading::Unsupported,
            npu_engine: Reading::Unsupported,
            power: Reading::Unsupported,
            power_trend: Reading::Unsupported,
            power_trend_score: 0.0,
            threads: Reading::Value(1),
            handles: Reading::Value(1),
            ports: Arc::from([]),
            windows: Arc::from([]),
            services: Arc::from([]),
            counters: Default::default(),
        }
    }

    fn names(processes: &[Process], rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                Row::Group { category, .. } => format!("[{}]", category.label()),
                Row::Process { index, depth, .. } => format!(
                    "{}{}:{}",
                    "-".repeat(*depth as usize),
                    processes[*index].info.name,
                    processes[*index].key.pid
                ),
                Row::Image {
                    members,
                    expanded,
                    key,
                    ..
                } => format!(
                    "{key}({}){}",
                    members.len(),
                    if *expanded { "v" } else { "" }
                ),
                Row::Sub {
                    index, depth, slot, ..
                } => format!(
                    "{}#{}:{slot}",
                    "-".repeat(*depth as usize),
                    processes[*index].key.pid
                ),
            })
            .collect()
    }

    fn build_with(processes: &[Process], mode: Mode, sort: Sort, query: &str) -> Vec<Row> {
        build(
            processes,
            &View {
                mode,
                sort,
                query: &Query::new(query),
                expansion: &Expansion::default(),
                frozen: None,
                frozen_images: None,
                network_percent: false,
                pinned: &[],
            },
        )
    }

    #[test]
    fn network_percent_sorts_by_traffic_without_loopback() {
        let make = |pid, name: &str, total, external| {
            let mut p = process(pid, 1, None, name);
            p.network = Reading::Value(total);
            p.counters.network_external = external;
            p
        };
        // loop：幾乎都是迴路流量；none：沒有不含迴路的量。
        let processes = [
            make(1, "loop", 1000, Reading::Value(0)),
            make(2, "real", 500, Reading::Value(400)),
            make(3, "none", 9999, Reading::Unsupported),
            make(4, "two", 1, Reading::Value(300)),
            make(5, "two", 1, Reading::Value(300)),
        ];
        let order = |mode, network_percent| {
            let rows = build(
                &processes,
                &View {
                    mode,
                    sort: by(Field::Network, true),
                    query: &Query::new(""),
                    expansion: &Expansion::default(),
                    frozen: None,
                    frozen_images: None,
                    network_percent,
                    pinned: &[],
                },
            );
            rows.iter()
                .filter_map(|row| match row {
                    Row::Process { index, .. } => Some(processes[*index].info.name.to_string()),
                    Row::Image { key, .. } => Some(key.to_string()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            order(Mode::Grouped, false),
            ["none", "loop", "real", "two", "two"]
        );
        assert_eq!(
            order(Mode::Grouped, true),
            ["real", "two", "two", "loop", "none"]
        );
        // 依檔名合併：兩個 two 合起來 600，排到 real 前面。
        assert_eq!(
            order(Mode::ByImage, true),
            ["two.exe", "real", "loop", "none"]
        );
    }

    fn by(field: Field, descending: bool) -> Sort {
        Sort { field, descending }
    }

    #[test]
    fn integer_sort_preserves_adjacent_byte_counts_above_float_precision() {
        let low = 1u64 << 53;
        let mut a = process(1, 1, None, "a");
        let mut b = process(2, 1, None, "b");
        a.memory = Reading::Value(low);
        b.memory = Reading::Value(low + 1);
        let sort = by(Field::Memory, true);
        let flat = build_with(&[a.clone(), b.clone()], Mode::Flat, sort, "");
        assert!(matches!(flat[0], Row::Process { index: 1, .. }));

        let group_order = super::compare(
            &super::total_of([&a].into_iter(), Field::Memory),
            &super::total_of([&b].into_iter(), Field::Memory),
            true,
        );
        assert_eq!(group_order, Ordering::Greater);
    }

    #[test]
    fn unknown_sorts_last_both_ways() {
        let mut list = vec![
            process(1, 1, None, "a"),
            process(2, 1, None, "b"),
            process(3, 1, None, "c"),
        ];
        list[0].cpu = Reading::NeedsAdmin;
        list[2].cpu = Reading::Value(9.0);
        for (descending, expected) in [
            (true, ["c:3", "b:2", "a:1"]),
            (false, ["b:2", "c:3", "a:1"]),
        ] {
            let rows = build_with(&list, Mode::Flat, by(Field::Cpu, descending), "");
            assert_eq!(names(&list, &rows), expected);
        }
    }

    #[test]
    fn tree_totals_and_reused_pid() {
        let list = vec![
            process(10, 5, None, "parent"),
            process(11, 6, Some(10), "child"),
            process(12, 7, Some(11), "grand"),
            // 比「父」早出生：那個 PID 是後來重用的，不能接上去。
            process(13, 1, Some(10), "older"),
        ];
        let rows = build_with(&list, Mode::Tree, Sort::default(), "");
        assert_eq!(
            names(&list, &rows),
            ["older:13", "parent:10", "-child:11", "--grand:12"]
        );
        let Row::Process {
            totals: Some(totals),
            descendants,
            ..
        } = &rows[1]
        else {
            panic!("沒有合計");
        };
        assert_eq!(*descendants, 2);
        assert_eq!(totals.get(Field::Memory), Some(Reading::Value(300.0)));
        assert_eq!(totals.get(Field::Network), Some(Reading::NeedsAdmin));
        assert_eq!(totals.get(Field::Gpu), Some(Reading::Unsupported));
    }

    #[test]
    fn groups_collapse_children_and_search_opens_them() {
        let mut list = vec![
            process(1, 1, None, "chrome"),
            process(2, 2, Some(1), "chrome"),
            process(3, 3, None, "svchost"),
        ];
        Arc::make_mut(&mut list[0].info).category = Category::App;
        Arc::make_mut(&mut list[1].info).category = Category::App;
        Arc::make_mut(&mut list[2].info).category = Category::Windows;
        let rows = build_with(&list, Mode::Grouped, Sort::default(), "");
        assert_eq!(
            names(&list, &rows),
            ["[應用程式]", "chrome:1", "[Windows 處理程序]", "svchost:3"]
        );
        let rows = build_with(&list, Mode::Grouped, Sort::default(), "2");
        assert_eq!(names(&list, &rows), ["[應用程式]", "chrome:1", "-chrome:2"]);
        let collapsed = Expansion {
            collapsed_groups: HashSet::from([Category::App]),
            ..Expansion::default()
        };
        let rows = build(
            &list,
            &View {
                mode: Mode::Grouped,
                sort: Sort::default(),
                query: &Query::default(),
                expansion: &collapsed,
                frozen: None,
                frozen_images: None,
                network_percent: false,
                pinned: &[],
            },
        );
        assert_eq!(rows.len(), 3);
    }

    #[test]
    fn frozen_order_keeps_rows_in_place() {
        let mut list = vec![process(1, 1, None, "a"), process(2, 1, None, "b")];
        let rank = HashMap::from([(list[1].key, 0), (list[0].key, 1)]);
        list.push(process(3, 1, None, "0new"));
        let rows = build(
            &list,
            &View {
                mode: Mode::Flat,
                sort: by(Field::Cpu, true),
                query: &Query::default(),
                expansion: &Expansion::default(),
                frozen: Some(&rank),
                frozen_images: None,
                network_percent: false,
                pinned: &[],
            },
        );
        assert_eq!(names(&list, &rows), ["b:2", "a:1", "0new:3"]);
    }

    #[test]
    fn cycle_does_not_hang() {
        let list = vec![process(1, 1, Some(2), "a"), process(2, 1, Some(1), "b")];
        assert_eq!(build_with(&list, Mode::Tree, Sort::default(), "").len(), 2);
    }

    #[test]
    fn missing_shows_dash() {
        let p = process(1, 1, None, "a");
        assert_eq!(display(&p, Field::Network, None), DASH);
        assert_eq!(display(&p, Field::Gpu, None), DASH);
        assert_eq!(display(&p, Field::Disk, None), "0.0 MB/秒");
        assert_eq!(Field::from_id("cpu"), Some(Field::Cpu));
    }

    fn image_view<'a>(sort: Sort, query: &'a Query, expansion: &'a Expansion) -> View<'a> {
        View {
            mode: Mode::ByImage,
            sort,
            query,
            expansion,
            frozen: None,
            frozen_images: None,
            network_percent: false,
            pinned: &[],
        }
    }

    fn chrome_and_friends() -> Vec<Process> {
        let mut list = vec![
            process(1, 1, None, "chrome"),
            process(2, 2, Some(1), "chrome"),
            process(3, 3, None, "Chrome"),
            process(4, 4, None, "big"),
        ];
        list[0].memory = Reading::Value(10);
        list[1].memory = Reading::Value(300);
        list[2].memory = Reading::NeedsAdmin;
        list[3].memory = Reading::Value(200);
        list
    }

    #[test]
    fn same_image_merges_sorts_by_total_and_keeps_expansion() {
        let mut list = chrome_and_friends();
        let none = Query::default();
        let mut open = Expansion::default();
        let sort = by(Field::Memory, true);
        let rows = build(&list, &image_view(sort, &none, &open));
        // 合計 310 排在 200 前面；預設收合；只有一個的照原樣。
        assert_eq!(names(&list, &rows), ["chrome.exe(3)", "big:4"]);
        let Row::Image { totals, .. } = &rows[0] else {
            panic!("沒有合併列");
        };
        assert_eq!(totals.get(Field::Memory), Some(Reading::Value(310.0)));
        assert_eq!(totals.get(Field::Network), Some(Reading::NeedsAdmin));
        assert_eq!(totals.get(Field::Pid), None);

        open.open_images.insert(image_key("Chrome.EXE"));
        let rows = build(&list, &image_view(sort, &none, &open));
        assert_eq!(
            names(&list, &rows),
            [
                "chrome.exe(3)v",
                "-chrome:2",
                "-chrome:1",
                "-Chrome:3",
                "big:4"
            ]
        );
        // 程式增減、重新排序後還是展開的。
        list.remove(0);
        list.push(process(9, 9, None, "chrome"));
        let rows = build(&list, &image_view(by(Field::Pid, false), &none, &open));
        assert_eq!(
            names(&list, &rows),
            [
                "chrome.exe(3)v",
                "-chrome:2",
                "-Chrome:3",
                "-chrome:9",
                "big:4"
            ]
        );
    }

    #[test]
    fn search_opens_matching_images_only() {
        let list = chrome_and_friends();
        let collapsed = Expansion::default();
        let both = Query::new("chrome");
        let rows = build(&list, &image_view(Sort::default(), &both, &collapsed));
        assert_eq!(rows.len(), 4);
        let one = Query::new("2");
        let rows = build(&list, &image_view(Sort::default(), &one, &collapsed));
        assert_eq!(names(&list, &rows), ["chrome:2"]);
    }

    #[test]
    fn shared_columns_only_when_all_equal() {
        let mut list = chrome_and_friends();
        assert_eq!(
            shared_text(list.iter(), Field::User),
            Some("demo".to_owned())
        );
        assert_eq!(shared_text(list.iter(), Field::Pid), None);
        Arc::make_mut(&mut list[1].info).user = Reading::Value("other".into());
        assert_eq!(shared_text(list.iter(), Field::User), None);
    }

    #[test]
    fn windows_and_services_open_under_a_process() {
        let mut list = vec![process(1, 1, None, "a")];
        list[0].windows = [Text::from("文件 - a")].into();
        list[0].services = [(Text::from("Dnscache"), Text::from("DNS Client"))].into();
        let query = Query::default();
        let mut expansion = Expansion::default();
        let view = |expansion: &Expansion| {
            build(
                &list,
                &View {
                    mode: Mode::Grouped,
                    sort: Sort::default(),
                    query: &query,
                    expansion,
                    frozen: None,
                    frozen_images: None,
                    network_percent: false,
                    pinned: &[],
                },
            )
        };
        let rows = view(&expansion);
        assert!(matches!(
            rows[1],
            Row::Process {
                expandable: true,
                expanded: false,
                ..
            }
        ));
        expansion.toggled.insert(list[0].key);
        assert_eq!(
            names(&list, &view(&expansion)),
            ["[背景處理程序]", "a:1", "-#1:0", "-#1:1"]
        );
    }
}

#[cfg(test)]
mod group_power_tests {
    use super::tests::process;
    use super::{Field, Mode, Row, Sort, View, build, display, group_power, totals};
    use crate::model::{PowerLevel, Process, Role};
    use crate::reading::Reading;

    fn quiet(pid: u32, name: &str) -> Process {
        let mut p = process(pid, u64::from(pid), None, name);
        p.cpu = Reading::Value(0.);
        p.gpu = Reading::Unsupported;
        p.gpu_engines = [].into();
        p.disk = Reading::Unsupported;
        p.npu = Reading::Unsupported;
        p.power = Reading::Value(PowerLevel::VeryLow);
        p
    }

    /// 單一程序的分數把 NPU 跟 GPU 取大的，整組的也要。
    #[test]
    fn group_power_counts_the_npu() {
        let mut list = [quiet(1, "a"), quiet(2, "a")];
        for p in &mut list {
            p.npu = Reading::Value(40.);
        }
        let level = group_power(&totals(list.iter()));
        assert!(
            level.get().copied() > Some(PowerLevel::VeryLow),
            "{level:?}"
        );
    }

    #[test]
    fn merged_images_sort_by_the_power_of_the_whole_group() {
        let mut list = vec![quiet(1, "aaa"), quiet(2, "zzz"), quiet(3, "zzz")];
        list[0].cpu = Reading::Value(1.);
        list[0].power = Reading::Value(PowerLevel::Low);
        list[1].cpu = Reading::Value(8.);
        list[2].cpu = Reading::Value(8.);
        let (query, expansion) = (Default::default(), Default::default());
        let view = View {
            mode: Mode::ByImage,
            sort: Sort {
                field: Field::Power,
                descending: true,
            },
            query: &query,
            expansion: &expansion,
            frozen: None,
            frozen_images: None,
            network_percent: false,
            pinned: &[],
        };
        let rows = build(&list, &view);
        assert!(matches!(rows[0], Row::Image { .. }), "{:?}", rows[0]);
    }

    /// 快照存代號：暫停更新時換語言，畫面與匯出的值跟著欄名走。
    #[test]
    fn coded_values_follow_the_language_in_cells_and_search() {
        use crate::i18n::{Lang, code, pin};
        let mut one = process(1, 1, None, "服務主機");
        let traits = &mut std::sync::Arc::make_mut(&mut one.info).traits;
        traits.platform = Reading::Value(code::BITS64.into());
        traits.uac_virtualization = Reading::Value(code::DISABLED.into());
        traits.control_flow_guard = Reading::Value("".into());
        std::sync::Arc::make_mut(&mut one.info).role = Some(Role::Child(code::RENDERER.into()));
        for (lang, platform, uac, shown) in [
            (Lang::Zh, "64 位元", "已停用", "服務主機: 轉譯器"),
            (Lang::En, "64-bit", "Disabled", "Service Host: Renderer"),
        ] {
            let _pin = pin(lang);
            assert_eq!(display(&one, Field::Platform, None), platform);
            assert_eq!(display(&one, Field::Uac, None), uac);
            assert_eq!(display(&one, Field::ControlFlowGuard, None), "");
            assert_eq!(one.info.display_name(), shown);
        }
        // AI 的搜尋兩種語言都找得到。
        for word in ["轉譯器", "renderer", "服務主機", "Service Host"] {
            assert!(
                crate::search::Query::new(word).matches_with(&one, None),
                "{word}"
            );
        }
    }

    #[test]
    fn service_names_are_joined_in_the_current_language() {
        use crate::i18n::{Lang, pin};
        let mut one = process(1, 1, None, "服務主機");
        std::sync::Arc::make_mut(&mut one.info).role = Some(Role::ServiceHost("A\u{1f}B".into()));
        for (lang, shown) in [
            (Lang::Zh, "服務主機: A、B"),
            (Lang::En, "Service Host: A, B"),
        ] {
            let _pin = pin(lang);
            assert_eq!(one.info.display_name(), shown);
        }
    }
}
