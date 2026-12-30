//! 實體磁碟：數字用 `PhysicalDisk` 計數器，型號與類型用不需要權限的 IOCTL。

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::time::{Duration, Instant};

use tm_core::i18n::{self, Lang};
use tm_core::source::DiskReading;
use tm_core::{DiskSample, Reading, Text, Volume};
use windows::Win32::Foundation::{
    ERROR_NO_MEDIA_IN_DRIVE, ERROR_NOT_READY, FVE_E_LOCKED_VOLUME, HANDLE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDiskFreeSpaceExW, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::Power::GetDevicePowerState;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::core::{HRESULT, PCWSTR};

use crate::background::Worker;
use crate::pdh::{Counter, Query, Values};
use crate::sys::{Handle, Key, read_u32, utf16_units, wide};
use crate::track::reading;

/// 這顆磁碟是誰：裝置出現時問一次（驅動程式記著的，問了不會讓硬碟轉）。
#[derive(Clone, Debug, Default)]
struct Identity {
    model: Text,
    kind: Reading<Text>,
    /// 型號加序號（沒有序號就用裝置的唯一識別碼，再沒有就型號與類型）的雜湊。
    id: Option<Text>,
    seek_penalty: Option<bool>,
    removable: bool,
}

/// 不太會變的部分。
#[derive(Clone, Debug)]
struct Info {
    name: Text,
    identity: Option<Identity>,
    capacity: Reading<u64>,
    formatted: Reading<u64>,
    system: Reading<bool>,
    page_file: Reading<bool>,
    volumes: Vec<Volume>,
    space_reads: u64,
    temperature: Reading<f32>,
    /// 休眠中：沒有去查。
    asleep: bool,
    /// 讀卡機沒插卡：不列出。
    empty: bool,
}

/// 這次要查哪些（有人看才查）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Want {
    space: bool,
    temperature: bool,
}

#[cfg(test)]
const ALL: Want = Want {
    space: true,
    temperature: true,
};

/// 問一顆磁碟的幾件事；測試換成假的。
trait Drive {
    fn identity(&self) -> Option<Identity>;
    /// `None`＝分不出來。
    fn powered(&self) -> Option<bool>;
    fn has_media(&self) -> bool;
    fn capacity(&self) -> Option<u64>;
    fn volume(&self, letter: &str) -> Option<Volume>;
    fn temperature(&self) -> Option<f32>;
}

/// 「0 C: D:」→（0, ["C:", "D:"]）。
pub fn instance(name: &str) -> Option<(u32, Vec<&str>)> {
    let mut words = name.split_whitespace();
    let index = words.next()?.parse().ok()?;
    Some((index, words.collect()))
}

pub fn kind_text(bus: u32, seek_penalty: Option<bool>, removable: bool) -> String {
    let bus_name = match bus {
        1 => "SCSI",
        3 => "ATA",
        7 => "USB",
        8 => "RAID",
        9 => "iSCSI",
        10 => "SAS",
        11 => "SATA",
        12 => "SD",
        13 => "MMC",
        14 => tm_core::t!(win::disk::virtual_disk),
        15 => tm_core::t!(win::disk::file_backed_virtual),
        16 => tm_core::t!(win::disk::storage_spaces),
        17 => "NVMe",
        18 => "SCM",
        19 => "UFS",
        _ => "",
    };
    let media = match seek_penalty {
        _ if removable => tm_core::t!(win::disk::removable),
        Some(true) => "HDD",
        Some(false) => "SSD",
        None => "",
    };
    match (media, bus_name) {
        ("", bus) => bus.to_owned(),
        (media, "") => media.to_owned(),
        (media, bus) => format!("{media} ({bus})"),
    }
}

fn ioctl(handle: HANDLE, code: u32, input: Option<&[u8]>, output: &mut [u64]) -> bool {
    let mut returned = 0u32;
    // SAFETY: 長度照 slice。
    unsafe {
        DeviceIoControl(
            handle,
            code,
            input.map(|i| i.as_ptr().cast::<c_void>()),
            input.map_or(0, |i| i.len() as u32),
            Some(output.as_mut_ptr().cast()),
            size_of_val(output) as u32,
            Some(&mut returned),
            None,
        )
    }
    .is_ok()
}

