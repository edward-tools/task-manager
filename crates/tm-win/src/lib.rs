//! Windows 的唯讀資料來源。快照只讀取程序計數與已完成的慢查詢；
//! 背景快取用有上限的佇列，程序相關結果以 PID 與建立時間辨識。
#![cfg(all(windows, target_arch = "x86_64"))]

pub mod actions;
pub mod admin;
mod app_history;
pub mod appearance;
mod background;
mod battery;
mod classify;
mod clock;
mod cpu_history;
mod device_sample;
mod disk;
pub mod docker;
pub mod eco_keeper;
pub mod events;
mod files;
mod gpu;
pub mod handoff;
mod icons;
pub mod locale;
mod net;
mod nt;
mod occupancy;
mod origin;
mod pdh;
pub mod peer;
mod ports;
pub mod power_log;
mod power_state;
mod process;
mod query;
pub mod recorder;
pub mod security;
mod services;
mod startup;
mod sys;
mod system;
pub mod system_dlls;
mod track;
pub mod tray;
mod users;
pub mod window;
mod windows_list;

use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use actions::state::SharedState;
use tm_core::elevated::{ElevatedData, app_key, boot_usage, startup_impact};
use tm_core::i18n::{self, Lang};
use tm_core::power;
use tm_core::*;

use crate::background::{Cache, Worker};
use crate::cpu_history::AppKind;
use crate::sys::Handle;
use crate::track::{Totals, Track, reading};

const SERVICES_MS: u64 = 5_000;
const QUERY_TIMEOUT: Duration = Duration::from_secs(10);

/// 查過簽章的結果。
type Signed = (Signature, Option<Text>);
/// 路徑、大小、修改時間：檔案換掉就重驗。
type SignedFile = (String, u64, u64);

/// 一個程式查過一次的東西與差值狀態。
struct Tracked {
    info: Arc<ProcessInfo>,
    /// `PROCESS_QUERY_LIMITED_INFORMATION`；打不開是 `None`。程式結束時跟著整筆丟掉。
    handle: Option<Handle>,
    track: Track,
    ports: Arc<[u16]>,
    metadata_requested: bool,
    metadata_ready: bool,
    denied: bool,
    file_ready: bool,
    signature_ready: bool,
    signed_file: Option<SignedFile>,
    sid: Option<String>,
    remote: bool,
    /// 圖示從哪裡拿。
    icon: icons::Source,
    windows: Arc<[Text]>,
    services: Arc<[(Text, Text)]>,
}

struct Lists {
    startup: Option<Worker<startup::Running, startup::Sample>>,
    startup_pending: Option<Instant>,
    startup_cancelled: bool,
    history: app_history::History,
    cpu: cpu_history::CpuHistory,
    /// 上一次清單用到的圖示（清理快取時保留）。
    startup_icons: Vec<icons::Source>,
    history_icons: Vec<icons::Source>,
}

pub struct WinSource {
    list: nt::ProcessList,
    tracked: HashMap<ProcessKey, Tracked>,
    properties: Worker<(ProcessKey, Arc<ProcessInfo>), (ProcessKey, process::Properties)>,
    files: Cache<String, files::FileInfo>,
    signatures: Cache<SignedFile, Signed>,
    icons: icons::Icons,
    battery: battery::Battery,
    accounts: Cache<String, Text>,
    devices: query::Devices,
    /// 效能計數器；第一次載入要半秒，在背景做。
    perf: Option<Perf>,
    loading: Option<Receiver<Perf>>,
    network: net::Network,
    device_worker: Worker<device_sample::Request, device_sample::Raw>,
    assembler: device_sample::Assembler,
    /// 畫面上看得到哪些硬體讀數。
    watch: tm_core::source::Watch,
    /// AI 明確要時剛查到的值。
    asked: gpu::Asked<tm_core::source::Readings>,
    device_sample: device_sample::Sample,
    sample_epoch: u64,
    hardware: Arc<Hardware>,
    logical_ids: Vec<(u16, u16)>,
    system_root: String,
    /// 清單尾端的延伸區段可以用（組建＋自我核對）。
    extension_ok: bool,
    service_worker: Worker<(), Reading<Vec<Service>>>,
    service_list: Reading<Vec<Service>>,
    service_pending: Option<Instant>,
    /// 進行中的那次查詢是動作之前開始的。
    service_outdated: bool,
    hosted: HashMap<ProcessKey, Vec<(Text, Text)>>,
    hosted_at: Option<Instant>,
    continuity: clock::Continuity,
    restart_sampling: bool,
    sleep_offset: fn() -> RangeInclusive<u64>,
    lists: Lists,
    /// 跟 [`actions::WinActions`] 共用：提權資料、歷程起算時間。
    shared: Arc<SharedState>,
    timings: Vec<(&'static str, Duration)>,
    /// 留著的字是哪個語言組的。
    lang: Lang,
    /// 記「誰開的」與有沒有在動，跟著每次取樣更新。
    ai: tm_core::ai_left::Tracker,
    ai_kept: Vec<ProcessKey>,
}

struct Perf {
    query: pdh::Query,
    counters: system::Counters,
    disks: disk::Disks,
    power: system::Power,
}

impl Perf {
    fn load() -> Self {
        let mut query = pdh::Query::new();
        let counters = system::Counters::add(&query);
        let disks = disk::Disks::add(&query);
        query.collect(false);
        Self {
            query,
            counters,
            disks,
            power: system::Power::new(),
        }
    }
}

/// 啟動時寫一個固定大小的無緩衝檔，看清單裡自己的磁碟寫入有沒有增加同樣的量。
/// 對不上就不用延伸區段（磁碟、工作物件顯示拿不到）。整個程序只做一次
/// （同時做兩次會搶同一個暫存檔名、彼此的寫入量也混在一起）。
fn extension_check() -> bool {
    disk_counter_check().is_ok()
}

/// 這台讀不讀得到每個程式的磁碟讀寫量；讀不到時畫面顯示「—」。失敗附原因，給測試與查問題用。
#[doc(hidden)]
pub fn disk_counter_check() -> Result<(), String> {
    static RESULT: OnceLock<Result<(), String>> = OnceLock::new();
    RESULT
        .get_or_init(|| {
            let build = system::build_number();
            if build < nt::EXTENSION_BUILD {
                return Err(format!("Windows build {build} is too old"));
            }
            write_check().or_else(|_| write_check())
        })
        .clone()
}

fn write_check() -> Result<(), String> {
    use std::io::Write;
    use std::os::windows::fs::OpenOptionsExt;

    const SIZE: usize = 4 << 20;
    /// NO_BUFFERING 要求緩衝對齊磁區。
    #[repr(C, align(4096))]
    #[derive(Clone, Copy)]
    struct Page([u8; 4096]);

    let written = |list: &mut nt::ProcessList| {
        let me = std::process::id();
        list.refresh()
            .then(|| list.raw.iter().find(|p| p.pid == me))
            .flatten()
            .and_then(|p| p.extension)
            .map(|e| e.disk_write)
    };
    let mut list = nt::ProcessList::default();
    let Some(before) = written(&mut list) else {
        return Err("the process list carries no disk counters".to_owned());
    };
    let pages = vec![Page([0x5a; 4096]); SIZE / 4096];
    // SAFETY: Page 只含位元組，長度是 SIZE。
    let bytes = unsafe { std::slice::from_raw_parts(pages.as_ptr().cast::<u8>(), SIZE) };
    let path = std::env::temp_dir().join(format!("tm-disk-check-{}.tmp", std::process::id()));
    // NO_BUFFERING | WRITE_THROUGH | DELETE_ON_CLOSE
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(0x2000_0000 | 0x8000_0000 | 0x0400_0000)
        .open(&path);
    let mut file = file.map_err(|error| format!("cannot create the probe file: {error}"))?;
    file.write_all(bytes)
        .map_err(|error| format!("cannot write the probe file: {error}"))?;
    drop(file);
    let after = written(&mut list).ok_or("disk counters unreadable after writing")?;
    let grown = after.saturating_sub(before);
    if grown >= SIZE as u64 && grown < 2 * SIZE as u64 {
        Ok(())
    } else {
        Err(format!(
            "wrote {SIZE} bytes, the disk write counter grew by {grown}"
        ))
    }
}

fn priority(base: i32) -> Priority {
    match base {
        ..=4 => Priority::Low,
        5..=6 => Priority::BelowNormal,
        7..=8 => Priority::Normal,
        9..=10 => Priority::AboveNormal,
        11..=15 => Priority::High,
        _ => Priority::Realtime,
    }
}

impl WinSource {
    pub fn new() -> Self {
        power_state::watch_display();
        Self::with_service_hook(|| {})
    }

