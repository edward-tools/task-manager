//! `NtQuerySystemInformation(SystemProcessInformation)` 與 `NtQueryInformationProcess`。
//! 版面參考 System Informer 的 phnt 標頭（MIT，https://github.com/winsiderss/phnt），
//! 位移都在本機實測過。
//! 解析只吃位元組緩衝，可以用假資料測。

use std::ffi::c_void;
use std::ops::Range;

use std::collections::HashMap;
use tm_core::ProcessKey;
use windows::Win32::Foundation::HANDLE;

use crate::sys::{read_u16, read_u32, read_u64};

#[link(name = "ntdll")]
unsafe extern "system" {
    pub fn NtQuerySystemInformation(class: u32, buf: *mut c_void, len: u32, ret: *mut u32) -> i32;
    pub fn NtQueryInformationProcess(
        process: HANDLE,
        class: u32,
        buf: *mut c_void,
        len: u32,
        ret: *mut u32,
    ) -> i32;
}

const SYSTEM_PROCESS_INFORMATION: u32 = 5;
const SYSTEM_PROCESS_ID_INFORMATION: u32 = 88;
const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
pub const PROCESS_NETWORK_IO_COUNTERS: u32 = 114;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004u32 as i32;

pub const RECORD_SIZE: usize = 0x100;
pub const THREAD_SIZE: usize = 0x50;
/// 清單尾端延伸區段的長度；不等於這個就不讀。
pub const EXTENSION_SIZE: usize = 368;
/// 延伸區段在這個組建以上才有。
pub const EXTENSION_BUILD: u32 = 26100;

/// 延伸區段裡要用的欄位。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Extension {
    pub disk_read: u64,
    pub disk_write: u64,
    /// 收＋送的線上位元組（不含本機迴路）。
    pub network: u64,
    pub job_object_id: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Raw {
    pub pid: u32,
    pub parent_pid: u32,
    pub session: u32,
    pub created: u64,
    /// 使用者＋核心時間（100 ns）。
    pub cpu_time: u64,
    pub cycles: u64,
    pub private_working_set: u64,
    pub working_set: u64,
    pub peak_working_set: u64,
    pub commit: u64,
    pub paged_pool: u64,
    pub nonpaged_pool: u64,
    pub handles: u32,
    pub threads: u32,
    pub base_priority: i32,
    pub page_faults: u32,
    pub reads: u64,
    pub writes: u64,
    pub others: u64,
    pub read_bytes: u64,
    pub write_bytes: u64,
    pub other_bytes: u64,
    /// 所有執行緒都在「暫停」的等候。
    pub suspended: bool,
    /// 映像名稱在緩衝裡的位置（UTF-16）。
    pub name: Range<usize>,
    pub extension: Option<Extension>,
}

impl Raw {
    pub fn name(&self, buffer: &[u8]) -> String {
        buffer
            .get(self.name.clone())
            .map(|bytes| String::from_utf16_lossy(&crate::sys::utf16_units(bytes)))
            .unwrap_or_default()
    }
    pub fn name_is(&self, buffer: &[u8], name: &str) -> bool {
        buffer.get(self.name.clone()).is_some_and(|bytes| {
            bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&b| u16::from_le_bytes(b))
                .eq(name.encode_utf16())
        })
    }
}

/// 解析一份清單。`base` 是緩衝在記憶體裡的位址（名稱指標是絕對位址）。
/// 版面不合就停在那裡，不讀超出緩衝的東西。
pub fn parse(buffer: &[u8], base: usize, out: &mut Vec<Raw>) -> bool {
    out.clear();
    let mut at = 0usize;
    loop {
        let Some(next) = read_u32(buffer, at).map(|v| v as usize) else {
            return false;
        };
        let end = if next == 0 { buffer.len() } else { at + next };
        let Some(record) = buffer.get(at..end).filter(|r| r.len() >= RECORD_SIZE) else {
            return false;
        };
        let Some(raw) = parse_record(record, at, base) else {
            return false;
        };
        out.push(raw);
        if next == 0 {
            return true;
        }
        at = end;
    }
}