fn property(handle: HANDLE, id: i32) -> Option<Vec<u8>> {
    // STORAGE_PROPERTY_QUERY { PropertyId, QueryType = Standard, AdditionalParameters[1] }
    let mut query = [0u8; 12];
    query[..4].copy_from_slice(&id.to_le_bytes());
    let mut output = [0u64; 128];
    ioctl(
        handle,
        IOCTL_STORAGE_QUERY_PROPERTY,
        Some(&query),
        &mut output,
    )
    .then(|| output.iter().flat_map(|v| v.to_le_bytes()).collect())
}

fn text_at(data: &[u8], offset: Option<u32>) -> String {
    let Some(start) = offset.filter(|o| *o > 0) else {
        return String::new();
    };
    let tail = data.get(start as usize..).unwrap_or_default();
    let end = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
    String::from_utf8_lossy(&tail[..end]).trim().to_owned()
}

/// 一個代號的剩餘空間；BitLocker 鎖住的照樣列出、標「已鎖定」。
fn volume(letter: &str) -> Option<Volume> {
    let root = wide(&format!("{letter}\\"));
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: 路徑以 0 結尾。
    let result = unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(root.as_ptr()),
            Some(&mut free),
            Some(&mut total),
            None,
        )
    };
    volume_from(letter, result.map(|()| (free, total)).map_err(|e| e.code()))
}

fn volume_from(letter: &str, result: Result<(u64, u64), HRESULT>) -> Option<Volume> {
    let (free, total, locked) = match result {
        Ok((free, total)) => (free, total, false),
        Err(code) if code == FVE_E_LOCKED_VOLUME => (0, 0, true),
        Err(_) => return None,
    };
    Some(Volume {
        letter: letter.into(),
        free,
        total,
        locked,
    })
}

/// 不含序號原文的磁碟代號（FNV-1a）。
fn identity_of(model: &str, serial: &[u8]) -> Text {
    let hash = model
        .bytes()
        .chain([0])
        .chain(serial.iter().copied())
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
        });
    format!("{hash:016x}").into()
}

/// `STORAGE_DEVICE_ID_DESCRIPTOR`：Size +4、NumberOfIdentifiers +8，識別碼從 +12。
fn unique_id(data: &[u8]) -> Option<&[u8]> {
    let size = read_u32(data, 4)? as usize;
    if read_u32(data, 8)? == 0 {
        return None;
    }
    data.get(12..size.min(data.len())).filter(|d| !d.is_empty())
}

/// 30 秒內有讀寫過。停轉式硬碟只有這時才能問溫度：更早用過的可能已經停轉。
fn busy(seen: &HashMap<String, Instant>, name: &str, now: Instant) -> bool {
    seen.get(name)
        .is_some_and(|at| now.saturating_duration_since(*at) < Duration::from_secs(30))
}

/// 可以查溫度嗎：查詢本身可能讓停轉的硬碟轉起來，所以要先確定它醒著。
/// Windows 說沒通電就不查；轉盤式（或分不出來的）還要最近真的有讀寫過。
fn may_ask_temperature(powered: bool, seek_penalty: Option<bool>, busy: bool) -> bool {
    powered && (seek_penalty == Some(false) || busy)
}

/// `STORAGE_TEMPERATURE_DATA_DESCRIPTOR`：InfoCount +12、第一筆溫度 +26。
fn temperature(data: &[u8]) -> Option<f32> {
    let count = u16::from_le_bytes(data.get(12..14)?.try_into().ok()?);
    let value = i16::from_le_bytes(data.get(26..28)?.try_into().ok()?);
    (count > 0 && (1..=150).contains(&value)).then_some(f32::from(value))
}

/// 分頁檔所在的磁碟代號。
fn page_file_letters() -> Option<Vec<String>> {
    let key = Key::open(
        HKEY_LOCAL_MACHINE,
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management",
        Default::default(),
    )?;
    let (_, data) = key.value("ExistingPageFiles")?;
    Some(
        utf16_units(&data)
            .split(|&c| c == 0)
            .filter_map(|line| {
                let line = String::from_utf16_lossy(line);
                let path = line.trim_start_matches(r"\??\");
                path.get(..2).map(str::to_uppercase)
            })
            .collect(),
    )
}

fn disk_name(index: u32, letters: &[&str]) -> Text {
    if letters.is_empty() {
        tm_core::t!(win::disk::name(index)).into()
    } else {
        tm_core::t!(win::disk::name_with_letters(index, &letters.join(" "))).into()
    }
}

/// 真的磁碟；開不起來（`None`）時只查得到剩餘空間。
struct Physical(Option<Handle>);

impl Physical {
    fn open(index: u32) -> Self {
        let path = wide(&format!(r"\\.\PhysicalDrive{index}"));
        // SAFETY: 存取權 0：只問屬性，不讀寫內容。
        let handle = unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                Default::default(),
                None,
            )
        };
        Self(handle.ok().map(Handle))
    }
}

