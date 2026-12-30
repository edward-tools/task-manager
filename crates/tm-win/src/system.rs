//! CPU、記憶體與開機後不變的硬體資訊。

use tm_core::{CpuSample, Hardware, MemorySample, Reading, Text};
use windows::Win32::System::Power::{
    CallNtPowerInformation, PROCESSOR_POWER_INFORMATION, ProcessorInformation,
};
use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::{
    ALL_PROCESSOR_GROUPS, GetActiveProcessorCount, GetActiveProcessorGroupCount,
    IsProcessorFeaturePresent, PF_SECOND_LEVEL_ADDRESS_TRANSLATION, PF_VIRT_FIRMWARE_ENABLED,
};

use crate::pdh::{Counter, Query, Values};
use crate::sys::{Key, read_u16, read_u32, read_u64};
use crate::track::reading;

#[derive(Debug, Default, PartialEq)]
pub struct Topology {
    pub sockets: u32,
    pub cores: u32,
    /// L1、L2、L3 合計位元組。
    pub caches: [u64; 3],
    /// NUMA 節點：（節點, 群組, 遮罩）。
    pub nodes: Vec<(u16, u16, u64)>,
}

/// 每個邏輯處理器屬於哪個節點；`nodes` 是（節點, 群組, 遮罩）。
pub fn node_of(ids: &[(u16, u16)], nodes: &[(u16, u16, u64)]) -> Vec<u16> {
    ids.iter()
        .map(|&(group, number)| {
            nodes
                .iter()
                .find(|n| n.1 == group && number < 64 && n.2 >> number & 1 != 0)
                .map_or(0, |n| n.0)
        })
        .collect()
}

/// `GetLogicalProcessorInformationEx(RelationAll)` 的緩衝。
pub fn topology(buffer: &[u8]) -> Topology {
    let mut out = Topology::default();
    let mut at = 0;
    while let (Some(relation), Some(size)) = (read_u32(buffer, at), read_u32(buffer, at + 4)) {
        let size = size as usize;
        if size < 8 || at + size > buffer.len() {
            break;
        }
        match relation {
            0 => out.cores += 1,
            // NUMA_NODE_RELATIONSHIP：節點編號在 +8、群組數在 +30（舊系統寫 0＝一個），
            // 之後每 16 位元組一個 (遮罩, 群組)。
            1 => {
                let node = read_u32(buffer, at + 8).unwrap_or(0) as u16;
                for i in 0..read_u16(buffer, at + 30).unwrap_or(0).max(1) as usize {
                    let entry = at + 32 + i * 16;
                    if let (Some(mask), Some(group)) =
                        (read_u64(buffer, entry), read_u16(buffer, entry + 8))
                    {
                        out.nodes.push((node, group, mask));
                    }
                }
            }
            3 => out.sockets += 1,
            2 => {
                // CACHE_RELATIONSHIP：Level u8 在 +8，CacheSize u32 在 +12。
                let level = buffer[at + 8] as usize;
                if (1..=3).contains(&level) {
                    out.caches[level - 1] += u64::from(read_u32(buffer, at + 12).unwrap_or(0));
                }
            }
            _ => {}
        }
        at += size;
    }
    out
}

#[derive(Debug, Default)]
pub struct Smbios {
    pub slots: Option<u32>,
    pub maximum: Option<u64>,
    /// 每個插槽：（位元組, MT/s）；空的是 `None`。
    pub modules: Vec<Option<(u64, u32)>>,
    pub form: Option<&'static str>,
}

/// SMBIOS 的外型代碼；韌體只寫「其他／未知」就是查不到。
fn form_factor(code: u8) -> Option<&'static str> {
    Some(match code {
        0x03 => "SIMM",
        0x04 => "SIP",
        0x05 => tm_core::i18n::code::CHIP,
        0x06 => "DIP",
        0x07 => "ZIP",
        0x08 => tm_core::i18n::code::PROPRIETARY,
        0x09 => "DIMM",
        0x0a => "TSOP",
        0x0b => tm_core::i18n::code::ROW_OF_CHIPS,
        0x0c => "RIMM",
        0x0d => "SODIMM",
        0x0e => "SRIMM",
        0x0f => "FB-DIMM",
        0x10 => "Die",
        _ => return None,
    })
}

