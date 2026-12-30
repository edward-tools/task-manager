//! `tm.exe` 不可以匯入讀寫別人記憶體、遠端建執行緒、做傾印的函式。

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

/// 載入設定目錄的 `DependentLoadFlags`。
fn dependent_load_flags(data: &[u8]) -> u16 {
    let pe = u32_at(data, 0x3c);
    let sections = usize::from(u16_at(data, pe + 6));
    let optional = pe + 24;
    let table = optional + usize::from(u16_at(data, pe + 20));
    // 資料目錄第十一個（編號 10）是載入設定。
    let rva = u32_at(data, optional + 112 + 10 * 8);
    let at = (0..sections)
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
        .expect("沒有載入設定目錄");
    u16_at(data, at + 0x4e)
}

/// 靜態匯入的 DLL 只從 System32 載入，程式資料夾裡的同名檔案不會被載入。
#[test]
fn tm_loads_its_imports_from_system32_only() {
    let data = std::fs::read(env!("CARGO_BIN_EXE_tm")).unwrap();
    assert_eq!(dependent_load_flags(&data), 0x800);
}

#[test]
fn tm_does_not_import_memory_access_functions() {
    let names = imports(&std::fs::read(env!("CARGO_BIN_EXE_tm")).unwrap());
    // 解析得出東西，檢查才算數。
    assert!(names.iter().any(|n| n == "CloseHandle"), "{}", names.len());
    for name in FORBIDDEN {
        assert!(!names.iter().any(|n| n == name), "匯入了 {name}");
    }
}
