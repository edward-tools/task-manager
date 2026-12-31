//! GPU 與 NPU：裝置用 DXCore 認（NPU 看裝置類型），數字用效能計數器，
//! 溫度用 D3DKMT，驅動日期與位置用 SetupAPI。
//! 整張卡的記憶體一律用 `GPU Adapter Memory`，不把各程序加總（共享表面會重複算）。

use std::collections::{BTreeMap, HashMap};
use std::ffi::c_void;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tm_core::source::GpuReading;
use tm_core::{AcceleratorSample, ProcessKey, Reading, Text};
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::*;
use windows::Win32::Foundation::{DEVPROPKEY, FILETIME, LUID, SYSTEMTIME};
use windows::Win32::Graphics::DXCore::*;
use windows::Win32::System::Power::CM_POWER_DATA;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::System::Time::FileTimeToSystemTime;
use windows::core::GUID;

use crate::background::Worker;
use crate::pdh::{Counter, Query, Values};
use crate::sys::{Key, utf16_string};
use crate::track::reading;

const HARDWARE_GPU: u128 = 0xb69eb219_3ded_4464_979f_a00bd4687006;
const HARDWARE_NPU: u128 = 0xd46140c4_add7_451b_9e56_06fe8c3b58ed;
const D3D11_GRAPHICS: u128 = 0x8c47866b_7583_450d_f0f0_6bada895af4b;
const D3D12_CORE_COMPUTE: u128 = 0x248e2800_a793_4724_abaa_23a6de1be090;

#[derive(Clone, Debug)]
pub struct Adapter {
    pub luid: u64,
    pub npu: bool,
    pub model: Text,
    /// 「GPU 0」「NPU 0」。
    pub name: Text,
    dedicated_total: Reading<u64>,
    shared_total: Reading<u64>,
    driver_version: Reading<Text>,
    driver_date: Reading<Text>,
    directx: Reading<Text>,
    location: Reading<Text>,
    integrated: Reading<bool>,
    /// 同型號的裝置節點，用來問電源狀態。
    devnodes: Vec<u32>,
}

fn property<T: Default>(adapter: &IDXCoreAdapter, which: DXCoreAdapterProperty) -> Option<T> {
    let mut value = T::default();
    // SAFETY: 大小即 T。
    unsafe {
        adapter.GetProperty(
            which,
            size_of::<T>(),
            (&mut value as *mut T).cast::<c_void>(),
        )
    }
    .ok()?;
    Some(value)
}

fn description(adapter: &IDXCoreAdapter) -> String {
    // SAFETY: 先問大小再讀。
    unsafe {
        let size = adapter.GetPropertySize(DriverDescription).unwrap_or(0);
        let mut bytes = vec![0u8; size];
        if size == 0
            || adapter
                .GetProperty(DriverDescription, size, bytes.as_mut_ptr().cast())
                .is_err()
        {
            return String::new();
        }
        String::from_utf8_lossy(&bytes)
            .trim_end_matches('\0')
            .to_owned()
    }
}

pub fn version_text(version: u64) -> String {
    format!(
        "{}.{}.{}.{}",
        version >> 48,
        (version >> 32) & 0xffff,
        (version >> 16) & 0xffff,
        version & 0xffff
    )
}

pub fn feature_level_text(level: u32) -> Option<String> {
    let (major, minor) = (level >> 12, (level >> 8) & 0xf);
    (major > 0).then(|| format!("12 (FL {major}.{minor})"))
}

/// Windows 記下的每張卡的 D3D12 功能等級（不用自己建裝置、不載入顯示驅動）。
fn directx(luid: u64, model: &str) -> Reading<Text> {
    const BASE: &str = r"SOFTWARE\Microsoft\DirectX";
    let Some(base) = Key::open(HKEY_LOCAL_MACHINE, BASE, Default::default()) else {
        return Reading::Unsupported;
    };
    let entries: Vec<Key> = base
        .subkeys()
        .iter()
        .filter_map(|name| {
            Key::open(
                HKEY_LOCAL_MACHINE,
                &format!(r"{BASE}\{name}"),
                Default::default(),
            )
        })
        .collect();
    let found = entries
        .iter()
        .find(|k| k.qword("AdapterLuid") == Some(luid))
        .or_else(|| {
            entries
                .iter()
                .find(|k| k.string("Description").as_deref() == Some(model))
        });
    reading(
        found
            .and_then(|k| k.dword("MaxD3D12FeatureLevel"))
            .and_then(feature_level_text)
            .map(Text::from),
    )
}

struct Device {
    node: u32,
    names: Vec<String>,
    date: Option<String>,
    version: Option<String>,
    location: Option<String>,
}

