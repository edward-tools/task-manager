//! 資安提醒的字。用詞是「值得看一下」，不下結論。

pub fn banner(count: usize) -> String {
    format!("有 {count} 件要看")
}
pub fn show() -> &'static str {
    "看看"
}
pub fn hide() -> &'static str {
    "收起"
}
pub fn known() -> &'static str {
    "這個我知道"
}
pub fn first_seen(time: &str) -> String {
    format!("{time} 第一次看到")
}
pub fn why_label(why: &str) -> String {
    format!("為什麼值得看：{why}")
}
pub fn advice_label(advice: &str) -> String {
    format!("建議：{advice}")
}
pub fn seen_label(what: &str) -> String {
    format!("看到什麼：{what}")
}
/// 時間軸上那一類變動：為什麼值得看。
pub mod change_why {
    pub fn startup() -> &'static str {
        "開機就自己執行；裝軟體會加，惡意程式也常靠它一直回來"
    }
    pub fn service() -> &'static str {
        "服務在背景執行，通常權限很高"
    }
    pub fn task() -> &'static str {
        "排程工作可以定時在背景執行程式"
    }
    pub fn exclusion() -> &'static str {
        "排除掉的地方防毒不會檢查"
    }
    pub fn log_cleared() -> &'static str {
        "清掉記錄可能是為了蓋掉做過的事"
    }
    pub fn detection() -> &'static str {
        "Defender 判定它有害或不該出現"
    }
}
/// 時間軸上那一類變動：建議怎麼做。
pub mod change_advice {
    pub fn startup() -> &'static str {
        "到「啟動應用程式」頁看是不是你認得的；不認得就停用並掃描。"
    }
    pub fn service() -> &'static str {
        "剛裝過軟體或驅動就屬正常；不是的話到「服務」頁找到它並掃描。"
    }
    pub fn task() -> &'static str {
        "到「工作排程器」看它要執行什麼；不認得就停用。"
    }
    pub fn exclusion() -> &'static str {
        "不是你加的話，到「Windows 安全性」移除排除項目並掃描。"
    }
    pub fn log_cleared() -> &'static str {
        "不是你或管理工具清的話，中斷網路並掃描。"
    }
}
pub fn row_note(title: &str) -> String {
    format!("值得看一下：{title}")
}
pub fn notification_title() -> &'static str {
    "有件事值得看一下"
}
pub fn line(title: &str, subject: &str) -> String {
    format!("{title}：{subject}")
}
pub fn filter() -> &'static str {
    "安全"
}
pub fn setting() -> &'static str {
    "資安提醒"
}
pub fn setting_note() -> &'static str {
    "看到值得注意的狀況時提一下。只提醒，不擋、不結束任何程式。"
}
pub fn ignored_title(count: usize) -> String {
    format!("已略過的 {count} 項")
}
pub fn ignored_none() -> &'static str {
    "沒有略過任何項目"
}
pub fn restore() -> &'static str {
    "再提醒"
}

/// 這一類這次沒查到。
pub fn unanswered(category: &str) -> &'static str {
    match category {
        "protection" => "Windows 防護狀態沒有查到",
        "entries" => "啟動項目、服務、排程工作沒有查到",
        "events" => "Defender 與系統的事件記錄沒有查到（全部或一部分）",
        _ => "在接聽的程式沒有查到",
    }
}
pub fn switched_off() -> &'static str {
    "資安提醒關著，沒有查"
}