    fn with_service_hook(before_services: impl Fn() + Send + Sync + 'static) -> Self {
        keep_com_alive();
        let logical_ids = system::logical_ids();
        let (send, loading) = sync_channel(1);
        std::thread::spawn(move || {
            let _ = send.send(Perf::load());
        });
        let before_services = Arc::new(before_services);
        let service_worker = Worker::new(1, 1, move || {
            let mut catalog = services::Catalog::default();
            let hook = before_services.clone();
            move |()| {
                hook();
                catalog.list()
            }
        });
        let submitted = Instant::now();
        let service_pending = service_worker.submit(()).then_some(submitted);
        Self {
            list: nt::ProcessList::default(),
            tracked: HashMap::new(),
            properties: Worker::new(4, 512, || {
                let mut devices = query::Devices::load();
                move |(key, info)| (key, process::properties(key, info, &mut devices))
            }),
            files: Cache::new(|| |path: &String| files::properties(path)),
            signatures: Cache::new(|| {
                |(path, ..): &SignedFile| {
                    let (state, name) = files::signature(path);
                    (state, name.map(Text::from))
                }
            }),
            icons: icons::Icons::new(),
            battery: Default::default(),
            accounts: Cache::new(|| |sid: &String| query::account_name(sid)),
            devices: query::Devices::load(),
            perf: None,
            loading: Some(loading),
            network: net::Network::default(),
            device_worker: device_sample::worker(),
            watch: Default::default(),
            asked: Default::default(),
            assembler: device_sample::Assembler::new(),
            device_sample: device_sample::Sample::default(),
            sample_epoch: 0,
            hardware: Arc::new(system::hardware(logical_ids.len().max(1) as u32)),
            logical_ids,
            system_root: std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned()),
            extension_ok: extension_check(),
            service_worker,
            service_list: Reading::Loading,
            service_pending,
            service_outdated: false,
            hosted: HashMap::new(),
            hosted_at: None,
            continuity: clock::Continuity::default(),
            restart_sampling: false,
            sleep_offset: clock::sleep_offset,
            lists: Lists {
                startup: None,
                startup_pending: None,
                startup_cancelled: false,
                history: app_history::History::new(),
                cpu: cpu_history::CpuHistory::new(),
                startup_icons: Vec::new(),
                history_icons: Vec::new(),
            },
            shared: SharedState::global(),
            timings: Vec::new(),
            lang: i18n::lang(),
            ai: Default::default(),
            ai_kept: Vec::new(),
        }
    }

    /// 換掉共用狀態（跟同一份 [`actions::WinActions`] 用）。
    pub fn share(&mut self, shared: Arc<SharedState>) {
        self.shared = shared;
    }

