//! 清單骨架頁：應用程式歷程、啟動、使用者、服務、連線、本地 AI。

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use tm_core::t;

use gpui_kit::assets::IconName;
use gpui_kit::*;
use tm_core::format;
use tm_core::reading::{DASH, sum, sum_known};
use tm_core::rows::{self, Field};
use tm_core::{
    AppHistory, AppHistorySample, Connection, HistoryKind, IconImage, Process, ProcessKey, Reading,
    Service, Snapshot, Source, StartupImpact, StartupItem, StartupSample, StartupSource, Text,
    User,
};

use super::columns::{self as columns_of, ResourceScales};
use super::{Main, Page};
use crate::theme::{self, Palette, SMALL};
use crate::ui::popup;
use crate::ui::table::{CellData, Column, RowKey, RowMeta};

#[derive(Default)]
pub struct Lists {
    history: Option<Reading<Vec<AppHistory>>>,
    history_since: Option<Text>,
    history_note: Option<Text>,
    history_cpu_since: Option<Text>,
    history_cpu_note: Option<Text>,
    startup: Option<Reading<StartupSample>>,
    users: Option<Reading<Vec<User>>>,
    services: Option<Reading<Vec<Service>>>,
    connections: Option<Reading<ConnectionList>>,
    open_users: HashSet<(u32, Text)>,
    open_history: HashSet<Text>,
    open_ai: HashSet<Text>,
    open_startup: HashSet<(Text, Text)>,
}

pub(super) struct ConnectionList {
    items: Vec<ConnectionRow>,
    complete: bool,
    table_error: Option<u32>,
}

pub(super) struct ConnectionRow {
    socket: Connection,
    name: Option<String>,
}

pub(super) enum ListData {
    History(Reading<AppHistorySample>),
    Startup(Reading<StartupSample>),
    Users(Reading<Vec<User>>),
    Services(Reading<Vec<Service>>),
    Connections(Reading<ConnectionList>),
}

impl ListData {
    pub(super) fn read(
        page: Page,
        source: &mut dyn Source,
        batch: Option<&Snapshot>,
    ) -> Option<Self> {
        Some(match page {
            Page::AppHistory => Self::History(source.app_history_sample()),
            Page::Startup => Self::Startup(source.startup_sample()),
            Page::Users => Self::Users(source.users()),
            Page::Services => Self::Services(source.services()),
            Page::Connections => Self::Connections(source.connections_sample().map(|sample| {
                let processes: HashMap<_, _> = batch
                    .into_iter()
                    .flat_map(|snapshot| &snapshot.processes)
                    .map(|process| (process.key, &process.info))
                    .collect();
                let items = sample
                    .items
                    .into_iter()
                    .map(|mut socket| {
                        socket.process_key = socket.process_key.filter(|key| key.pid == socket.pid);
                        let name = socket
                            .process_key
                            .and_then(|key| processes.get(&key))
                            .map(|info| info.display_name().into_owned())
                            .map(|name| match &socket.container {
                                Some(container) => t!(app::lists::with_container(&name, container)),
                                None => name,
                            });
                        ConnectionRow { socket, name }
                    })
                    .collect();
                ConnectionList {
                    items,
                    complete: sample.complete,
                    table_error: sample.table_error,
                }
            })),
            _ => return None,
        })
    }

    /// 資料來源還在背景查。
    pub(super) fn loading(&self) -> bool {
        match self {
            Self::History(Reading::Value(sample)) => sample.querying,
            Self::History(Reading::Loading)
            | Self::Startup(Reading::Loading)
            | Self::Services(Reading::Loading) => true,
            _ => false,
        }
    }

    pub(super) fn page(&self) -> Page {
        match self {
            Self::History(_) => Page::AppHistory,
            Self::Startup(_) => Page::Startup,
            Self::Users(_) => Page::Users,
            Self::Services(_) => Page::Services,
            Self::Connections(_) => Page::Connections,
        }
    }
}

impl Lists {
    pub(super) fn apply(&mut self, data: ListData) {
        match data {
            ListData::History(data) => {
                self.history_since = data.get().and_then(|s| s.started_date.clone());
                self.history_note = data.get().and_then(|s| s.note.clone());
                self.history_cpu_since = data.get().and_then(|s| s.cpu_since.clone());
                self.history_cpu_note = data.get().and_then(|s| s.cpu_note.clone());
                self.history = Some(match data {
                    // 沒有說原因的不完整才整頁蓋掉；有原因的照樣列出查到的。
                    Reading::Value(sample) if !sample.complete && sample.note.is_none() => {
                        Reading::Incomplete
                    }
                    data => data.map(|sample| sample.items),
                });
            }
            ListData::Startup(data) => self.startup = Some(data),
            ListData::Users(data) => {
                if let Reading::Value(users) = &data {
                    let alive: HashSet<_> =
                        users.iter().map(|u| (u.session, u.name.clone())).collect();
                    self.open_users.retain(|id| alive.contains(id));
                }
                self.users = Some(data);
            }
            ListData::Services(data) => self.services = Some(data),
            ListData::Connections(data) => self.connections = Some(data),
        }
    }
}

fn items<T>(data: &Option<Reading<Vec<T>>>) -> &[T] {
    data.as_ref()
        .and_then(Reading::get)
        .map_or(&[], Vec::as_slice)
}