impl Drive for Physical {
    fn identity(&self) -> Option<Identity> {
        let handle = self.0.as_ref()?.0;
        // 0 = StorageDeviceProperty、7 = StorageDeviceSeekPenaltyProperty
        let seek = property(handle, 7).and_then(|d| d.get(8).map(|&b| b != 0));
        let data = property(handle, 0)?;
        // STORAGE_DEVICE_DESCRIPTOR：Removable +10、Vendor +12、Product +16、
        // SerialNumber +24、BusType +28
        let vendor = text_at(&data, read_u32(&data, 12));
        let product = text_at(&data, read_u32(&data, 16));
        let model = format!("{vendor} {product}").trim().to_owned();
        let removable = data.get(10) == Some(&1);
        let kind = kind_text(read_u32(&data, 28).unwrap_or(0), seek, removable);
        let serial = text_at(&data, read_u32(&data, 24));
        // 2 = StorageDeviceIdProperty；一樣是驅動程式記著的。
        let other = serial.is_empty().then(|| property(handle, 2)).flatten();
        let id = if serial.is_empty() {
            let unique = other.as_deref().and_then(unique_id);
            // 識別碼不能跟著畫面語言變。
            let stable = {
                let _zh = i18n::pin(Lang::Zh);
                i18n::relabel_hardware(&kind).into_owned()
            };
            identity_of(&model, unique.unwrap_or(stable.as_bytes()))
        } else {
            identity_of(&model, serial.as_bytes())
        };
        Some(Identity {
            id: Some(id),
            model: model.into(),
            kind: reading((!kind.is_empty()).then(|| Text::from(kind))),
            seek_penalty: seek,
            removable,
        })
    }

    fn powered(&self) -> Option<bool> {
        let handle = self.0.as_ref()?.0;
        let mut on = windows::core::BOOL(0);
        // SAFETY: 只問電源狀態，不碰內容。
        unsafe { GetDevicePowerState(handle, &mut on) }
            .as_bool()
            .then(|| on.as_bool())
    }

    fn has_media(&self) -> bool {
        let Some(handle) = self.0.as_ref() else {
            return true;
        };
        let mut returned = 0u32;
        // SAFETY: 沒有輸入輸出緩衝。
        let result = unsafe {
            DeviceIoControl(
                handle.0,
                IOCTL_STORAGE_CHECK_VERIFY2,
                None,
                0,
                None,
                0,
                Some(&mut returned),
                None,
            )
        };
        // 只有明確說「沒有媒體」才算；別的錯誤照樣列出。
        !result.is_err_and(|e| {
            e.code() == ERROR_NOT_READY.to_hresult()
                || e.code() == ERROR_NO_MEDIA_IN_DRIVE.to_hresult()
        })
    }

    fn capacity(&self) -> Option<u64> {
        let handle = self.0.as_ref()?.0;
        let mut geometry = [0u64; 32];
        // DISK_GEOMETRY_EX：DiskSize 在 +24。
        ioctl(
            handle,
            IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
            None,
            &mut geometry,
        )
        .then(|| geometry[3])
    }

    fn volume(&self, letter: &str) -> Option<Volume> {
        volume(letter)
    }

    fn temperature(&self) -> Option<f32> {
        // 52 = StorageDeviceTemperatureProperty
        property(self.0.as_ref()?.0, 52).and_then(|d| temperature(&d))
    }
}