    /// 上一次 `snapshot` 各段花的時間（開發用）。
    pub fn timings(&self) -> &[(&'static str, Duration)] {
        &self.timings
    }

    /// 畫面語言換了：查一次就留著的字重新組。
    fn follow_language(&mut self) {
        let lang = i18n::lang();
        if lang == self.lang {
            return;
        }
        self.lang = lang;
        for tracked in self.tracked.values_mut() {
            tracked.metadata_requested = false;
            tracked.file_ready = false;
            tracked.signature_ready = false;
            if tracked.info.role.is_some() {
                Arc::make_mut(&mut tracked.info).role = None;
            }
        }
        self.hardware = Arc::new(system::hardware(self.logical_ids.len().max(1) as u32));
    }

    fn refresh_properties(&mut self) {
        track::sweep(
            &mut self.tracked,
            self.list
                .raw
                .iter()
                .filter(|r| r.pid != 0)
                .map(nt::Raw::key),
        );
        self.properties
            .retain(|(key, _)| self.tracked.contains_key(key));
        while let Some((key, props)) = self.properties.poll() {
            if let Some(tracked) = self.tracked.get_mut(&key) {
                tracked.handle = props.handle;
                tracked.icon = props.icon;
                tracked.sid = props.sid;
                tracked.remote = props.remote;
                tracked.denied = props.denied;
                tracked.info = Arc::new(props.info);
                tracked.metadata_ready = true;
                // 換語言後重查的：檔案與簽章的欄位要再填一次。
                tracked.file_ready = false;
                tracked.signature_ready = false;
            }
        }
        self.files.poll();
        self.signatures.poll();
        self.icons.poll();
        self.accounts.poll();
        for raw in self.list.raw.iter().rev().filter(|r| r.pid != 0) {
            let key = raw.key();
            let tracked = self.tracked.entry(key).or_insert_with(|| Tracked {
                info: Arc::new(process::initial(
                    raw,
                    raw.name(self.list.bytes()),
                    self.extension_ok,
                )),
                handle: None,
                track: Track::default(),
                ports: Arc::from([]),
                metadata_requested: false,
                metadata_ready: false,
                denied: false,
                file_ready: false,
                signature_ready: false,
                signed_file: None,
                sid: None,
                remote: false,
                icon: icons::Source::default(),
                windows: Arc::from([]),
                services: Arc::from([]),
            });
            if !tracked.metadata_requested {
                tracked.metadata_requested = self.properties.submit((key, tracked.info.clone()));
            }
        }
    }

    fn prune_properties(&mut self) {
        let used = self
            .tracked
            .values()
            .filter_map(|t| t.icon.path.clone())
            .collect();
        self.files.retain(&used);
        let signed = self
            .tracked
            .values()
            .filter_map(|t| t.signed_file.clone())
            .collect();
        self.signatures.retain(&signed);
        let sids = self
            .tracked
            .values()
            .filter_map(|t| t.sid.clone())
            .collect();
        self.accounts.retain(&sids);
        self.icons.keep(
            self.tracked
                .values()
                .filter(|t| t.metadata_ready)
                .map(|t| &t.icon)
                .chain(&self.lists.startup_icons)
                .chain(&self.lists.history_icons),
        );
    }

    fn refresh_services(&mut self) {
        if let Some(list) = self.service_worker.poll() {
            self.service_pending = None;
            // 動作之前就在查的，丟掉重查。查得慢但查到了的照用。
            if !std::mem::take(&mut self.service_outdated) {
                self.hosted = list
                    .get()
                    .map(|rows| services::hosted(rows))
                    .unwrap_or_default();
                self.service_list = list;
                self.hosted_at = Some(Instant::now());
            }
        }

        let limit = if self.tracked.iter().any(|(key, t)| {
            t.info.image.eq_ignore_ascii_case("svchost.exe") && !self.hosted.contains_key(key)
        }) {
            Duration::from_secs(1)
        } else {
            Duration::from_millis(SERVICES_MS)
        };
        if self.service_pending.is_none() && self.hosted_at.is_none_or(|at| at.elapsed() >= limit) {
            let submitted = Instant::now();
            self.service_pending = self.service_worker.submit(()).then_some(submitted);
        }
    }

    /// 歷程的識別碼：桌面程式是裝置路徑，市集應用是「系列名!應用」。
    fn history_icon(&self, item: &AppHistory) -> icons::Source {
        let id: &str = &item.attribution_id;
        if id.starts_with('\\') {
            icons::Source {
                path: self.devices.to_drive(id),
                package: None,
            }
        } else {
            let family = id.split('!').next().unwrap_or(id);
            icons::Source {
                path: None,
                // 桌面程式與服務（名稱可能含底線）不查套件。
                package: (item.kind != HistoryKind::Program && family.contains('_'))
                    .then(|| icons::Package::Family(family.to_owned())),
            }
        }
    }

    /// 同名父子是一家：任何一個有視窗，整家都算應用程式。回傳每一筆的分類。
    fn categories(&self, windows: &windows_list::Windows) -> Vec<Category> {
        let raw = &self.list.raw;
        let by_pid: HashMap<u32, usize> = raw.iter().enumerate().map(|(i, r)| (r.pid, i)).collect();
        let image = |i: usize| self.tracked.get(&raw[i].key()).map(|t| &t.info.image);
        let roots: Vec<usize> = (0..raw.len())
            .map(|start| {
                let mut at = start;
                // 上限只是防建立時間相同時繞圈。
                for _ in 0..64 {
                    let Some(&parent) = by_pid.get(&raw[at].parent_pid) else {
                        break;
                    };
                    let same = parent != at
                        && raw[parent].created <= raw[at].created
                        && image(parent)
                            .zip(image(at))
                            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
                    if !same {
                        break;
                    }
                    at = parent;
                }
                at
            })
            .collect();
        let apps: HashSet<usize> = (0..raw.len())
            .filter(|&i| windows.apps.contains(&raw[i].pid))
            .map(|i| roots[i])
            .collect();
        raw.iter()
            .enumerate()
            .map(|(i, r)| {
                let Some(tracked) = self.tracked.get(&r.key()) else {
                    return Category::Background;
                };
                classify::category(
                    &classify::Subject {
                        pid: r.pid,
                        parent_pid: r.parent_pid,
                        image: &tracked.info.image,
                        path: tracked.info.path.get().map(|p| &**p),
                        has_window: apps.contains(&roots[i]),
                    },
                    &self.system_root,
                )
            })
            .collect()
    }
}

impl Default for WinSource {
    fn default() -> Self {
        Self::new()
    }
}

/// 名稱後面的身分。
fn role(
    tracked: &Tracked,
    key: ProcessKey,
    hosted: &HashMap<ProcessKey, Vec<(Text, Text)>>,
) -> Option<Role> {
    let info = &tracked.info;
    if info.image.eq_ignore_ascii_case("svchost.exe") {
        return hosted.get(&key).map(|list| {
            let names: Vec<&str> = list.iter().map(|s| &*s.1).collect();
            let separator = tm_core::i18n::SERVICE_SEPARATOR.to_string();
            Role::ServiceHost(names.join(&separator).into())
        });
    }
    // 命令列只看一次就決定，之後沿用。
    if info.role.is_some() {
        return info.role.clone();
    }
    classify::browser_role(&info.image, info.command_line.get().map(|c| &**c))
        .map(|kind| Role::Child(kind.into()))
}

/// Windows 的組建號。
pub fn windows_build() -> u32 {
    system::build_number()
}

impl WinSource {
    fn sample(&mut self, now_ms: u64, sleep_offset: RangeInclusive<u64>) -> Snapshot {
        let restarted = self.continuity.restarted(now_ms, sleep_offset)
            | std::mem::take(&mut self.restart_sampling);
        self.follow_language();
        self.timings.clear();
        let mut since = Instant::now();
        let mut lap = |timings: &mut Vec<(&'static str, Duration)>, name| {
            timings.push((name, since.elapsed()));
            since = Instant::now();
        };

        // 先收背景做完的再讀清單：這份清單一定晚於背景那次取樣，拿來核對 PID 身分。
        let done: Vec<_> = std::iter::from_fn(|| self.device_worker.poll()).collect();
        let before_ok = self.list.refresh();
        lap(&mut self.timings, "程序清單");
        let mut windows = windows_list::enumerate();
        lap(&mut self.timings, "視窗");

        if let Some(loading) = &self.loading {
            match loading.try_recv() {
                Ok(perf) => {
                    self.perf = Some(perf);
                    self.loading = None;
                }
                Err(TryRecvError::Disconnected) => self.loading = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        // 逐核心位置在 PDH 初始化期間也要保留。
        let mut cpu = CpuSample {
            logical_ids: self.logical_ids.clone(),
            logical: Reading::Value(vec![None; self.logical_ids.len()]),
            parked: Reading::Value(vec![None; self.logical_ids.len()]),
            ..CpuSample::default()
        };
        let mut memory = MemorySample::default();
        let mut disks = Vec::new();
        let mut performance = None;
        let mut interrupts = Reading::Unsupported;
        if let Some(perf) = &mut self.perf {
            perf.query.collect(restarted);
            (cpu, performance, interrupts) =
                perf.counters.cpu(&mut perf.query, self.hardware.base_ghz);
            cpu.package_watts = perf.power.sample(now_ms, self.watch.power, restarted);
            let bytes = self.list.bytes();
            let compressed = self
                .list
                .raw
                .iter()
                .find(|r| {
                    r.name_is(bytes, "Memory Compression") || r.name_is(bytes, "MemCompression")
                })
                .map(|r| r.working_set);
            memory = perf.counters.memory(&mut perf.query, compressed);
            perf.disks
                .watch(self.watch.disk_space, self.watch.disk_temperature);
            disks = perf.disks.sample(&mut perf.query);
        }
        lap(&mut self.timings, "CPU／記憶體／磁碟");
        let networks = self.network.sample(now_ms, restarted);
        lap(&mut self.timings, "網路");

        if restarted {
            self.sample_epoch = self.sample_epoch.wrapping_add(1);
            self.device_sample.graphics.clear_rates();
        }
        let identities = self.list.identities();
        for raw in done {
            let sample = self.assembler.finish(raw, &identities, before_ok);
            if sample.epoch == self.sample_epoch {
                self.device_sample = sample;
            }
        }
        // 如果裝置查詢還忙，只保留最新一份身分清單。
        self.device_worker.retain(|_| false);
        self.device_worker.submit(device_sample::Request {
            epoch: self.sample_epoch,
            before: identities,
            before_ok,
        });
        lap(&mut self.timings, "GPU／連接埠");

        self.refresh_properties();
        self.refresh_services();
        self.prune_properties();
        self.hosted.retain(|key, _| self.tracked.contains_key(key));
        let categories = self.categories(&windows);
        lap(&mut self.timings, "程序屬性／服務／分類");

        let graphics = &self.device_sample.graphics;
        let mut processes = Vec::with_capacity(self.list.raw.len() + 1);
        for (raw, category) in self.list.raw.iter().zip(categories) {
            let key = raw.key();
            let Some(tracked) = self.tracked.get_mut(&key) else {
                continue;
            };
            // 不太會變的部分有變才換一份。
            let role = role(tracked, key, &self.hosted);
            if tracked.info.category != category || tracked.info.role != role {
                let info = Arc::make_mut(&mut tracked.info);
                info.category = category;
                info.role = role;
            }
            if tracked.metadata_ready {
                if !tracked.file_ready
                    && let Some(path) = &tracked.icon.path
                    && let Some(file) = self.files.get(path, tracked.remote)
                {
                    let info = Arc::make_mut(&mut tracked.info);
                    info.name =
                        classify::display_name(&info.image, file.description.as_deref()).into();
                    info.description =
                        Reading::Value(file.description.as_deref().unwrap_or("").into());
                    info.publisher = reading(file.company.as_deref().map(Text::from));
                    info.traits.os_context = reading(file.os_context.map(Text::from));
                    tracked.file_ready = true;
                }
                if tracked.file_ready && !tracked.signature_ready {
                    if tracked.signed_file.is_none()
                        && let Some(path) = &tracked.icon.path
                    {
                        // 網路上的不問大小時間（可能卡住），反正也不檢查。
                        let (size, modified) = if tracked.remote {
                            (0, 0)
                        } else {
                            files::stamp(path)
                        };
                        tracked.signed_file = Some((path.clone(), size, modified));
                    }
                    if let Some(file) = &tracked.signed_file
                        && let Some((state, signer)) = self.signatures.get(file, tracked.remote)
                    {
                        let info = Arc::make_mut(&mut tracked.info);
                        info.signature = Reading::Value(*state);
                        // 驗證過的簽署者比版本資訊自己寫的可信。
                        if let Some(signer) = signer {
                            info.publisher = Reading::Value(signer.clone());
                        }
                        tracked.signature_ready = true;
                    }
                }
                if tracked.icon.path.is_none() && tracked.info.signature.get().is_none() {
                    Arc::make_mut(&mut tracked.info).signature = Reading::Unsupported;
                }
                if let Some(sid) = &tracked.sid
                    && let Some(name) = self.accounts.get(sid, false)
                    && tracked.info.user.get() != Some(name)
                {
                    Arc::make_mut(&mut tracked.info).user = Reading::Value(name.clone());
                }
                if tracked.info.icon.get().is_none() {
                    let icon = self.icons.get(&tracked.icon, tracked.remote);
                    if icon.get().is_some() {
                        Arc::make_mut(&mut tracked.info).icon = icon;
                    }
                }
            }
            let titles = windows.titles.remove(&raw.pid).unwrap_or_default();
            if *tracked.windows != *titles {
                tracked.windows = titles.into();
            }
            let hosted = self.hosted.get(&key).map_or(&[][..], Vec::as_slice);
            if *tracked.services != *hosted {
                tracked.services = hosted.into();
            }
            let listening_ports = self
                .device_sample
                .ports
                .get(&key)
                .map_or(&[][..], Vec::as_slice);
            if *tracked.ports != *listening_ports {
                tracked.ports = listening_ports.into();
            }

            let live = tracked.handle.as_ref().map(|h| query::live(h.0));
            let extension = raw.extension.filter(|_| self.extension_ok);
            if restarted {
                tracked.track = Track::default();
            }
            let deltas = tracked.track.update(
                now_ms,
                Totals {
                    cpu_time: raw.cpu_time,
                    disk: extension.map(|e| e.disk_read.saturating_add(e.disk_write)),
                    network_with_loopback: live.as_ref().and_then(|l| l.network),
                    network_without_loopback: extension.map(|e| e.network),
                    page_faults: raw.page_faults,
                    working_set: raw.working_set,
                },
                self.hardware.logical,
            );
            let gpu_usage = graphics.gpu.get(&key).cloned().unwrap_or_default();
            let npu_usage = graphics.npu.get(&key).cloned().unwrap_or_default();
            let gpu = gpu_usage.utilization;
            let npu = npu_usage.utilization;
            let busiest = match (gpu.get(), npu.get()) {
                (Some(g), Some(n)) => Some(g.max(*n)),
                (g, n) => g.or(n).copied(),
            };
            let score = power::score(
                deltas.cpu.get().copied(),
                busiest,
                deltas.disk.get().copied(),
            );
            let trend = score.map(|s| tracked.track.trend.push(now_ms, s));
            let efficiency = live.as_ref().is_some_and(|l| l.efficiency);
            let (throttled, user_objects, gdi_objects) = match &live {
                Some(l) => (l.throttled, l.user_objects, l.gdi_objects),
                None if !tracked.metadata_ready => {
                    (Reading::Loading, Reading::Loading, Reading::Loading)
                }
                None if tracked.denied => (
                    Reading::NeedsAdmin,
                    Reading::NeedsAdmin,
                    Reading::NeedsAdmin,
                ),
                None => (
                    Reading::Unsupported,
                    Reading::Unsupported,
                    Reading::Unsupported,
                ),
            };
            let status = if raw.suspended {
                Status::Suspended
            } else if windows.hung.contains(&raw.pid) {
                Status::NotResponding
            } else {
                Status::Running
            };
            processes.push(Process {
                key,
                info: tracked.info.clone(),
                status,
                efficiency,
                cpu: deltas.cpu,
                cpu_seconds: Reading::Value(raw.cpu_time / 10_000_000),
                memory: Reading::Value(raw.private_working_set),
                working_set: Reading::Value(raw.working_set),
                commit: Reading::Value(raw.commit),
                disk: deltas.disk,
                network: deltas.network_bits,
                gpu,
                gpu_engine: gpu_usage.engine,
                gpu_engines: gpu_usage.engines,
                npu,
                npu_engine: npu_usage.engine,
                power: reading(score.map(power::level)),
                power_trend: reading(trend.map(power::level)),
                power_trend_score: trend.unwrap_or(0.0),
                threads: Reading::Value(raw.threads),
                handles: Reading::Value(raw.handles),
                ports: tracked.ports.clone(),
                windows: tracked.windows.clone(),
                services: tracked.services.clone(),
                counters: Counters {
                    // 逐程序 CPU Utility 是估算：用全機的效能比縮放 CPU 時間。
                    cpu_utility: match (deltas.cpu, performance) {
                        (Reading::Value(cpu), Some(ratio)) if !restarted => {
                            Reading::Value(cpu * ratio / 100.0)
                        }
                        _ => Reading::Unsupported,
                    },
                    cycles: Reading::Value(raw.cycles),
                    cpu_100ns: Reading::Value(raw.cpu_time),
                    peak_working_set: Reading::Value(raw.peak_working_set),
                    working_set_delta: deltas.working_set,
                    private_working_set: Reading::Value(raw.private_working_set),
                    shared_working_set: Reading::Value(
                        raw.working_set.saturating_sub(raw.private_working_set),
                    ),
                    paged_pool: Reading::Value(raw.paged_pool),
                    nonpaged_pool: Reading::Value(raw.nonpaged_pool),
                    page_faults: Reading::Value(u64::from(raw.page_faults)),
                    page_fault_delta: deltas.page_faults,
                    base_priority: Reading::Value(priority(raw.base_priority)),
                    user_objects,
                    gdi_objects,
                    io_reads: Reading::Value(raw.reads),
                    io_writes: Reading::Value(raw.writes),
                    io_other: Reading::Value(raw.others),
                    io_read_bytes: Reading::Value(raw.read_bytes),
                    io_write_bytes: Reading::Value(raw.write_bytes),
                    io_other_bytes: Reading::Value(raw.other_bytes),
                    network_external: deltas.network_external_bits,
                    power_throttling: throttled,
                    gpu_dedicated: gpu_usage.dedicated,
                    gpu_shared: gpu_usage.shared,
                    npu_dedicated: npu_usage.dedicated,
                    npu_shared: npu_usage.shared,
                },
            });
        }
        // 整機忙碌的時間扣掉清單裡各程序與插斷，剩下的是中途結束掉的。
        let listed: f32 = processes
            .iter()
            .filter_map(|p| p.cpu.get().copied())
            .chain(interrupts.get().copied())
            .sum();
        processes.push(process::system_row(
            ProcessKind::ShortLived,
            None,
            cpu.total.map(|total| (total - listed).max(0.0)),
        ));
        processes.push(process::system_row(
            ProcessKind::SystemIdle,
            self.list.raw.iter().find(|r| r.pid == 0),
            cpu.total.map(|percent| 100.0 - percent),
        ));
        processes.push(process::system_row(
            ProcessKind::SystemInterrupts,
            None,
            interrupts,
        ));
        let kept = &self.ai_kept;
        let ai_left = self
            .ai
            .update(&processes, now_ms)
            .into_iter()
            .filter(|row| !row.members.iter().any(|key| kept.contains(key)))
            .collect();
        lap(&mut self.timings, "組裝");

        Snapshot {
            at_ms: now_ms,
            processes,
            perf: Arc::new(PerfSample {
                cpu,
                memory,
                disks,
                networks,
                gpus: graphics.gpus.clone(),
                npus: graphics.npus.clone(),
                battery: self.battery.sample(),
            }),
            hardware: self.hardware.clone(),
            restarted,
            slept_ms: self.continuity.slept_ms(),
            ports_complete: self.device_sample.ports_complete && before_ok,
            ai_left,
        }
    }
}

/// 讓多執行緒 COM 環境活到程序結束。歷程記錄用的 Windows 介面會被快取起來重複用；
/// 環境被最後一個背景執行緒收掉時它的 DLL 會卸載，下次再用就存取違規當掉。
fn keep_com_alive() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // SAFETY: 只增加使用計數，故意不歸還。
        let _ = unsafe { windows::Win32::System::Com::CoIncrementMTAUsage() };
    });
}