pub mod title {
    pub fn windows_update_old() -> &'static str {
        "Windows 太久沒更新"
    }
    pub fn webview2_old() -> &'static str {
        "WebView2 太久沒更新"
    }
    pub fn wrong_place() -> &'static str {
        "系統程式的名稱，位置不對"
    }
    pub fn wrong_parent() -> &'static str {
        "系統程式的上層程式不對"
    }
    pub fn lookalike() -> &'static str {
        "名稱很像系統程式"
    }
    pub fn unsigned_temp() -> &'static str {
        "沒簽章的程式從暫存或下載資料夾執行"
    }
    pub fn unsigned_admin() -> &'static str {
        "沒簽章的程式有系統管理員權限"
    }
    pub fn bad_signature() -> &'static str {
        "簽章驗不過"
    }
    pub fn app_shell() -> &'static str {
        "文件或瀏覽器開出了命令列工具"
    }
    pub fn hidden_powershell() -> &'static str {
        "看不見視窗的 PowerShell"
    }
    pub fn run_dialog() -> &'static str {
        "「執行」紀錄裡像是貼上的指令"
    }
    pub fn antivirus_off() -> &'static str {
        "防毒保護沒有開啟或需要處理"
    }
    pub fn firewall_off() -> &'static str {
        "防火牆沒有開啟或需要處理"
    }
    pub fn smartscreen_off() -> &'static str {
        "SmartScreen 關著"
    }
    pub fn blocklist_off() -> &'static str {
        "有漏洞驅動程式的封鎖清單關著"
    }
    pub fn memory_integrity_off() -> &'static str {
        "記憶體完整性被關掉了"
    }
    pub fn detection() -> &'static str {
        "Defender 抓到東西"
    }
    pub fn remote_control() -> &'static str {
        "出現遠端控制軟體"
    }
    pub fn new_listener() -> &'static str {
        "沒簽章的程式在對外接聽"
    }
}

pub mod fact {
    pub fn windows_update_old(date: &str, days: &str) -> String {
        format!("Windows 上次裝累積更新是 {date}，已經 {days} 天")
    }
    pub fn webview2_old(date: &str, days: &str) -> String {
        format!("現在用的 WebView2 是 {date} 裝的，已經 {days} 天")
    }
    pub fn wrong_place(name: &str, path: &str) -> String {
        format!("{name} 在 {path}")
    }
    pub fn wrong_parent(name: &str, parent: &str) -> String {
        format!("{name} 是 {parent} 開的")
    }
    pub fn lookalike(name: &str, system: &str, path: &str) -> String {
        format!("{name} 跟系統的 {system} 只差一點，在 {path}")
    }
    pub fn unsigned_temp(name: &str, path: &str) -> String {
        format!("{name} 沒有簽章，在 {path}")
    }
    pub fn unsigned_admin(name: &str, path: &str) -> String {
        format!("{name} 沒有簽章、以系統管理員執行，在 {path}")
    }
    pub fn bad_signature(name: &str, path: &str) -> String {
        format!("{name} 的簽章無效或已撤銷，在 {path}")
    }
    pub fn app_shell(parent: &str, name: &str) -> String {
        format!("{parent} 開了 {name}")
    }
    pub fn hidden_powershell(name: &str, how: &str, code: &str) -> String {
        if how == "download" {
            format!("{name} 隱藏視窗，指令裡有從網路下載的寫法（指令代號 {code}）")
        } else {
            format!("{name} 隱藏視窗，指令經過編碼（指令代號 {code}）")
        }
    }
    pub fn run_dialog(program: &str, code: &str) -> String {
        format!(
            "「執行」（Win+R）紀錄裡有一筆 {program} 指令，寫法是從網路下載或經過編碼（指令代號 {code}）"
        )
    }
    pub fn antivirus_off() -> &'static str {
        "Windows 安全中心回報防毒保護不是正常狀態"
    }
    pub fn firewall_off() -> &'static str {
        "Windows 安全中心回報防火牆不是正常狀態"
    }
    pub fn smartscreen_off() -> &'static str {
        "Windows 的 SmartScreen 設定是關閉"
    }
    pub fn blocklist_off() -> &'static str {
        "「易受攻擊的驅動程式封鎖清單」設定是關閉"
    }
    pub fn memory_integrity_off() -> &'static str {
        "記憶體完整性之前開著，現在關著"
    }
    pub fn detection(name: &str) -> String {
        format!("一天內 Defender 記錄到：{name}")
    }
    pub fn remote_control(name: &str) -> String {
        format!("{name} 正在執行，之前沒看過")
    }
    pub fn new_listener(name: &str, path: &str) -> String {
        format!("{name} 正在對外的網路介面接聽，在 {path}")
    }
}

