//! 讀 PE：匯入表、資訊清單、版本資訊。解析方式跟 `tm-app/tests/imports.rs` 一樣。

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

/// x64 執行檔匯入表裡所有用名稱匯入的函式。
pub fn imports(data: &[u8]) -> Vec<String> {
    let pe = u32_at(data, 0x3c);
    let sections = usize::from(u16_at(data, pe + 6));
    let optional = pe + 24;
    let table = optional + usize::from(u16_at(data, pe + 20));
    let offset = |rva: usize| {
        (0..sections)
            .map(|i| table + i * 40)
            .find_map(|s| {
                let (size, start, raw) = (
                    u32_at(data, s + 8),
                    u32_at(data, s + 12),
                    u32_at(data, s + 20),
                );
                (start..start + size)
                    .contains(&rva)
                    .then(|| rva - start + raw)
            })
            .unwrap()
    };
    let mut names = Vec::new();
    // PE32+：資料目錄從 112 開始，第二個是匯入表。
    let mut descriptor = offset(u32_at(data, optional + 120));
    while u32_at(data, descriptor + 12) != 0 {
        let lookup = match u32_at(data, descriptor) {
            0 => u32_at(data, descriptor + 16),
            rva => rva,
        };
        let mut thunk = offset(lookup);
        loop {
            let value = u64::from_le_bytes(data[thunk..thunk + 8].try_into().unwrap());
            if value == 0 {
                break;
            }
            if value >> 63 == 0 {
                let at = offset(value as usize) + 2;
                let end = at + data[at..].iter().position(|&b| b == 0).unwrap();
                names.push(String::from_utf8_lossy(&data[at..end]).into_owned());
            }
            thunk += 8;
        }
        descriptor += 20;
    }
    names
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