/// SMBIOS 結構表（不含前面 8 位元組的表頭）的第 16、17 型。
pub fn smbios(table: &[u8]) -> Smbios {
    let mut out = Smbios::default();
    let mut at = 0;
    while at + 4 <= table.len() {
        let (kind, length) = (table[at], table[at + 1] as usize);
        if length < 4 || at + length > table.len() {
            break;
        }
        let s = &table[at..at + length];
        match kind {
            // 實體記憶體陣列
            16 => {
                out.slots = read_u16(s, 0x0d).map(u32::from);
                let kb = read_u32(s, 0x07);
                out.maximum = match kb {
                    Some(0x8000_0000) => read_u64(s, 0x0f),
                    Some(0) | None => None,
                    Some(kb) => Some(u64::from(kb) * 1024),
                };
            }
            // 記憶體裝置
            17 => {
                let size = read_u16(s, 0x0c).unwrap_or(0);
                if size == 0 || size == 0xffff {
                    out.modules.push(None);
                } else {
                    let megabytes = if size == 0x7fff {
                        u64::from(read_u32(s, 0x1c).unwrap_or(0))
                    } else if size & 0x8000 != 0 {
                        u64::from(size & 0x7fff) / 1024
                    } else {
                        u64::from(size)
                    };
                    let speed = read_u16(s, 0x20)
                        .filter(|v| *v != 0)
                        .or_else(|| read_u16(s, 0x15))
                        .unwrap_or(0);
                    out.form = s.get(0x0e).and_then(|c| form_factor(*c));
                    out.modules
                        .push(Some((megabytes * 1024 * 1024, u32::from(speed))));
                }
            }
            127 => break,
            _ => {}
        }
        // 字串區以兩個 0 結束。
        let mut end = at + length;
        while end + 1 < table.len() && !(table[end] == 0 && table[end + 1] == 0) {
            end += 1;
        }
        at = end + 2;
    }
    out
}

fn topology_now() -> Topology {
    let mut length = 0u32;
    // SAFETY: 先問大小，再給足夠的緩衝。
    unsafe {
        let _ = GetLogicalProcessorInformationEx(RelationAll, None, &mut length);
        let mut buffer = vec![0u64; length as usize / 8 + 1];
        if GetLogicalProcessorInformationEx(
            RelationAll,
            Some(buffer.as_mut_ptr().cast()),
            &mut length,
        )
        .is_err()
        {
            return Topology::default();
        }
        topology(std::slice::from_raw_parts(
            buffer.as_ptr().cast::<u8>(),
            length as usize,
        ))
    }
}

fn smbios_now() -> Smbios {
    // SAFETY: 先問大小。
    unsafe {
        let size = GetSystemFirmwareTable(RSMB, 0, None);
        let mut buffer = vec![0u8; size as usize];
        if size <= 8 || GetSystemFirmwareTable(RSMB, 0, Some(&mut buffer)) != size {
            return Smbios::default();
        }
        smbios(&buffer[8..])
    }
}

fn memory_status() -> Option<MEMORYSTATUSEX> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: dwLength 已填。
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    Some(status)
}

/// （在虛擬機器裡, 有 Hypervisor）。
fn hypervisor() -> (bool, bool) {
    let present = std::arch::x86_64::__cpuid(1).ecx >> 31 & 1 != 0;
    if !present {
        return (false, false);
    }
    let vendor = std::arch::x86_64::__cpuid(0x4000_0000);
    let microsoft = vendor.ebx == u32::from_le_bytes(*b"Micr");
    // 根分割區（開著 Hyper-V 的實體機）有建立分割區的權限。
    let root = microsoft && std::arch::x86_64::__cpuid(0x4000_0003).ebx & 1 != 0;
    (!root, true)
}

