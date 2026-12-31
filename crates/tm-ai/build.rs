fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/tm.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // 靜態匯入的 DLL 只從 System32 載入。
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    // 上面那個旗標只管直接匯入的；這些系統 DLL 自己再匯入的照樣會先找程式旁邊。
    // 改成延後載入：`main` 限定只從 System32 找之後才載入，連帶的那些也一樣。
    // KnownDLLs 裡的不用列；comctl32 要靠資訊清單轉到新版，維持原樣。
    println!("cargo:rustc-link-arg-bins=/DELAYLOAD:bcryptprimitives.dll");
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_language(0x0404) // 繁體中文（台灣）
        .set("FileDescription", "工作管理員 TM：AI 連線程式")
        .set("ProductName", "工作管理員 TM")
        .set("CompanyName", "Edward")
        .set("InternalName", "tm-ai")
        .set("OriginalFilename", "tm-ai.exe")
        .set_icon("../../assets/tm.ico");
    // 只嵌進執行檔本身：函式庫會被 tm.exe 連結，不能把資源帶過去。
    resource.compile_for("tm-ai").expect("嵌入版本資訊失敗");
}
