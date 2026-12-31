//! 1.3 時間軸畫面的字：篩選、同一件事、整理、存證、嚴重事件提醒的設定。

pub fn only_windows() -> &'static str {
    "只看 Windows 事件"
}
pub fn only_ai_tm() -> &'static str {
    "只看 TM 的 AI 動作"
}
pub fn only_ai_fm() -> &'static str {
    "只看 FM 的 AI 動作"
}
pub fn task(id: &str, count: usize, first: &str) -> String {
    format!("同一件事（編號 {id}）・{count} 個動作：{first}")
}
pub fn install_note() -> &'static str {
    "安裝與移除只列得出用 .msi（Windows Installer）裝的程式，其他方式裝的可能不會出現。"
}
pub fn legend_update() -> &'static str {
    "Windows 更新"
}
pub fn legend_install() -> &'static str {
    "安裝與移除"
}
pub fn legend_power() -> &'static str {
    "開關機"
}
pub fn legend_incident() -> &'static str {
    "出事存證"
}

pub fn report_recent() -> &'static str {
    "整理最近 30 分鐘"
}
pub fn selected(from: &str, to: &str) -> String {
    format!("已選 {from} – {to}")
}
pub fn report_picked() -> &'static str {
    "整理這一段"
}
pub fn report_title() -> &'static str {
    "整理剛才發生什麼"
}
pub fn report_loading() -> &'static str {
    "正在整理…"
}
pub fn report_save() -> &'static str {
    "存成文字檔"
}
pub fn report_copy() -> &'static str {
    "複製"
}
pub fn report_copied() -> &'static str {
    "已複製"
}
pub fn report_saved() -> &'static str {
    "已存成文字檔"
}
pub fn report_failed(why: &str) -> String {
    format!("整理不出來：{why}")
}
pub fn report_save_failed(why: &str) -> String {
    format!("文字檔沒有存成：{why}")
}
pub fn report_file() -> &'static str {
    "剛才發生的事"
}
pub fn close() -> &'static str {
    "關閉"
}

pub fn incidents() -> &'static str {
    "出事存證"
}
pub fn open_incident() -> &'static str {
    "打開存證"
}
pub fn open() -> &'static str {
    "打開"
}
pub fn incidents_all(count: usize) -> String {
    format!("顯示全部存證（{count}）")
}
pub fn incident_gone() -> &'static str {
    "這份存證已經不在了"
}
pub fn incident_unreadable(why: &str) -> String {
    format!("讀不到這份存證：{why}")
}
pub fn incident_partial() -> &'static str {
    "之後那 2 分鐘還沒收齊。"
}
pub fn incident_usage() -> &'static str {
    "前後各 2 分鐘的 CPU 使用率"
}
pub fn incident_no_usage() -> &'static str {
    "那時沒有用量紀錄"
}
pub fn incident_programs() -> &'static str {
    "當時最忙的程式"
}
pub fn incident_events() -> &'static str {
    "那段時間的事件"
}
pub fn column_name() -> &'static str {
    "名稱"
}
pub fn column_memory() -> &'static str {
    "記憶體"
}
pub fn column_disk() -> &'static str {
    "磁碟"
}
pub fn column_network() -> &'static str {
    "網路"
}

pub fn incidents_title() -> &'static str {
    "出事自動存證"
}
pub fn incidents_note(count: usize) -> String {
    format!(
        "提醒跳出來、程式當掉或嚴重事件時，自動存下前後各 2 分鐘的用量。最多 50 份、30 天、合計 20 MB。現在有 {count} 份。"
    )
}
pub fn incidents_clear() -> &'static str {
    "清除存證"
}
pub fn incidents_clear_body() -> &'static str {
    "清掉全部的出事存證？清掉後找不回來。"
}
pub fn incidents_clear_ok() -> &'static str {
    "清除"
}
pub fn incidents_clear_failed(why: &str) -> String {
    format!("存證沒有清掉：{why}")
}

pub fn serious_title() -> &'static str {
    "嚴重事件提醒"
}
pub fn serious_note() -> &'static str {
    "藍屏或不正常關機、磁碟錯誤、硬體錯誤、同一個程式 10 分鐘內當掉 3 次以上。同一種 6 小時內只提醒一次。"
}
pub fn ignored_crash() -> &'static str {
    "藍屏與不正常關機的提醒"
}
pub fn ignored_disk() -> &'static str {
    "磁碟錯誤的提醒"
}
pub fn ignored_hardware() -> &'static str {
    "硬體錯誤的提醒"
}
pub fn ignored_program(name: &str) -> String {
    format!("「{name}」一直當掉的提醒")
}
pub fn dont_again() -> &'static str {
    "別再提醒"
}

/// 事件清單「類別」那一欄多寬（要放得下最長的那一個）。
pub fn category_width() -> f32 {
    96.
}