pub(super) enum DataStatus {
    Loading,
    Unavailable(&'static str),
    ConnectionFailed(u32),
    /// 查到了、但一列都沒有：測試用的識別與畫面文字。
    Empty(&'static str, &'static str),
}

fn connection_status(data: &Option<Reading<ConnectionList>>) -> Option<DataStatus> {
    match data {
        Some(Reading::Value(ConnectionList {
            table_error: Some(code),
            ..
        })) => Some(DataStatus::ConnectionFailed(*code)),
        Some(Reading::Incomplete) => Some(DataStatus::Unavailable(t!(app::lists::table_failed))),
        Some(Reading::Value(sample)) if sample.items.is_empty() => Some(if sample.complete {
            DataStatus::Empty("connections-empty", t!(app::lists::no_connections))
        } else {
            DataStatus::Unavailable(t!(app::lists::partial_tables))
        }),
        _ => status(data),
    }
}

fn status<T>(data: &Option<Reading<T>>) -> Option<DataStatus> {
    match data {
        None => Some(DataStatus::Loading),
        Some(Reading::Loading) => Some(DataStatus::Loading),
        Some(data) => data.reason().map(DataStatus::Unavailable),
    }
}

#[derive(Clone, Copy, Default)]
enum OrderValue {
    #[default]
    Text,
    Unsigned(u128),
    Float(f64),
    Missing,
}

#[derive(Default)]
struct ListCell {
    display: CellData,
    order: OrderValue,
}

impl ListCell {
    fn compare(&self, other: &Self, descending: bool) -> Ordering {
        let order = match (self.order, other.order) {
            (OrderValue::Missing, OrderValue::Missing) => Ordering::Equal,
            (OrderValue::Missing, _) => return Ordering::Greater,
            (_, OrderValue::Missing) => return Ordering::Less,
            (OrderValue::Unsigned(a), OrderValue::Unsigned(b)) => a.cmp(&b),
            (OrderValue::Float(a), OrderValue::Float(b)) => a.total_cmp(&b),
            _ => tm_core::rows::compare_text(&self.display.text, &other.display.text),
        };
        if descending { order.reverse() } else { order }
    }
}

struct ListRow {
    key: RowKey,
    cells: Vec<ListCell>,
    icon: Option<Reading<Arc<IconImage>>>,
    expander: Option<bool>,
    children: Vec<ListRow>,
    child: bool,
}

impl ListRow {
    fn new(key: RowKey, cells: Vec<ListCell>) -> Self {
        Self {
            key,
            cells,
            icon: None,
            expander: None,
            children: Vec::new(),
            child: false,
        }
    }

    fn with_icon(mut self, icon: &Reading<Arc<IconImage>>) -> Self {
        self.icon = Some(icon.clone());
        self
    }

    fn matches(&self, query: &tm_core::search::Query) -> bool {
        let texts: Vec<&str> = self.cells.iter().map(|c| c.display.text.as_ref()).collect();
        query.matches_texts(&texts)
    }
}

/// （代號, 標題, 寬, 是否數字, 預設顯示）
type Spec = (&'static str, &'static str, f32, bool, bool);

fn specs(page: Page) -> Vec<Spec> {
    match page {
        Page::AppHistory => vec![
            ("name", t!(app::lists::name), 300., false, true),
            ("cputime", t!(app::lists::cpu_time), 110., true, true),
            ("network", t!(app::lists::network), 100., true, true),
            ("metered", t!(app::lists::metered), 130., true, true),
            ("nonmetered", t!(app::lists::non_metered), 140., true, false),
            ("notify", t!(app::lists::notifications), 100., true, true),
            ("download", t!(app::lists::download), 100., true, false),
            ("upload", t!(app::lists::upload), 100., true, false),
        ],
        Page::Startup => vec![
            ("name", t!(app::lists::name), 240., false, true),
            ("publisher", t!(app::lists::publisher), 180., false, true),
            ("signature", t!(app::lists::signature), 90., false, false),
            ("state", t!(app::lists::status), 90., false, true),
            ("impact", t!(app::lists::impact), 100., false, true),
            ("kind", t!(app::lists::kind), 100., false, false),
            ("disk", t!(app::lists::startup_disk), 140., true, false),
            ("cpu", t!(app::lists::startup_cpu), 120., true, false),
            ("running", t!(app::lists::running), 100., false, true),
            (
                "disabled",
                t!(app::lists::disabled_since),
                170.,
                false,
                false,
            ),
            ("cmdline", t!(app::lists::command_line), 360., false, false),
        ],
        Page::Users => vec![
            ("name", t!(app::lists::user), 260., false, true),
            ("id", t!(app::lists::id), 72., true, false),
            ("session", t!(app::lists::session), 100., false, false),
            ("client", t!(app::lists::client), 120., false, false),
            ("status", t!(app::lists::status), 90., false, true),
            ("cpu", "CPU", 80., true, true),
            ("memory", t!(app::lists::memory), 120., true, true),
            ("disk", t!(app::lists::disk), 100., true, true),
            ("network", t!(app::lists::network), 100., true, true),
            ("gpu", "GPU", 72., true, true),
            ("gpuengine", t!(app::lists::gpu_engine), 156., false, false),
            ("npu", "NPU", 72., true, true),
            ("npuengine", t!(app::lists::npu_engine), 156., false, false),
        ],
        Page::Services => vec![
            ("name", t!(app::lists::name), 200., false, true),
            ("pid", "PID", 80., true, true),
            (
                "description",
                t!(app::lists::description),
                340.,
                false,
                true,
            ),
            ("status", t!(app::lists::status), 90., false, true),
            ("group", t!(app::lists::group), 240., false, true),
        ],
        Page::Connections => vec![
            ("name", t!(app::lists::process), 240., false, true),
            ("pid", "PID", 72., true, true),
            ("protocol", t!(app::lists::protocol), 90., false, true),
            ("local", t!(app::lists::local_address), 140., false, true),
            ("port", t!(app::lists::local_port), 100., true, true),
            ("remote", t!(app::lists::remote_address), 160., false, true),
            ("rport", t!(app::lists::remote_port), 100., true, true),
            ("status", t!(app::lists::status), 90., false, true),
        ],
        _ => vec![
            ("name", t!(app::lists::name), 280., false, true),
            ("pid", "PID", 72., true, true),
            ("memory", t!(app::lists::memory), 120., true, true),
            ("gpu", "GPU", 72., true, true),
            ("gpumemory", t!(app::lists::gpu_memory), 120., true, true),
            ("npu", "NPU", 72., true, true),
            ("ports", t!(app::lists::ports), 260., false, true),
        ],
    }
}

pub(super) fn columns(page: Page) -> Vec<Column> {
    specs(page)
        .iter()
        .map(|&(id, title, width, numeric, shown)| Column {
            tip: match page {
                Page::AppHistory => history_tip(id),
                Page::Users if id == "disk" => Some(columns_of::disk_tip()),
                _ => None,
            },
            ..Column::new(
                id,
                title,
                columns_of::fit_width(title, width),
                numeric,
                shown,
            )
        })
        .collect()
}

fn history_tip(id: &str) -> Option<&'static str> {
    Some(match id {
        "cputime" => t!(app::lists::tip_cpu_time),
        "network" => t!(app::lists::tip_network),
        "metered" => t!(app::lists::tip_metered),
        "nonmetered" => t!(app::lists::tip_non_metered),
        "notify" => t!(app::lists::tip_notify),
        "download" => t!(app::lists::tip_download),
        "upload" => t!(app::lists::tip_upload),
        _ => return None,
    })
}