fn parse_record(b: &[u8], at: usize, base: usize) -> Option<Raw> {
    let threads = read_u32(b, 4)?;
    let name_len = usize::from(read_u16(b, 0x38)?);
    let name_ptr = read_u64(b, 0x40)? as usize;
    let thread_end = RECORD_SIZE.checked_add((threads as usize).checked_mul(THREAD_SIZE)?)?;
    if thread_end > b.len() {
        return None;
    }
    let mut suspended = threads > 0;
    for t in 0..threads as usize {
        let start = RECORD_SIZE + t * THREAD_SIZE;
        // 5 = Waiting，等候原因 5 = Suspended
        if read_u32(b, start + 0x44)? != 5 || read_u32(b, start + 0x48)? != 5 {
            suspended = false;
            break;
        }
    }
    let mut name = 0..0;
    let mut extension = None;
    if let Some(offset) = name_ptr.checked_sub(base).and_then(|p| p.checked_sub(at))
        && name_len > 0
        && name_len.is_multiple_of(2)
        && offset.is_multiple_of(2)
        && offset >= thread_end
        && let Some(end) = offset.checked_add(name_len).filter(|&end| end <= b.len())
    {
        name = at + offset..at + end;
        if offset - thread_end == EXTENSION_SIZE {
            let e = &b[thread_end..offset];
            extension = Some(Extension {
                disk_read: read_u64(e, 0)?,
                disk_write: read_u64(e, 8)?,
                network: read_u64(e, 152)?,
                job_object_id: read_u32(e, 352)?,
            });
        }
    }
    Some(Raw {
        pid: read_u64(b, 0x50)? as u32,
        parent_pid: read_u64(b, 0x58)? as u32,
        session: read_u32(b, 0x64)?,
        created: read_u64(b, 0x20)?,
        cpu_time: read_u64(b, 0x28)?.saturating_add(read_u64(b, 0x30)?),
        cycles: read_u64(b, 0x18)?,
        private_working_set: read_u64(b, 0x08)?,
        working_set: read_u64(b, 0x90)?,
        peak_working_set: read_u64(b, 0x88)?,
        commit: read_u64(b, 0xC8)?,
        paged_pool: read_u64(b, 0xA0)?,
        nonpaged_pool: read_u64(b, 0xB0)?,
        handles: read_u32(b, 0x60)?,
        threads,
        base_priority: read_u32(b, 0x48)? as i32,
        page_faults: read_u32(b, 0x80)?,
        reads: read_u64(b, 0xD0)?,
        writes: read_u64(b, 0xD8)?,
        others: read_u64(b, 0xE0)?,
        read_bytes: read_u64(b, 0xE8)?,
        write_bytes: read_u64(b, 0xF0)?,
        other_bytes: read_u64(b, 0xF8)?,
        suspended,
        name,
        extension,
    })
}

/// 重複使用緩衝的清單讀取器。
#[derive(Default)]
pub struct ProcessList {
    // u64 讓開頭對齊 8。
    buffer: Vec<u64>,
    pub raw: Vec<Raw>,
    returned: usize,
}

impl ProcessList {
    pub fn refresh(&mut self) -> bool {
        if self.buffer.is_empty() {
            self.buffer = vec![0; (1 << 20) / 8];
        }
        loop {
            let size = self.buffer.len() * 8;
            let mut needed = 0u32;
            // SAFETY: 緩衝大小即 size。
            let status = unsafe {
                NtQuerySystemInformation(
                    SYSTEM_PROCESS_INFORMATION,
                    self.buffer.as_mut_ptr().cast(),
                    size as u32,
                    &mut needed,
                )
            };
            if status == STATUS_INFO_LENGTH_MISMATCH {
                let grown = (needed as usize).max(size) + (1 << 18);
                self.buffer.resize(grown / 8, 0);
                continue;
            }
            if status < 0 || needed as usize > size {
                self.raw.clear();
                self.returned = 0;
                return false;
            }
            self.returned = needed as usize;
            break;
        }
        let base = self.buffer.as_ptr() as usize;
        // SAFETY: ReturnLength 已核對不超過配置的大小。
        let bytes =
            unsafe { std::slice::from_raw_parts(self.buffer.as_ptr().cast::<u8>(), self.returned) };
        let valid = parse(bytes, base, &mut self.raw);
        if !valid {
            self.raw.clear();
        }
        valid
    }

    pub fn bytes(&self) -> &[u8] {
        // SAFETY: 只讀取這次系統回傳的範圍。
        unsafe { std::slice::from_raw_parts(self.buffer.as_ptr().cast::<u8>(), self.returned) }
    }

    pub fn identities(&self) -> HashMap<u32, ProcessKey> {
        self.raw.iter().map(|r| (r.pid, r.key())).collect()
    }

    pub fn contains(&mut self, key: ProcessKey) -> bool {
        self.refresh() && self.raw.iter().any(|r| r.key() == key)
    }
}

impl Raw {
    pub fn key(&self) -> ProcessKey {
        ProcessKey {
            pid: self.pid,
            created: self.created,
        }
    }
}

pub fn stable_keys(
    before: &HashMap<u32, ProcessKey>,
    after: &HashMap<u32, ProcessKey>,
) -> HashMap<u32, ProcessKey> {
    before
        .iter()
        .filter_map(|(&pid, &key)| (after.get(&pid) == Some(&key)).then_some((pid, key)))
        .collect()
}