/// 查一次。休眠中的不碰：容量、剩餘空間沿用上次的，醒了才更新。
/// 分不出有沒有醒著時不查幾何（會叫醒硬碟）。
fn refresh(drive: &impl Drive, letters: &[&str], busy: bool, want: Want, mut info: Info) -> Info {
    if info.identity.is_none() {
        info.identity = drive.identity();
    }
    info.temperature = Reading::Unsupported;
    let powered = drive.powered();
    info.asleep = powered == Some(false);
    if info.asleep {
        return info;
    }
    let identity = info.identity.as_ref();
    let removable = identity.is_some_and(|i| i.removable);
    info.empty = removable && !drive.has_media();
    if info.empty {
        info.capacity = Reading::Unsupported;
        info.formatted = Reading::Unsupported;
        info.volumes.clear();
        return info;
    }
    // 卸除式的可能換過片子。
    if powered == Some(true) && (removable || info.capacity.get().is_none()) {
        info.capacity = reading(drive.capacity());
    }
    if want.space {
        info.volumes = letters.iter().filter_map(|l| drive.volume(l)).collect();
        info.space_reads += 1;
        let open: Vec<u64> = info
            .volumes
            .iter()
            .filter(|v| !v.locked)
            .map(|v| v.total)
            .collect();
        info.formatted = reading((!open.is_empty()).then(|| open.iter().sum()));
    }
    let seek = identity.and_then(|i| i.seek_penalty);
    if want.temperature && may_ask_temperature(powered == Some(true), seek, busy) {
        info.temperature = reading(drive.temperature());
    }
    info
}

fn blank(index: u32, letters: &[&str]) -> Info {
    let system_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
    Info {
        name: disk_name(index, letters),
        identity: None,
        capacity: Reading::Unsupported,
        formatted: Reading::Unsupported,
        system: Reading::Value(
            letters
                .iter()
                .any(|l| l.eq_ignore_ascii_case(&system_drive)),
        ),
        page_file: reading(
            page_file_letters().map(|p| letters.iter().any(|l| p.contains(&l.to_uppercase()))),
        ),
        volumes: Vec::new(),
        space_reads: 0,
        temperature: Reading::Unsupported,
        asleep: false,
        empty: false,
    }
}

fn describe(index: u32, letters: &[&str], busy: bool, want: Want, previous: Option<Info>) -> Info {
    let info = previous.unwrap_or_else(|| blank(index, letters));
    refresh(&Physical::open(index), letters, busy, want, info)
}

/// （實例名稱, 正在讀寫, 要查哪些, 上次的結果）。
type Job = (String, bool, Want, Option<Info>);

pub struct Disks {
    idle: Counter,
    response: Counter,
    read: Counter,
    write: Counter,
    /// （上次查的時間, 結果）；時間是 `None`＝馬上重查。
    info: HashMap<String, (Option<Instant>, Info)>,
    want: Want,
    /// 上次取樣的時間。
    sampled: Option<Instant>,
    names: Vec<(u32, String)>,
    pending: HashSet<String>,
    /// 每顆磁碟最後一次看到讀寫的時間。
    busy: HashMap<String, Instant>,
    worker: Worker<Job, (String, Info)>,
}

impl Disks {
    pub fn add(query: &Query) -> Self {
        let disk = |name: &str| query.add(&format!(r"\PhysicalDisk(*)\{name}"));
        Self {
            idle: disk("% Idle Time"),
            response: disk("Avg. Disk sec/Transfer"),
            read: disk("Disk Read Bytes/sec"),
            write: disk("Disk Write Bytes/sec"),
            info: HashMap::new(),
            names: Vec::new(),
            pending: HashSet::new(),
            busy: HashMap::new(),
            want: Want::default(),
            sampled: None,
            worker: Worker::new(2, 32, || {
                |(name, busy, want, previous): Job| {
                    let (index, letters) = instance(&name).unwrap();
                    let info = describe(index, &letters, busy, want, previous);
                    (name, info)
                }
            }),
        }
    }

    /// 畫面上看不看得到剩餘空間、溫度。剛開始看就馬上重查。
    pub fn watch(&mut self, space: bool, temperature: bool) {
        let want = Want { space, temperature };
        if (space && !self.want.space) || (temperature && !self.want.temperature) {
            for (at, _) in self.info.values_mut() {
                *at = None;
            }
            self.worker.retain(|_| false);
            self.pending.clear();
        }
        self.want = want;
    }

    /// 每顆當下查一次要看的（可在別的執行緒跑）。休眠中的照樣不叫醒。
    pub fn query(
        &self,
        space: bool,
        temperature: bool,
    ) -> impl FnOnce() -> HashMap<u32, DiskReading> + Send + use<> {
        let want = Want { space, temperature };
        let asked: Vec<_> = self
            .names
            .iter()
            .map(|(_, name)| {
                let busy = busy(&self.busy, name, Instant::now());
                let previous = self.info.get(name).map(|(_, i)| i.clone());
                (name.clone(), busy, previous)
            })
            .collect();
        move || {
            asked
                .into_iter()
                .filter_map(|(name, busy, previous)| {
                    let (index, letters) = instance(&name)?;
                    let info = describe(index, &letters, busy, want, previous);
                    let found = DiskReading {
                        temperature_c: if want.temperature {
                            info.temperature
                        } else {
                            Reading::Unsupported
                        },
                        volumes: if want.space { info.volumes } else { Vec::new() },
                        asleep: info.asleep,
                    };
                    Some((index, found))
                })
                .collect()
        }
    }

