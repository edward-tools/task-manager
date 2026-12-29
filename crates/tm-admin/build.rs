fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/tm.ico");
    println!("cargo:rerun-if-changed=app.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // 靜態匯入的 DLL 只從 System32 載入。
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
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
