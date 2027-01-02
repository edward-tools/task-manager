//! 共用的小工具：寬字串、控制代碼、登錄檔讀取、時間。

use windows::Win32::Foundation::{
    CloseHandle, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, FILETIME, HANDLE, SYSTEMTIME,
    WIN32_ERROR,
};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_ACCESS_RIGHTS};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::core::{PCWSTR, PWSTR};

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// `…\System32`。問 Windows 拿，不看環境變數（那是改得了的）。
pub fn system_directory() -> String {
    // 接在後面而不用 GetSystemDirectoryW：那個回小寫的 system32，畫面上的路徑會跟原本不同。
    format!(r"{}\System32", windows_directory())
}

/// Windows 資料夾，同上。
pub fn windows_directory() -> String {
    // SAFETY: 長度跟著緩衝區走。
    directory(
        |buffer| unsafe { GetSystemWindowsDirectoryW(Some(buffer)) },
        r"C:\Windows",
    )
}

fn directory(ask: impl FnOnce(&mut [u16]) -> u32, fallback: &str) -> String {
    let mut buffer = [0u16; 260];
    match ask(&mut buffer) as usize {
        n if n > 0 && n < buffer.len() => String::from_utf16_lossy(&buffer[..n]),
        _ => fallback.to_owned(),
    }
}