/// 併成一列的三種：名稱固定。
fn history_bucket(kind: HistoryKind) -> Option<&'static str> {
    match kind {
        HistoryKind::Uninstalled => Some(t!(app::lists::bucket_uninstalled)),
        HistoryKind::Remote => Some(t!(app::lists::bucket_remote)),
        HistoryKind::System => Some(t!(app::lists::bucket_system)),
        HistoryKind::Package | HistoryKind::Program => None,
    }
}

/// 跟自己記的 CPU 時間比對用的代號。
fn record_id(item: &AppHistory) -> &str {
    match item.kind {
        HistoryKind::Program if item.path.contains(':') => &item.path,
        _ => &item.attribution_id,
    }
}

/// 命令列開頭的執行檔完整路徑。
fn program_path(command: &str) -> Option<Text> {
    let command = command.trim();
    let path = match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => {
            let end = command.to_ascii_lowercase().find(".exe")? + 4;
            &command[..end]
        }
    };
    path.get(1..3)
        .is_some_and(|s| s == ":\\")
        .then(|| path.into())
}

fn history_cells(name: String, of: &[&AppHistory]) -> Vec<ListCell> {
    type Get = fn(&AppHistory) -> Reading<u64>;
    let total = |f: Get| sum_known(of.iter().map(|h| f(h)));
    let size = |f: Get| integer(total(f), |v| format::bytes(*v));
    vec![
        plain(name),
        integer(total(|h| h.cpu_seconds), |v| format::duration(*v)),
        size(|h| h.network_bytes),
        size(|h| h.metered_bytes),
        size(|h| h.non_metered_bytes),
        size(|h| h.notification_bytes),
        size(|h| h.download_bytes),
        size(|h| h.upload_bytes),
    ]
}

fn cell<T>(reading: &Reading<T>, format: impl FnOnce(&T) -> String) -> ListCell {
    ListCell {
        display: CellData {
            text: reading.text(format).into(),
            missing: reading.reason(),
            ..CellData::default()
        },
        order: if reading.get().is_some() {
            OrderValue::Text
        } else {
            OrderValue::Missing
        },
    }
}

fn plain(text: impl Into<SharedString>) -> ListCell {
    ListCell {
        display: CellData::text(text),
        ..ListCell::default()
    }
}

fn integer<T: Copy + Into<u128>>(
    reading: Reading<T>,
    format: impl FnOnce(&T) -> String,
) -> ListCell {
    ListCell {
        order: reading
            .get()
            .map_or(OrderValue::Missing, |&raw| OrderValue::Unsigned(raw.into())),
        ..cell(&reading, format)
    }
}

fn id<T: Copy + Into<u128> + ToString>(value: Option<T>) -> ListCell {
    value.map_or_else(
        || ListCell {
            order: OrderValue::Missing,
            ..ListCell::default()
        },
        |value| integer(Reading::Value(value), ToString::to_string),
    )
}

fn float(reading: Reading<f64>, format: impl FnOnce(&f64) -> String) -> ListCell {
    ListCell {
        order: reading
            .get()
            .map_or(OrderValue::Missing, |&raw| OrderValue::Float(raw)),
        ..cell(&reading, format)
    }
}

fn resource(
    reading: Reading<u128>,
    scale: Option<Reading<f64>>,
    format: impl FnOnce(&f64) -> String,
) -> ListCell {
    let mut result = integer(reading, |&raw| format(&(raw as f64)));
    if let Some(scale) = scale {
        result.display = cell(
            &super::columns::resource_percent(reading.map(|raw| raw as f64), scale),
            |v| format::percent(*v),
        )
        .display;
    }
    result
}

/// 網路那一格：百分比用不含本機迴路的量算。
fn network(
    reading: Reading<u128>,
    external: Reading<u128>,
    scale: Option<Reading<f64>>,
) -> ListCell {
    let mut result = integer(reading, |&raw| format::network_rate(raw as f64));
    if let Some(scale) = scale {
        let (share, why) = columns_of::network_share(
            reading.map(|raw| raw as f64),
            external.map(|raw| raw as f64),
            scale,
        );
        result.display = cell(&share, |v| format::percent(*v)).display;
        result.display.missing = why;
        // 排序跟顯示用同一個量；算不出百分比的歸在沒有值那一群。
        result.order = match (reading, external) {
            (Reading::Value(_), Reading::Value(raw)) => OrderValue::Unsigned(raw),
            _ => OrderValue::Missing,
        };
    }
    result
}

/// 一列或一組本地 AI 程序；`key` 只有合成列要給。
fn ai_row(name: String, of: &[&Process], key: Option<RowKey>) -> ListRow {
    let bytes = |f: fn(&Process) -> Reading<u64>| sum_known(of.iter().map(|p| f(p)));
    let memory = |r| integer(r, |v| format::megabytes(*v as f64));
    let share = |field| {
        float(rows::combined(of.iter().copied(), field), |v| {
            format::percent(*v)
        })
    };
    let mut ports: Vec<u16> = of.iter().flat_map(|p| p.ports.iter().copied()).collect();
    ports.sort_unstable();
    ports.dedup();
    let ports = ports
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(t!(app::lists::port_separator));
    let mut listed = plain(ports.clone());
    // 欄寬放不下時停上去看全部。
    listed.display.note = (!ports.is_empty()).then(|| ports.into());
    let pid = match of {
        [p] => id(Some(p.key.pid)),
        _ => id(None::<u32>),
    };
    let key = key.unwrap_or_else(|| RowKey::Process(of[0].key));
    ListRow::new(
        key,
        vec![
            plain(name),
            pid,
            memory(bytes(|p| p.memory)),
            share(Field::Gpu),
            memory(sum_known(of.iter().flat_map(|p| {
                [p.counters.gpu_dedicated, p.counters.gpu_shared]
            }))),
            share(Field::Npu),
            listed,
        ],
    )
    .with_icon(&of[0].info.icon)
}

const AI_IMAGES: [&str; 5] = [
    "llama-server.exe",
    "ollama.exe",
    "LM Studio.exe",
    "python.exe",
    "vllm.exe",
];

