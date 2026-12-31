//! core

pub mod action {
    pub fn gone() -> &'static str {
        "這個程式已經結束"
    }
    pub fn replaced() -> &'static str {
        "這個程式已經結束，同一個 PID 現在是別的程式，沒有動它"
    }
    pub fn needs_admin() -> &'static str {
        "需要系統管理員權限"
    }
    pub fn cancelled() -> &'static str {
        "已取消"
    }
    pub fn denied() -> &'static str {
        "Windows 不允許"
    }
    pub fn unsupported() -> &'static str {
        "目前還不能做這個動作"
    }
    pub fn interrupted() -> &'static str {
        "動作中斷了，沒有結果"
    }
    pub fn not_supported() -> &'static str {
        "不支援"
    }
    pub fn this_program() -> &'static str {
        "這個程式"
    }
    pub fn end() -> &'static str {
        "結束"
    }
    pub fn end_tree() -> &'static str {
        "結束處理程序樹狀目錄"
    }
    pub fn change_priority() -> &'static str {
        "變更優先順序"
    }
    pub fn turn_on_efficiency() -> &'static str {
        "開啟效率模式"
    }
    pub fn change() -> &'static str {
        "變更"
    }
    pub fn sign_off_user() -> &'static str {
        "登出使用者"
    }
    pub fn disconnect_user() -> &'static str {
        "中斷連線使用者"
    }
    pub fn end_critical_body() -> &'static str {
        "結束這個處理程序會造成 Windows 無法使用或關機，未儲存的資料會遺失。"
    }
    pub fn end_tree_body() -> &'static str {
        "開啟中的程式與它啟動的所有程式都會結束，未儲存的資料會遺失。"
    }
    pub fn realtime_body() -> &'static str {
        "即時優先順序可能讓整台電腦沒有回應。"
    }
    pub fn priority_body() -> &'static str {
        "變更某些處理程序的優先順序可能造成系統不穩定。"
    }
    pub fn efficiency_body() -> &'static str {
        "效率模式會降低處理程序優先順序並減少耗電，某些程式可能因此不穩定。"
    }
    pub fn uac_body() -> &'static str {
        "變更 UAC 模擬可能讓程式無法正常運作。"
    }
    pub fn sign_off_body() -> &'static str {
        "這個使用者未儲存的資料會遺失。"
    }
    pub fn disconnect_body() -> &'static str {
        "中斷連線後，對方的程式會繼續執行。"
    }
    pub fn end_critical_title(name: &str) -> String {
        format!("要結束系統處理程序「{name}」嗎？")
    }
    pub fn end_tree_title(name: &str) -> String {
        format!("要結束「{name}」的處理程序樹狀目錄嗎？")
    }
    pub fn realtime_title(name: &str) -> String {
        format!("要把「{name}」設為即時優先順序嗎？")
    }
    pub fn priority_title(name: &str) -> String {
        format!("要變更「{name}」的優先順序嗎？")
    }
    pub fn efficiency_title(name: &str) -> String {
        format!("要對「{name}」套用效率模式嗎？")
    }
    pub fn uac_title(name: &str) -> String {
        format!("要變更「{name}」的 UAC 模擬嗎？")
    }
    pub fn sign_off_title(user: &str) -> String {
        format!("要登出 {user} 嗎？")
    }
    pub fn disconnect_title(user: &str) -> String {
        format!("要中斷 {user} 的連線嗎？")
    }
}

