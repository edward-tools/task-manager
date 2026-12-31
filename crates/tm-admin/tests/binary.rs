//! 正式的 `tm-admin.exe`：匯入表、沒有參數就什麼都不做。
#![cfg(windows)]

#[path = "pe/mod.rs"]
mod pe;

const EXE: &str = env!("CARGO_BIN_EXE_tm-admin");

#[test]
fn does_not_import_memory_access_functions() {
    let names = pe::imports(&std::fs::read(EXE).unwrap());
    assert!(names.iter().any(|n| n == "CloseHandle"), "{}", names.len());
    for name in pe::FORBIDDEN {
        assert!(!names.iter().any(|n| n == name), "匯入了 {name}");
    }
}

#[test]
fn loads_its_dlls_from_system32_only() {
    pe::assert_loads_only_from_system32(EXE);
}

#[test]
fn has_manifest_and_version_information() {
    pe::check_resources(EXE, "tm-admin.exe");
}

#[test]
fn without_its_three_arguments_it_just_exits() {
    for args in [&[][..], &["--run", "cmd.exe"]] {
        let status = std::process::Command::new(EXE).args(args).status().unwrap();
        assert_eq!(status.code(), Some(tm_admin::exit::BAD_ARGUMENTS));
    }
}