/// `one`：這一列就是一個程序時給它，引擎欄才寫得出來。
fn usage(of: &[&Process], one: Option<&Process>, scales: ResourceScales) -> Vec<ListCell> {
    let engine = |f: fn(&Process) -> &Reading<Text>| match one {
        Some(p) => cell(f(p), ToString::to_string),
        None => cell(&Reading::<Text>::Unsupported, ToString::to_string),
    };
    let share = |field| rows::combined(of.iter().copied(), field);
    let total = |f: fn(&Process) -> Reading<f64>| sum(of.iter().map(|p| f(p)));
    let total_bytes =
        |f: fn(&Process) -> Reading<u64>| sum_known(of.iter().map(|p| f(p).map(u128::from)));
    let percent = |v: &f64| format::percent(*v);
    vec![
        float(total(|p| p.cpu.map(f64::from)), percent),
        resource(total_bytes(|p| p.memory), scales.memory, |v| {
            format::megabytes(*v)
        }),
        resource(total_bytes(|p| p.disk), scales.disk, |v| {
            format::disk_rate(*v)
        }),
        network(
            total_bytes(|p| p.network),
            total_bytes(|p| p.counters.network_external),
            scales.network,
        ),
        float(share(Field::Gpu), percent),
        engine(|p| &p.gpu_engine),
        float(share(Field::Npu), percent),
        engine(|p| &p.npu_engine),
    ]
}

impl Main {
    pub(super) fn toggle_user(&mut self, session: u32, name: Text) {
        let key = (session, name);
        if !self.lists.open_users.remove(&key) {
            self.lists.open_users.insert(key);
        }
    }

    fn user_row(&self, user: &User, scales: ResourceScales) -> Option<ListRow> {
        let mine: Vec<&Process> = self
            .snapshot
            .processes
            .iter()
            .filter(|p| p.info.traits.session_id == Reading::Value(user.session))
            .collect();
        let shown = if self.settings.full_account_name {
            user.full_name.get().unwrap_or(&user.name)
        } else {
            &user.name
        };
        let key = (user.session, user.name.clone());
        let mut cells = vec![
            plain(format!("{shown} ({})", mine.len())),
            id(Some(user.session)),
            cell(&user.session_name, ToString::to_string),
            cell(&user.client_name, ToString::to_string),
            plain(user.status.to_string()),
        ];
        cells.extend(usage(&mine, None, scales));
        let mut row = ListRow::new(RowKey::User(key.0, key.1.clone()), cells);
        let searching = !self.query.is_empty();
        let user_matches = row.matches(&self.query);
        let open = searching || self.lists.open_users.contains(&key);
        if open {
            row.children = mine
                .iter()
                .filter(|p| !searching || user_matches || self.query.matches(p))
                .map(|p| {
                    let mut cells = vec![plain(p.info.display_name().into_owned())];
                    cells.resize_with(5, ListCell::default);
                    cells.extend(usage(&[p], Some(p), scales));
                    let mut child =
                        ListRow::new(RowKey::Process(p.key), cells).with_icon(&p.info.icon);
                    child.child = true;
                    child
                })
                .collect();
        }
        row.expander = (!mine.is_empty()).then_some(open);
        (!searching || user_matches || !row.children.is_empty()).then_some(row)
    }

    /// 有展開的啟動項目時，子列要跟著程序清單走。
    pub(super) fn startup_open(&self) -> bool {
        !self.lists.open_startup.is_empty()
    }

    pub(super) fn toggle_startup(&mut self, source: Text, name: Text) {
        let key = (source, name);
        if !self.lists.open_startup.remove(&key) {
            self.lists.open_startup.insert(key);
        }
    }

    /// 這個啟動項目現在開著的程序：路徑相同，或屬於同一個套件。
    fn startup_processes(&self, item: &StartupItem) -> Vec<&Process> {
        if !item.running {
            return Vec::new();
        }
        let path = item
            .command_line
            .get()
            .and_then(|c| program_path(c))
            .map(|p| p.to_lowercase());
        self.snapshot
            .processes
            .iter()
            .filter(|p| {
                let same_path = path.as_deref().is_some_and(|path| {
                    p.info.path.get().is_some_and(|p| p.to_lowercase() == path)
                });
                // 套件完整名稱是「名稱_版本_架構__發行者」，家族名稱是「名稱_發行者」。
                let same_package = matches!(&item.source, StartupSource::Packaged { family, .. }
                if family.rsplit_once('_').is_some_and(|(name, publisher)| {
                    p.info.traits.package_name.get().is_some_and(|full| {
                        full.strip_prefix(name).is_some_and(|rest| rest.starts_with('_'))
                            && full.ends_with(publisher)
                    })
                }));
                same_path || same_package
            })
            .collect()
    }

    pub(super) fn toggle_history(&mut self, name: Text) {
        if !self.lists.open_history.remove(&name) {
            self.lists.open_history.insert(name);
        }
    }

    /// 查到的歷程；沒有系統紀錄時 CPU 時間用自己記的，只有 CPU 用量的也列出來。
    fn history_items(&self) -> Vec<AppHistory> {
        let mut found: Vec<AppHistory> = items(&self.lists.history).to_vec();
        if self.demo || self.lists.history_cpu_since.is_some() {
            return found;
        }
        let mut seen = HashSet::new();
        for item in &mut found {
            let id = record_id(item);
            seen.insert(tm_core::elevated::app_key(id));
            if item.cpu_seconds.get().is_none()
                && let Some(seconds) = self.cpu.record().seconds(id)
            {
                item.cpu_seconds = Reading::Value(seconds);
            }
        }
        for (key, app) in &self.cpu.record().apps {
            if app.seconds == 0 || seen.contains(key) {
                continue;
            }
            let program = app.path.contains('\\');
            found.push(AppHistory {
                attribution_id: app.path.as_str().into(),
                name: app.name.as_str().into(),
                cpu_seconds: Reading::Value(app.seconds),
                network_bytes: Reading::Unsupported,
                metered_bytes: Reading::Unsupported,
                non_metered_bytes: Reading::Unsupported,
                notification_bytes: Reading::Unsupported,
                download_bytes: Reading::Unsupported,
                upload_bytes: Reading::Unsupported,
                icon: Reading::Unsupported,
                kind: if program {
                    HistoryKind::Program
                } else {
                    HistoryKind::Package
                },
                path: app.path.as_str().into(),
            });
        }
        found
    }