/// 到第一個 0 為止。
pub fn from_wide(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

/// # Safety
/// `pointer` 是空指標或以 0 結尾的寬字串。
pub unsafe fn from_pwstr(pointer: PWSTR) -> String {
    if pointer.is_null() {
        return String::new();
    }
    // SAFETY: 呼叫者保證。
    String::from_utf16_lossy(unsafe { pointer.as_wide() })
}

/// 離開範圍就關掉的核心物件控制代碼。
pub struct Handle(pub HANDLE);

// SAFETY: 核心控制代碼可以在任何執行緒使用與關閉。
unsafe impl Send for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: 只有這個物件擁有它。
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub fn open_process(access: PROCESS_ACCESS_RIGHTS, pid: u32) -> windows::core::Result<Handle> {
    // SAFETY: 回傳的控制代碼交給 Handle 關閉。
    unsafe { OpenProcess(access, false, pid) }.map(Handle)
}

pub struct Key(HKEY);

impl Key {
    /// 唯讀開啟。`view` 是 `KEY_WOW64_32KEY`、`KEY_WOW64_64KEY` 或 0。
    pub fn open(root: HKEY, path: &str, view: REG_SAM_FLAGS) -> Option<Key> {
        let path = wide(path);
        let mut key = HKEY::default();
        // SAFETY: 路徑以 0 結尾，key 是輸出。
        let result =
            unsafe { RegOpenKeyExW(root, PCWSTR(path.as_ptr()), None, KEY_READ | view, &mut key) };
        (result.0 == 0).then_some(Key(key))
    }

    /// 全部的值：（名稱, 型別, 內容）。
    pub fn values(&self) -> RegistryValues {
        let mut count = 0;
        // SAFETY: 只查值的數量，count 是輸出。
        let status = unsafe {
            RegQueryInfoKeyW(
                self.0,
                None,
                None,
                None,
                None,
                None,
                None,
                Some(&mut count),
                None,
                None,
                None,
                None,
            )
        };
        if status != ERROR_SUCCESS {
            return RegistryValues {
                items: Vec::new(),
                complete: false,
            };
        }
        enum_values(count, |index, name, name_len, kind, data, data_len| {
            // SAFETY: 緩衝與長度相符。
            unsafe {
                RegEnumValueW(
                    self.0,
                    index,
                    Some(PWSTR(name.as_mut_ptr())),
                    name_len,
                    None,
                    Some(kind),
                    Some(data.as_mut_ptr()),
                    Some(data_len),
                )
            }
        })
    }

    pub fn value(&self, name: &str) -> Option<(u32, Vec<u8>)> {
        let name = wide(name);
        let mut size = 0u32;
        let mut kind = REG_VALUE_TYPE(0);
        // SAFETY: 先問大小。
        let result = unsafe {
            RegQueryValueExW(
                self.0,
                PCWSTR(name.as_ptr()),
                None,
                Some(&mut kind),
                None,
                Some(&mut size),
            )
        };
        if result.0 != 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        // SAFETY: 緩衝大小即 size。
        let result = unsafe {
            RegQueryValueExW(
                self.0,
                PCWSTR(name.as_ptr()),
                None,
                Some(&mut kind),
                Some(data.as_mut_ptr()),
                Some(&mut size),
            )
        };
        (result.0 == 0).then(|| {
            data.truncate(size as usize);
            (kind.0, data)
        })
    }

    pub fn string(&self, name: &str) -> Option<String> {
        self.value(name).map(|(_, data)| utf16_string(&data))
    }

    pub fn dword(&self, name: &str) -> Option<u32> {
        let (_, data) = self.value(name)?;
        Some(u32::from_le_bytes(data.get(..4)?.try_into().ok()?))
    }

    pub fn qword(&self, name: &str) -> Option<u64> {
        let (_, data) = self.value(name)?;
        Some(u64::from_le_bytes(data.get(..8)?.try_into().ok()?))
    }

    pub fn subkeys(&self) -> Vec<String> {
        let mut out = Vec::new();
        for index in 0.. {
            let mut name = [0u16; 512];
            let mut len = name.len() as u32;
            // SAFETY: 緩衝與長度相符。
            let result = unsafe {
                RegEnumKeyExW(
                    self.0,
                    index,
                    Some(PWSTR(name.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if result.0 != 0 {
                break;
            }
            out.push(String::from_utf16_lossy(&name[..len as usize]));
        }
        out
    }
}

pub struct RegistryValues {
    pub items: Vec<(String, u32, Vec<u8>)>,
    pub complete: bool,
}

// 每個值最多配置 1 MiB，避免壞掉的長度吃掉大量記憶體。
const MAX_REGISTRY_VALUE: usize = 1024 * 1024;

fn enum_values(
    count: u32,
    mut read: impl FnMut(u32, &mut [u16], &mut u32, &mut u32, &mut [u8], &mut u32) -> WIN32_ERROR,
) -> RegistryValues {
    let mut out = RegistryValues {
        items: Vec::new(),
        complete: true,
    };
    let mut name = vec![0u16; 16_384];
    let mut data = vec![0u8; 65_536];
    for index in 0..count {
        loop {
            let mut name_len = name.len() as u32;
            let mut data_len = data.len() as u32;
            let mut kind = 0;
            let status = read(
                index,
                &mut name,
                &mut name_len,
                &mut kind,
                &mut data,
                &mut data_len,
            );
            let needed = data_len as usize;
            if status == ERROR_MORE_DATA
                && needed <= MAX_REGISTRY_VALUE
                && data.len() < MAX_REGISTRY_VALUE
            {
                data.resize(needed.max(data.len() * 2).min(MAX_REGISTRY_VALUE), 0);
                continue;
            }
            if status == ERROR_NO_MORE_ITEMS {
                out.complete = false;
                return out;
            }
            if status == ERROR_SUCCESS
                && let Some(name) = name
                    .get(..name_len as usize)
                    .and_then(|n| String::from_utf16(n).ok())
                && let Some(data) = data.get(..needed)
            {
                out.items.push((name, kind, data.to_vec()));
            } else {
                out.complete = false;
            }
            break;
        }
    }
    out
}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: 只有這個物件擁有它。
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

pub fn utf16_units(data: &[u8]) -> Vec<u16> {
    data.as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b))
        .collect()
}

pub fn utf16_string(data: &[u8]) -> String {
    from_wide(&utf16_units(data))
}

/// FILETIME（UTC，100 ns）換成本地時間文字。
pub fn local_time(filetime: u64) -> Option<String> {
    let local = local_parts(filetime)?;
    Some(format!(
        "{}/{}/{} {:02}:{:02}",
        local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute
    ))
}

/// 只要本地日期（`YYYY-MM-DD`）。
pub fn local_date(filetime: u64) -> Option<String> {
    let local = local_parts(filetime)?;
    Some(format!(
        "{}-{:02}-{:02}",
        local.wYear, local.wMonth, local.wDay
    ))
}

/// 同上，寫到秒。
pub fn local_time_seconds(filetime: u64) -> Option<String> {
    let second = local_parts(filetime)?.wSecond;
    Some(format!("{}:{second:02}", local_time(filetime)?))
}

fn local_parts(filetime: u64) -> Option<SYSTEMTIME> {
    if filetime == 0 {
        return None;
    }
    let file = FILETIME {
        dwLowDateTime: filetime as u32,
        dwHighDateTime: (filetime >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    // SAFETY: 兩個都是有效的輸出。
    unsafe {
        FileTimeToSystemTime(&file, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    Some(local)
}

/// 現在的 FILETIME（UTC）。
pub fn now_filetime() -> u64 {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() / 100);
    since as u64 + 116_444_736_000_000_000
}

/// 緩衝讀值；超出範圍回 `None`。
pub fn read_u16(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

pub fn read_u32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

pub fn read_u64(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(data.get(at..at + 8)?.try_into().ok()?))
}

#[cfg(test)]
#[test]
fn registry_enum_retries_large_value_and_skips_failure_without_losing_later_values() {
    let mut visited = Vec::new();
    let values = enum_values(4, |index, name, name_len, _, data, data_len| {
        visited.push(index);
        let size = match index {
            0 => 80 * 1024,
            1 => MAX_REGISTRY_VALUE + 1,
            2 => 1,
            _ => return ERROR_NO_MORE_ITEMS,
        };
        *data_len = size as u32;
        if data.len() < size {
            return ERROR_MORE_DATA;
        }
        name[0] = b'a' as u16 + index as u16;
        *name_len = 1;
        ERROR_SUCCESS
    });
    assert_eq!(visited, [0, 0, 1, 2, 3]);
    assert!(!values.complete);
    assert_eq!(
        values
            .items
            .iter()
            .map(|(name, _, data)| (name.as_str(), data.len()))
            .collect::<Vec<_>>(),
        [("a", 80 * 1024), ("c", 1)]
    );
}

#[cfg(test)]
mod directory_tests {
    #[test]
    fn system_folders_come_from_windows() {
        let system = super::system_directory();
        assert!(
            std::path::Path::new(&system).join("kernel32.dll").is_file(),
            "{system}"
        );
        let windows = super::windows_directory();
        assert!(
            std::path::Path::new(&windows)
                .join("explorer.exe")
                .is_file(),
            "{windows}"
        );
    }
}
