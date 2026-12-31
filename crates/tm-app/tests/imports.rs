//! `tm.exe` 不可以匯入讀寫別人記憶體、遠端建執行緒、做傾印的函式。

#[path = "../../tm-admin/tests/pe/mod.rs"]
mod pe;

use pe::{FORBIDDEN, imports};

#[test]
fn tm_loads_its_dlls_from_system32_only() {
    pe::assert_loads_only_from_system32(env!("CARGO_BIN_EXE_tm"));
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