pub mod why {
    pub fn windows_update_old() -> &'static str {
        "每月的累積更新帶安全性修正，沒裝就還留著已知漏洞"
    }
    pub fn webview2_old() -> &'static str {
        "很多程式用它顯示網頁內容，舊版留著已知漏洞"
    }
    pub fn wrong_place() -> &'static str {
        "有些惡意程式借系統程式的名字藏在別處"
    }
    pub fn wrong_parent() -> &'static str {
        "Windows 固定由某個程式開它，換成別的不尋常"
    }
    pub fn lookalike() -> &'static str {
        "取很像的名字是常見的偽裝"
    }
    pub fn unsigned_temp() -> &'static str {
        "從網路下載、沒人具名的程式常在這些地方執行"
    }
    pub fn unsigned_admin() -> &'static str {
        "它能改整台電腦，卻沒有人具名負責"
    }
    pub fn bad_signature() -> &'static str {
        "檔案可能被改過，或發行者的憑證已作廢"
    }
    pub fn app_shell() -> &'static str {
        "惡意文件與網頁常靠命令列工具做下一步"
    }
    pub fn hidden_powershell() -> &'static str {
        "藏起視窗又不讓人看懂做什麼，是常見的手法；管理工具偶爾也會這樣"
    }
    pub fn run_dialog() -> &'static str {
        "假的驗證網頁會騙人按 Win+R 貼上指令"
    }
    pub fn antivirus_off() -> &'static str {
        "沒有即時保護時，新進來的檔案不會被檢查"
    }
    pub fn firewall_off() -> &'static str {
        "同一個網路上的電腦可能直接連進來"
    }
    pub fn smartscreen_off() -> &'static str {
        "下載來的不明程式執行前不會再警告"
    }
    pub fn blocklist_off() -> &'static str {
        "攻擊者常帶有漏洞的驅動程式進來關掉防護"
    }
    pub fn memory_integrity_off() -> &'static str {
        "少了一層擋惡意驅動程式的保護"
    }
    pub fn detection() -> &'static str {
        "Windows 的防毒認為有問題"
    }
    pub fn remote_control() -> &'static str {
        "詐騙常請人裝遠端控制軟體"
    }
    pub fn new_listener() -> &'static str {
        "防火牆允許的話，別的電腦連得到它"
    }
}

pub mod advice {
    pub fn windows_update() -> &'static str {
        "到「設定」→「Windows Update」，按「檢查更新」，裝完重新開機。"
    }
    pub fn webview2() -> &'static str {
        "它平常會自己更新：重新開機、連著網路放一陣子再看。還是沒變，就到微軟的 WebView2 下載頁裝最新版。"
    }
    pub fn impostor() -> &'static str {
        "開啟檔案位置確認是不是你認得的程式；不認得就用防毒掃描。"
    }
    pub fn unsigned() -> &'static str {
        "確認是不是你自己下載、自己要跑的；是的話按「這個我知道」。"
    }
    pub fn shell() -> &'static str {
        "想一下剛剛是不是你或你裝的工具做的；不是的話中斷網路並掃描。"
    }
    pub fn run_dialog() -> &'static str {
        "如果是照網頁指示貼的：中斷網路、掃描，重要帳號換密碼。"
    }
    pub fn protection() -> &'static str {
        "不是你關的話，到「Windows 安全性」開回來。"
    }
    pub fn detection() -> &'static str {
        "到「Windows 安全性」的保護歷程記錄看處理結果。"
    }
    pub fn remote_control() -> &'static str {
        "不是你自己裝的、或有人打電話要你裝的，關掉並移除。"
    }
    pub fn listener() -> &'static str {
        "確認是不是你架的服務；不是的話結束它並查清楚來源。"
    }
}

pub mod change {
    pub fn startup(name: &str) -> String {
        format!("新增開機啟動項目：{name}")
    }
    pub fn service(name: &str) -> String {
        format!("新增服務：{name}")
    }
    pub fn task(name: &str) -> String {
        format!("新增排程工作：{name}")
    }
    pub fn startup_replaced(name: &str) -> String {
        format!("啟動項目的執行內容變了：{name}")
    }
    pub fn service_replaced(name: &str) -> String {
        format!("服務的執行內容變了：{name}")
    }
    pub fn task_replaced(name: &str) -> String {
        format!("排程工作的執行內容變了：{name}")
    }
    pub fn exclusion(name: &str) -> String {
        format!("Defender 掃描排除項目有變動：{name}")
    }
    pub fn log_cleared() -> &'static str {
        "系統事件記錄被清除"
    }
    pub fn detection(name: &str) -> String {
        format!("Defender 抓到：{name}")
    }
}
