//! about

pub fn user_placeholder() -> &'static str {
    "<使用者>"
}
pub fn not_saving() -> &'static str {
    "這次不存檔"
}
pub fn about_text(version: &str, built: &str, folder: &str, data: &str) -> String {
    format!(
        "版本 {version}（{built} 建置）\n安裝位置：{folder}\n設定與紀錄：{data}\n發行者：Edward　授權：MIT"
    )
}
pub fn heading() -> &'static str {
    "說明與關於"
}
pub fn manual_title() -> &'static str {
    "使用說明"
}
pub fn manual_note() -> &'static str {
    "按 F1 也可以打開。裝在這台電腦裡，沒有網路也能看。"
}
pub fn open_manual() -> &'static str {
    "開啟使用說明"
}
pub fn whats_new() -> &'static str {
    "這一版更新了什麼"
}
pub fn version_line(version: &str) -> String {
    format!("版本 {version}")
}
pub fn see_whats_new() -> &'static str {
    "看更新內容"
}
pub fn about_title() -> &'static str {
    "關於工作管理員 TM"
}
pub fn copy_version() -> &'static str {
    "複製版本資訊"
}
pub fn version_copied() -> &'static str {
    "已複製版本資訊"
}
pub fn project_title() -> &'static str {
    "專案網址"
}
pub fn copy_address() -> &'static str {
    "複製網址"
}
pub fn address_copied() -> &'static str {
    "已複製網址"
}
pub fn packages_title() -> &'static str {
    "開放原始碼套件"
}
pub fn packages_note() -> &'static str {
    "這個程式用到的套件與它們的授權。"
}
pub fn see_licenses() -> &'static str {
    "看套件授權"
}
pub fn license_list() -> &'static str {
    "套件授權清單"
}
pub fn report(version: &str, built: &str, build: u32, folder: &str) -> String {
    format!("工作管理員 TM {version}（{built} 建置）\nWindows 組建 {build}\n安裝位置 {folder}")
}
pub fn document_missing(what: &str, path: &str) -> String {
    format!("找不到{what}：{path}。用安裝包裝好的版本，程式資料夾裡才有。")
}