pub fn hardware(logical: u32) -> Hardware {
    let topology = topology_now();
    let smbios = smbios_now();
    let cpu = Key::open(
        HKEY_LOCAL_MACHINE,
        r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        Default::default(),
    );
    let total = memory_status().map_or(0, |m| m.ullTotalPhys);
    let mut installed = 0u64;
    // SAFETY: 輸出。
    let installed = unsafe { GetPhysicallyInstalledSystemMemory(&mut installed) }
        .is_ok()
        .then_some(installed * 1024);
    let (virtual_machine, present) = hypervisor();
    // SAFETY: 唯讀查詢。
    let (virtualization, slat) = unsafe {
        (
            IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED).as_bool(),
            IsProcessorFeaturePresent(PF_SECOND_LEVEL_ADDRESS_TRANSLATION).as_bool(),
        )
    };
    let used = smbios.modules.iter().filter(|m| m.is_some()).count() as u32;
    let nonzero = |v: u64| reading((v > 0).then_some(v));
    let bios_seconds = Key::open(
        HKEY_LOCAL_MACHINE,
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Power",
        Default::default(),
    )
    .and_then(|k| k.dword("FwPOSTTime"))
    .filter(|ms| *ms > 0)
    .map(|ms| ms as f32 / 1000.0);
    Hardware {
        bios_seconds: reading(bios_seconds),
        cpu_name: cpu
            .as_ref()
            .and_then(|k| k.string("ProcessorNameString"))
            .map(|n| n.trim().to_owned())
            .unwrap_or_default()
            .into(),
        base_ghz: reading(base_mhz().map(|mhz| mhz as f32 / 1000.0)),
        sockets: reading((topology.sockets > 0).then_some(topology.sockets)),
        cores: reading((topology.cores > 0).then_some(topology.cores)),
        logical,
        numa_nodes: node_of(&logical_ids(), &topology.nodes),
        virtualization: Reading::Value(virtualization || present),
        l1_bytes: nonzero(topology.caches[0]),
        l2_bytes: nonzero(topology.caches[1]),
        l3_bytes: nonzero(topology.caches[2]),
        memory_total: total,
        memory_speed_mts: reading(
            smbios
                .modules
                .iter()
                .flatten()
                .map(|m| m.1)
                .filter(|s| *s > 0)
                .max(),
        ),
        memory_slots: reading(smbios.slots.filter(|s| *s > 0).map(|slots| (used, slots))),
        memory_form: reading(smbios.form.map(Text::from)),
        memory_reserved: reading(installed.and_then(|i| i.checked_sub(total))),
        // 有些韌體填的上限比裝著的還少，那就不可信。
        memory_maximum: reading(
            smbios
                .maximum
                .filter(|max| installed.is_none_or(|i| *max >= i)),
        ),
        memory_modules: smbios.modules,
        hyper_v: Reading::Value(slat || present),
        virtual_machine: Reading::Value(virtual_machine),
        virtual_processors: reading(virtual_machine.then_some(logical)),
    }
}

/// 基本速度（MHz）；效能核心與效率核心不同時取最高的。
///
/// 不用登錄檔的 `~MHz`：那是時間戳記的頻率，有些 CPU 跟基本速度差很多。
fn base_mhz() -> Option<u32> {
    // SAFETY: 唯讀查詢。
    let count = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) } as usize;
    let mut list = vec![PROCESSOR_POWER_INFORMATION::default(); count];
    // SAFETY: 緩衝夠放全部的邏輯處理器，沒填到的是 0。
    let status = unsafe {
        CallNtPowerInformation(
            ProcessorInformation,
            None,
            0,
            Some(list.as_mut_ptr().cast()),
            std::mem::size_of_val(list.as_slice()) as u32,
        )
    };
    status
        .is_ok()
        .then(|| list.iter().map(|p| p.MaxMhz).max())
        .flatten()
        .filter(|mhz| *mhz > 0)
}

