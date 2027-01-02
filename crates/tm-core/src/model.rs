//! 資料型別：程序快照、效能快照、服務、啟動項目、使用者、連接埠。

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::reading::Reading;

pub type Text = Arc<str>;

/// 程式圖示：由上到下、非預乘的 BGRA，每列 `width × 4` 位元組。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconImage {
    pub width: u32,
    pub height: u32,
    pub bgra: Arc<[u8]>,
}

/// 程式的鑰匙。PID 會重用，一定要連建立時間一起看。
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct ProcessKey {
    pub pid: u32,
    /// 建立時間（Windows FILETIME 或任何單調遞增的值）。
    pub created: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    App,
    Background,
    Windows,
}

impl Category {
    pub const ALL: [Category; 3] = [Self::App, Self::Background, Self::Windows];

    pub fn label(self) -> &'static str {
        match self {
            Self::App => crate::t!(core::model::apps),
            Self::Background => crate::t!(core::model::background),
            Self::Windows => crate::t!(core::model::windows),
        }
    }

    pub fn kind(self) -> &'static str {
        match self {
            Self::App => crate::t!(core::model::apps),
            Self::Background => crate::t!(core::model::background),
            Self::Windows => crate::t!(core::model::windows),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    #[default]
    Running,
    Suspended,
    NotResponding,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => crate::t!(core::model::running),
            Self::Suspended => crate::t!(core::model::suspended),
            Self::NotResponding => crate::t!(core::model::not_responding),
        }
    }
}

/// 用電量分級（估算）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PowerLevel {
    VeryLow,
    Low,
    Moderate,
    High,
    VeryHigh,
}

impl PowerLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::VeryLow => crate::t!(core::model::power_very_low),
            Self::Low => crate::t!(core::model::power_low),
            Self::Moderate => crate::t!(core::model::power_moderate),
            Self::High => crate::t!(core::model::power_high),
            Self::VeryHigh => crate::t!(core::model::power_very_high),
        }
    }
}

/// 名稱後面要加的身分：服務主機裡的服務、瀏覽器子程序的類型。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Role {
    /// 「服務主機: 〈名稱〉」。
    ServiceHost(Text),
    /// 「〈應用程式〉: 轉譯器」。
    Child(Text),
}

/// 不太會變的部分，每個程式只查一次，快照之間共用。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProcessKind {
    #[default]
    Normal,
    SystemIdle,
    SystemInterrupts,
    /// 取樣之間就結束的程序用掉的 CPU。
    ShortLived,
}

#[derive(Clone, Debug)]
pub struct ProcessInfo {
    pub kind: ProcessKind,
    /// 顯示名稱（例如「Google Chrome」）。
    pub name: Text,
    /// 檔名（例如 `chrome.exe`）。
    pub image: Text,
    pub category: Category,
    /// Windows 只給父 PID；是不是同一個父程式由 `rows` 用建立時間核對。
    pub parent_pid: Option<u32>,
    /// 簽章驗證通過時是簽署者，不然是版本資訊自己寫的公司名（可以亂寫）。
    pub publisher: Reading<Text>,
    /// 數位簽章；背景查，還沒查到是 `Loading`。
    pub signature: Reading<Signature>,
    pub description: Reading<Text>,
    pub path: Reading<Text>,
    pub command_line: Reading<Text>,
    pub user: Reading<Text>,
    pub architecture: Reading<Text>,
    pub role: Option<Role>,
    /// 「詳細資料」多出來、不太會變的欄位。
    pub traits: Traits,
    pub icon: Reading<Arc<IconImage>>,
}

/// 執行檔的數位簽章驗證結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signature {
    /// 內嵌或型錄簽章通過驗證。
    Verified,
    Unsigned,
    /// 有簽章但驗不過（檔案被改過、憑證不受信任或已撤銷）。
    Invalid,
    /// 讀不到檔案或算不出雜湊，不下結論。
    Unreadable,
    /// 檔案在網路位置，不檢查。
    NotCheckedNetwork,
}

impl Signature {
    pub fn label(self) -> &'static str {
        match self {
            Self::Verified => crate::t!(core::model::verified),
            Self::Unsigned => crate::t!(core::model::unsigned),
            Self::Invalid => crate::t!(core::model::invalid),
            Self::Unreadable => crate::t!(core::model::unreadable),
            Self::NotCheckedNetwork => crate::t!(core::model::not_checked_network),
        }
    }
}