/// 開機紀錄填進啟動項目：停用的維持「無」，紀錄裡沒有的維持「未測量」。
fn merge_boot<'a>(
    items: &mut [StartupItem],
    targets: impl Iterator<Item = Option<&'a str>>,
    data: &ElevatedData,
) {
    let record = data.boot.as_ref().ok();
    for (item, target) in items.iter_mut().zip(targets) {
        let usage = record
            .zip(target)
            .and_then(|(record, path)| boot_usage(record, path));
        item.cpu_ms = reading(usage.map(|(cpu, _)| cpu / 1000));
        item.disk_bytes = reading(usage.map(|(_, disk)| disk));
        if let (true, Some((cpu, disk))) = (item.enabled, usage) {
            item.impact = Reading::Value(startup_impact(cpu, disk));
        }
    }
}

/// 系統紀錄的 CPU 時間併進網路那一份；只有 CPU 的應用另外列出。
/// `described`：[`describe_cpu`] 查好的名稱與種類。
fn merge_cpu(
    items: &mut Vec<AppHistory>,
    cpu: &[cpu_history::AppCpu],
    described: &HashMap<String, AppHistory>,
) {
    // 服務跟其他的分開記：服務名稱含底線時會跟套件系列名稱撞在一起。
    let mut left: HashMap<(String, bool), (u64, &str)> = HashMap::new();
    for app in cpu {
        let key = (app_key(&app.app), app.kind == AppKind::Service);
        let entry = left.entry(key).or_insert((0, &app.app));
        entry.0 = entry.0.saturating_add(app.cpu_seconds);
    }
    for item in items.iter_mut() {
        let mut key = (app_key(&item.attribution_id), false);
        let mut found = left.remove(&key);
        if found.is_none() && item.kind != HistoryKind::Package {
            key.1 = true;
            found = left.remove(&key);
            // 網路那份只有名稱，含底線的服務會被當成已解除安裝的套件。
            if found.is_some() && item.kind == HistoryKind::Uninstalled {
                item.kind = HistoryKind::Program;
            }
        }
        item.cpu_seconds = reading(found.map(|(seconds, _)| seconds));
    }
    let mut extra: Vec<_> = left.into_values().filter(|(s, _)| *s > 0).collect();
    extra.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    for (seconds, id) in extra {
        if let Some(item) = described.get(id) {
            let mut item = item.clone();
            item.cpu_seconds = Reading::Value(seconds);
            items.push(item);
        }
    }
}