/// 現在的速度：Windows 的實際頻率；沒有這個計數器才用基本速度 × 效能比。
fn speed_ghz(actual_mhz: Option<f32>, ratio: Option<f32>, base_ghz: Option<f32>) -> Option<f32> {
    actual_mhz
        .filter(|mhz| *mhz > 0.0)
        .map(|mhz| mhz / 1000.0)
        .or_else(|| Some(base_ghz? * ratio? / 100.0))
}

pub fn logical_ids() -> Vec<(u16, u16)> {
    // SAFETY: 唯讀處理器群組拓撲。
    unsafe {
        (0..GetActiveProcessorGroupCount())
            .flat_map(|group| (0..GetActiveProcessorCount(group) as u16).map(move |n| (group, n)))
            .collect()
    }
}

/// 依系統群組拓撲對齊實例，無效與缺漏各留一個空位。
/// 讀到 0 不是「0 GHz」，是沒有值。
fn core_ghz(read: Vec<Option<f32>>) -> Vec<Option<f32>> {
    read.into_iter()
        .map(|ghz| ghz.filter(|g| *g > 0.0))
        .collect()
}

fn per_processor<T>(
    values: Option<&Values>,
    ids: &[(u16, u16)],
    map: impl Fn(f64) -> T,
) -> Vec<Option<T>> {
    ids.iter()
        .map(|&(group, number)| {
            values?
                .get(&format!("{group},{number}"))
                .copied()
                .flatten()
                .map(&map)
        })
        .collect()
}

/// `Energy Meter` 的 `Power` 單位是毫瓦；每個插槽一個 `..._PKG`，加起來。
/// 在 Ryzen AI Max+ 395 上核對過：整顆約 90～100 W、各核心 2～9 W。
/// 沒人在看瓦數時隔多久讀一次：讀到的值最舊不超過 5 秒。
/// 最慢的更新速度是 4 秒一次，門檻低一些才不會因為差幾毫秒又多等一輪。
const POWER_EVERY_MS: u64 = 3_500;

/// 處理器瓦數另開一個查詢：讀一次電表約 2.5 毫秒，是整份效能計數器其他部分的好幾倍。
/// 沒讀的取樣沿用上一次的值（那段時間的平均）。
pub struct Power {
    query: Query,
    counter: Counter,
    read_at: Option<u64>,
    watts: Option<f32>,
}

impl Power {
    pub fn new() -> Self {
        let mut query = Query::new();
        let counter = query.add(r"\Energy Meter(*)\Power");
        query.collect(false);
        Self {
            query,
            counter,
            read_at: None,
            watts: None,
        }
    }

    /// `watched`：畫面看得到瓦數。`restarted`：睡眠回來之類，舊的值不能接著用。
    pub fn sample(&mut self, now_ms: u64, watched: bool, restarted: bool) -> Reading<f32> {
        if power_due(watched, restarted, self.read_at, now_ms) {
            self.query.collect(restarted);
            self.watts = self
                .query
                .rates(self.counter)
                .and_then(|v| package_watts(&v));
            // 重新起算的那一次沒有值：下一次就再讀。
            self.read_at = (!restarted).then_some(now_ms);
        }
        reading(self.watts)
    }
}

fn power_due(watched: bool, restarted: bool, read_at: Option<u64>, now_ms: u64) -> bool {
    watched || restarted || read_at.is_none_or(|at| now_ms < at || now_ms - at >= POWER_EVERY_MS)
}

fn package_watts(values: &Values) -> Option<f32> {
    let mut sum = None;
    for (name, value) in values {
        if name.to_ascii_uppercase().ends_with("_PKG") {
            *sum.get_or_insert(0.0) += (*value)? / 1000.0;
        }
    }
    sum.filter(|w| *w > 0.0).map(|w| w as f32)
}