impl ProcessInfo {
    /// 處理程序頁顯示的名稱。
    pub fn display_name(&self) -> std::borrow::Cow<'_, str> {
        let name = crate::i18n::relabel_program(&self.name);
        match &self.role {
            Some(Role::ServiceHost(service)) => {
                format!("{name}: {}", crate::i18n::service_list(service)).into()
            }
            Some(Role::Child(kind)) => format!("{name}: {}", crate::i18n::code_text(kind)).into(),
            None => name,
        }
    }
}

/// 「詳細資料」的固定屬性。
#[derive(Clone, Debug, Default)]
pub struct Traits {
    pub package_name: Reading<Text>,
    pub session_id: Reading<u32>,
    pub job_object_id: Reading<u32>,
    pub os_context: Reading<Text>,
    /// 「32 位元」「64 位元」。
    pub platform: Reading<Text>,
    pub elevated: Reading<bool>,
    pub uac_virtualization: Reading<Text>,
    pub data_execution_prevention: Reading<Text>,
    pub enterprise_context: Reading<Text>,
    pub stack_protection: Reading<Text>,
    pub control_flow_guard: Reading<Text>,
    pub dpi_awareness: Reading<Text>,
    pub isolation: Reading<Text>,
}

/// 「詳細資料」會一直變的數字。
#[derive(Clone, Copy, Debug, Default)]
pub struct Counters {
    /// CPU 公用程式（乘上處理器效能比）。
    pub cpu_utility: Reading<f32>,
    pub cycles: Reading<u64>,
    /// 累計處理器時間，100 奈秒為單位（`Process::cpu_seconds` 的細版）。
    pub cpu_100ns: Reading<u64>,
    pub peak_working_set: Reading<u64>,
    pub working_set_delta: Reading<i64>,
    /// 記憶體 (私人工作集)；`Process::memory` 是使用中的那一個。
    pub private_working_set: Reading<u64>,
    pub shared_working_set: Reading<u64>,
    pub paged_pool: Reading<u64>,
    pub nonpaged_pool: Reading<u64>,
    pub page_faults: Reading<u64>,
    pub page_fault_delta: Reading<u64>,
    pub base_priority: Reading<Priority>,
    pub user_objects: Reading<u32>,
    pub gdi_objects: Reading<u32>,
    pub io_reads: Reading<u64>,
    pub io_writes: Reading<u64>,
    pub io_other: Reading<u64>,
    pub io_read_bytes: Reading<u64>,
    pub io_write_bytes: Reading<u64>,
    pub io_other_bytes: Reading<u64>,
    /// 網路每秒位元，不含本機迴路；網路欄切百分比時用（分母是實體網卡速率）。
    pub network_external: Reading<u64>,
    pub power_throttling: Reading<bool>,
    pub gpu_dedicated: Reading<u64>,
    pub gpu_shared: Reading<u64>,
    pub npu_dedicated: Reading<u64>,
    pub npu_shared: Reading<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Priority {
    Low,
    BelowNormal,
    Normal,
    AboveNormal,
    High,
    Realtime,
}

impl Priority {
    pub fn label(self) -> &'static str {
        match self {
            Self::Low => crate::t!(core::model::priority_low),
            Self::BelowNormal => crate::t!(core::model::priority_below_normal),
            Self::Normal => crate::t!(core::model::priority_normal),
            Self::AboveNormal => crate::t!(core::model::priority_above_normal),
            Self::High => crate::t!(core::model::priority_high),
            Self::Realtime => crate::t!(core::model::priority_realtime),
        }
    }
}

/// 一個實體引擎在同一張介面卡上的身分。
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct GpuEngineId {
    pub adapter: u64,
    pub physical: u32,
    pub engine: u32,
}

