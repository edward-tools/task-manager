//! `tm-dump.exe` 的 DLL 只從 System32 載入。
#![cfg(windows)]

#[path = "../../tm-admin/tests/pe/mod.rs"]
mod pe;

#[test]
fn tm_dump_loads_its_dlls_from_system32_only() {
    pe::assert_loads_only_from_system32(env!("CARGO_BIN_EXE_tm-dump"));
}