pub mod model {
    pub fn apps() -> &'static str {
        "應用程式"
    }
    pub fn background() -> &'static str {
        "背景處理程序"
    }
    pub fn windows() -> &'static str {
        "Windows 處理程序"
    }
    pub fn running() -> &'static str {
        "執行中"
    }
    pub fn suspended() -> &'static str {
        "已暫停"
    }
    pub fn not_responding() -> &'static str {
        "沒有回應"
    }
    pub fn power_very_low() -> &'static str {
        "非常低"
    }
    pub fn power_low() -> &'static str {
        "低"
    }
    pub fn power_moderate() -> &'static str {
        "中"
    }
    pub fn power_high() -> &'static str {
        "高"
    }
    pub fn power_very_high() -> &'static str {
        "非常高"
    }
    pub fn verified() -> &'static str {
        "已驗證"
    }
    pub fn unsigned() -> &'static str {
        "未簽章"
    }
    pub fn invalid() -> &'static str {
        "驗證失敗"
    }
    pub fn unreadable() -> &'static str {
        "讀不到"
    }
    pub fn not_checked_network() -> &'static str {
        "沒有檢查（在網路位置）"
    }
    pub fn priority_low() -> &'static str {
        "低"
    }
    pub fn priority_below_normal() -> &'static str {
        "在標準以下"
    }
    pub fn priority_normal() -> &'static str {
        "標準"
    }
    pub fn priority_above_normal() -> &'static str {
        "在標準以上"
    }
    pub fn priority_high() -> &'static str {
        "高"
    }
    pub fn priority_realtime() -> &'static str {
        "即時"
    }
    pub fn service_running() -> &'static str {
        "執行中"
    }
    pub fn service_stopped() -> &'static str {
        "已停止"
    }
    pub fn service_starting() -> &'static str {
        "啟動中"
    }
    pub fn service_stopping() -> &'static str {
        "停止中"
    }
    pub fn service_continuing() -> &'static str {
        "正在繼續"
    }
    pub fn service_pausing() -> &'static str {
        "暫停中"
    }
    pub fn service_paused() -> &'static str {
        "已暫停"
    }
    pub fn impact_none() -> &'static str {
        "無"
    }
    pub fn impact_not_measured() -> &'static str {
        "未測量"
    }
    pub fn impact_low() -> &'static str {
        "低"
    }
    pub fn impact_medium() -> &'static str {
        "中"
    }
    pub fn impact_high() -> &'static str {
        "高"
    }
    pub fn needs_location() -> &'static str {
        "需要 Windows 定位權限"
    }
    pub fn incomplete() -> &'static str {
        "資料查詢不完整"
    }
    pub fn timed_out() -> &'static str {
        "Windows 查詢逾時"
    }
    pub fn loading() -> &'static str {
        "讀取中"
    }
    pub fn needs_admin() -> &'static str {
        "需要系統管理員權限"
    }
    pub fn unsupported() -> &'static str {
        "Windows 沒有提供，或這個裝置不支援"
    }
}