    /// 同名的併成一列、展開看各個路徑；沒開「所有處理程序」只列市集應用程式。
    fn history_rows(&self) -> Vec<ListRow> {
        let mut groups: Vec<(String, Vec<&AppHistory>)> = Vec::new();
        let mut index = HashMap::new();
        let all = self.history_items();
        for item in &all {
            if !self.settings.all_history && item.kind != HistoryKind::Package {
                continue;
            }
            let bucket = history_bucket(item.kind);
            let name = bucket.map_or_else(|| item.name.to_string(), str::to_owned);
            let at = *index
                .entry((bucket.is_some(), name.to_lowercase()))
                .or_insert_with(|| {
                    groups.push((name, Vec::new()));
                    groups.len() - 1
                });
            groups[at].1.push(item);
        }
        let searching = !self.query.is_empty();
        groups
            .into_iter()
            .filter_map(|(name, members)| {
                let bucket = members.iter().any(|h| history_bucket(h.kind).is_some());
                if members.len() == 1 && !bucket {
                    let item = members[0];
                    let row = ListRow::new(
                        RowKey::History(item.attribution_id.clone()),
                        history_cells(name, &members),
                    )
                    .with_icon(&item.icon);
                    return (!searching || row.matches(&self.query)).then_some(row);
                }
                let text: Text = name.as_str().into();
                let mut row = ListRow::new(
                    RowKey::HistoryGroup(text.clone()),
                    history_cells(name, &members),
                );
                row.icon = Some(if bucket {
                    Reading::Unsupported
                } else {
                    members[0].icon.clone()
                });
                let matched = !searching || row.matches(&self.query);
                let children: Vec<ListRow> = members
                    .iter()
                    .map(|&item| {
                        let shown = if bucket && item.kind != HistoryKind::Uninstalled {
                            item.name.to_string()
                        } else {
                            item.path.to_string()
                        };
                        let mut child = ListRow::new(
                            RowKey::History(item.attribution_id.clone()),
                            history_cells(shown, &[item]),
                        )
                        .with_icon(&item.icon);
                        child.child = true;
                        child
                    })
                    .filter(|child| matched || child.matches(&self.query))
                    .collect();
                if !matched && children.is_empty() {
                    return None;
                }
                let open = searching || self.lists.open_history.contains(&text);
                row.expander = Some(open);
                if open {
                    row.children = children;
                }
                Some(row)
            })
            .collect()
    }

    /// 清單上選到的那一個歷程項目（併成一列的不算）。
    pub(super) fn picked_history(&self, cx: &App) -> Option<AppHistory> {
        let RowKey::History(id) = self.picked_key(cx)? else {
            return None;
        };
        self.history_items()
            .into_iter()
            .find(|h| h.attribution_id == id)
    }

    fn startup_items(&self) -> &[StartupItem] {
        self.lists
            .startup
            .as_ref()
            .and_then(Reading::get)
            .map_or(&[][..], |sample| sample.items.as_slice())
    }

    pub(super) fn picked_startup_item(&self, cx: &App) -> Option<&StartupItem> {
        let RowKey::Startup(source, name) = self.picked_key(cx)? else {
            return None;
        };
        self.startup_items()
            .iter()
            .find(|s| s.source.key() == source && s.name == name)
    }

    /// 啟動頁游標那一項：（名稱, 可開啟的路徑）。
    pub(super) fn picked_startup(&self, cx: &App) -> Option<(Text, Option<Text>)> {
        let item = self.picked_startup_item(cx)?;
        Some((
            item.name.clone(),
            item.command_line.get().and_then(|c| program_path(c)),
        ))
    }

    /// 服務清單裡的這一個。
    pub(super) fn service(&self, name: &Text) -> Option<Service> {
        items(&self.lists.services)
            .iter()
            .find(|s| s.name == *name)
            .cloned()
    }

    /// 這個程序的第一個服務（清單讀到了才有）。
    pub(super) fn service_of(&self, key: ProcessKey) -> Option<Text> {
        items(&self.lists.services)
            .iter()
            .find(|s| s.process_key == Some(key))
            .map(|s| s.name.clone())
    }

    fn list_rows(&self) -> Vec<ListRow> {
        match self.page {
            Page::AppHistory => self.history_rows(),
            Page::Startup => self
                .startup_items()
                .iter()
                .map(|s| {
                    let mut date = cell(&s.disabled_at, ToString::to_string);
                    date.order = s
                        .disabled_at_ms
                        .get()
                        .map_or(OrderValue::Missing, |&v| OrderValue::Unsigned(v.into()));
                    let mut impact = cell(&s.impact, |level| level.label().to_owned());
                    if s.impact == Reading::Value(StartupImpact::NotMeasured) {
                        impact.display.note = Some(t!(app::lists::not_measured).into());
                    }
                    impact.order = s.impact.get().map_or(OrderValue::Missing, |&level| {
                        OrderValue::Unsigned(u128::from(level as u8))
                    });
                    let cells = vec![
                        plain(s.name.to_string()),
                        {
                            let mut publisher = cell(&s.publisher, ToString::to_string);
                            publisher.display.check =
                                s.signature == Reading::Value(tm_core::Signature::Verified);
                            publisher
                        },
                        cell(&s.signature, |s| s.label().to_owned()),
                        plain(if s.enabled {
                            t!(app::lists::enabled)
                        } else {
                            t!(app::lists::disabled)
                        }),
                        impact,
                        plain(s.kind.to_string()),
                        integer(s.disk_bytes, |v| format::bytes(*v)),
                        integer(s.cpu_ms, |v| format!("{v} ms")),
                        plain(if s.running { t!(app::lists::yes) } else { "" }),
                        date,
                        cell(&s.command_line, ToString::to_string),
                    ];
                    let mut row =
                        ListRow::new(RowKey::Startup(s.source.key(), s.name.clone()), cells)
                            .with_icon(&s.icon);
                    let running = self.startup_processes(s);
                    if !running.is_empty() {
                        let open = self
                            .lists
                            .open_startup
                            .contains(&(s.source.key(), s.name.clone()));
                        row.expander = Some(open);
                        if open {
                            row.children = running
                                .into_iter()
                                .map(|p| {
                                    let mut cells = vec![plain(p.info.display_name().into_owned())];
                                    cells.resize_with(10, ListCell::default);
                                    let mut child = ListRow::new(RowKey::Process(p.key), cells)
                                        .with_icon(&p.info.icon);
                                    child.child = true;
                                    child
                                })
                                .collect();
                        }
                    }
                    row
                })
                .collect(),
            Page::Users => {
                let scales = ResourceScales::new(&self.snapshot, &self.settings);
                items(&self.lists.users)
                    .iter()
                    .filter_map(|u| self.user_row(u, scales))
                    .collect()
            }
            Page::Services => items(&self.lists.services)
                .iter()
                .map(|s| {
                    ListRow::new(
                        RowKey::Service(s.name.clone()),
                        vec![
                            plain(s.name.to_string()),
                            id(s.pid),
                            plain(s.description.to_string()),
                            plain(s.state.label()),
                            plain(s.group.to_string()),
                        ],
                    )
                })
                .collect(),
            Page::Connections => self
                .lists
                .connections
                .as_ref()
                .and_then(Reading::get)
                .map_or(&[][..], |sample| sample.items.as_slice())
                .iter()
                .map(|entry| {
                    let c = &entry.socket;
                    ListRow::new(
                        RowKey::Connection(Box::new(crate::ui::table::ConnectionKey::new(c))),
                        vec![
                            plain(entry.name.clone().unwrap_or_else(|| {
                                // PID 0 沒有擁有者（TIME_WAIT），不把「0」當名稱。
                                if c.pid == 0 {
                                    "—".into()
                                } else {
                                    t!(app::lists::unknown_owner).into()
                                }
                            })),
                            id(Some(c.pid)),
                            plain(c.protocol.to_string()),
                            plain(c.local_address.to_string()),
                            id(Some(c.local_port)),
                            plain(
                                c.remote
                                    .as_ref()
                                    .map_or_else(String::new, |r| r.0.to_string()),
                            ),
                            id(c.remote.as_ref().map(|r| r.1)),
                            plain(c.state.to_string()),
                        ],
                    )
                })
                .collect(),
            _ => self.ai_rows(),
        }
    }

