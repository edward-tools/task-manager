//! 讀 PE：匯入表（含延後載入的）、資訊清單、版本資訊。四個執行檔的測試共用。
#![allow(dead_code)]

pub const FORBIDDEN: [&str; 4] = [
    "MiniDumpWriteDump",
    "ReadProcessMemory",
    "WriteProcessMemory",
    "CreateRemoteThread",
];

fn u16_at(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(data[at..at + 2].try_into().unwrap())
}

fn u32_at(data: &[u8], at: usize) -> usize {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize
}

/// 載入器在 `main` 之前就會載入的 DLL 只能是這些：KnownDLLs（一定從 System32 拿）與
/// comctl32（靠資訊清單轉到新版）。其他的要延後載入。`api-ms-*` 是 Windows 的 API 集合。
pub const AT_STARTUP: [&str; 13] = [
    "advapi32.dll",
    "combase.dll",
    "comctl32.dll",
    "gdi32.dll",
    "imm32.dll",
    "kernel32.dll",
    "ntdll.dll",
    "ole32.dll",
    "oleaut32.dll",
    "psapi.dll",
    "setupapi.dll",
    "shell32.dll",
    "user32.dll",
];

struct Image<'a> {
    data: &'a [u8],
    sections: usize,
    optional: usize,
    table: usize,
}

impl<'a> Image<'a> {
    fn new(data: &'a [u8]) -> Self {
        let pe = u32_at(data, 0x3c);
        let optional = pe + 24;
        Self {
            data,
            sections: usize::from(u16_at(data, pe + 6)),
            optional,
            table: optional + usize::from(u16_at(data, pe + 20)),
        }
    }

    fn offset(&self, rva: usize) -> usize {
        (0..self.sections)
            .map(|i| self.table + i * 40)
            .find_map(|s| {
                let (size, start, raw) = (
                    u32_at(self.data, s + 8),
                    u32_at(self.data, s + 12),
                    u32_at(self.data, s + 20),
                );
                (start..start + size)
                    .contains(&rva)
                    .then(|| rva - start + raw)
            })
            .unwrap()
    }

    fn text(&self, rva: usize) -> String {
        let at = self.offset(rva);
        let end = at + self.data[at..].iter().position(|&b| b == 0).unwrap();
        String::from_utf8_lossy(&self.data[at..end]).into_owned()
    }

    /// 匯入表（`delayed`＝延後載入的那一份）：（DLL 名稱, 名稱表的 RVA）。
    fn descriptors(&self, delayed: bool) -> Vec<(String, usize)> {
        // PE32+：資料目錄從 112 開始；第二個是匯入表，第十四個是延後載入。
        let (entry, size, name) = if delayed { (13, 32, 4) } else { (1, 20, 12) };
        let rva = u32_at(self.data, self.optional + 112 + entry * 8);
        let mut found = Vec::new();
        if rva == 0 {
            return found;
        }
        let mut at = self.offset(rva);
        while u32_at(self.data, at + name) != 0 {
            let lookup = if delayed {
                u32_at(self.data, at + 16)
            } else {
                match u32_at(self.data, at) {
                    0 => u32_at(self.data, at + 16),
                    rva => rva,
                }
            };
            found.push((
                self.text(u32_at(self.data, at + name)).to_ascii_lowercase(),
                lookup,
            ));
            at += size;
        }
        found
    }
}

/// x64 執行檔用名稱匯入的所有函式，含延後載入的。
pub fn imports(data: &[u8]) -> Vec<String> {
    let image = Image::new(data);
    let mut names = Vec::new();
    for (_, lookup) in [false, true]
        .into_iter()
        .flat_map(|delayed| image.descriptors(delayed))
    {
        let mut thunk = image.offset(lookup);
        loop {
            let value = u64::from_le_bytes(data[thunk..thunk + 8].try_into().unwrap());
            if value == 0 {
                break;
            }
            if value >> 63 == 0 {
                names.push(image.text(value as usize + 2));
            }
            thunk += 8;
        }
    }
    names
}

/// 載入設定目錄的 `DependentLoadFlags`。
fn dependent_load_flags(data: &[u8]) -> u16 {
    let image = Image::new(data);
    // 資料目錄第十一個（編號 10）是載入設定。
    let rva = u32_at(data, image.optional + 112 + 10 * 8);
    u16_at(data, image.offset(rva) + 0x4e)
}

/// 程式資料夾裡的同名檔案不會被載入：直接匯入的只從 System32 載入，啟動時就載入的
/// 又只有上面那幾個，其他都延後到 `main` 限定搜尋位置之後。
pub fn assert_loads_only_from_system32(exe: &str) {
    let data = std::fs::read(exe).unwrap();
    assert_eq!(dependent_load_flags(&data), 0x800, "{exe}");
    let image = Image::new(&data);
    let early: Vec<String> = image
        .descriptors(false)
        .into_iter()
        .map(|(dll, _)| dll)
        .filter(|dll| !dll.starts_with("api-ms-") && !AT_STARTUP.contains(&dll.as_str()))
        .collect();
    assert_eq!(
        early,
        Vec::<String>::new(),
        "{exe} 這些要列進 build.rs 延後載入"
    );
    // 解析得出延後載入的那一份，檢查才算數。
    assert!(!image.descriptors(true).is_empty(), "{exe}");
}

/// 版本資訊與資訊清單真的嵌進去了。
pub fn check_resources(path: &str, name: &str) {
    let data = std::fs::read(path).unwrap();
    let has = |needle: &[u8]| data.windows(needle.len()).any(|w| w == needle);
    let wide = |text: &str| {
        text.encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>()
    };
    for text in ["OriginalFilename", name, "FileDescription", "Edward"] {
        assert!(has(&wide(text)), "版本資訊少了 {text}");
    }
    assert!(has(br#"level="asInvoker""#), "資訊清單不是 asInvoker");
}
