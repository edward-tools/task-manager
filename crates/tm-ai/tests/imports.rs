//! `tm-ai.exe` 跟 `tm.exe` 一樣不可以匯入讀寫別人記憶體、遠端建執行緒、做傾印的函式，也不連網。
#![cfg(windows)]

const FORBIDDEN: [&str; 4] = [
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
fn imports(data: &[u8]) -> Vec<String> {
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

/// 匯入的 DLL 名稱（小寫）裡不該有網路用的。
const NETWORK: [&str; 4] = ["ws2_32.dll", "wininet.dll", "winhttp.dll", "urlmon.dll"];

#[test]
fn tm_ai_does_not_import_memory_access_or_network() {
    let data = std::fs::read(env!("CARGO_BIN_EXE_tm-ai")).unwrap();
    let names = imports(&data);
    // 解析得出東西，檢查才算數。
    assert!(names.iter().any(|n| n == "CloseHandle"), "{}", names.len());
    for name in FORBIDDEN {
        assert!(!names.iter().any(|n| n == name), "匯入了 {name}");
    }
    let lower = String::from_utf8_lossy(&data).to_ascii_lowercase();
    for dll in NETWORK {
        assert!(!lower.contains(dll), "用到了 {dll}");
    }
}