/// CPU 與記憶體的計數器。
pub struct Counters {
    time: Counter,
    kernel: Counter,
    utility: Counter,
    performance: Counter,
    frequency: Counter,
    parking: Counter,
    interrupts: Counter,
    dpc: Counter,
    ids: Vec<(u16, u16)>,
    modified: Counter,
    standby: [Counter; 3],
    free: Counter,
    limit: Counter,
}

impl Counters {
    pub fn add(query: &Query) -> Self {
        let cpu = |name: &str| query.add(&format!(r"\Processor Information(*)\{name}"));
        let memory = |name: &str| query.add(&format!(r"\Memory\{name}"));
        Self {
            time: cpu("% Processor Time"),
            kernel: cpu("% Privileged Time"),
            utility: cpu("% Processor Utility"),
            performance: cpu("% Processor Performance"),
            frequency: cpu("Actual Frequency"),
            parking: cpu("Parking Status"),
            interrupts: cpu("% Interrupt Time"),
            dpc: cpu("% DPC Time"),
            ids: logical_ids(),
            modified: memory("Modified Page List Bytes"),
            standby: [
                memory("Standby Cache Core Bytes"),
                memory("Standby Cache Normal Priority Bytes"),
                memory("Standby Cache Reserve Bytes"),
            ],
            free: memory("Free & Zero Page List Bytes"),
            limit: cpu("% Performance Limit"),
        }
    }

    /// 回傳 CPU 取樣與 CPU 效能比（%）。
    pub fn cpu(
        &self,
        query: &mut Query,
        base_ghz: Reading<f32>,
    ) -> (CpuSample, Option<f32>, Reading<f32>) {
        let total = |values: &Option<Values>| {
            reading(
                values
                    .as_ref()
                    .and_then(|v| *v.get("_Total")?)
                    .map(|v| v as f32),
            )
        };
        let time = query.rates(self.time);
        let kernel = query.rates(self.kernel);
        let utility = query.rates(self.utility);
        let performance = query.rates(self.performance);
        let parking = query.values(self.parking);
        let interrupts = total(&query.rates(self.interrupts));
        let dpc = total(&query.rates(self.dpc));
        let interrupts = reading(
            interrupts
                .get()
                .zip(dpc.get())
                .map(|(i, d)| (i + d).min(100.0)),
        );
        let ratio = total(&performance).get().copied();
        let frequencies = query.rates(self.frequency);
        let actual = total(&frequencies).get().copied();
        let percent = |r: Reading<f32>| r.map(|v| v.min(100.0));
        let mut sample = CpuSample {
            total: percent(total(&time)),
            kernel: percent(total(&kernel)),
            logical: Reading::Value(per_processor(time.as_ref(), &self.ids, |v| {
                v.min(100.0) as f32
            })),
            logical_ids: self.ids.clone(),
            speed_ghz: reading(speed_ghz(actual, ratio, base_ghz.get().copied())),
            utility: total(&utility),
            parked: Reading::Value(per_processor(parking.as_ref(), &self.ids, |v| v != 0.0)),
            performance_limit: total(&query.rates(self.limit)),
            core_ghz: core_ghz(per_processor(frequencies.as_ref(), &self.ids, |v| {
                (v / 1000.0) as f32
            })),
            ..CpuSample::default()
        };
        // SAFETY: 唯讀查詢。
        sample.uptime_seconds = Reading::Value(unsafe { GetTickCount64() } / 1000);
        if let Some(info) = performance_info() {
            sample.processes = Reading::Value(info.ProcessCount);
            sample.threads = Reading::Value(info.ThreadCount);
            sample.handles = Reading::Value(info.HandleCount);
        }
        (sample, ratio, interrupts)
    }