/// 系統紀錄裡各應用的名稱與種類。要查檔案與套件清單（一百多毫秒），在背景做。
fn describe_cpu(apps: &[cpu_history::AppCpu]) -> HashMap<String, AppHistory> {
    let devices = query::Devices::load();
    let mut described = HashMap::new();
    let mut ask = Vec::new();
    for app in apps {
        let mut item = cpu_only(&app.app, &devices);
        let system = app.app.starts_with("System");
        // 只有套件要查套件清單、裝置路徑要查檔案；服務名稱直接用（含底線也不是套件）。
        match app.kind {
            AppKind::Package => ask.push(item),
            AppKind::Path if system || app.app.starts_with('\\') => ask.push(item),
            _ => {
                if system {
                    item.kind = HistoryKind::System;
                }
                item.path = app.app.as_str().into();
                described.insert(app.app.clone(), item);
            }
        }
    }
    for item in app_history::describe(ask) {
        described.insert(item.attribution_id.to_string(), item);
    }
    described
}

/// 網路與系統紀錄兩份合成畫面要的一份（CPU 的數字另外併，見 [`merge_cpu`]）。
/// `cpu_pending`：CPU 那一份還沒有任何結果。
fn combine_history(
    network: Reading<AppHistorySample>,
    cpu: &cpu_history::CpuView,
    cpu_pending: bool,
) -> Reading<AppHistorySample> {
    let network_loading = matches!(network, Reading::Loading);
    // 網路還沒好，CPU 時間查到了就先顯示。
    let network = if network_loading && cpu.is_ok() {
        Reading::Value(AppHistorySample {
            items: Vec::new(),
            complete: false,
            started_at_unix_ms: None,
            started_date: None,
            note: Some(tm_core::t!(win::net::querying).into()),
            cpu_since: None,
            cpu_note: None,
            querying: true,
        })
    } else {
        network
    };
    network.map(|mut sample| {
        sample.querying = network_loading || cpu_pending;
        match cpu {
            Ok(data) => {
                let date =
                    sys::local_time(data.start).and_then(|t| t.split(' ').next().map(Text::from));
                sample.cpu_since = Some(date.unwrap_or_default());
                sample.cpu_note = data.note.as_deref().map(Text::from);
            }
            Err(why) => sample.cpu_note = Some(why.as_str().into()),
        }
        sample
    })
}