    /// 本地 AI：同一個執行檔的多個行程收成一列可展開。
    fn ai_rows(&self) -> Vec<ListRow> {
        let mut ai: Vec<&Process> = self
            .snapshot
            .processes
            .iter()
            .filter(|p| {
                AI_IMAGES.contains(&&*p.info.image) || p.npu.get().is_some_and(|v| *v > 0.0)
            })
            .collect();
        ai.sort_by_key(|p| std::cmp::Reverse(p.memory.get().copied()));
        let mut groups: Vec<(String, Vec<&Process>)> = Vec::new();
        for p in ai {
            let image = p.info.image.to_lowercase();
            match groups.iter_mut().find(|g| g.0 == image) {
                Some(group) => group.1.push(p),
                None => groups.push((image, vec![p])),
            }
        }
        let searching = !self.query.is_empty();
        groups
            .into_iter()
            .filter_map(|(image, members)| {
                if let [p] = members[..] {
                    let row = ai_row(p.info.display_name().into_owned(), &members, None);
                    return (!searching || self.query.matches(p) || row.matches(&self.query))
                        .then_some(row);
                }
                let name = format!("{} ({})", members[0].info.display_name(), members.len());
                let key: Text = image.into();
                let mut row = ai_row(name, &members, Some(RowKey::Image(key.clone())));
                let matched = !searching || row.matches(&self.query);
                let children: Vec<ListRow> = members
                    .iter()
                    .filter(|p| matched || self.query.matches(p))
                    .map(|&p| {
                        let mut child = ai_row(p.info.display_name().into_owned(), &[p], None);
                        child.child = true;
                        child
                    })
                    .collect();
                if !matched && children.is_empty() {
                    return None;
                }
                let open = searching || self.lists.open_ai.contains(&key);
                row.expander = Some(open);
                if open {
                    row.children = children;
                }
                Some(row)
            })
            .collect()
    }

    pub(super) fn toggle_ai(&mut self, name: Text) {
        if !self.lists.open_ai.remove(&name) {
            self.lists.open_ai.insert(name);
        }
    }

    pub(super) fn refresh_list(&mut self, cx: &mut Context<Self>) {
        let Some(table) = self.table() else {
            return;
        };
        let columns = specs(self.page);
        let mut rows = self.list_rows();
        // 使用者與歷程自己處理搜尋（子列也要能被找到）。
        let nested = matches!(self.page, Page::Users | Page::AppHistory | Page::LocalAi);
        let filtered_keys: HashSet<_> = if !self.query.is_empty() && !nested {
            rows.iter().map(|row| row.key.clone()).collect()
        } else {
            HashSet::new()
        };
        if !self.query.is_empty() && !nested {
            rows.retain(|row| row.matches(&self.query));
        }
        let (sort, hovered, shown) = {
            let table = table.read(cx);
            let shown: HashMap<RowKey, usize> = table
                .rows
                .iter()
                .enumerate()
                .map(|(i, row)| (row.key.clone(), i))
                .collect();
            (table.sort, table.hovered, shown)
        };
        if let Some((id, descending)) = sort
            && let Some(at) = columns.iter().position(|c| c.0 == id)
        {
            let compare = |a: &ListRow, b: &ListRow| a.cells[at].compare(&b.cells[at], descending);
            rows.sort_by(compare);
            for row in &mut rows {
                row.children.sort_by(compare);
            }
        }
        // 滑鼠停在清單上時照畫面現在的順序，新的排最後。
        if hovered {
            let at = |row: &ListRow| shown.get(&row.key).copied().unwrap_or(usize::MAX);
            rows.sort_by_key(at);
            for row in &mut rows {
                row.children.sort_by_key(at);
            }
        }
        let rows: Vec<ListRow> = rows
            .into_iter()
            .flat_map(|mut row| {
                let children = std::mem::take(&mut row.children);
                std::iter::once(row).chain(children)
            })
            .collect();
        let metas = rows
            .iter()
            .map(|row| RowMeta {
                key: row.key.clone(),
                depth: u16::from(row.child),
                expander: row.expander,
                group: false,
                icon: row.icon.as_ref().map(|_| IconName::AppWindow),
                image: row.icon.as_ref().and_then(|icon| self.icons.get(icon)),
            })
            .collect();
        let cells = Rc::new(rows);
        table.update(cx, |table, cx| {
            table.set_data(
                metas,
                Rc::new(move |row, column| {
                    let at = columns.iter().position(|c| c.0 == column);
                    at.and_then(|at| cells.get(row).and_then(|r| r.cells.get(at)))
                        .map(|c| c.display.clone())
                        .unwrap_or_default()
                }),
                |key| {
                    filtered_keys.contains(key)
                        || self.hidden_user_row_alive(key)
                        || self.hidden_history_row_alive(key)
                        || (matches!(self.page, Page::LocalAi | Page::Startup)
                            && columns_of::process_row_alive(&self.snapshot, key))
                },
                cx,
            );
        });
    }

    fn hidden_user_row_alive(&self, key: &RowKey) -> bool {
        if self.page != Page::Users {
            return false;
        }
        let users = items(&self.lists.users);
        match key {
            RowKey::User(session, name) => users
                .iter()
                .any(|u| u.session == *session && u.name == *name),
            RowKey::Process(key) => self
                .snapshot
                .processes
                .iter()
                .find(|p| p.key == *key)
                .is_some_and(|p| {
                    users
                        .iter()
                        .any(|u| p.info.traits.session_id == Reading::Value(u.session))
                }),
            _ => false,
        }
    }