    pub fn memory(&self, query: &mut Query, compressed: Option<u64>) -> MemorySample {
        let mut one = |counter| query.value(counter).map(|v| v as u64);
        let modified = one(self.modified);
        let standby = self.standby.iter().map(|&c| one(c)).sum::<Option<u64>>();
        let free = one(self.free);
        let status = memory_status();
        let available = status.map(|s| s.ullAvailPhys);
        let in_use = status.map(|s| {
            s.ullTotalPhys
                .saturating_sub(s.ullAvailPhys)
                .saturating_sub(modified.unwrap_or(0))
        });
        let mut sample = MemorySample {
            in_use: reading(in_use),
            compressed: reading(compressed),
            modified: reading(modified),
            standby: reading(standby),
            free: reading(free),
            available: reading(available),
            cached: reading(standby.zip(modified).map(|(a, b)| a + b)),
            // 壓縮省下的量要問記憶體存放區，需要系統管理員。
            compression_saved: Reading::NeedsAdmin,
            ..MemorySample::default()
        };
        if let Some(info) = performance_info() {
            let bytes = |pages: usize| Reading::Value(pages as u64 * info.PageSize as u64);
            sample.committed = bytes(info.CommitTotal);
            sample.commit_limit = bytes(info.CommitLimit);
            sample.paged_pool = bytes(info.KernelPaged);
            sample.nonpaged_pool = bytes(info.KernelNonpaged);
        }
        sample
    }
}

fn performance_info() -> Option<PERFORMANCE_INFORMATION> {
    let mut info = PERFORMANCE_INFORMATION::default();
    // SAFETY: 大小相符。
    unsafe { GetPerformanceInfo(&mut info, size_of::<PERFORMANCE_INFORMATION>() as u32) }.ok()?;
    Some(info)
}

