//! `tm-ai.exe` 跟 `tm.exe` 一樣不可以匯入讀寫別人記憶體、遠端建執行緒、做傾印的函式，也不連網。
#![cfg(windows)]

#[path = "../../tm-admin/tests/pe/mod.rs"]
mod pe;

use pe::{FORBIDDEN, imports};

#[test]
fn tm_ai_loads_its_dlls_from_system32_only() {
    pe::assert_loads_only_from_system32(env!("CARGO_BIN_EXE_tm-ai"));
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