    /// 收起來或被搜尋藏掉的歷程列還在：保留選取。
    fn hidden_history_row_alive(&self, key: &RowKey) -> bool {
        if self.page != Page::AppHistory {
            return false;
        }
        let history = items(&self.lists.history);
        match key {
            RowKey::History(id) => history.iter().any(|h| h.attribution_id == *id),
            RowKey::HistoryGroup(name) => history.iter().any(|h| {
                history_bucket(h.kind).unwrap_or(&h.name).to_lowercase() == name.to_lowercase()
            }),
            _ => false,
        }
    }

    pub(super) fn data_status(&self) -> Option<DataStatus> {
        fn or_empty<T>(
            data: &Option<Reading<Vec<T>>>,
            id: &'static str,
            text: &'static str,
        ) -> Option<DataStatus> {
            status(data).or_else(|| {
                items(data)
                    .is_empty()
                    .then_some(DataStatus::Empty(id, text))
            })
        }
        match self.page {
            // 沒有網路紀錄時，自己記的 CPU 時間照樣要看得到。
            Page::AppHistory if !self.history_items().is_empty() => None,
            Page::AppHistory => or_empty(
                &self.lists.history,
                "history-empty",
                t!(app::lists::no_data),
            ),
            Page::Startup => status(&self.lists.startup).or_else(|| {
                let data = self.lists.startup.as_ref()?.get()?;
                (data.complete && data.items.is_empty()).then_some(DataStatus::Empty(
                    "startup-empty",
                    t!(app::lists::no_startup),
                ))
            }),
            Page::Users => status(&self.lists.users),
            Page::Services => status(&self.lists.services),
            Page::Connections => connection_status(&self.lists.connections),
            Page::Processes | Page::Details | Page::LocalAi | Page::Performance
                if self.samples == 0 =>
            {
                Some(DataStatus::Loading)
            }
            Page::Processes if self.ai_only && self.snapshot.ai_left.is_empty() => {
                Some(DataStatus::Empty("ai-left-empty", t!(app::ai_left::empty)))
            }
            _ => None,
        }
    }

    /// 清單上方的一行說明或摘要卡。
    pub(super) fn list_header(&self, colors: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let note = |text: SharedString| {
            Some(
                div()
                    .mx(px(theme::ROW_INSET))
                    .my(px(theme::ROW_INSET))
                    .px(px(12.))
                    .py(px(6.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .text_size(px(SMALL))
                    .text_color(colors.muted)
                    .rounded(px(theme::ITEM_RADIUS))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.card)
                    .child(div().flex_1().min_w_0().child(text)),
            )
        };
        // 要系統管理員權限的那一份資料：按了才提權。
        let load = |label: &'static str, cx: &mut Context<Self>| {
            popup::button("load-elevated", label, false, colors)
                .h(px(24.))
                .flex_shrink_0()
                .test_support()
                .on_click(cx.listener(|m, _, w, cx| {
                    if let Some(command) = m.button_command("load-elevated", cx) {
                        m.run(command, w, cx);
                    }
                }))
        };
        match self.page {
            Page::Processes if self.ai_only => note(self.ai_left_summary().into()).map(|row| {
                row.child(
                    popup::button("ai-left-back", t!(app::ai_left::back), false, colors)
                        .h(px(24.))
                        .flex_shrink_0()
                        .test_support()
                        .on_click(
                            cx.listener(|m, _, w, cx| m.run(super::Command::AiLeft(false), w, cx)),
                        ),
                )
            }),
            Page::AppHistory => {
                let mut text = match &self.lists.history_since {
                    Some(since) => t!(app::lists::network_since(since)),
                    None if self.demo => t!(app::lists::fake_data).to_owned(),
                    None => String::new(),
                };
                if let Some(why) = &self.lists.history_note {
                    tm_core::i18n::append(&mut text, why);
                }
                if let Some(why) = self.lists.history.as_ref().and_then(Reading::reason) {
                    tm_core::i18n::append(&mut text, &t!(app::lists::network_failed(why)));
                }
                if let Some(since) = &self.lists.history_cpu_since {
                    // 重查失敗或逾時：原因接在起始日後面。
                    let why = self.lists.history_cpu_note.as_deref().unwrap_or_default();
                    tm_core::i18n::append(
                        &mut text,
                        &t!(app::lists::cpu_since_windows(since, why)),
                    );
                } else {
                    if let Some(why) = &self.lists.history_cpu_note {
                        tm_core::i18n::append(&mut text, why);
                    }
                    if let Some(since) = (self.cpu.record().since_ms > 0)
                        .then(|| tm_win::window::local_time(self.cpu.record().since_ms))
                        .flatten()
                    {
                        tm_core::i18n::append(&mut text, &t!(app::lists::cpu_since_own(&since)));
                    }
                }
                if !self.settings.all_history {
                    tm_core::i18n::append(&mut text, t!(app::lists::store_apps_only));
                }
                note(text.into())
            }
            Page::Startup => {
                let bios = self
                    .snapshot
                    .hardware
                    .bios_seconds
                    .text(|s| t!(app::lists::bios_seconds(*s)));
                let incomplete = self
                    .lists
                    .startup
                    .as_ref()
                    .and_then(Reading::get)
                    .is_some_and(|sample| !sample.complete);
                let suffix = if incomplete {
                    t!(app::lists::startup_incomplete)
                } else {
                    ""
                };
                let status = self.backend.elevated_status();
                let impact = match (&status.startup_date, &status.startup_error) {
                    (_, Some(why)) => t!(app::lists::impact_unreadable(why)),
                    (Some(date), None) => t!(app::lists::impact_date(date)),
                    (None, None) => t!(app::lists::impact_needs_admin).to_owned(),
                };
                let bar = note(t!(app::lists::bios_note(&bios, suffix, &impact)).into())?;
                Some(bar.children(
                    (status.startup_date.is_none()).then(|| load(t!(app::lists::read_impact), cx)),
                ))
            }
            Page::Connections
                if self
                    .lists
                    .connections
                    .as_ref()
                    .and_then(Reading::get)
                    .is_some_and(|sample| !sample.complete && sample.table_error.is_none()) =>
            {
                note(t!(app::lists::incomplete).into())
            }
            Page::LocalAi => Some(self.ai_cards(colors)),
            _ => None,
        }
    }