/// 只有 CPU 時間、沒有網路用量的應用。
fn cpu_only(id: &str, devices: &query::Devices) -> AppHistory {
    let path = devices.to_drive(id).unwrap_or_else(|| id.to_owned());
    AppHistory {
        attribution_id: id.into(),
        name: app_history::app_name("", &path).into(),
        cpu_seconds: Reading::Unsupported,
        network_bytes: Reading::Unsupported,
        metered_bytes: Reading::Unsupported,
        non_metered_bytes: Reading::Unsupported,
        notification_bytes: Reading::Unsupported,
        download_bytes: Reading::Unsupported,
        upload_bytes: Reading::Unsupported,
        icon: Reading::Unsupported,
        kind: HistoryKind::Program,
        path: Text::default(),
    }
}

impl WinSource {
    fn docker_program(&self, key: ProcessKey) -> bool {
        self.tracked
            .get(&key)
            .is_some_and(|t| docker::is_docker_program(&t.info.image))
    }

    /// 連接埠表，Docker 在聽的附上容器名稱（查詢在背景，這裡不等）。
    fn named_connections(&mut self) -> ConnectionSample {
        let mut sample = ports::connections();
        docker::annotate(
            &mut sample.items,
            |c| c.process_key.is_some_and(|key| self.docker_program(key)),
            Duration::ZERO,
        );
        sample
    }
}

impl Source for WinSource {
    fn snapshot(&mut self, now_ms: u64) -> Snapshot {
        self.sample(now_ms, (self.sleep_offset)())
    }

    fn set_watch(&mut self, watch: tm_core::source::Watch) {
        self.assembler.watch(watch.gpus.clone());
        self.watch = watch;
    }

    fn hardware_query(&self) -> tm_core::source::HardwareQuery {
        let gpus = self.assembler.query(None);
        let disks = self.perf.as_ref().map(|p| p.disks.query(true, true));
        let asked = self.asked.clone();
        Box::new(move || {
            gpu::on_demand(&asked, std::time::Instant::now(), || {
                tm_core::source::Readings {
                    gpus: gpus(),
                    disks: disks.map(|query| query()).unwrap_or_default(),
                }
            })
        })
    }

    fn watched_query(&self) -> tm_core::source::HardwareQuery {
        let watch = &self.watch;
        let gpus = self.assembler.query(Some(&watch.gpus));
        let disks = self
            .perf
            .as_ref()
            .filter(|_| watch.disk_space || watch.disk_temperature)
            .map(|p| p.disks.query(watch.disk_space, watch.disk_temperature));
        // 不經 AI 那份快取：這裡只查一部分，留著會讓 AI 拿到不完整的。
        Box::new(move || tm_core::source::Readings {
            gpus: gpus(),
            disks: disks.map(|query| query()).unwrap_or_default(),
        })
    }

    fn container_query(&self) -> tm_core::source::ContainerQuery {
        let programs: Vec<ProcessKey> = self
            .tracked
            .keys()
            .copied()
            .filter(|&key| self.docker_program(key))
            .collect();
        Box::new(move |items| {
            docker::annotate(
                items,
                |c| c.process_key.is_some_and(|key| programs.contains(&key)),
                docker::TIMEOUT,
            );
        })
    }

    fn set_ai_kept(&mut self, kept: Vec<ProcessKey>) {
        self.ai_kept = kept;
    }

    fn set_view(&mut self, view: SourceView) {
        self.network.set_view(view);
    }

    fn display_off(&self) -> bool {
        power_state::display_off()
    }

    fn restart_sampling(&mut self) {
        self.restart_sampling = true;
    }

    fn file_user_query(&self) -> tm_core::source::FileUserQuery {
        Box::new(occupancy::file_users)
    }

    /// 服務與啟動項目有快取，動作後丟掉；其他清單每次都現查。
    fn applied(&mut self, action: &tm_core::action::Action) {
        match action {
            tm_core::action::Action::Service { .. } => self.refresh(),
            tm_core::action::Action::Startup { .. } => self.cancel_startup(),
            _ => {}
        }
    }

    fn refresh(&mut self) {
        self.service_list = Reading::Loading;
        self.service_outdated = self.service_pending.is_some();
        self.hosted_at = None;
        self.refresh_services();
    }

    fn cancel_startup(&mut self) {
        self.lists.startup_cancelled = self.lists.startup_pending.is_some();
    }

    fn services(&mut self) -> Reading<Vec<Service>> {
        self.refresh_services();
        if self
            .service_pending
            .is_some_and(|start| start.elapsed() >= QUERY_TIMEOUT)
        {
            Reading::TimedOut
        } else {
            self.service_list.clone()
        }
    }

    fn startup(&mut self) -> Reading<Vec<StartupItem>> {
        self.startup_sample().map(|sample| sample.items)
    }