    pub fn sample(&mut self, query: &mut Query) -> Vec<DiskSample> {
        let idle = query.rates(self.idle);
        let response = query.rates(self.response);
        let instances = query.values(self.read);
        let read = query.rates_ready().then_some(instances.as_ref()).flatten();
        let write = query.rates(self.write);
        while let Some((name, info)) = self.worker.poll() {
            if self.pending.remove(&name) {
                self.info.insert(name, (Some(Instant::now()), info));
            }
        }
        // 速率剛重設時，仍可用實例清單維持磁碟列。
        if let Some(values) = instances
            .as_ref()
            .or(idle.as_ref())
            .or(response.as_ref())
            .or(write.as_ref())
        {
            self.names = values
                .keys()
                .filter_map(|name| instance(name).map(|(index, _)| (index, name.clone())))
                .collect();
            self.names.sort();
            let live: HashSet<&str> = self.names.iter().map(|(_, n)| n.as_str()).collect();
            self.worker
                .retain(|(name, ..)| live.contains(name.as_str()));
            self.pending.retain(|name| live.contains(name.as_str()));
            self.info.retain(|name, _| live.contains(name.as_str()));
        }
        // 隔太久（暫停中）才取樣的速率是整段的平均，分不出是不是剛剛讀寫的。
        let now = Instant::now();
        let fresh = self
            .sampled
            .replace(now)
            .is_none_or(|at| now - at < Duration::from_secs(30));
        for (_, name) in &self.names {
            let value = |values: Option<&Values>| values?.get(name).copied().flatten();
            if fresh && value(read).unwrap_or(0.0) + value(write.as_ref()).unwrap_or(0.0) > 0.0 {
                self.busy.insert(name.clone(), now);
            }
        }
        self.names
            .iter()
            .filter_map(|(index, name)| {
                let value = |values: Option<&Values>| values?.get(name).copied().flatten();
                let busy = busy(&self.busy, name, now);
                let cached = self.info.get(name);
                // 第一次照查；之後有人看才每 30 秒查一次（剛開始看時 `at` 是空的，馬上查）。
                let watched = self.want.space || self.want.temperature;
                let due = cached.is_none_or(|(at, _)| {
                    watched && at.is_none_or(|at| at.elapsed() >= Duration::from_secs(30))
                });
                if due
                    && !self.pending.contains(name)
                    && self.worker.submit((
                        name.clone(),
                        busy,
                        self.want,
                        cached.map(|(_, i)| i.clone()),
                    ))
                {
                    self.pending.insert(name.clone());
                }
                let info = cached.map(|(_, i)| i);
                // 沒插卡的讀卡機不列出；有人看的時候上面照樣問，插卡後才看得到。
                if info.is_some_and(|i| i.empty) {
                    return None;
                }
                let identity = info.and_then(|i| i.identity.as_ref());
                Some(DiskSample {
                    disk_number: *index,
                    // 查到的結果會留著用：換語言時在這裡跟著換。
                    name: info.map_or_else(
                        || disk_name(*index, &instance(name).unwrap().1),
                        |i| i18n::relabel_hardware(&i.name).as_ref().into(),
                    ),
                    model: identity.map_or_else(|| "".into(), |i| i.model.clone()),
                    kind: identity.map_or(Reading::Unsupported, |i| {
                        i.kind
                            .clone()
                            .map(|k| i18n::relabel_hardware(&k).as_ref().into())
                    }),
                    id: identity.and_then(|i| i.id.clone()),
                    asleep: info.is_some_and(|i| i.asleep),
                    capacity: info.map_or(Reading::Unsupported, |i| i.capacity),
                    active: reading(
                        value(idle.as_ref()).map(|v| (100.0 - v).clamp(0.0, 100.0) as f32),
                    ),
                    read: reading(value(read).map(|v| v.round() as u64)),
                    write: reading(value(write.as_ref()).map(|v| v.round() as u64)),
                    response_ms: reading(value(response.as_ref()).map(|v| (v * 1000.0) as f32)),
                    formatted: info.map_or(Reading::Unsupported, |i| i.formatted),
                    system_disk: info.map_or(Reading::Unsupported, |i| i.system),
                    page_file: info.map_or(Reading::Unsupported, |i| i.page_file),
                    // 沒人看的時候不拿舊的剩餘空間充當現在的。
                    volumes: info
                        .filter(|_| self.want.space)
                        .map_or_else(Vec::new, |i| i.volumes.clone()),
                    space_reads: info.map_or(0, |i| i.space_reads),
                    temperature_c: info
                        .filter(|_| self.want.temperature)
                        .map_or(Reading::Unsupported, |i| i.temperature),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    #[test]
    fn a_resting_drive_is_never_asked_for_its_temperature() {
        assert!(!may_ask_temperature(false, Some(false), true));
        assert!(!may_ask_temperature(true, Some(true), false));
        assert!(!may_ask_temperature(true, None, false));
        assert!(may_ask_temperature(true, Some(true), true));
        assert!(may_ask_temperature(true, Some(false), false));
        let mut data = [0u8; 40];
        data[12] = 1;
        data[26] = 41;
        assert_eq!(temperature(&data), Some(41.0));
        data[12] = 0;
        assert_eq!(temperature(&data), None);
    }

    /// 在實機上印出每顆讀到什麼（手動跑）。
    #[test]
    #[ignore]
    fn print_this_machine() {
        for (index, letters) in [(0, "C:"), (1, "D:"), (2, "E:")] {
            let info = describe(index, &[letters], false, ALL, None);
            println!(
                "{index} {:?} asleep={} {:?} {:?}",
                info.identity, info.asleep, info.temperature, info.volumes
            );
        }
    }

    #[derive(Default)]
    struct Fake {
        powered: Cell<bool>,
        /// 電源狀態問不到。
        unknown: bool,
        removable: bool,
        media: Cell<bool>,
        asked: RefCell<Vec<&'static str>>,
    }

    impl Fake {
        fn ask<T>(&self, what: &'static str, value: T) -> T {
            self.asked.borrow_mut().push(what);
            value
        }
    }

    impl Drive for Fake {
        fn identity(&self) -> Option<Identity> {
            self.ask(
                "identity",
                Some(Identity {
                    removable: self.removable,
                    seek_penalty: Some(true),
                    ..Identity::default()
                }),
            )
        }
        fn powered(&self) -> Option<bool> {
            (!self.unknown).then(|| self.powered.get())
        }
        fn has_media(&self) -> bool {
            self.ask("media", self.media.get())
        }
        fn capacity(&self) -> Option<u64> {
            self.ask("geometry", Some(1000))
        }
        fn volume(&self, letter: &str) -> Option<Volume> {
            self.ask("space", volume_from(letter, Ok((10, 100))))
        }
        fn temperature(&self) -> Option<f32> {
            self.ask("temperature", Some(40.0))
        }
    }

    #[test]
    fn a_sleeping_drive_keeps_the_last_space_and_is_not_queried() {
        let drive = Fake::default();
        // 一開始就在睡：只問它是誰。
        let info = refresh(&drive, &["E:"], true, ALL, blank(1, &["E:"]));
        assert!(info.asleep && info.volumes.is_empty());
        assert_eq!(*drive.asked.borrow(), ["identity"]);
        drive.powered.set(true);
        let info = refresh(&drive, &["E:"], true, ALL, info);
        assert!(!info.asleep);
        assert_eq!(info.volumes[0].free, 10);
        // 身分與幾何只問一次。
        drive.asked.borrow_mut().clear();
        let info = refresh(&drive, &["E:"], true, ALL, info);
        assert_eq!(*drive.asked.borrow(), ["space", "temperature"]);
        // 沒人看：什麼都不問；只開了空間提醒：不問溫度。
        drive.asked.borrow_mut().clear();
        let info = refresh(&drive, &["E:"], true, Want::default(), info);
        assert!(drive.asked.borrow().is_empty());
        let only_space = Want {
            space: true,
            temperature: false,
        };
        let info = refresh(&drive, &["E:"], true, only_space, info);
        assert_eq!(*drive.asked.borrow(), ["space"]);
        drive.powered.set(false);
        drive.asked.borrow_mut().clear();
        let info = refresh(&drive, &["E:"], true, ALL, info);
        assert!(info.asleep && drive.asked.borrow().is_empty());
        assert_eq!(info.volumes[0].free, 10);
        assert_eq!(info.capacity, Reading::Value(1000));
        assert_eq!(info.temperature, Reading::Unsupported);
    }

    #[test]
    fn a_drive_used_over_thirty_seconds_ago_is_not_asked_for_its_temperature() {
        let query = Query::new();
        let mut disks = Disks::add(&query);
        let name = "1".to_owned();
        let now = Instant::now();
        for (ago, asked) in [(31, false), (5, true)] {
            disks
                .busy
                .insert(name.clone(), now - Duration::from_secs(ago));
            let drive = Fake::default();
            drive.powered.set(true);
            let recent = busy(&disks.busy, &name, now);
            refresh(&drive, &["E:"], recent, ALL, blank(1, &["E:"]));
            assert_eq!(drive.asked.borrow().contains(&"temperature"), asked);
        }
    }

    #[test]
    fn an_unknown_power_state_reads_space_but_not_geometry_or_temperature() {
        let drive = Fake {
            unknown: true,
            ..Fake::default()
        };
        let info = refresh(&drive, &["E:"], true, ALL, blank(1, &["E:"]));
        assert_eq!(*drive.asked.borrow(), ["identity", "space"]);
        assert_eq!(info.capacity, Reading::Unsupported);
    }

    #[test]
    fn an_empty_card_reader_is_hidden_until_a_card_arrives() {
        let drive = Fake {
            removable: true,
            ..Fake::default()
        };
        drive.powered.set(true);
        let info = refresh(&drive, &[], false, Want::default(), blank(2, &[]));
        assert!(info.empty);
        drive.media.set(true);
        assert!(!refresh(&drive, &[], false, Want::default(), info).empty);
    }

    #[test]
    fn a_hidden_card_reader_is_asked_again_after_a_while() {
        let mut query = Query::new();
        let mut disks = Disks::add(&query);
        // 不存在的編號：只看有沒有排進去查。
        let name = "99".to_owned();
        disks.names = vec![(99, name.clone())];
        let mut info = blank(99, &[]);
        info.empty = true;
        let old = Instant::now() - Duration::from_secs(31);
        disks.info.insert(name.clone(), (Some(old), info.clone()));
        // 沒人看：放多久都不查。
        assert!(disks.sample(&mut query).is_empty());
        assert!(disks.pending.is_empty());
        disks.want.space = true;
        assert!(disks.sample(&mut query).is_empty());
        assert!(disks.pending.contains(&name));
        // 剛查過的不再查。
        disks.pending.clear();
        disks
            .info
            .insert(name.clone(), (Some(Instant::now()), info));
        assert!(disks.sample(&mut query).is_empty());
        assert!(disks.pending.is_empty());
        // 又多一樣要看：馬上重查。
        disks.watch(true, true);
        disks.sample(&mut query);
        assert!(disks.pending.contains(&name));
    }

    #[test]
    fn a_locked_volume_is_listed_as_locked() {
        let locked = volume_from("E:", Err(FVE_E_LOCKED_VOLUME)).unwrap();
        assert!(locked.locked && locked.total == 0);
        assert!(volume_from("E:", Err(ERROR_NOT_READY.to_hresult())).is_none());
    }

    #[test]
    fn the_disk_code_does_not_contain_the_serial() {
        let code = identity_of("Model", b"S1234567");
        assert_eq!(code.len(), 16);
        assert!(!code.contains("S1234567"));
        assert_ne!(code, identity_of("Model", b"S1234568"));
        let mut data = [0u8; 20];
        data[4] = 16;
        assert_eq!(unique_id(&data), None);
        data[8] = 1;
        data[12] = 7;
        assert_eq!(unique_id(&data), Some(&[7, 0, 0, 0][..]));
    }

    #[test]
    fn names_and_kinds() {
        assert_eq!(instance("0 C: D:"), Some((0, vec!["C:", "D:"])));
        assert_eq!(instance("1"), Some((1, vec![])));
        assert_eq!(instance("_Total"), None);
        assert_eq!(kind_text(17, Some(false), false), "SSD (NVMe)");
        assert_eq!(kind_text(7, None, true), "卸除式 (USB)");
        assert_eq!(kind_text(11, Some(true), false), "HDD (SATA)");
    }
}