/// 一個程式在某一刻的狀態。
#[derive(Clone, Debug)]
pub struct Process {
    pub key: ProcessKey,
    pub info: Arc<ProcessInfo>,
    pub status: Status,
    pub efficiency: bool,
    /// 占整台 CPU 的百分比。
    pub cpu: Reading<f32>,
    pub cpu_seconds: Reading<u64>,
    /// 私有工作集（位元組）。
    pub memory: Reading<u64>,
    pub working_set: Reading<u64>,
    pub commit: Reading<u64>,
    /// 每秒位元組。
    pub disk: Reading<u64>,
    /// 每秒位元。
    pub network: Reading<u64>,
    pub gpu: Reading<f32>,
    pub gpu_engine: Reading<Text>,
    /// 各個實體 GPU 引擎的負載，供群組合計。
    pub gpu_engines: Arc<[(GpuEngineId, f32)]>,
    pub npu: Reading<f32>,
    pub npu_engine: Reading<Text>,
    pub power: Reading<PowerLevel>,
    pub power_trend: Reading<PowerLevel>,
    /// `power_trend` 背後的分數，合併列加總用；沒有趨勢時是 0。
    pub power_trend_score: f32,
    pub threads: Reading<u32>,
    pub handles: Reading<u32>,
    /// 在聽的連接埠。
    pub ports: Arc<[u16]>,
    pub counters: Counters,
    /// 看得到的最上層視窗標題（沒標題的不列）。
    pub windows: Arc<[Text]>,
    /// 這個程序裡執行中的服務：（服務名稱, 顯示名稱）。
    pub services: Arc<[(Text, Text)]>,
}

impl Process {
    /// 系統插斷是合成列，沒有可供操作的 PID。
    pub fn display_pid(&self) -> Option<u32> {
        (!matches!(
            self.info.kind,
            ProcessKind::SystemInterrupts | ProcessKind::ShortLived
        ))
        .then_some(self.key.pid)
    }
}