    fn startup_sample(&mut self) -> Reading<StartupSample> {
        let worker = self.lists.startup.get_or_insert_with(startup::worker);
        if let Some(sample) = worker.poll() {
            self.lists.startup_pending = None;
            // 查得慢但查到了的照用；取消過的才丟掉重查。
            if !std::mem::take(&mut self.lists.startup_cancelled) {
                self.icons.poll();
                let (mut items, sources): (Vec<_>, Vec<_>) = sample.found.into_iter().unzip();
                for (item, source) in items.iter_mut().zip(&sources) {
                    item.icon = self.icons.get(
                        source,
                        source
                            .path
                            .as_deref()
                            .is_some_and(|p| self.devices.remote(p)),
                    );
                }
                // 按過提權後讀到的開機紀錄。
                if let Some(data) = self.shared.data() {
                    let targets = sources.iter().map(|s| s.path.as_deref());
                    merge_boot(&mut items, targets, &data);
                }
                self.lists.startup_icons = sources;
                return Reading::Value(StartupSample {
                    items,
                    complete: sample.complete,
                });
            }
        }
        if let Some(start) = self.lists.startup_pending {
            return if start.elapsed() >= QUERY_TIMEOUT {
                Reading::TimedOut
            } else {
                Reading::Loading
            };
        }

        let running = startup::Running {
            paths: self
                .tracked
                .values()
                .filter_map(|t| t.info.path.get().map(|p| p.to_lowercase()))
                .collect(),
            packages: self
                .tracked
                .values()
                .filter_map(|t| t.info.traits.package_name.get())
                .filter(|p| !p.is_empty())
                .map(|p| p.to_string())
                .collect(),
        };
        let start = Instant::now();
        if worker.submit(running) {
            self.lists.startup_pending = Some(start);
        }
        Reading::Loading
    }

    fn users(&mut self) -> Reading<Vec<User>> {
        users::list()
    }

    fn connections(&mut self) -> Reading<Vec<Connection>> {
        let sample = self.named_connections();
        if sample.table_error.is_some() {
            Reading::Incomplete
        } else {
            Reading::Value(sample.items)
        }
    }

    fn connections_sample(&mut self) -> Reading<ConnectionSample> {
        Reading::Value(self.named_connections())
    }

    fn app_history(&mut self) -> Reading<Vec<AppHistory>> {
        match self.app_history_sample() {
            Reading::Value(sample) if sample.complete => Reading::Value(sample.items),
            Reading::Value(_) => Reading::Incomplete,
            why => why.map(|sample| sample.items),
        }
    }