pub mod field {
    pub fn name() -> &'static str {
        "名稱"
    }
    pub fn kind() -> &'static str {
        "類型"
    }
    pub fn status() -> &'static str {
        "狀態"
    }
    pub fn publisher() -> &'static str {
        "發行者"
    }
    pub fn signature() -> &'static str {
        "簽章"
    }
    pub fn image() -> &'static str {
        "處理程序名稱"
    }
    pub fn package() -> &'static str {
        "套件名稱"
    }
    pub fn user() -> &'static str {
        "使用者名稱"
    }
    pub fn session() -> &'static str {
        "工作階段識別碼"
    }
    pub fn job() -> &'static str {
        "工作物件識別碼"
    }
    pub fn cputime() -> &'static str {
        "CPU 時間"
    }
    pub fn cpuutility() -> &'static str {
        "CPU 公用程式"
    }
    pub fn cycles() -> &'static str {
        "週期"
    }
    pub fn workingset() -> &'static str {
        "工作集 (記憶體)"
    }
    pub fn peakws() -> &'static str {
        "尖峰工作集 (記憶體)"
    }
    pub fn wsdelta() -> &'static str {
        "工作集差異 (記憶體)"
    }
    pub fn memory() -> &'static str {
        "記憶體"
    }
    pub fn privatews() -> &'static str {
        "記憶體 (私人工作集)"
    }
    pub fn sharedws() -> &'static str {
        "記憶體 (共用工作集)"
    }
    pub fn commit() -> &'static str {
        "認可大小"
    }
    pub fn pagedpool() -> &'static str {
        "分頁集區"
    }
    pub fn nonpagedpool() -> &'static str {
        "非分頁集區"
    }
    pub fn pagefaults() -> &'static str {
        "分頁錯誤"
    }
    pub fn pfdelta() -> &'static str {
        "分頁錯誤差異"
    }
    pub fn priority() -> &'static str {
        "基本優先順序"
    }
    pub fn handles() -> &'static str {
        "控制代碼"
    }
    pub fn threads() -> &'static str {
        "執行緒"
    }
    pub fn userobjects() -> &'static str {
        "使用者物件"
    }
    pub fn gdiobjects() -> &'static str {
        "GDI 物件"
    }
    pub fn ioreads() -> &'static str {
        "I/O 讀取次數"
    }
    pub fn iowrites() -> &'static str {
        "I/O 寫入次數"
    }
    pub fn ioother() -> &'static str {
        "其他 I/O 次數"
    }
    pub fn ioreadbytes() -> &'static str {
        "I/O 讀取位元組"
    }
    pub fn iowritebytes() -> &'static str {
        "I/O 寫入位元組"
    }
    pub fn iootherbytes() -> &'static str {
        "其他 I/O 位元組"
    }
    pub fn path() -> &'static str {
        "映像路徑名稱"
    }
    pub fn cmdline() -> &'static str {
        "命令列"
    }
    pub fn oscontext() -> &'static str {
        "作業系統內容"
    }
    pub fn platform() -> &'static str {
        "平台"
    }
    pub fn arch() -> &'static str {
        "架構"
    }
    pub fn elevated() -> &'static str {
        "已提高權限"
    }
    pub fn uac() -> &'static str {
        "UAC 模擬"
    }
    pub fn description() -> &'static str {
        "描述"
    }
    pub fn dep() -> &'static str {
        "資料執行防止"
    }
    pub fn enterprise() -> &'static str {
        "企業內容"
    }
    pub fn throttling() -> &'static str {
        "電源節流"
    }
    pub fn disk() -> &'static str {
        "磁碟"
    }
    pub fn network() -> &'static str {
        "網路"
    }
    pub fn gpuengine() -> &'static str {
        "GPU 引擎"
    }
    pub fn gpudedicated() -> &'static str {
        "專屬 GPU 記憶體"
    }
    pub fn gpushared() -> &'static str {
        "共用 GPU 記憶體"
    }
    pub fn stackprotection() -> &'static str {
        "硬體強制堆疊保護"
    }
    pub fn cfg() -> &'static str {
        "延伸控制流量防護"
    }
    pub fn dpi() -> &'static str {
        "DPI 感知"
    }
    pub fn isolation() -> &'static str {
        "隔離"
    }
    pub fn npuengine() -> &'static str {
        "NPU 引擎"
    }
    pub fn npudedicated() -> &'static str {
        "專用 NPU 記憶體"
    }
    pub fn npushared() -> &'static str {
        "共用 NPU 記憶體"
    }
    pub fn power() -> &'static str {
        "電源用量(估算)"
    }
    pub fn powertrend() -> &'static str {
        "電源用量趨勢(估算)"
    }
    pub fn efficiency() -> &'static str {
        "效率模式"
    }
    pub fn pid() -> &'static str {
        "PID"
    }
    pub fn cpu() -> &'static str {
        "CPU"
    }
    pub fn gpu() -> &'static str {
        "GPU"
    }
    pub fn npu() -> &'static str {
        "NPU"
    }
}

pub mod cell {
    pub fn yes() -> &'static str {
        "是"
    }
    pub fn no() -> &'static str {
        "否"
    }
    pub fn enabled() -> &'static str {
        "已啟用"
    }
    pub fn disabled() -> &'static str {
        "已停用"
    }
    pub fn on() -> &'static str {
        "開啟"
    }
}

pub mod settings {
    pub fn speed_high() -> &'static str {
        "高"
    }
    pub fn speed_normal() -> &'static str {
        "標準"
    }
    pub fn speed_low() -> &'static str {
        "低"
    }
    pub fn speed_paused() -> &'static str {
        "暫停中"
    }
    pub fn cpu() -> &'static str {
        "CPU"
    }
    pub fn memory() -> &'static str {
        "記憶體"
    }
    pub fn disk() -> &'static str {
        "磁碟"
    }
    pub fn network() -> &'static str {
        "網路"
    }
    pub fn gpu() -> &'static str {
        "GPU"
    }
    pub fn broken(path: &str) -> String {
        format!("設定檔讀不懂，已改用預設值；原檔保留在 {path}")
    }
}