/// 固定大小的查詢。
pub fn query<T: Copy + Default>(process: HANDLE, class: u32) -> Option<T> {
    let mut value = T::default();
    let mut returned = 0u32;
    // SAFETY: 大小即 T。
    let status = unsafe {
        NtQueryInformationProcess(
            process,
            class,
            (&mut value as *mut T).cast(),
            size_of::<T>() as u32,
            &mut returned,
        )
    };
    (status >= 0 && returned as usize == size_of::<T>()).then_some(value)
}

/// 只要 `PROCESS_QUERY_LIMITED_INFORMATION`，不讀對方的記憶體。
pub fn command_line(process: HANDLE) -> Option<String> {
    let mut length = 0u32;
    // SAFETY: 長度 0 只問大小。
    unsafe {
        NtQueryInformationProcess(
            process,
            PROCESS_COMMAND_LINE_INFORMATION,
            std::ptr::null_mut(),
            0,
            &mut length,
        )
    };
    if length < 16 {
        return None;
    }
    let mut buffer = vec![0u64; length as usize / 8 + 2];
    let size = (buffer.len() * 8) as u32;
    // SAFETY: 緩衝大小即 size。
    let status = unsafe {
        NtQueryInformationProcess(
            process,
            PROCESS_COMMAND_LINE_INFORMATION,
            buffer.as_mut_ptr().cast(),
            size,
            &mut length,
        )
    };
    if status < 0 {
        return None;
    }
    // UNICODE_STRING { u16 Length; u16 MaximumLength; PWSTR Buffer }，內容就在同一塊緩衝裡。
    let chars = (buffer[0] & 0xffff) as usize / 2;
    let pointer = buffer[1] as usize;
    let start = pointer.checked_sub(buffer.as_ptr() as usize)?;
    if start + chars * 2 > buffer.len() * 8 {
        return None;
    }
    // SAFETY: 上面核對過範圍；UTF-16 對齊 2。
    let text = unsafe { std::slice::from_raw_parts(pointer as *const u16, chars) };
    Some(String::from_utf16_lossy(text))
}

