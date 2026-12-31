fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/tm.ico");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=../../Cargo.toml");
    println!("cargo:rustc-env=TM_BUILD_DATE={}", today());
    // 正式打包時帶著 `tm-admin.exe` 的 SHA-256（tools/build-release.ps1），提權前核對。
    println!("cargo:rerun-if-env-changed=TM_ADMIN_SHA256");
    let hash = std::env::var("TM_ADMIN_SHA256").unwrap_or_default();
    assert!(
        hash.is_empty() || (hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())),
        "TM_ADMIN_SHA256 不是 SHA-256"
    );
    println!(
        "cargo:rustc-env=TM_ADMIN_SHA256_MARK=tm-admin-sha256={}",
        hash.to_lowercase()
    );
    // 正式打包時帶著 `tm-dump.exe` 的 SHA-256（tools/build-release.ps1），執行它之前核對。
    println!("cargo:rerun-if-env-changed=TM_DUMP_SHA256");
    let hash = std::env::var("TM_DUMP_SHA256").unwrap_or_default();
    assert!(
        hash.is_empty() || (hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())),
        "TM_DUMP_SHA256 不是 SHA-256"
    );
    println!(
        "cargo:rustc-env=TM_DUMP_SHA256_MARK=tm-dump-sha256={}",
        hash.to_lowercase()
    );
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // 靜態匯入的 DLL 只從 System32 載入。
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    // 上面那個旗標只管直接匯入的；這些系統 DLL 自己再匯入的照樣會先找程式旁邊。
    // 改成延後載入：`main` 限定只從 System32 找之後才載入，連帶的那些也一樣。
    // KnownDLLs 裡的不用列；comctl32 要靠資訊清單轉到新版，維持原樣。
    for dll in [
        "bcrypt",
        "bcryptprimitives",
        "cfgmgr32",
        "crypt32",
        "d3d11",
        "dcomp",
        "dwmapi",
        "dwrite",
        "dxcore",
        "dxgi",
        "gdiplus",
        "icuuc",
        "iphlpapi",
        "pdh",
        "powrprof",
        "rstrtmgr",
        "uiautomationcore",
        "userenv",
        "version",
        "wevtapi",
        "winmm",
        "wintrust",
        "wlanapi",
        "wtsapi32",
    ] {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{dll}.dll");
    }
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_language(0x0404) // 繁體中文（台灣）
        .set("FileDescription", "工作管理員 TM")
        .set("ProductName", "工作管理員 TM")
        .set("CompanyName", "Edward")
        .set("InternalName", "tm")
        .set("OriginalFilename", "tm.exe")
        // 編號 1：gpui 的視窗類別拿這個當視窗與工作列圖示。
        .set_icon("../../assets/tm.ico")
        .set_manifest_file("app.manifest");
    resource.compile().expect("嵌入版本資訊與資訊清單失敗");
}

/// 建置當天（台灣時間）的年-月-日。
fn today() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut days = (seconds + 8 * 3600) / 86_400;
    let leap = |y: u64| y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    let mut year = 1970;
    while days >= 365 + u64::from(leap(year)) {
        days -= 365 + u64::from(leap(year));
        year += 1;
    }
    let february = 28 + u64::from(leap(year));
    let mut month = 1;
    for length in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    format!("{year}-{month:02}-{:02}", days + 1)
}