pub mod alert {
    pub fn cpu(percent: &str, seconds: u32) -> String {
        format!("CPU 使用率 {percent}，已超過 {seconds} 秒")
    }
    pub fn memory(percent: &str, seconds: u32) -> String {
        format!("記憶體不足：已使用 {percent}，已超過 {seconds} 秒")
    }
    pub fn process_cpu(name: &str, pid: u32, percent: &str, seconds: u32) -> String {
        format!("{name}（PID {pid}）使用 CPU {percent}，已超過 {seconds} 秒")
    }
    pub fn process_memory(name: &str, pid: u32, size: &str, seconds: u32) -> String {
        format!("{name}（PID {pid}）使用記憶體 {size}，已超過 {seconds} 秒")
    }
    pub fn disk(letter: &str, limit: &str, free: &str, seconds: u64) -> String {
        format!("磁碟 {letter} 剩不到 {limit}（剩 {free}），已超過 {seconds} 秒")
    }
    pub fn top(text: &str, list: &[String]) -> String {
        format!("{text}。占最多：{}", list.join("、"))
    }
    pub fn crashing(name: &str, count: u32) -> String {
        format!("{name} 10 分鐘內當掉 {count} 次")
    }
}

pub mod record {
    pub fn cpu_unreadable(error: &str) -> String {
        format!("讀不到 CPU 時間紀錄，之後存檔時再試：{error}")
    }
    pub fn busy() -> &'static str {
        "紀錄檔一直被別的程式占用"
    }
    pub fn write_interrupted() -> &'static str {
        "寫檔中斷了"
    }
    pub fn write_unfinished() -> &'static str {
        "紀錄檔寫不完"
    }
    pub fn cpu_broken(path: &str) -> String {
        format!("CPU 時間紀錄讀不懂，已重新開始記；原檔保留在 {path}")
    }
    pub fn history_broken(path: &str) -> String {
        format!("跨日歷史有讀不懂的內容，原檔保留在 {path}")
    }
    pub fn history_write_failed(error: &str) -> String {
        format!("跨日歷史寫不進去：{error}")
    }
    pub fn history_skipped(path: &str) -> String {
        format!("有讀不懂的紀錄被略過：{path}")
    }
    pub fn read_failed(error: &str) -> String {
        format!("讀不到紀錄：{error}")
    }
}

pub mod format {
    pub fn rate(value: &str) -> String {
        format!("{value} MB/秒")
    }
    pub fn now() -> &'static str {
        "現在"
    }
    pub fn seconds_ago(seconds: u64) -> String {
        format!("{seconds} 秒前")
    }
    pub fn minutes_ago(minutes: u64, seconds: u64) -> String {
        format!("{minutes} 分 {seconds:02} 秒前")
    }
}

pub mod hotkey {
    pub fn builtin() -> &'static str {
        "Ctrl+Shift+Esc 是內建工作管理員的，不攔截。"
    }
    pub fn bad_key() -> &'static str {
        "這個按鍵不能當快捷鍵；請用字母、數字、功能鍵或方向鍵。"
    }
    pub fn need_modifier() -> &'static str {
        "要搭配 Ctrl、Alt 或 Windows 鍵。"
    }
    pub fn reserved() -> &'static str {
        "Ctrl+Alt+Delete 是 Windows 保留的。"
    }
}