/// 開機後不會變的硬體資訊。
#[derive(Clone, Debug, Default)]
pub struct Hardware {
    /// 上次開機韌體（BIOS）花的秒數。
    pub bios_seconds: Reading<f32>,
    pub cpu_name: Text,
    pub base_ghz: Reading<f32>,
    pub sockets: Reading<u32>,
    pub cores: Reading<u32>,
    pub logical: u32,
    /// 每個邏輯處理器屬於哪個 NUMA 節點（順序同 [`CpuSample::logical`]）。
    pub numa_nodes: Vec<u16>,
    pub virtualization: Reading<bool>,
    pub l1_bytes: Reading<u64>,
    pub l2_bytes: Reading<u64>,
    pub l3_bytes: Reading<u64>,
    pub memory_total: u64,
    pub memory_speed_mts: Reading<u32>,
    pub memory_slots: Reading<(u32, u32)>,
    pub memory_form: Reading<Text>,
    pub memory_reserved: Reading<u64>,
    pub memory_maximum: Reading<u64>,
    /// 每個插槽：容量與速度；空的是 `None`。
    pub memory_modules: Vec<Option<(u64, u32)>>,
    pub hyper_v: Reading<bool>,
    pub virtual_machine: Reading<bool>,
    pub virtual_processors: Reading<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct CpuSample {
    pub total: Reading<f32>,
    pub kernel: Reading<f32>,
    pub logical: Reading<Vec<Option<f32>>>,
    /// 與 logical、parked 相同順序的 (群組, 編號)。
    pub logical_ids: Vec<(u16, u16)>,
    pub speed_ghz: Reading<f32>,
    pub processes: Reading<u32>,
    pub threads: Reading<u32>,
    pub handles: Reading<u32>,
    pub uptime_seconds: Reading<u64>,
    /// CPU 公用程式。
    pub utility: Reading<f32>,
    /// 停駐中的邏輯處理器。
    pub parked: Reading<Vec<Option<bool>>>,
    /// 整顆封裝的瓦數（`Energy Meter` 計數器；不是每台電腦都有）。
    pub package_watts: Reading<f32>,
    /// Windows 回報的效能上限（%）。
    pub performance_limit: Reading<f32>,
    /// 與 logical 相同順序的實際時脈。
    pub core_ghz: Vec<Option<f32>>,
}

#[derive(Clone, Debug, Default)]
pub struct MemorySample {
    pub in_use: Reading<u64>,
    pub compressed: Reading<u64>,
    pub modified: Reading<u64>,
    pub standby: Reading<u64>,
    pub free: Reading<u64>,
    pub available: Reading<u64>,
    pub committed: Reading<u64>,
    pub commit_limit: Reading<u64>,
    pub cached: Reading<u64>,
    pub paged_pool: Reading<u64>,
    pub nonpaged_pool: Reading<u64>,
    /// 壓縮省下的量。
    pub compression_saved: Reading<u64>,
}

#[derive(Clone, Debug)]
pub struct DiskSample {
    pub disk_number: u32,
    /// 「磁碟 0 (C:)」。
    pub name: Text,
    pub model: Text,
    pub kind: Reading<Text>,
    pub capacity: Reading<u64>,
    pub active: Reading<f32>,
    pub read: Reading<u64>,
    pub write: Reading<u64>,
    pub response_ms: Reading<f32>,
    pub formatted: Reading<u64>,
    pub system_disk: Reading<bool>,
    pub page_file: Reading<bool>,
    /// 這顆上面每個代號的剩餘空間。
    pub volumes: Vec<Volume>,
    /// 剩餘空間實際查過幾次；沒變就是同一次查到的舊數字。
    pub space_reads: u64,
    pub temperature_c: Reading<f32>,
    /// 認磁碟本身的代號（型號加序號的雜湊，不含序號原文）；讀不到是 `None`。
    pub id: Option<Text>,
    /// 休眠中：沒有去查，剩餘空間是上次的。
    pub asleep: bool,
}

#[derive(Clone, Debug)]
pub struct Volume {
    /// 「C:」。
    pub letter: Text,
    /// 目前使用者還能用的位元組。
    pub free: u64,
    pub total: u64,
    /// BitLocker 鎖住：沒有剩餘空間可言。
    pub locked: bool,
}

#[derive(Clone, Debug)]
pub struct NetworkSample {
    /// 網路介面 LUID，可傳給 Source::set_view。
    pub interface_id: u64,
    pub name: Text,
    pub adapter: Text,
    pub send_bps: Reading<u64>,
    pub receive_bps: Reading<u64>,
    pub ssid: Reading<Text>,
    pub signal_percent: Reading<u8>,
    pub ipv4: Reading<Text>,
    pub ipv6: Reading<Text>,
    pub connected: bool,
    /// 「802.11be」「乙太網路」、行動網路的 GPRS～5G。
    pub connection_type: Reading<Text>,
    pub dns_name: Reading<Text>,
    pub domain_name: Reading<Text>,
    pub device_name: Reading<Text>,
    pub provider: Reading<Text>,
    pub details: NetworkDetails,
    /// 虛擬介面（VPN、虛擬機的虛擬網卡）：它的流量也會走實體網卡，加總時不算。
    pub is_virtual: bool,
}

/// 兩個路徑是不是同一個（不分大小寫）。每秒要比很多次，不另外配置字串。
pub fn same_path(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(char::to_lowercase)
        .eq(b.chars().flat_map(char::to_lowercase))
}

/// 合計流量要算哪幾張網卡：有實體網卡時不算虛擬的（它的流量也走實體那張）；
/// 整台只有虛擬網卡（例如虛擬機）就照算。
pub fn counted<T>(all: &[T], is_virtual: impl Fn(&T) -> bool) -> impl Iterator<Item = &T> {
    let any_real = all.iter().any(|n| !is_virtual(n));
    all.iter().filter(move |n| !any_real || !is_virtual(n))
}

/// 「網路詳細資料」表格的一欄（一張介面卡）。
#[derive(Clone, Copy, Debug, Default)]
pub struct NetworkDetails {
    pub utilization: Reading<f32>,
    pub link_bps: Reading<u64>,
    pub transmit_link_bps: Reading<u64>,
    pub receive_link_bps: Reading<u64>,
    pub state: Reading<bool>,
    pub bytes: TrafficCount,
    pub unicast: TrafficCount,
    pub non_unicast: TrafficCount,
}

/// 傳送與接收：累計量、每個間隔的量、輸送量百分比。合計由兩邊相加。
#[derive(Clone, Copy, Debug, Default)]
pub struct TrafficCount {
    pub sent: Reading<u64>,
    pub received: Reading<u64>,
    pub sent_per_interval: Reading<u64>,
    pub received_per_interval: Reading<u64>,
    pub sent_throughput: Reading<f32>,
    pub received_throughput: Reading<f32>,
}

/// GPU 與 NPU 同一種形狀。
#[derive(Clone, Debug)]
pub struct AcceleratorSample {
    pub adapter_id: u64,
    pub name: Text,
    pub model: Text,
    /// 整合式（跟系統共用記憶體）。
    pub integrated: Reading<bool>,
    pub utilization: Reading<f32>,
    pub engines: Vec<(Text, Reading<f32>, GpuEngineId)>,
    pub dedicated_used: Reading<u64>,
    pub dedicated_total: Reading<u64>,
    pub shared_used: Reading<u64>,
    pub shared_total: Reading<u64>,
    /// `asleep` 時是休眠前最後一次查到的（沒查到過就沒有）。
    pub temperature_c: Reading<f32>,
    /// 獨立顯示卡休眠中：沒有去查溫度。
    pub asleep: bool,
    pub driver_version: Reading<Text>,
    pub directx: Reading<Text>,
    pub location: Reading<Text>,
    pub driver_date: Reading<Text>,
    pub reserved_memory: Reading<u64>,
    /// 多卡連結的編號。
    pub link: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct PerfSample {
    pub cpu: CpuSample,
    pub memory: MemorySample,
    pub disks: Vec<DiskSample>,
    pub networks: Vec<NetworkSample>,
    pub gpus: Vec<AcceleratorSample>,
    pub npus: Vec<AcceleratorSample>,
    /// `None`＝沒有電池，畫面上完全不出現。
    pub battery: Option<crate::battery::BatterySample>,
}

/// 一次取到的全部即時資料。
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub at_ms: u64,
    pub processes: Vec<Process>,
    pub perf: Arc<PerfSample>,
    pub hardware: Arc<Hardware>,
    /// 中斷過（睡眠、暫停回來），差值重新起算；曲線要在這裡斷開。
    pub restarted: bool,
    /// 這次取樣前電腦睡了多久（毫秒）；沒睡是 0。
    pub slept_ms: u64,
    /// 四張連接埠表與程序身分均已取得。
    pub ports_complete: bool,
    /// 「AI 留下的」（見 [`crate::ai_left`]），按過「留著」的不在裡面。
    pub ai_left: std::sync::Arc<[crate::ai_left::AiLeft]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceState {
    Running,
    Stopped,
    Starting,
    Stopping,
    Continuing,
    Pausing,
    Paused,
}

impl ServiceState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => crate::t!(core::model::service_running),
            Self::Stopped => crate::t!(core::model::service_stopped),
            Self::Starting => crate::t!(core::model::service_starting),
            Self::Stopping => crate::t!(core::model::service_stopping),
            Self::Continuing => crate::t!(core::model::service_continuing),
            Self::Pausing => crate::t!(core::model::service_pausing),
            Self::Paused => crate::t!(core::model::service_paused),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Service {
    pub name: Text,
    pub pid: Option<u32>,
    pub process_key: Option<ProcessKey>,
    pub description: Text,
    pub state: ServiceState,
    pub group: Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupImpact {
    None,
    NotMeasured,
    Low,
    Medium,
    High,
}

impl StartupImpact {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => crate::t!(core::model::impact_none),
            Self::NotMeasured => crate::t!(core::model::impact_not_measured),
            Self::Low => crate::t!(core::model::impact_low),
            Self::Medium => crate::t!(core::model::impact_medium),
            Self::High => crate::t!(core::model::impact_high),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartupScope {
    CurrentUser,
    AllUsers,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartupSource {
    Registry {
        scope: StartupScope,
        view_32_bit: bool,
        key: Text,
        value_name: Text,
    },
    Folder {
        scope: StartupScope,
        path: Text,
    },
    Packaged {
        family: Text,
        task_id: Text,
    },
}

impl StartupSource {
    /// 同一個項目每次讀都一樣的識別（使用者範圍、登錄檢視、路徑）。
    pub fn key(&self) -> Text {
        match self {
            Self::Registry {
                scope,
                view_32_bit,
                key,
                value_name,
            } => format!("registry|{scope:?}|{view_32_bit}|{key}|{value_name}"),
            Self::Folder { scope, path } => format!("folder|{scope:?}|{path}"),
            Self::Packaged { family, task_id } => format!("packaged|{family}|{task_id}"),
        }
        .into()
    }

    /// 這個項目自己的名字：登錄值名稱、捷徑檔名、工作代號。
    pub fn entry_name(&self) -> &str {
        match self {
            Self::Registry { value_name, .. } => value_name,
            Self::Folder { path, .. } => path.rsplit('\\').next().unwrap_or(path),
            Self::Packaged { task_id, .. } => task_id,
        }
    }
}

#[derive(Clone, Debug)]
pub struct StartupItem {
    pub name: Text,

    pub publisher: Reading<Text>,
    pub signature: Reading<Signature>,
    pub enabled: bool,
    pub impact: Reading<StartupImpact>,
    pub source: StartupSource,
    pub kind: Text,
    pub disk_bytes: Reading<u64>,
    pub cpu_ms: Reading<u64>,
    pub running: bool,
    pub command_line: Reading<Text>,
    /// 停用的時間（畫面文字）。
    pub disabled_at: Reading<Text>,
    /// 停用時間的 Unix 毫秒，供排序。
    pub disabled_at_ms: Reading<u64>,
    pub icon: Reading<Arc<IconImage>>,
}

#[derive(Clone, Debug)]
pub struct User {
    pub name: Text,
    /// 完整帳戶名稱（「顯示完整的帳戶名稱」）。
    pub full_name: Reading<Text>,
    /// 識別碼（工作階段 ID）。
    pub session: u32,
    /// 「主控台」、RDP。
    pub session_name: Reading<Text>,
    pub client_name: Reading<Text>,
    pub status: Text,
}

#[derive(Clone, Debug)]
pub struct Connection {
    pub protocol: Text,
    pub local_address: Text,
    pub local_port: u16,
    pub remote: Option<(Text, u16)>,
    pub state: Text,
    pub pid: u32,
    pub process_key: Option<ProcessKey>,
    /// Docker 在聽的連接埠是哪個容器的。
    pub container: Option<Text>,
}

#[derive(Clone, Debug)]
pub struct ConnectionSample {
    pub items: Vec<Connection>,
    pub complete: bool,
    /// Windows 錯誤碼，只有四張表都失敗才填。
    pub table_error: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct StartupSample {
    pub items: Vec<StartupItem>,
    pub complete: bool,
}

#[derive(Clone, Debug)]
pub struct AppHistorySample {
    pub items: Vec<AppHistory>,
    pub complete: bool,
    /// 查詢期間的起點（Unix epoch 起算的毫秒）。
    pub started_at_unix_ms: Option<u64>,
    /// 同一個起點的本地時間文字。
    pub started_date: Option<Text>,
    /// 查不到或不完整時，畫面上寫的原因。
    pub note: Option<Text>,
    /// 有值＝CPU 時間來自系統紀錄，這是它的起始日。
    pub cpu_since: Option<Text>,
    /// 沒用系統紀錄、或只能顯示上次查到的系統紀錄的原因。
    pub cpu_note: Option<Text>,
    /// 網路或 CPU 還有一邊沒有任何結果：要繼續問。
    pub querying: bool,
}

/// 開著某個檔案的一個程序。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileUser {
    pub key: ProcessKey,
    pub name: Text,
    pub status: FileUserStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileUserStatus {
    Active,
    Ended,
    Unverified,
}

/// 「應用程式歷程記錄」的一列。
#[derive(Clone, Debug)]
pub struct AppHistory {
    pub attribution_id: Text,
    pub name: Text,
    pub cpu_seconds: Reading<u64>,
    pub network_bytes: Reading<u64>,
    pub metered_bytes: Reading<u64>,
    pub non_metered_bytes: Reading<u64>,
    pub notification_bytes: Reading<u64>,
    pub download_bytes: Reading<u64>,
    pub upload_bytes: Reading<u64>,
    pub icon: Reading<Arc<IconImage>>,
    pub kind: HistoryKind,
    /// 給人看的路徑或套件代號。
    pub path: Text,
}

/// 歷程項目的種類：預設只列市集應用程式，後三種各併成一列。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HistoryKind {
    Package,
    #[default]
    Program,
    Uninstalled,
    Remote,
    System,
}

#[cfg(test)]
#[test]
fn startup_entries_are_named_by_value_file_or_task() {
    let folder = StartupSource::Folder {
        scope: StartupScope::CurrentUser,
        path: r"C:\Users\me\Startup\My Tool.lnk".into(),
    };
    assert_eq!(folder.entry_name(), "My Tool.lnk");
    let packaged = StartupSource::Packaged {
        family: "Vendor.App_x".into(),
        task_id: "AppStart".into(),
    };
    assert_eq!(packaged.entry_name(), "AppStart");
}

#[cfg(test)]
mod counted_tests {
    #[test]
    fn virtual_cards_count_only_when_there_is_nothing_else() {
        let sum =
            |cards: &[(u32, bool)]| -> u32 { super::counted(cards, |c| c.1).map(|c| c.0).sum() };
        assert_eq!(sum(&[(1, false), (10, true), (2, false)]), 3);
        assert_eq!(sum(&[(10, true), (20, true)]), 30);
    }
}
