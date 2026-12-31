fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/tm.ico");
    println!("cargo:rerun-if-changed=app.manifest");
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
    for dll in ["bcrypt", "bcryptprimitives", "wtsapi32"] {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{dll}.dll");
    }
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_language(0x0404) // 繁體中文（台灣）
        .set("FileDescription", "工作管理員 TM：系統管理員小程式")
        .set("ProductName", "工作管理員 TM")
        .set("CompanyName", "Edward")
        .set("InternalName", "tm-admin")
        .set("OriginalFilename", "tm-admin.exe")
        .set_icon("../../assets/tm.ico")
        .set_manifest_file("app.manifest");
    resource.compile().expect("嵌入版本資訊與資訊清單失敗");
}