fn device_property(set: HDEVINFO, info: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<Vec<u8>> {
    let mut kind = DEVPROPTYPE::default();
    let mut buffer = vec![0u8; 1024];
    let mut needed = 0u32;
    // SAFETY: 緩衝長度由 slice 給。
    unsafe {
        SetupDiGetDevicePropertyW(
            set,
            info,
            key,
            &mut kind,
            Some(&mut buffer),
            Some(&mut needed),
            0,
        )
    }
    .ok()?;
    buffer.truncate(needed as usize);
    Some(buffer)
}

fn filetime_date(data: &[u8]) -> Option<String> {
    let value = u64::from_le_bytes(data.get(..8)?.try_into().ok()?);
    let file = FILETIME {
        dwLowDateTime: value as u32,
        dwHighDateTime: (value >> 32) as u32,
    };
    let mut date = SYSTEMTIME::default();
    // SAFETY: 兩個都有效。
    unsafe { FileTimeToSystemTime(&file, &mut date) }.ok()?;
    Some(format!("{}/{}/{}", date.wYear, date.wMonth, date.wDay))
}

/// 顯示與運算加速器兩個裝置類別。
fn devices() -> Vec<Device> {
    let mut out = Vec::new();
    for class in [
        GUID::from_u128(0x4d36e968_e325_11ce_bfc1_08002be10318),
        GUID::from_u128(0xf01a9d53_3ff6_48d2_9f97_c8a7004be10c),
    ] {
        // SAFETY: 列舉完一定銷毀清單。
        unsafe {
            let Ok(set) = SetupDiGetClassDevsW(Some(&class), None, None, DIGCF_PRESENT) else {
                continue;
            };
            for index in 0.. {
                let mut info = SP_DEVINFO_DATA {
                    cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
                    ..Default::default()
                };
                if SetupDiEnumDeviceInfo(set, index, &mut info).is_err() {
                    break;
                }
                let text = |key: &DEVPROPKEY| {
                    device_property(set, &info, key)
                        .map(|d| utf16_string(&d))
                        .filter(|t| !t.is_empty())
                };
                out.push(Device {
                    node: info.DevInst,
                    names: [&DEVPKEY_Device_FriendlyName, &DEVPKEY_Device_DeviceDesc]
                        .into_iter()
                        .filter_map(text)
                        .collect(),
                    date: device_property(set, &info, &DEVPKEY_Device_DriverDate)
                        .and_then(|d| filetime_date(&d)),
                    version: text(&DEVPKEY_Device_DriverVersion),
                    location: text(&DEVPKEY_Device_LocationInfo),
                });
            }
            let _ = SetupDiDestroyDeviceInfoList(set);
        }
    }
    out
}

/// 實體裝置的清單。驅動更新、插拔後重新呼叫。
pub fn adapters() -> Vec<Adapter> {
    // SAFETY: DXCore 工廠與清單都是 COM 物件，離開時釋放。
    let Ok(factory) = (unsafe { DXCoreCreateAdapterFactory::<IDXCoreAdapterFactory>() }) else {
        return Vec::new();
    };
    let mut found: BTreeMap<u64, IDXCoreAdapter> = BTreeMap::new();
    for attribute in [
        HARDWARE_GPU,
        HARDWARE_NPU,
        D3D11_GRAPHICS,
        D3D12_CORE_COMPUTE,
    ] {
        // SAFETY: 屬性陣列在呼叫期間有效。
        let list = unsafe {
            factory.CreateAdapterList::<IDXCoreAdapterList>(&[GUID::from_u128(attribute)])
        };
        let Ok(list) = list else { continue };
        // SAFETY: 索引在範圍內。
        for i in 0..unsafe { list.GetAdapterCount() } {
            // SAFETY: 同上。
            let Ok(adapter) = (unsafe { list.GetAdapter::<IDXCoreAdapter>(i) }) else {
                continue;
            };
            // Microsoft Basic Render Driver 是軟體的，不列。
            if property::<u8>(&adapter, IsHardware) != Some(1) {
                continue;
            }
            if let Some(luid) = property::<LUID>(&adapter, InstanceLuid) {
                let luid = (luid.HighPart as u32 as u64) << 32 | u64::from(luid.LowPart);
                found.insert(luid, adapter);
            }
        }
    }
    let devices = devices();
    let mut counts = [0, 0];
    found
        .into_iter()
        .map(|(luid, adapter)| {
            // SAFETY: GUID 在呼叫期間有效。
            let npu = unsafe { adapter.IsAttributeSupported(&GUID::from_u128(HARDWARE_NPU)) };
            let model = description(&adapter);
            let index = &mut counts[usize::from(npu)];
            let name = format!("{} {index}", if npu { "NPU" } else { "GPU" });
            *index += 1;
            let device = devices.iter().find(|d| d.names.contains(&model));
            let version = property::<u64>(&adapter, DriverVersion)
                .filter(|v| *v != 0)
                .map(version_text)
                .or_else(|| device.and_then(|d| d.version.clone()));
            Adapter {
                devnodes: devices
                    .iter()
                    .filter(|d| d.names.contains(&model))
                    .map(|d| d.node)
                    .collect(),
                luid,
                npu,
                name: name.into(),
                dedicated_total: reading(property::<u64>(&adapter, DedicatedAdapterMemory)),
                shared_total: reading(property::<u64>(&adapter, SharedSystemMemory)),
                driver_version: reading(version.map(Text::from)),
                driver_date: reading(device.and_then(|d| d.date.clone()).map(Text::from)),
                directx: directx(luid, &model),
                integrated: reading(property::<u8>(&adapter, IsIntegrated).map(|v| v != 0)),
                location: reading(device.and_then(|d| d.location.clone()).map(Text::from)),
                model: model.into(),
            }
        })
        .collect()
}

/// 裝置最近的電源狀態（1＝D0、2～4＝D1～D3）。讀的是 Windows 記著的值，不開顯示卡。
fn power_state(node: u32) -> Option<i32> {
    let mut data = CM_POWER_DATA::default();
    let mut size = size_of::<CM_POWER_DATA>() as u32;
    let mut kind = DEVPROPTYPE::default();
    // SAFETY: 緩衝大小即結構大小。
    let status = unsafe {
        CM_Get_DevNode_PropertyW(
            node,
            &DEVPKEY_Device_PowerData,
            &mut kind,
            Some((&mut data as *mut CM_POWER_DATA).cast()),
            &mut size,
            0,
        )
    };
    (status == CR_SUCCESS).then_some(data.PD_MostRecentPowerState.0)
}

/// 睡著（D1～D3）就不查；醒著或讀不到照查。同型號有好幾張時，全部睡著才算。
fn read_card(
    nodes: &[u32],
    state: impl Fn(u32) -> Option<i32>,
    temperature: impl FnOnce() -> Reading<f32>,
) -> GpuReading {
    let asleep = !nodes.is_empty() && nodes.iter().all(|&node| matches!(state(node), Some(2..=4)));
    GpuReading {
        temperature_c: if asleep {
            Reading::Unsupported
        } else {
            temperature()
        },
        asleep,
    }
}

/// 一張卡：（LUID, 裝置節點）。
type Card = (u64, Vec<u32>);

/// 開著以來每張卡最後一次查到的溫度。
type LastSeen = Arc<Mutex<HashMap<u64, f32>>>;

/// 睡著的卡補上最後一次查到的溫度（`asleep` 讓用的人知道那是舊的）；沒查到過就維持沒有。
fn remember(last: &mut HashMap<u64, f32>, luid: u64, mut found: GpuReading) -> GpuReading {
    if let Some(&now) = found.temperature_c.get() {
        last.insert(luid, now);
    } else if found.asleep
        && let Some(&before) = last.get(&luid)
    {
        found.temperature_c = Reading::Value(before);
    }
    found
}

fn read_cards(cards: &[Card], last: &LastSeen) -> HashMap<u64, GpuReading> {
    cards
        .iter()
        .map(|(luid, nodes)| {
            let found = read_card(nodes, power_state, || temperature(*luid));
            let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
            (*luid, remember(&mut last, *luid, found))
        })
        .collect()
}

/// 0.1 °C；0 或問不到是拿不到。
fn temperature(luid: u64) -> Reading<f32> {
    let mut open = D3DKMT_OPENADAPTERFROMLUID {
        AdapterLuid: LUID {
            LowPart: luid as u32,
            HighPart: (luid >> 32) as i32,
        },
        hAdapter: 0,
    };
    // SAFETY: 開了一定關；資料結構大小相符。
    unsafe {
        if D3DKMTOpenAdapterFromLuid(&mut open).0 < 0 {
            return Reading::Unsupported;
        }
        let mut data = D3DKMT_ADAPTER_PERFDATA::default();
        let mut query = D3DKMT_QUERYADAPTERINFO {
            hAdapter: open.hAdapter,
            Type: KMTQAITYPE_ADAPTERPERFDATA,
            pPrivateDriverData: (&mut data as *mut D3DKMT_ADAPTER_PERFDATA).cast(),
            PrivateDriverDataSize: size_of::<D3DKMT_ADAPTER_PERFDATA>() as u32,
        };
        let status = D3DKMTQueryAdapterInfo(&mut query);
        let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
            hAdapter: open.hAdapter,
        });
        if status.0 < 0 || data.Temperature == 0 {
            Reading::Unsupported
        } else {
            Reading::Value(data.Temperature as f32 / 10.0)
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Instance<'a> {
    pub pid: Option<u32>,
    pub luid: u64,
    pub phys: u32,
    pub engine: Option<(u32, &'a str)>,
}

/// `pid_12_luid_0x00000000_0x0000ABCD_phys_0_eng_3_engtype_3D` 這類實例名稱。
pub fn instance(name: &str) -> Option<Instance<'_>> {
    let pid = match name.strip_prefix("pid_") {
        Some(rest) => Some(rest.split('_').next()?.parse().ok()?),
        None => None,
    };
    let at = name.find("luid_0x")?;
    let mut parts = name[at + 5..].split('_');
    let mut hex = || u64::from_str_radix(parts.next()?.strip_prefix("0x")?, 16).ok();
    let (high, low) = (hex()?, hex()?);
    if parts.next()? != "phys" {
        return None;
    }
    let phys = parts.next()?.parse().ok()?;
    let engine = name.find("_eng_").and_then(|at| {
        let rest = &name[at + 5..];
        let number = rest.split('_').next()?.parse().ok()?;
        let kind = rest.split_once("engtype_").map_or("", |(_, k)| k);
        Some((number, kind))
    });
    Some(Instance {
        pid,
        luid: high << 32 | low,
        phys,
        engine,
    })
}

/// 一個程式在 GPU（或 NPU）上的量，各欄獨立判斷是否可用。
#[derive(Clone, Debug, Default)]
pub struct Usage {
    pub utilization: Reading<f32>,
    pub engine: Reading<Text>,
    pub engines: Arc<[(tm_core::GpuEngineId, f32)]>,
    pub dedicated: Reading<u64>,
    pub shared: Reading<u64>,
}

#[derive(Default)]
pub struct Frame {
    pub gpus: Vec<AcceleratorSample>,
    pub npus: Vec<AcceleratorSample>,
    pub gpu: HashMap<ProcessKey, Usage>,
    pub npu: HashMap<ProcessKey, Usage>,
}

impl Frame {
    pub fn clear_rates(&mut self) {
        for usage in self.gpu.values_mut().chain(self.npu.values_mut()) {
            usage.utilization = Reading::Unsupported;
            usage.engine = Reading::Unsupported;
            usage.engines = Arc::from([]);
        }
        for card in self.gpus.iter_mut().chain(&mut self.npus) {
            card.utilization = Reading::Unsupported;
            for (_, value, _) in &mut card.engines {
                *value = Reading::Unsupported;
            }
        }
    }
}

#[derive(Default)]
pub struct Counts {
    engines: Option<Values>,
    process_memory: [Option<Values>; 2],
    adapter_memory: [Option<Values>; 2],
}

impl Counts {
    /// 引擎使用率是跟上一次取樣相減算的：上一次不是同一個程序（或沒核對到）就不算。
    pub fn invalidate_reused_engines(
        &mut self,
        previous: &HashMap<u32, ProcessKey>,
        current: &HashMap<u32, ProcessKey>,
    ) {
        for (name, value) in self.engines.iter_mut().flatten() {
            if let Some(pid) = instance(name).and_then(|i| i.pid)
                && let Some(new) = current.get(&pid)
                && previous.get(&pid) != Some(new)
            {
                *value = None;
            }
        }
    }
}

pub struct Gpu {
    query: Query,
    engine: Counter,
    process_dedicated: Counter,
    process_shared: Counter,
    adapter_dedicated: Counter,
    adapter_shared: Counter,
}

impl Gpu {
    pub fn new() -> Self {
        let mut query = Query::new();
        let engine = query.add(r"\GPU Engine(*)\Utilization Percentage");
        let process_dedicated = query.add(r"\GPU Process Memory(*)\Dedicated Usage");
        let process_shared = query.add(r"\GPU Process Memory(*)\Shared Usage");
        let adapter_dedicated = query.add(r"\GPU Adapter Memory(*)\Dedicated Usage");
        let adapter_shared = query.add(r"\GPU Adapter Memory(*)\Shared Usage");
        query.collect(false);
        Self {
            query,
            engine,
            process_dedicated,
            process_shared,
            adapter_dedicated,
            adapter_shared,
        }
    }

    pub fn sample(&mut self, restarted: bool) -> Counts {
        self.query.collect(restarted);
        Counts {
            engines: self.query.rates(self.engine),
            process_memory: [
                self.query.values(self.process_dedicated),
                self.query.values(self.process_shared),
            ],
            adapter_memory: [
                self.query.values(self.adapter_dedicated),
                self.query.values(self.adapter_shared),
            ],
        }
    }
}

enum DeviceUpdate {
    Adapters(Vec<Adapter>),
    Temperatures(HashMap<u64, GpuReading>),
}

/// 明確要時剛查到的值，幾秒內重複問就用它。
pub type Asked<T> = Arc<Mutex<Option<(Instant, T)>>>;
const REUSE: Duration = Duration::from_secs(5);

/// 鎖著查：同時來的要求也只查一次。
pub fn on_demand<T: Clone>(asked: &Asked<T>, now: Instant, query: impl FnOnce() -> T) -> T {
    let mut asked = asked.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((at, found)) = &*asked
        && now.saturating_duration_since(*at) < REUSE
    {
        return found.clone();
    }
    let found = query();
    *asked = Some((now, found.clone()));
    found
}

pub struct Devices {
    worker: Worker<Vec<u64>, DeviceUpdate>,
    adapters: Vec<Adapter>,
    temperatures: HashMap<u64, GpuReading>,
    seen: LastSeen,
    pending: bool,
    last: Option<Instant>,
    /// 畫面上看得到溫度的卡。
    watching: Vec<u64>,
}

/// 多久做一次背景工作。沒在看溫度時只剩每分鐘列一次顯示卡，溫度完全不查：
/// 每次查都可能把筆電的獨立顯示卡叫醒。
fn temperature_every(watching: bool) -> Duration {
    Duration::from_secs(if watching { 5 } else { 60 })
}

/// 畫面上看得到的才查。
fn watched(cards: &[Card], watching: &[u64]) -> Vec<Card> {
    cards
        .iter()
        .filter(|c| watching.contains(&c.0))
        .cloned()
        .collect()
}

fn cards(adapters: &[Adapter]) -> Vec<Card> {
    adapters
        .iter()
        .map(|a| (a.luid, a.devnodes.clone()))
        .collect()
}

impl Devices {
    pub fn new() -> Self {
        let seen = LastSeen::default();
        let by_worker = seen.clone();
        let worker = Worker::new(1, 1, move || {
            let seen = by_worker.clone();
            let mut last_enum: Option<Instant> = None;
            let mut all = Vec::new();
            move |watching: Vec<u64>| {
                if last_enum.is_none_or(|at| at.elapsed() >= Duration::from_secs(60)) {
                    let found = adapters();
                    all = cards(&found);
                    last_enum = Some(Instant::now());
                    DeviceUpdate::Adapters(found)
                } else {
                    DeviceUpdate::Temperatures(read_cards(&watched(&all, &watching), &seen))
                }
            }
        });
        Self {
            worker,
            adapters: Vec::new(),
            temperatures: HashMap::new(),
            seen,
            pending: false,
            last: None,
            watching: Vec::new(),
        }
    }

    pub fn watch(&mut self, gpus: Vec<u64>) {
        // 多了要看的卡：不等下一輪。
        if gpus.iter().any(|id| !self.watching.contains(id)) {
            self.last = None;
        }
        self.watching = gpus;
    }

    /// 當下查一次（可在別的執行緒跑）；`only` 沒給就是全部的卡。
    pub fn query(
        &self,
        only: Option<&[u64]>,
    ) -> impl FnOnce() -> HashMap<u64, GpuReading> + Send + use<> {
        let mut asked = cards(&self.adapters);
        if let Some(only) = only {
            asked = watched(&asked, only);
        }
        let seen = self.seen.clone();
        move || read_cards(&asked, &seen)
    }

    pub fn assemble(&mut self, counts: Counts, keys: &HashMap<u32, ProcessKey>) -> Frame {
        if let Some(result) = self.worker.poll() {
            self.pending = false;
            match result {
                DeviceUpdate::Adapters(adapters) => {
                    self.temperatures
                        .retain(|id, _| adapters.iter().any(|a| a.luid == *id));
                    self.adapters = adapters;
                    self.last = None;
                }
                DeviceUpdate::Temperatures(temperatures) => {
                    // 這次查的時候還沒要看的卡：下一輪就查，不等五秒。
                    let all = self.adapters.iter().all(|a| {
                        !self.watching.contains(&a.luid) || temperatures.contains_key(&a.luid)
                    });
                    self.temperatures = temperatures;
                    self.last = all.then(Instant::now);
                }
            }
        }
        if !self.pending
            && self
                .last
                .is_none_or(|t| t.elapsed() >= temperature_every(!self.watching.is_empty()))
        {
            self.pending = self.worker.submit(self.watching.clone());
        }
        assemble(&self.adapters, counts, keys, |id| {
            // 沒在看的不拿舊數字充當現在的溫度。
            self.temperatures
                .get(&id)
                .filter(|_| self.watching.contains(&id))
                .copied()
                .unwrap_or_default()
        })
    }
}

fn add(total: &mut Option<f64>, value: Option<f64>) {
    *total = total.zip(value).map(|(a, b)| a + b);
}

fn busiest<T>(total: &mut Option<(f32, T)>, value: Option<f64>, detail: T) -> bool {
    let Some(value) = value else { return false };
    let value = value.clamp(0.0, 100.0) as f32;
    if total.as_ref().is_none_or(|(old, _)| value > *old) {
        *total = Some((value, detail));
    }
    true
}

type EngineKey = (u64, u32, u32, String);

fn assemble(
    adapters: &[Adapter],
    counts: Counts,
    keys: &HashMap<u32, ProcessKey>,
    temperature: impl Fn(u64) -> GpuReading,
) -> Frame {
    let mut frame = Frame::default();
    let find = |luid| adapters.iter().find(|a| a.luid == luid);
    let mut per_engine: BTreeMap<EngineKey, Option<f64>> = BTreeMap::new();
    let mut per_process: BTreeMap<(u32, EngineKey), Option<f64>> = BTreeMap::new();
    for (name, &value) in counts.engines.iter().flatten() {
        let Some(Instance {
            pid,
            luid,
            phys,
            engine: Some((number, kind)),
        }) = instance(name)
        else {
            continue;
        };
        let key = (luid, phys, number, kind.to_owned());
        // 整張卡的值：剛出現、還沒有速率的程式不讓整格變成未知，加已知的就好。
        let total = per_engine.entry(key.clone()).or_insert(None);
        if let Some(value) = value {
            *total = Some(total.unwrap_or(0.0) + value);
        }
        if let Some(pid) = pid.filter(|p| keys.contains_key(p)) {
            add(per_process.entry((pid, key)).or_insert(Some(0.0)), value);
        }
    }
    for npu in [false, true] {
        if !adapters.iter().any(|a| a.npu == npu) {
            continue;
        }
        let mut totals = HashMap::new();
        let mut loads: HashMap<u32, Vec<(tm_core::GpuEngineId, f32)>> = HashMap::new();
        let mut invalid = std::collections::HashSet::new();
        for ((pid, (luid, physical, engine, kind)), value) in &per_process {
            let Some(adapter) = find(*luid).filter(|a| a.npu == npu) else {
                continue;
            };
            let total = totals.entry(*pid).or_insert(None);
            if !busiest(total, *value, (&adapter.name, kind)) {
                invalid.insert(*pid);
            } else if !npu && let Some(value) = value.filter(|v| *v > 0.0) {
                loads.entry(*pid).or_default().push((
                    tm_core::GpuEngineId {
                        adapter: *luid,
                        physical: *physical,
                        engine: *engine,
                    },
                    value.clamp(0.0, 100.0) as f32,
                ));
            }
        }
        let memory = counts.process_memory.each_ref().map(|values| {
            let mut memory = HashMap::new();
            for (name, &value) in values.iter().flatten() {
                if let Some(Instance {
                    pid: Some(pid),
                    luid,
                    ..
                }) = instance(name)
                    && keys.contains_key(&pid)
                    && find(luid).is_some_and(|a| a.npu == npu)
                {
                    add(memory.entry(pid).or_insert(Some(0.0)), value);
                }
            }
            values.as_ref().map(|_| memory)
        });
        let map = if npu { &mut frame.npu } else { &mut frame.gpu };
        for (&pid, &key) in keys {
            let peak = totals.remove(&pid).flatten();
            let valid = counts.engines.is_some() && !invalid.contains(&pid);
            let utilization = reading(valid.then(|| peak.map_or(0.0, |(v, _)| v)));
            let engine = reading(valid.then(|| {
                peak.filter(|(v, _)| *v > 0.0).map_or_else(
                    || "".into(),
                    |(_, (card, kind))| format!("{card} - {kind}").into(),
                )
            }));
            let bytes = |slot: usize| {
                reading(
                    memory[slot]
                        .as_ref()
                        .and_then(|m| m.get(&pid).copied().unwrap_or(Some(0.0)).map(|v| v as u64)),
                )
            };
            map.insert(
                key,
                Usage {
                    utilization,
                    engine,
                    engines: loads.remove(&pid).unwrap_or_default().into(),
                    dedicated: bytes(0),
                    shared: bytes(1),
                },
            );
        }
    }
    let used = |values: &Option<Values>, luid: u64| {
        reading(values.as_ref().and_then(|values| {
            let mut found = false;
            let mut total = Some(0.0);
            for (name, &value) in values {
                if instance(name).is_some_and(|i| i.luid == luid) {
                    found = true;
                    add(&mut total, value);
                }
            }
            found.then_some(total).flatten().map(|v| v as u64)
        }))
    };
    for adapter in adapters {
        let mut names = HashMap::new();
        let mut list = Vec::new();
        let mut peak = None;
        for ((luid, physical, engine, kind), &value) in &per_engine {
            if *luid != adapter.luid {
                continue;
            }
            let times = names.entry(kind).or_insert(0);
            let label: Text = if *times == 0 {
                kind.as_str().into()
            } else {
                format!("{kind} {times}").into()
            };
            *times += 1;
            busiest(&mut peak, value, ());
            list.push((
                label,
                reading(value.map(|v| v.clamp(0.0, 100.0) as f32)),
                tm_core::GpuEngineId {
                    adapter: *luid,
                    physical: *physical,
                    engine: *engine,
                },
            ));
        }
        let heat = temperature(adapter.luid);
        let sample = AcceleratorSample {
            adapter_id: adapter.luid,
            name: adapter.name.clone(),
            model: adapter.model.clone(),
            integrated: adapter.integrated,
            utilization: reading(peak.map(|(v, ())| v)),
            engines: list,
            dedicated_used: used(&counts.adapter_memory[0], adapter.luid),
            dedicated_total: adapter.dedicated_total,
            shared_used: used(&counts.adapter_memory[1], adapter.luid),
            shared_total: adapter.shared_total,
            temperature_c: heat.temperature_c,
            asleep: heat.asleep,
            driver_version: adapter.driver_version.clone(),
            directx: adapter.directx.clone(),
            location: adapter.location.clone(),
            driver_date: adapter.driver_date.clone(),
            reserved_memory: Reading::Unsupported,
            link: None,
        };
        if adapter.npu {
            frame.npus.push(sample);
        } else {
            frame.gpus.push(sample);
        }
    }
    frame
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_explicit_request_asks_once_and_reuses_it_for_a_few_seconds() {
        let count = std::cell::Cell::new(0);
        let query = || {
            count.set(count.get() + 1);
            count.get()
        };
        let asked = Asked::default();
        let start = Instant::now();
        assert_eq!(on_demand(&asked, start, query), 1);
        assert_eq!(on_demand(&asked, start + Duration::from_secs(4), query), 1);
        assert_eq!(on_demand(&asked, start + Duration::from_secs(6), query), 2);
    }

    #[test]
    fn a_sleeping_card_is_not_asked_for_its_temperature() {
        let asked = std::cell::Cell::new(0);
        let read = |nodes: &[u32], state: Option<i32>| {
            read_card(
                nodes,
                |_| state,
                || {
                    asked.set(asked.get() + 1);
                    Reading::Value(40.)
                },
            )
        };
        // D1～D3：睡著，不查。
        for state in 2..=4 {
            let found = read(&[7], Some(state));
            assert!(found.asleep && found.temperature_c == Reading::Unsupported);
        }
        assert_eq!(asked.get(), 0);
        // D0、讀不到、找不到裝置：照查。
        for (nodes, state) in [(&[7][..], Some(1)), (&[7], None), (&[], Some(4))] {
            let found = read(nodes, state);
            assert!(!found.asleep && found.temperature_c == Reading::Value(40.));
        }
        assert_eq!(asked.get(), 3);
    }

    #[test]
    fn a_sleeping_card_keeps_its_last_temperature() {
        let mut last = HashMap::new();
        let read = |celsius: Reading<f32>, asleep| GpuReading {
            temperature_c: celsius,
            asleep,
        };
        let asleep = read(Reading::Unsupported, true);
        // 沒查到過：維持沒有。
        assert_eq!(remember(&mut last, 1, asleep), asleep);
        remember(&mut last, 1, read(Reading::Value(45.), false));
        assert_eq!(
            remember(&mut last, 1, asleep),
            read(Reading::Value(45.), true)
        );
        // 別張卡不借用；醒著查不到時不拿舊的充數。
        assert_eq!(remember(&mut last, 2, asleep), asleep);
        let awake = read(Reading::Unsupported, false);
        assert_eq!(remember(&mut last, 1, awake), awake);
    }

    #[test]
    fn only_the_cards_on_screen_are_asked() {
        let all: Vec<Card> = vec![(1, vec![]), (2, vec![])];
        assert!(watched(&all, &[]).is_empty());
        assert_eq!(watched(&all, &[2]), [(2, vec![])]);
    }

    /// 這台電腦的顯示卡：電源狀態與溫度（手動跑，只讀）。
    #[test]
    #[ignore]
    fn print_the_cards_of_this_machine() {
        for adapter in adapters() {
            println!(
                "{} {:?} 電源 {:?} {:?}",
                adapter.model,
                adapter.devnodes,
                adapter
                    .devnodes
                    .iter()
                    .map(|&n| power_state(n))
                    .collect::<Vec<_>>(),
                read_card(&adapter.devnodes, power_state, || temperature(adapter.luid)),
            );
        }
    }

    fn adapter(luid: u64, npu: bool, name: &str) -> Adapter {
        Adapter {
            luid,
            npu,
            model: "x".into(),
            name: name.into(),
            dedicated_total: Reading::Value(8),
            shared_total: Reading::Value(8),
            driver_version: Reading::Unsupported,
            driver_date: Reading::Unsupported,
            directx: Reading::Unsupported,
            location: Reading::Unsupported,
            integrated: Reading::Unsupported,
            devnodes: Vec::new(),
        }
    }

    #[test]
    fn instance_names() {
        let found = instance("pid_12_luid_0x00000001_0x0000ABCD_phys_0_eng_3_engtype_Compute 0");
        assert_eq!(
            found,
            Some(Instance {
                pid: Some(12),
                luid: 0x1_0000_abcd,
                phys: 0,
                engine: Some((3, "Compute 0")),
            })
        );
        assert_eq!(
            instance("luid_0x00000000_0x0000000F_phys_0").unwrap().luid,
            15
        );
        assert_eq!(instance("_Total"), None);
        assert_eq!(version_text(0x0020_0000_7d1f_1389), "32.0.32031.5001");
        assert_eq!(feature_level_text(0xc200).as_deref(), Some("12 (FL 12.2)"));
    }

    /// PID 換人那一輪核對不到、不會記進上一次；下一輪的使用率還是拿前一個程序相減的，不能算。
    #[test]
    fn a_rate_measured_against_another_process_is_dropped() {
        let key = |pid, created| ProcessKey { pid, created };
        let mut counts = Counts {
            engines: Some(
                [7, 8]
                    .map(|pid| {
                        let name = format!("pid_{pid}_luid_0x0_0x1_phys_0_eng_0_engtype_3D");
                        (name, Some(50.0))
                    })
                    .into_iter()
                    .collect(),
            ),
            ..Counts::default()
        };
        let previous = HashMap::from([(8, key(8, 1))]);
        let current = HashMap::from([(7, key(7, 2)), (8, key(8, 1))]);
        counts.invalidate_reused_engines(&previous, &current);
        let left: Vec<_> = counts.engines.iter().flatten().map(|(_, v)| *v).collect();
        assert_eq!(left.iter().flatten().count(), 1);
        assert!(
            counts
                .engines
                .iter()
                .flatten()
                .all(|(name, value)| value.is_some() == name.starts_with("pid_8_"))
        );
    }

    #[test]
    fn physical_engines_and_each_counter_status_are_independent() {
        let adapters = [adapter(1, false, "GPU 0"), adapter(2, true, "NPU 0")];
        let values = |list: &[(&str, Option<f64>)]| {
            Some(list.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect())
        };
        let key = |pid| ProcessKey { pid, created: 10 };
        let keys = (1..=4).map(|pid| (pid, key(pid))).collect();
        let frame = assemble(
            &adapters,
            Counts {
                engines: values(&[
                    ("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3D", Some(30.0)),
                    ("pid_1_luid_0x0_0x1_phys_1_eng_0_engtype_3D", Some(41.0)),
                    ("pid_2_luid_0x0_0x1_phys_0_eng_0_engtype_3D", Some(25.0)),
                    ("pid_2_luid_0x0_0x2_phys_0_eng_0_engtype_Compute", None),
                    ("pid_3_luid_0x0_0x1_phys_0_eng_1_engtype_Copy", None),
                    ("pid_5_luid_0x0_0x1_phys_0_eng_0_engtype_3D", Some(3.0)),
                ]),
                process_memory: [
                    values(&[
                        ("pid_1_luid_0x0_0x1_phys_0", Some(100.0)),
                        ("pid_2_luid_0x0_0x1_phys_0", None),
                    ]),
                    values(&[("pid_2_luid_0x0_0x1_phys_0", Some(50.0))]),
                ],
                adapter_memory: [values(&[("luid_0x0_0x1_phys_0", Some(120.0))]), None],
            },
            &keys,
            |_| GpuReading::default(),
        );
        assert_eq!(frame.gpu[&key(1)].utilization, Reading::Value(41.0));
        assert_eq!(
            frame.gpu[&key(1)].engine.get().map(|e| &**e),
            Some("GPU 0 - 3D")
        );
        assert_eq!(frame.gpu[&key(2)].dedicated, Reading::Unsupported);
        assert_eq!(frame.gpu[&key(2)].shared, Reading::Value(50));
        assert_eq!(frame.npu[&key(2)].utilization, Reading::Unsupported);
        assert_eq!(frame.gpu[&key(3)].utilization, Reading::Unsupported);
        assert_eq!(frame.gpu[&key(4)].utilization, Reading::Value(0.0));
        assert!(!frame.gpu.contains_key(&key(5)));
        assert_eq!(frame.gpus[0].utilization, Reading::Value(58.0));
        assert_eq!(frame.gpus[0].engines[0].1, Reading::Value(58.0));
        assert_eq!(frame.gpus[0].engines[2].1, Reading::Value(41.0));
        assert_eq!(frame.gpus[0].dedicated_used, Reading::Value(120));
        assert_eq!(frame.gpus[0].shared_used, Reading::Unsupported);
        assert_eq!(frame.npus[0].utilization, Reading::Unsupported);
    }
}
