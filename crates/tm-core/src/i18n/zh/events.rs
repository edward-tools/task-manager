//! 事件時間軸的字。

pub mod category {
    pub fn crash() -> &'static str {
        "當機"
    }
    pub fn disk() -> &'static str {
        "磁碟"
    }
    pub fn display() -> &'static str {
        "顯示卡"
    }
    pub fn memory() -> &'static str {
        "記憶體"
    }
    pub fn program() -> &'static str {
        "程式"
    }
    pub fn service() -> &'static str {
        "服務"
    }
    pub fn ai() -> &'static str {
        "AI 動作"
    }
}

pub mod text {
    pub fn blue_screen(code: u32) -> String {
        format!("藍屏，代碼 0x{code:X}")
    }
    pub fn unclean() -> &'static str {
        "電腦沒有正常關機"
    }
    pub fn disk_named(number: u32, model: &str) -> String {
        format!("磁碟 {number}（{model}）")
    }
    pub fn disk_number(number: u32) -> String {
        format!("磁碟 {number} ")
    }
    pub fn disk_raw(raw: &str) -> String {
        format!("磁碟控制器（{raw}）")
    }
    pub fn reset(disk: &str) -> String {
        format!("{disk}沒有回應，Windows 重設連線")
    }
    pub fn controller(disk: &str) -> String {
        format!("{disk}的控制器發生錯誤")
    }
    pub fn bad_block(disk: &str) -> String {
        format!("{disk}有壞軌")
    }
    pub fn paging(disk: &str) -> String {
        format!("{disk}分頁時讀寫出錯")
    }
    pub fn retried(disk: &str) -> String {
        format!("{disk}讀寫出錯，已重試")
    }
    pub fn failed(disk: &str) -> String {
        format!("{disk}硬體錯誤，讀寫失敗")
    }
    pub fn display() -> &'static str {
        "顯示卡沒有回應，已恢復"
    }
    pub fn memory() -> &'static str {
        "記憶體快用完"
    }
    pub fn program_crash(name: &str) -> String {
        format!("{name} 當掉")
    }
    pub fn program_hang(name: &str) -> String {
        format!("{name} 沒有回應")
    }
    pub fn service(name: &str) -> String {
        format!("服務「{name}」意外停止")
    }
}

pub mod ai {
    pub fn done(what: &str) -> String {
        format!("AI 做了：{what}")
    }
    pub fn asked(what: &str, outcome: &str) -> String {
        format!("AI 要求{what}，{outcome}")
    }
    pub fn failed() -> &'static str {
        "沒有成功"
    }
    pub fn cancelled() -> &'static str {
        "取消了"
    }
    pub fn declined() -> &'static str {
        "你按了否"
    }
    pub fn timeout() -> &'static str {
        "等不到你確認，沒有做"
    }
    pub fn not_allowed() -> &'static str {
        "沒有開放，沒有做"
    }
    pub fn unfinished() -> &'static str {
        "工作管理員關掉時還沒做完"
    }
    pub fn refused() -> &'static str {
        "沒有做"
    }
}

pub mod note {
    pub fn system() -> &'static str {
        "當機、磁碟、顯示卡、記憶體、服務"
    }
    pub fn application() -> &'static str {
        "程式當掉"
    }
    pub fn ai_log() -> &'static str {
        "AI 動作紀錄"
    }
    pub fn only_30_days() -> &'static str {
        "只查最近 30 天"
    }
    pub fn since(what: &str, date: &str) -> String {
        format!("{what}的紀錄只到 {date}")
    }
    pub fn unreadable(what: &str) -> String {
        format!("讀不到{what}的 Windows 紀錄（不代表沒有問題）")
    }
}

pub mod list {
    pub fn title() -> &'static str {
        "這段時間發生的事"
    }
    pub fn remark() -> &'static str {
        "只列出同一時間發生的事，不代表誰造成誰。"
    }
    pub fn none() -> &'static str {
        "這段時間沒有記錄到問題"
    }
    pub fn loading() -> &'static str {
        "正在讀 Windows 事件記錄…"
    }
    pub fn not_open() -> &'static str {
        "當時 TM 沒開，沒有用量紀錄"
    }
    pub fn none_seen() -> &'static str {
        "有紀錄的那段沒有看到問題"
    }
    pub fn gap_asleep() -> &'static str {
        "當時電腦睡眠，沒有用量紀錄"
    }
    pub fn gap_off() -> &'static str {
        "當時電腦關機，沒有用量紀錄"
    }
    pub fn gap_paused() -> &'static str {
        "當時暫停紀錄，沒有用量紀錄"
    }
    pub fn gap_unknown() -> &'static str {
        "那一刻沒有用量紀錄"
    }
    pub fn times(count: usize) -> String {
        format!("{count} 次")
    }
    pub fn between(from: &str, to: &str) -> String {
        format!("{from}～{to}")
    }
    pub fn id(provider: &str, id: u32) -> String {
        format!("來源 {provider}・事件編號 {id}")
    }
    pub fn source(provider: &str) -> String {
        format!("來源 {provider}")
    }
    pub fn ai_detail(tool: &str, result: &str) -> String {
        format!("工具 {tool}・結果 {result}")
    }
    pub fn logged_at_boot() -> &'static str {
        "時間是 Windows 重新開機後記下的時間。"
    }
    pub fn copy() -> &'static str {
        "複製"
    }
    pub fn expand() -> &'static str {
        "展開"
    }
    pub fn collapse() -> &'static str {
        "收合"
    }
    pub fn legend_windows() -> &'static str {
        "Windows 事件"
    }
    pub fn legend_ai() -> &'static str {
        "AI 動作"
    }
    pub fn legend_alert() -> &'static str {
        "提醒"
    }
    pub fn show_all(count: usize) -> String {
        format!("顯示全部（{count}）")
    }
    pub fn show_more(count: usize) -> String {
        format!("再顯示 200 筆（共 {count}）")
    }
    pub fn marks(count: usize) -> String {
        format!("另外還有 {count} 件")
    }
}