    fn app_history_sample(&mut self) -> Reading<AppHistorySample> {
        let since = self.shared.history_since();
        let cpu = self.lists.cpu.get(since);
        let cpu_pending = self.lists.cpu.pending();
        let network = self.lists.history.get(since);
        combine_history(network, &cpu, cpu_pending).map(|mut sample| {
            if let Ok(data) = &cpu {
                merge_cpu(&mut sample.items, &data.apps, &data.described);
            }
            let sources: Vec<_> = sample
                .items
                .iter()
                .map(|item| self.history_icon(item))
                .collect();
            self.icons.poll();
            for (item, source) in sample.items.iter_mut().zip(&sources) {
                item.icon = self.icons.get(
                    source,
                    source
                        .path
                        .as_deref()
                        .is_some_and(|p| self.devices.remote(p)),
                );
            }
            self.lists.history_icons = sources;
            sample
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cpu_app(app: &str, kind: AppKind, cpu_seconds: u64) -> cpu_history::AppCpu {
        cpu_history::AppCpu {
            app: app.to_owned(),
            kind,
            cpu_seconds,
        }
    }

    #[test]
    fn a_service_with_an_underscore_is_not_looked_up_as_a_package() {
        let apps = [
            cpu_app("Some_service", AppKind::Service, 5),
            cpu_app("Tm.NoSuchPackage_abc", AppKind::Package, 3),
        ];
        let described = describe_cpu(&apps);
        let mut items = Vec::new();
        merge_cpu(&mut items, &apps, &described);
        let kinds: Vec<_> = items
            .iter()
            .map(|i| (&*i.attribution_id, i.kind, i.cpu_seconds.get().copied()))
            .collect();
        assert_eq!(
            kinds,
            [
                ("Some_service", HistoryKind::Program, Some(5)),
                ("Tm.NoSuchPackage_abc", HistoryKind::Uninstalled, Some(3)),
            ]
        );
        let source = WinSource::with_service_hook(|| {});
        assert!(source.history_icon(&items[0]).package.is_none());

        // 網路那份也有同一個服務：併成一列，不留在「已解除安裝」。
        let mut network = items[..1].to_vec();
        network[0].kind = HistoryKind::Uninstalled;
        merge_cpu(&mut network, &apps[..1], &described);
        assert_eq!(network.len(), 1);
        assert_eq!(network[0].kind, HistoryKind::Program);
        assert_eq!(network[0].cpu_seconds.get(), Some(&5));
    }

    #[test]
    fn history_keeps_asking_until_both_sides_answered() {
        let network = |note: Option<&str>| {
            Reading::Value(AppHistorySample {
                items: Vec::new(),
                complete: true,
                started_at_unix_ms: None,
                started_date: None,
                note: note.map(Text::from),
                cpu_since: None,
                cpu_note: None,
                querying: false,
            })
        };
        let data = |note: Option<&str>| {
            Ok(cpu_history::CpuData {
                start: 1,
                apps: Arc::default(),
                described: Arc::default(),
                note: note.map(str::to_owned),
            })
        };
        let of = |network, cpu: cpu_history::CpuView, pending| {
            combine_history(network, &cpu, pending)
                .get()
                .map(|s| (s.querying, s.cpu_note.as_deref().map(str::to_owned)))
        };
        let reading = Err("讀取中".to_owned());
        // 兩邊都沒好。
        assert_eq!(of(Reading::Loading, reading.clone(), true), None);
        // 只有一邊好了：繼續問。
        assert_eq!(of(Reading::Loading, data(None), false), Some((true, None)));
        assert_eq!(
            of(network(None), reading, true),
            Some((true, Some("讀取中".to_owned())))
        );
        // 兩邊都有結果（含失敗、逾時說明）：不再問。
        assert_eq!(of(network(None), data(None), false), Some((false, None)));
        assert_eq!(
            of(network(Some("查詢逾時")), Err("逾時".to_owned()), false),
            Some((false, Some("逾時".to_owned())))
        );
        // 重查失敗：舊資料照用，原因一起給。
        assert_eq!(
            of(network(None), data(Some("重查失敗")), false),
            Some((false, Some("重查失敗".to_owned())))
        );
    }

    #[test]
    fn slow_startup_job_times_out_without_replacing_the_in_flight_job() {
        let (entered, started) = sync_channel(1);
        let gate = Arc::new(std::sync::Barrier::new(2));
        let mut source = WinSource::with_service_hook(|| {});
        source.lists.startup = Some(Worker::new(1, 1, {
            let gate = gate.clone();
            move || {
                let (gate, entered) = (gate.clone(), entered.clone());
                move |_: startup::Running| {
                    entered.send(()).unwrap();
                    gate.wait();
                    startup::Sample {
                        found: Vec::new(),
                        complete: true,
                    }
                }
            }
        }));

        let first = source.startup_sample();
        started.recv_timeout(Duration::from_secs(2)).unwrap();
        let again = source.startup_sample();
        let started_too_soon = started.try_recv().is_ok();

        source.lists.startup_pending = Some(Instant::now() - QUERY_TIMEOUT);
        let timed_out = source.startup_sample();
        gate.wait();

        assert!(matches!(first, Reading::Loading));
        assert!(matches!(again, Reading::Loading));
        assert!(!started_too_soon);
        assert!(matches!(timed_out, Reading::TimedOut));

        // 逾時之後才查完：結果照用，不丟掉重查。
        let end = Instant::now() + Duration::from_secs(5);
        while matches!(source.startup_sample(), Reading::TimedOut) {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(started.try_recv().is_err());
    }

    /// 一直問到查到清單為止。
    fn listed(source: &mut WinSource) {
        let end = Instant::now() + Duration::from_secs(8);
        while !matches!(source.services(), Reading::Value(_)) {
            assert!(Instant::now() < end, "服務清單查不到");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn stop_service() -> tm_core::action::Action {
        tm_core::action::Action::Service {
            name: "Spooler".to_owned(),
            op: tm_core::action::ServiceOp::Stop,
        }
    }

    #[test]
    fn a_service_action_drops_the_cached_list_and_the_query_already_running() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let queries = Arc::new(AtomicUsize::new(0));
        let gate = Arc::new(std::sync::Mutex::new(()));
        let mut source = WinSource::with_service_hook({
            let (queries, gate) = (queries.clone(), gate.clone());
            move || {
                let _open = gate.lock().unwrap();
                queries.fetch_add(1, Ordering::SeqCst);
            }
        });
        listed(&mut source);
        // 新的那一次先擋住：查得快時它可能在下一行之前就回來，看起來像沒丟掉舊的。
        let held = gate.lock().unwrap();
        source.applied(&stop_service());
        assert!(matches!(source.services(), Reading::Loading), "不能給舊的");
        drop(held);
        listed(&mut source);

        // 動作之前就在查的那一次，結果也不能用。
        let held = gate.lock().unwrap();
        source.hosted_at = None;
        let before = queries.load(Ordering::SeqCst);
        let _ = source.services();
        source.applied(&stop_service());
        drop(held);
        listed(&mut source);
        assert!(queries.load(Ordering::SeqCst) >= before + 2);
    }

    #[test]
    fn refresh_drops_the_cached_service_list() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let queries = Arc::new(AtomicUsize::new(0));
        let gate = Arc::new(std::sync::Mutex::new(()));
        let mut source = WinSource::with_service_hook({
            let (queries, gate) = (queries.clone(), gate.clone());
            move || {
                let _open = gate.lock().unwrap();
                queries.fetch_add(1, Ordering::SeqCst);
            }
        });
        listed(&mut source);
        let before = queries.load(Ordering::SeqCst);
        // 同上：新的那一次先擋住。
        let held = gate.lock().unwrap();
        tm_core::Source::refresh(&mut source);
        assert!(matches!(source.services(), Reading::Loading), "不能給舊的");
        drop(held);
        listed(&mut source);
        assert!(queries.load(Ordering::SeqCst) > before);
    }

    #[test]
    fn a_startup_action_drops_the_result_read_before_it() {
        let (done, finished) = sync_channel(4);
        let mut source = WinSource::with_service_hook(|| {});
        source.lists.startup = Some(Worker::new(1, 1, move || {
            let done = done.clone();
            move |_: startup::Running| {
                done.send(()).unwrap();
                startup::Sample {
                    found: Vec::new(),
                    complete: true,
                }
            }
        }));
        assert!(matches!(source.startup_sample(), Reading::Loading));
        finished.recv_timeout(Duration::from_secs(2)).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        source.applied(&tm_core::action::Action::Startup {
            source: tm_core::StartupSource::Packaged {
                family: "測試".into(),
                task_id: "測試".into(),
            },
            enable: false,
        });
        assert!(matches!(source.startup_sample(), Reading::Loading));
    }

    #[test]
    fn priorities() {
        for (base, expected) in [
            (4, Priority::Low),
            (6, Priority::BelowNormal),
            (8, Priority::Normal),
            (10, Priority::AboveNormal),
            (13, Priority::High),
            (24, Priority::Realtime),
        ] {
            assert_eq!(priority(base), expected, "{base}");
        }
    }

    #[test]
    fn source_can_move_to_a_thread() {
        fn send<T: Send>() {}
        send::<WinSource>();
    }
    #[test]
    fn snapshot_does_not_wait_for_five_second_service_query() {
        let (entered, entering) = std::sync::mpsc::sync_channel(1);
        let mut source = WinSource::with_service_hook(move || {
            let _ = entered.try_send(());
            std::thread::sleep(Duration::from_secs(5));
        });
        entering.recv_timeout(Duration::from_secs(2)).unwrap();
        for at in [1, 1001] {
            let began = Instant::now();
            let snapshot = source.snapshot(at);
            assert!(
                began.elapsed() < Duration::from_millis(100),
                "{:?}: {:?}",
                began.elapsed(),
                source.timings()
            );
            assert!(
                snapshot
                    .processes
                    .iter()
                    .any(|p| p.key.pid == std::process::id())
            );
            assert_eq!(source.service_list.get().map(Vec::len), None);
        }
    }

    #[test]
    fn short_sleep_restarts_process_and_interface_baselines() {
        let mut source = WinSource::new();
        let first = source.sample(1000, 42..=42);
        let me = |snapshot: &Snapshot| {
            snapshot
                .processes
                .iter()
                .find(|p| p.key.pid == std::process::id())
                .unwrap()
                .cpu
        };
        assert_eq!(me(&first), Reading::Unsupported);
        let awake = source.sample(2000, 42..=42);
        assert!(me(&awake).get().is_some());
        let woke = source.sample(2001, 43..=43);
        assert!(woke.restarted);
        assert!(woke.processes.iter().all(|p| {
            [
                p.cpu.get().is_none(),
                p.disk.get().is_none(),
                p.network.get().is_none(),
                p.power_trend.get().is_none(),
                p.counters.cpu_utility.get().is_none(),
                p.counters.working_set_delta.get().is_none(),
                p.counters.page_fault_delta.get().is_none(),
            ]
            .into_iter()
            .all(|blank| blank)
        }));
        assert!(
            woke.perf
                .networks
                .iter()
                .all(|n| n.send_bps.get().is_none() && n.receive_bps.get().is_none())
        );
        assert!(woke.perf.cpu.utility.get().is_none());
        assert!(me(&source.sample(3001, 43..=43)).get().is_some());
    }
}