    fn ai_cards(&self, colors: Palette) -> Div {
        let card = |(title, value, detail): (String, String, String)| {
            div()
                .flex_1()
                .min_w(px(180.))
                .p(px(12.))
                .rounded(px(theme::CARD_RADIUS))
                .border_1()
                .border_color(colors.border)
                .bg(colors.card)
                .child(
                    div()
                        .text_size(px(SMALL))
                        .text_color(colors.muted)
                        .child(title),
                )
                .child(div().text_size(px(22.)).line_height(px(30.)).child(value))
                .child(
                    div()
                        .text_size(px(SMALL))
                        .text_color(colors.muted)
                        .child(detail),
                )
        };
        div()
            .flex_shrink_0()
            .flex()
            .flex_wrap()
            .gap(px(10.))
            .p(px(12.))
            .children(ai_card_texts(&self.snapshot).into_iter().map(card))
    }
}

/// 本地 AI 頁上面的摘要卡：（標題, 大字, 小字）。
fn ai_card_texts(snapshot: &Snapshot) -> Vec<(String, String, String)> {
    let perf = &snapshot.perf;
    let total = snapshot.hardware.memory_total;
    let pair = |used: Option<&u64>, all: Option<&u64>| match (used, all) {
        (Some(u), Some(a)) => format!("{} / {}", format::bytes(*u), format::bytes(*a)),
        _ => DASH.to_owned(),
    };
    // 有獨立顯示卡時，系統記憶體就不是跟 GPU 共用的那一塊。
    let discrete = |g: &tm_core::AcceleratorSample| g.integrated == Reading::Value(false);
    let (title, detail) = if perf.gpus.iter().any(discrete) {
        (
            t!(app::lists::card_memory),
            t!(app::lists::card_system_memory),
        )
    } else {
        (
            t!(app::lists::card_unified),
            t!(app::lists::card_shared_with_gpu),
        )
    };
    let mut cards = vec![(
        title.to_owned(),
        pair(perf.memory.in_use.get(), Some(&total)),
        detail.to_owned(),
    )];
    // 每個裝置一張；一個都沒有就留一張空的。
    let mut add = |kind: &str,
                   units: &[tm_core::AcceleratorSample],
                   detail: &dyn Fn(&tm_core::AcceleratorSample) -> String| {
        if units.is_empty() {
            cards.push((kind.to_owned(), DASH.to_owned(), String::new()));
        }
        cards.extend(units.iter().map(|unit| {
            (
                unit.name.to_string(),
                unit.utilization.text(|v| format!("{v:.0}%")),
                detail(unit),
            )
        }));
    };
    add("GPU", &perf.gpus, &|g| {
        let used = if discrete(g) {
            pair(g.dedicated_used.get(), g.dedicated_total.get())
        } else {
            g.dedicated_used.text(|v| format::bytes(*v))
        };
        t!(app::lists::dedicated_memory(&used))
    });
    add("NPU", &perf.npus, &|n| {
        t!(app::lists::shared_memory(
            &n.shared_used.text(|v| format::bytes(*v))
        ))
    });
    cards
}

#[cfg(test)]
mod tests {
    use super::{ConnectionList, ConnectionRow, DataStatus, ai_card_texts, connection_status};
    use std::sync::Arc;
    use tm_core::{Connection, Reading, Snapshot, format};

    #[test]
    fn incomplete_connection_results_have_distinct_messages() {
        let failed = Reading::Value(ConnectionList {
            items: Vec::new(),
            complete: false,
            table_error: Some(5),
        });
        assert!(matches!(
            connection_status(&Some(failed)),
            Some(DataStatus::ConnectionFailed(5))
        ));
        let no_rows = Reading::Value(ConnectionList {
            items: Vec::new(),
            complete: false,
            table_error: None,
        });
        assert!(matches!(
            connection_status(&Some(no_rows)),
            Some(DataStatus::Unavailable(_))
        ));
        let partial = Reading::Value(ConnectionList {
            items: vec![ConnectionRow {
                socket: Connection {
                    protocol: "TCP".into(),
                    local_address: "127.0.0.1".into(),
                    local_port: 1234,
                    remote: None,
                    state: "".into(),
                    pid: 12,
                    process_key: None,
                    container: None,
                },
                name: None,
            }],
            complete: false,
            table_error: None,
        });
        assert!(connection_status(&Some(partial)).is_none());
    }

    fn card(name: &str, integrated: bool) -> tm_core::AcceleratorSample {
        tm_core::AcceleratorSample {
            adapter_id: 0,
            name: name.into(),
            model: "x".into(),
            integrated: Reading::Value(integrated),
            utilization: Reading::Value(10.),
            engines: Vec::new(),
            dedicated_used: Reading::Value(1 << 30),
            dedicated_total: Reading::Value(8 << 30),
            shared_used: Reading::Value(2 << 30),
            shared_total: Reading::Value(16 << 30),
            temperature_c: Reading::Unsupported,
            asleep: false,
            driver_version: Reading::Unsupported,
            directx: Reading::Unsupported,
            location: Reading::Unsupported,
            driver_date: Reading::Unsupported,
            reserved_memory: Reading::Unsupported,
            link: None,
        }
    }

    #[test]
    fn every_gpu_and_npu_gets_its_own_card() {
        let mut snapshot = Snapshot::default();
        Arc::make_mut(&mut snapshot.perf).gpus = vec![card("GPU 0", true)];
        Arc::make_mut(&mut snapshot.perf).npus = vec![card("NPU 0", false)];
        let texts = ai_card_texts(&snapshot);
        let titles: Vec<&str> = texts.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(titles, ["統一記憶體", "GPU 0", "NPU 0"]);
        assert_eq!(texts[0].2, "系統與 GPU 共用");
        assert_eq!(texts[1].2, format!("專屬記憶體 {}", format::bytes(1 << 30)));

        Arc::make_mut(&mut snapshot.perf)
            .gpus
            .push(card("GPU 1", false));
        Arc::make_mut(&mut snapshot.perf)
            .npus
            .push(card("NPU 1", false));
        let texts = ai_card_texts(&snapshot);
        let titles: Vec<&str> = texts.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(titles, ["記憶體", "GPU 0", "GPU 1", "NPU 0", "NPU 1"]);
        assert_eq!(texts[0].2, "系統記憶體");
        assert_eq!(
            texts[2].2,
            format!(
                "專屬記憶體 {} / {}",
                format::bytes(1 << 30),
                format::bytes(8 << 30)
            )
        );
    }

    #[test]
    fn without_any_adapter_the_cards_stay_as_placeholders() {
        let titles: Vec<String> = ai_card_texts(&Snapshot::default())
            .into_iter()
            .map(|c| c.0)
            .collect();
        assert_eq!(titles, ["統一記憶體", "GPU", "NPU"]);
    }
}