/// 打不開的程式也拿得到映像路徑（NT 形式：`\Device\HarddiskVolume3\...`）。
pub fn image_path_by_pid(pid: u32) -> Option<String> {
    let mut name = vec![0u16; 1024];
    // { HANDLE ProcessId; UNICODE_STRING { u16 Length; u16 Max; PWSTR Buffer } }
    let mut info: [usize; 3] = [pid as usize, 2048usize << 16, name.as_mut_ptr() as usize];
    // SAFETY: 結構指到上面的緩衝，最大長度 2048 位元組。
    let status = unsafe {
        NtQuerySystemInformation(
            SYSTEM_PROCESS_ID_INFORMATION,
            info.as_mut_ptr().cast(),
            size_of_val(&info) as u32,
            std::ptr::null_mut(),
        )
    };
    let length = (info[1] & 0xffff) / 2;
    (status >= 0 && length > 0 && length <= name.len())
        .then(|| String::from_utf16_lossy(&name[..length]))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) struct Fake<'a> {
        pub pid: u32,
        pub created: u64,
        pub name: &'a str,
        /// 每個執行緒的（狀態, 原因）。
        pub threads: &'a [(u32, u32)],
        pub extension_len: usize,
        pub disk_write: u64,
    }

    /// 照真的版面組一份假清單。
    pub(crate) fn buffer(records: &[Fake<'_>], base: usize) -> Vec<u8> {
        let mut out = Vec::new();
        for (index, fake) in records.iter().enumerate() {
            let start = out.len();
            let name: Vec<u8> = fake
                .name
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect();
            let extension_at = start + RECORD_SIZE + fake.threads.len() * THREAD_SIZE;
            let name_at = extension_at + fake.extension_len;
            let end = (name_at + name.len()).next_multiple_of(8);
            out.resize(end, 0);
            let next = if index + 1 == records.len() {
                0
            } else {
                (end - start) as u32
            };
            put(&mut out, start, &next.to_le_bytes());
            put(
                &mut out,
                start + 4,
                &(fake.threads.len() as u32).to_le_bytes(),
            );
            put(&mut out, start + 0x20, &fake.created.to_le_bytes());
            put(&mut out, start + 0x28, &70u64.to_le_bytes());
            put(&mut out, start + 0x30, &30u64.to_le_bytes());
            put(&mut out, start + 0x38, &(name.len() as u16).to_le_bytes());
            put(
                &mut out,
                start + 0x40,
                &((base + name_at) as u64).to_le_bytes(),
            );
            put(&mut out, start + 0x50, &u64::from(fake.pid).to_le_bytes());
            for (t, &(state, reason)) in fake.threads.iter().enumerate() {
                let at = start + RECORD_SIZE + t * THREAD_SIZE;
                put(&mut out, at + 0x44, &state.to_le_bytes());
                put(&mut out, at + 0x48, &reason.to_le_bytes());
            }
            if fake.extension_len >= 368 {
                put(&mut out, extension_at + 8, &fake.disk_write.to_le_bytes());
                put(&mut out, extension_at + 152, &5u64.to_le_bytes());
                put(&mut out, extension_at + 352, &9u32.to_le_bytes());
            }
            put(&mut out, name_at, &name);
        }
        out
    }

    fn put(out: &mut [u8], at: usize, bytes: &[u8]) {
        out[at..at + bytes.len()].copy_from_slice(bytes);
    }

    fn fake(name: &str) -> Fake<'_> {
        Fake {
            pid: 1234,
            created: 99,
            name,
            threads: &[(5, 5), (5, 5)],
            extension_len: EXTENSION_SIZE,
            disk_write: 4096,
        }
    }

    #[test]
    fn reads_records_and_the_extension() {
        let base = 0x10_0000;
        let second = Fake {
            pid: 5678,
            threads: &[(5, 5), (2, 0)],
            ..fake("b.exe")
        };
        let bytes = buffer(&[fake("甲.exe"), second], base);
        let mut out = Vec::new();
        parse(&bytes, base, &mut out);
        assert_eq!(out.len(), 2);
        assert_eq!(
            (out[0].pid, out[0].created, out[0].cpu_time),
            (1234, 99, 100)
        );
        assert_eq!(out[0].name(&bytes), "甲.exe");
        assert!(out[0].suspended && !out[1].suspended);
        let extension = out[0].extension.unwrap();
        assert_eq!(
            (
                extension.disk_write,
                extension.network,
                extension.job_object_id
            ),
            (4096, 5, 9)
        );
        assert_eq!(out[1].pid, 5678);
    }

    #[test]
    fn wrong_extension_length_is_not_read() {
        for length in [0, 360, 376] {
            let bytes = buffer(
                &[Fake {
                    extension_len: length,
                    ..fake("a.exe")
                }],
                8,
            );
            let mut out = Vec::new();
            parse(&bytes, 8, &mut out);
            assert_eq!(out[0].extension, None, "{length}");
            assert_eq!(out[0].name(&bytes), "a.exe");
        }
    }

    #[test]
    fn broken_buffer_does_not_read_outside() {
        let mut bytes = buffer(&[fake("a.exe")], 8);
        bytes[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        let mut out = Vec::new();
        parse(&bytes, 8, &mut out);
        assert!(out.is_empty());
        parse(&bytes[..100], 8, &mut out);
        assert!(out.is_empty());
    }
    #[test]
    fn record_bounds_exclude_next_record_and_unused_buffer() {
        let base = 0x10_0000;
        let mut bytes = buffer(&[fake("a.exe"), fake("b.exe")], base);
        let next = read_u32(&bytes, 0).unwrap() as usize;
        let other_name = read_u64(&bytes, next + 0x40).unwrap();
        put(&mut bytes, 0x40, &other_name.to_le_bytes());
        let mut out = Vec::new();
        assert!(parse(&bytes, base, &mut out));
        assert_eq!(out[0].name(&bytes), "");
        assert!(out[0].extension.is_none());
        assert_eq!(out[1].name(&bytes), "b.exe");

        let returned = bytes.len();
        bytes.extend([0xff; 1024]);
        put(
            &mut bytes,
            next + 0x40,
            &((base + returned) as u64).to_le_bytes(),
        );
        assert!(parse(&bytes[..returned], base, &mut out));
        assert_eq!(out[1].name(&bytes), "");
        assert!(!parse(
            &bytes[..next + RECORD_SIZE + THREAD_SIZE],
            base,
            &mut out
        ));

        put(&mut bytes, 4, &12u32.to_le_bytes());
        assert!(!parse(&bytes[..returned], base, &mut out));
        assert!(out.is_empty());
    }

    #[test]
    fn identity_must_match_on_both_sides() {
        let old = ProcessKey { pid: 7, created: 1 };
        let new = ProcessKey { pid: 7, created: 2 };
        let same = ProcessKey { pid: 8, created: 1 };
        let before = HashMap::from([(7, old), (8, same)]);
        let after = HashMap::from([(7, new), (8, same)]);
        assert_eq!(stable_keys(&before, &after), HashMap::from([(8, same)]));
        assert!(stable_keys(&before, &HashMap::new()).is_empty());
    }
}