pub mod origin {
    /// 一段裡每一行前面的縮排。
    pub fn indent() -> &'static str {
        "　"
    }
    pub fn unreadable() -> &'static str {
        "　讀不到"
    }
    pub fn parents() -> &'static str {
        "上層程式"
    }
    pub fn none() -> &'static str {
        "沒有"
    }
    pub fn services() -> &'static str {
        "所屬服務"
    }
    pub fn not_service() -> &'static str {
        "不是服務"
    }
    pub fn late() -> &'static str {
        "查太久，這次沒查完"
    }
    pub fn startup() -> &'static str {
        "啟動項目（比對路徑，可能來自）"
    }
    pub fn no_startup() -> &'static str {
        "沒有指向這個檔案的"
    }
    pub fn tasks() -> &'static str {
        "排程工作（比對路徑，可能來自）"
    }
    pub fn no_tasks() -> &'static str {
        "沒有找到執行這個檔案的"
    }
    pub fn crashes() -> &'static str {
        "最近 30 天同檔名的當掉紀錄"
    }
    pub fn partial() -> &'static str {
        "有些項目沒有權限讀，可能不完整"
    }
    pub fn source_startup() -> &'static str {
        "啟動項目"
    }
    pub fn source_tasks() -> &'static str {
        "排程工作"
    }
    pub fn source_crashes() -> &'static str {
        "當掉紀錄"
    }
    pub fn parent(name: &str, pid: u32) -> String {
        format!("{name}（PID {pid}）")
    }
    pub fn parent_ended(pid: u32) -> String {
        format!("PID {pid}（已經結束）")
    }
}

pub mod requests {
    pub fn display() -> &'static str {
        "不讓螢幕關閉"
    }
    pub fn system() -> &'static str {
        "不讓電腦睡眠"
    }
    pub fn away_mode() -> &'static str {
        "讓電腦進離開模式（看起來睡了、其實還醒著）"
    }
    pub fn execution() -> &'static str {
        "要求程式繼續執行"
    }
    pub fn perf_boost() -> &'static str {
        "要求提高效能"
    }
    pub fn lock_screen() -> &'static str {
        "不讓鎖定畫面關閉"
    }
    pub fn process() -> &'static str {
        "程式"
    }
    pub fn service() -> &'static str {
        "服務"
    }
    pub fn driver() -> &'static str {
        "驅動程式"
    }
    pub fn nobody() -> &'static str {
        "現在沒有任何程式要求電腦保持清醒。"
    }
    pub fn entry(kind: &str, who: &str) -> String {
        format!("・{kind}：{who}")
    }
    pub fn unknown_entry(line: &str) -> String {
        format!("・{line}")
    }
    pub fn reason(line: &str) -> String {
        format!("　理由：{line}")
    }
}

pub mod slow {
    pub fn recovering() -> &'static str {
        "（恢復中）"
    }
    pub fn memory_left(percent: &str) -> String {
        format!("記憶體剩 {percent}")
    }
    pub fn cpu_usage(percent: &str) -> String {
        format!("CPU 使用率 {percent}")
    }
    pub fn disk_name(number: u32) -> String {
        format!("磁碟 {number}")
    }
    pub fn disk_busy(name: &str, percent: &str) -> String {
        format!("{name} 忙碌 {percent}")
    }
    pub fn cpu_limit(percent: &str) -> String {
        format!("CPU 效能上限 {percent}（Windows 回報）")
    }
    pub fn top() -> &'static str {
        "占最多"
    }
    pub fn busiest() -> &'static str {
        "讀寫最多"
    }
    pub fn busiest_all_disks() -> &'static str {
        "讀寫最多（所有磁碟合計）"
    }
    pub fn with_top(head: &str, verb: &str, name: &str, amount: &str) -> String {
        format!("{head}，{verb}：{name} {amount}")
    }
}

pub mod timeline {
    pub fn minute() -> &'static str {
        "60 秒"
    }
    pub fn half_hour() -> &'static str {
        "30 分鐘"
    }
    pub fn day() -> &'static str {
        "24 小時"
    }
    pub fn week() -> &'static str {
        "7 天"
    }
    pub fn month() -> &'static str {
        "30 天"
    }
    pub fn asleep() -> &'static str {
        "電腦睡眠"
    }
    pub fn off() -> &'static str {
        "電腦關機"
    }
    pub fn paused() -> &'static str {
        "暫停紀錄"
    }
    pub fn closed() -> &'static str {
        "TM 沒有開著"
    }
    pub fn unknown() -> &'static str {
        "沒有紀錄"
    }
}

pub mod source {
    pub fn demo_unsupported() -> &'static str {
        "假資料不支援"
    }
}