/// 目前的組建號。
pub fn build_number() -> u32 {
    Key::open(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        Default::default(),
    )
    .and_then(|k| k.string("CurrentBuildNumber"))
    .and_then(|s| s.parse().ok())
    .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_prefers_the_frequency_windows_reports() {
        // 沒有實際頻率時才估；各核心基準不同的 CPU 會估得偏高。
        let fallback = speed_ghz(None, Some(226.7), Some(2.0)).unwrap();
        assert!((fallback - 4.534).abs() < 0.001, "{fallback}");
        assert_eq!(speed_ghz(Some(4500.0), Some(226.7), Some(3.3)), Some(4.5));
        assert_eq!(speed_ghz(Some(0.0), Some(50.0), Some(2.0)), Some(1.0));
        assert_eq!(speed_ghz(None, None, Some(2.0)), None);
        assert_eq!(speed_ghz(None, Some(50.0), None), None);
    }

    /// 這台機器上：電源介面問得到基本速度，實際頻率跟「基本速度 × 效能比」同一個量級。
    #[test]
    fn a_core_reading_zero_has_no_speed() {
        assert_eq!(
            core_ghz(vec![Some(0.0), Some(2.5), None]),
            [None, Some(2.5), None]
        );
    }

    #[test]
    fn base_speed_matches_the_performance_ratio() {
        let base = base_mhz().unwrap() as f32 / 1000.0;
        let mut query = Query::new();
        let counters = Counters::add(&query);
        query.collect(false);
        std::thread::sleep(std::time::Duration::from_millis(1000));
        query.collect(false);
        let actual = query.rates(counters.frequency).unwrap();
        assert!(actual["_Total"].unwrap() > 0.0, "讀不到實際頻率");
        let (sample, ratio, _) = counters.cpu(&mut query, Reading::Value(base));
        let speed = *sample.speed_ghz.get().unwrap();
        let expected = base * ratio.unwrap() / 100.0;
        assert!(
            (speed / expected - 1.0).abs() < 0.15,
            "{speed} 對 {expected}（基本 {base}）"
        );
    }

    #[test]
    fn unwatched_power_is_read_every_few_seconds() {
        let due = |read_at, now| power_due(false, false, read_at, now);
        assert!(due(None, 10_000));
        assert!(!due(Some(10_000), 11_000));
        assert!(!due(Some(10_000), 13_499));
        assert!(due(Some(10_000), 13_500));
        // 最慢的更新速度差幾毫秒也要讀到。
        assert!(due(Some(10_000), 13_990));
        // 時鐘往回跳不能一直不讀。
        assert!(due(Some(10_000), 9_000));
        // 切到效能頁後的第一筆馬上讀，不管上次多近。
        assert!(power_due(true, false, Some(10_000), 10_500));
    }

    #[test]
    fn package_power_is_in_milliwatts() {
        let values = Values::from([
            ("RAPL_Package0_PKG".to_owned(), Some(95_563.0)),
            ("RAPL_Package0_Core0_CORE".to_owned(), Some(7_107.0)),
            ("_Total".to_owned(), Some(0.0)),
        ]);
        let watts = package_watts(&values).unwrap();
        assert!((watts - 95.563).abs() < 0.01, "{watts}");
        assert_eq!(package_watts(&Values::new()), None);
    }

    #[test]
    fn topology_records() {
        let record = |relation: u32, level: u8, size: u32| {
            let mut r = vec![0u8; 32];
            r[..4].copy_from_slice(&relation.to_le_bytes());
            r[4..8].copy_from_slice(&32u32.to_le_bytes());
            r[8] = level;
            r[12..16].copy_from_slice(&size.to_le_bytes());
            r
        };
        let bytes = [
            record(3, 0, 0),
            record(0, 0, 0),
            record(0, 0, 0),
            record(2, 1, 100),
            record(2, 3, 300),
        ]
        .concat();
        assert_eq!(
            topology(&bytes),
            Topology {
                sockets: 1,
                cores: 2,
                caches: [100, 0, 300],
                nodes: Vec::new(),
            }
        );
        assert_eq!(topology(&bytes[..10]), Topology::default());
    }

    #[test]
    fn logical_processors_map_to_their_numa_node() {
        let ids = [(0, 0), (0, 1), (1, 0)];
        assert_eq!(node_of(&ids, &[(0, 0, 0b11), (1, 1, 0b1)]), [0, 0, 1]);
    }

    #[test]
    fn smbios_modules() {
        let mut array = vec![0u8; 0x17];
        array[0] = 16;
        array[1] = 0x17;
        array[0x07..0x0b].copy_from_slice(&(64u32 << 20).to_le_bytes());
        array[0x0d] = 2;
        let mut device = vec![0u8; 0x22];
        device[0] = 17;
        device[1] = 0x22;
        device[0x0c..0x0e].copy_from_slice(&16384u16.to_le_bytes());
        device[0x0e] = 0x0d;
        device[0x20..0x22].copy_from_slice(&6400u16.to_le_bytes());
        let mut empty = device.clone();
        empty[0x0c..0x0e].copy_from_slice(&0u16.to_le_bytes());
        let mut table = Vec::new();
        for s in [array, device, empty] {
            table.extend(s);
            table.extend([0, 0]);
        }
        let found = smbios(&table);
        assert_eq!(found.slots, Some(2));
        assert_eq!(found.maximum, Some(64 << 30));
        assert_eq!(found.modules, [Some((16 << 30, 6400)), None]);
        assert_eq!(found.form, Some("SODIMM"));
    }

    #[test]
    fn processors_preserve_groups_and_holes() {
        let ids = [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1)];
        let values = Values::from([
            ("0,0".to_owned(), Some(3.0)),
            ("0,2".to_owned(), Some(2.0)),
            ("_Total".to_owned(), Some(9.0)),
            ("0,_Total".to_owned(), Some(9.0)),
            ("1,0".to_owned(), None),
            ("1,1".to_owned(), Some(0.0)),
        ]);
        assert_eq!(
            per_processor(Some(&values), &ids, |v| v),
            [Some(3.0), None, Some(2.0), None, Some(0.0)]
        );
        assert_eq!(
            per_processor(Some(&values), &ids, |v| v != 0.0),
            [Some(true), None, Some(true), None, Some(false)]
        );
    }
}
