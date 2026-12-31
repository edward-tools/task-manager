//! win

pub mod names {
    pub fn service_host() -> &'static str {
        "服務主機"
    }
    pub fn idle() -> &'static str {
        "系統閒置處理程序"
    }
    pub fn interrupts() -> &'static str {
        "系統插斷"
    }
    pub fn short_lived() -> &'static str {
        "短暫程序"
    }
    pub fn list_join() -> &'static str {
        "、"
    }
}

pub mod roles {
    pub fn service_worker() -> &'static str {
        "Service Worker Host"
    }
    pub fn extension() -> &'static str {
        "擴充功能"
    }
    pub fn renderer() -> &'static str {
        "轉譯器"
    }
    pub fn gpu() -> &'static str {
        "GPU 程序"
    }
    pub fn plugin() -> &'static str {
        "外掛程式"
    }
    pub fn network() -> &'static str {
        "公用程式：網路服務"
    }
    pub fn storage() -> &'static str {
        "公用程式：儲存體服務"
    }
    pub fn audio() -> &'static str {
        "公用程式：音訊服務"
    }
    pub fn video() -> &'static str {
        "公用程式：視訊擷取"
    }
    pub fn utility() -> &'static str {
        "公用程式"
    }
    pub fn child() -> &'static str {
        "子程序"
    }
}

pub mod ports {
    pub fn closed() -> &'static str {
        "已關閉"
    }
    pub fn listen() -> &'static str {
        "聆聽"
    }
    pub fn syn_sent() -> &'static str {
        "SYN 已送出"
    }
    pub fn syn_received() -> &'static str {
        "SYN 已收到"
    }
    pub fn established() -> &'static str {
        "已建立"
    }
    pub fn fin_wait_1() -> &'static str {
        "FIN 等待 1"
    }
    pub fn fin_wait_2() -> &'static str {
        "FIN 等待 2"
    }
    pub fn close_wait() -> &'static str {
        "關閉等待"
    }
    pub fn closing() -> &'static str {
        "正在關閉"
    }
    pub fn last_ack() -> &'static str {
        "最後確認"
    }
    pub fn time_wait() -> &'static str {
        "時間等待"
    }
    pub fn delete() -> &'static str {
        "刪除中"
    }
}

pub mod startup {
    pub fn registry() -> &'static str {
        "登錄"
    }
    pub fn folder() -> &'static str {
        "資料夾"
    }
    pub fn packaged() -> &'static str {
        "市集應用"
    }
}

pub mod disk {
    pub fn virtual_disk() -> &'static str {
        "虛擬"
    }
    pub fn file_backed_virtual() -> &'static str {
        "檔案型虛擬"
    }
    pub fn storage_spaces() -> &'static str {
        "儲存空間"
    }
    pub fn removable() -> &'static str {
        "卸除式"
    }
    pub fn prefix() -> &'static str {
        "磁碟 "
    }
    pub fn name(index: u32) -> String {
        format!("磁碟 {index}")
    }
    pub fn name_with_letters(index: u32, letters: &str) -> String {
        format!("磁碟 {index} ({letters})")
    }
}

pub mod net {
    pub fn cellular() -> &'static str {
        "行動網路"
    }
    pub fn bluetooth() -> &'static str {
        "藍牙"
    }
    pub fn ethernet() -> &'static str {
        "乙太網路"
    }
    pub fn querying() -> &'static str {
        "網路用量還在查詢中。"
    }
}

pub mod form {
    pub fn chip() -> &'static str {
        "晶片"
    }
    pub fn proprietary() -> &'static str {
        "專利卡"
    }
    pub fn row_of_chips() -> &'static str {
        "晶片列"
    }
}

pub mod users {
    pub fn active() -> &'static str {
        "使用中"
    }
    pub fn disconnected() -> &'static str {
        "已中斷連線"
    }
    pub fn connected() -> &'static str {
        "已連線"
    }
    pub fn idle() -> &'static str {
        "閒置"
    }
    pub fn other() -> &'static str {
        "其他"
    }
    pub fn console() -> &'static str {
        "主控台"
    }
}

pub mod query {
    pub fn not_allowed() -> &'static str {
        "不允許"
    }
    pub fn disabled() -> &'static str {
        "已停用"
    }
    pub fn enabled() -> &'static str {
        "已啟用"
    }
    pub fn bits64() -> &'static str {
        "64 位元"
    }
    pub fn bits32() -> &'static str {
        "32 位元"
    }
    pub fn per_monitor_v2() -> &'static str {
        "每個監視器 (v2)"
    }
    pub fn per_monitor() -> &'static str {
        "每個監視器"
    }
    pub fn system() -> &'static str {
        "系統"
    }
    pub fn unaware_scaled() -> &'static str {
        "非識別 (GDI 縮放)"
    }
    pub fn unaware() -> &'static str {
        "非識別"
    }
    pub fn all_modules() -> &'static str {
        "所有模組"
    }
    pub fn compatible_modules() -> &'static str {
        "相容模組"
    }
    pub fn audit() -> &'static str {
        "稽核模式"
    }
}

pub mod tray {
    pub fn tip(cpu: &str, memory: &str, disk: &str, network: &str) -> String {
        format!("CPU {cpu}\n記憶體 {memory}\n磁碟 {disk}\n網路 {network}")
    }
    pub fn restore() -> &'static str {
        "還原"
    }
    pub fn topmost() -> &'static str {
        "最上層顯示"
    }
    pub fn close() -> &'static str {
        "關閉"
    }
    pub fn app_name() -> &'static str {
        "工作管理員 TM"
    }
}

pub mod chain {
    pub fn critical_section() -> &'static str {
        "重要區段"
    }
    pub fn send_message() -> &'static str {
        "傳送訊息"
    }
    pub fn thread_wait() -> &'static str {
        "執行緒等候"
    }
    pub fn process_wait() -> &'static str {
        "程序等候"
    }
    pub fn thread() -> &'static str {
        "執行緒"
    }
    pub fn com() -> &'static str {
        "COM 啟用"
    }
    pub fn network_io() -> &'static str {
        "網路 I/O"
    }
    pub fn unknown() -> &'static str {
        "未知"
    }
    pub fn no_access() -> &'static str {
        "沒有存取權"
    }
    pub fn running() -> &'static str {
        "正常執行中"
    }
    pub fn blocked() -> &'static str {
        "已封鎖"
    }
    pub fn pid_only() -> &'static str {
        "只有程序 ID"
    }
    pub fn pid_only_rpc() -> &'static str {
        "程序 ID（遠端呼叫）"
    }
    pub fn owned() -> &'static str {
        "持有中"
    }
    pub fn not_owned() -> &'static str {
        "未持有"
    }
    pub fn abandoned() -> &'static str {
        "已放棄"
    }
    pub fn error() -> &'static str {
        "錯誤"
    }
    pub fn failed() -> &'static str {
        "無法分析等候鏈結"
    }
    pub fn deadlock() -> &'static str {
        "鎖死"
    }
}

pub mod action {
    pub fn bad_reply() -> &'static str {
        "回應不對"
    }
    pub fn no_debugger() -> &'static str {
        "沒有登記偵錯工具"
    }
    pub fn app_not_found() -> &'static str {
        "找不到這個應用程式"
    }
    pub fn nothing_to_open() -> &'static str {
        "這一項沒有可以開啟的程式"
    }
    pub fn dumper_unopened() -> &'static str {
        "開不了 tm-dump.exe，沒有建立傾印檔"
    }
    pub fn dumper_mismatch() -> &'static str {
        "tm-dump.exe 跟這個工作管理員不是同一套（壞了或被換過），沒有執行它，也沒有建立傾印檔。請重新安裝工作管理員。"
    }
    pub fn dumper_replaced() -> &'static str {
        "工作管理員已經更新，請關掉再重新開啟後再建立傾印檔。"
    }
    pub fn choose_full_path() -> &'static str {
        "請選一個完整的存放位置"
    }
    pub fn file_exists() -> &'static str {
        "檔案已經存在"
    }
    pub fn disk_full() -> &'static str {
        "磁碟空間不足，沒寫完的傾印檔已經刪掉"
    }
    pub fn dumper_crashed() -> &'static str {
        "傾印程式意外結束"
    }
    pub fn member(name: &str, why: &str) -> String {
        format!("{name}（{why}）")
    }
    pub fn partly_ended(ended: u32, list: &[String]) -> String {
        format!(
            "結束了 {ended} 個，{} 個沒有結束：{}",
            list.len(),
            list.join("、")
        )
    }
    pub fn ended_not_restarted(why: &str) -> String {
        format!("已經結束，但沒有重新開啟：{why}")
    }
    pub fn own_path_missing(error: &str) -> String {
        format!("找不到自己的位置：{error}")
    }
    pub fn config_unwritable(error: &str) -> String {
        format!("寫不進設定資料夾：{error}")
    }
    pub fn export_failed(error: &str) -> String {
        format!("匯出失敗：{error}")
    }
    pub fn dumper_start_failed(error: &str) -> String {
        format!("無法啟動 tm-dump.exe：{error}")
    }
    pub fn dumper_wait_failed(error: &str) -> String {
        format!("等不到 tm-dump：{error}")
    }
    pub fn dump_moved(real: &str) -> String {
        format!("選的位置會連到別處（{real}），沒有建立傾印檔。請直接選實際的資料夾。")
    }
}

pub mod proc {
    pub fn failed(what: &str, error: &str, code: u32) -> String {
        format!("{what}：{error}（錯誤 0x{code:08X}）")
    }
    pub fn no_created_time() -> &'static str {
        "讀不到程式的建立時間，沒有動它"
    }
    pub fn open_failed() -> &'static str {
        "打不開這個程式"
    }
    pub fn end_failed() -> &'static str {
        "無法結束"
    }
    pub fn still_running() -> &'static str {
        "已經要求結束，但 3 秒後它還沒結束（可能卡在驅動程式）"
    }
    pub fn list_failed() -> &'static str {
        "讀不到程序清單"
    }
    pub fn priority_unreadable() -> &'static str {
        "讀不到優先順序"
    }
    pub fn priority_failed() -> &'static str {
        "無法變更優先順序"
    }
    pub fn efficiency_failed() -> &'static str {
        "無法設定效率模式"
    }
    pub fn token_failed() -> &'static str {
        "打不開這個程式的權杖"
    }
    pub fn uac_not_allowed() -> &'static str {
        "這個程式不允許 UAC 模擬"
    }
    pub fn uac_failed() -> &'static str {
        "無法變更 UAC 模擬"
    }
    pub fn uac_unchanged() -> &'static str {
        "改完讀回來不一樣，UAC 模擬沒有改成"
    }
    pub fn groups_unreadable() -> &'static str {
        "讀不到處理器群組"
    }
    pub fn affinity_unreadable() -> &'static str {
        "讀不到親和性"
    }
    pub fn no_group() -> &'static str {
        "沒有這個處理器群組"
    }
    pub fn pick_processor() -> &'static str {
        "至少要選一個處理器"
    }
    pub fn bad_processor() -> &'static str {
        "選了不存在的處理器"
    }
    pub fn group_failed() -> &'static str {
        "無法換處理器群組"
    }
    pub fn affinity_failed() -> &'static str {
        "無法設定親和性"
    }
    pub fn no_file_path() -> &'static str {
        "讀不到這個程式的檔案位置"
    }
    pub fn priority_clamped(got: &str, wanted: &str) -> String {
        format!("Windows 只給到「{got}」，沒有改成「{wanted}」")
    }
}

pub mod service {
    pub fn no_service(what: &str) -> String {
        format!("{what}：沒有這個服務")
    }
    pub fn has_dependents(what: &str) -> String {
        format!("{what}：有其他執行中的服務依賴它")
    }
    pub fn control_failed() -> &'static str {
        "無法操作服務"
    }
    pub fn state_unreadable() -> &'static str {
        "讀不到服務狀態"
    }
    pub fn start_failed() -> &'static str {
        "無法啟動服務"
    }
    pub fn stop_failed() -> &'static str {
        "無法停止服務"
    }
    pub fn bad_name() -> &'static str {
        "服務名稱不對"
    }
    pub fn wrong_state(wanted: &str, got: &str) -> String {
        format!("服務沒有變成「{wanted}」，目前是「{got}」")
    }
    pub fn stopped_not_started(why: &str) -> String {
        format!("服務已停止，但沒有啟動起來：{why}")
    }
}

pub mod system {
    pub fn shell_silent() -> &'static str {
        "Windows 外殼沒有回應"
    }
    pub fn startup_write_failed() -> &'static str {
        "無法寫入啟動項目的設定"
    }
    pub fn disconnect_failed() -> &'static str {
        "無法中斷連線"
    }
    pub fn sign_out_failed() -> &'static str {
        "無法登出"
    }
    pub fn message_failed() -> &'static str {
        "無法傳送訊息"
    }
    pub fn connect_failed() -> &'static str {
        "無法連線"
    }
    pub fn file_not_found() -> &'static str {
        "找不到這個檔案"
    }
    pub fn open_location_failed() -> &'static str {
        "無法開啟檔案位置"
    }
    pub fn properties_failed() -> &'static str {
        "無法開啟內容視窗"
    }
    pub fn open_failed() -> &'static str {
        "無法開啟"
    }
    pub fn bad_startup_file() -> &'static str {
        "啟動項目的檔名不對"
    }
    pub fn startup_unchanged() -> &'static str {
        "寫完讀回來不一樣，沒有改成"
    }
    pub fn bad_startup_name() -> &'static str {
        "啟動項目的名稱不對"
    }
    pub fn enter_name() -> &'static str {
        "請輸入要執行的名稱"
    }
    pub fn explorer_not_back() -> &'static str {
        "檔案總管已結束，但沒有開回來；請用「執行新工作」輸入 explorer"
    }
    pub fn wrong_password(what: &str) -> String {
        format!("{what}：密碼不對")
    }
    pub fn no_shell(file: &str, code: u32) -> String {
        format!(
            "拿不到檔案總管（可能沒有在執行），沒辦法用一般權限開啟「{file}」，所以沒有開（錯誤 {code:#010x}）"
        )
    }
    pub fn run_not_found(file: &str) -> String {
        format!("找不到「{file}」，請確認名稱是否正確")
    }
}

pub mod powercfg {
    pub fn no_system_folder() -> &'static str {
        "找不到系統資料夾"
    }
    pub fn timed_out() -> &'static str {
        "powercfg 太久沒有回應"
    }
    pub fn failed(why: &str) -> String {
        format!("powercfg 沒有成功：{why}")
    }
    pub fn not_run(error: &str) -> String {
        format!("無法執行 powercfg：{error}")
    }
}

pub mod window {
    pub fn rejected() -> &'static str {
        "Windows 沒有接受這個視窗操作"
    }
    pub fn no_window() -> &'static str {
        "這個程式沒有視窗"
    }
    pub fn no_switch() -> &'static str {
        "Windows 不讓切換到這個視窗"
    }
}

pub mod admin {
    pub fn unknown_helper() -> &'static str {
        "認不出剛啟動的提權小程式"
    }
    pub fn no_account() -> &'static str {
        "讀不到目前帳號"
    }
    pub fn no_own_time() -> &'static str {
        "讀不到自己的建立時間"
    }
    pub fn updated() -> &'static str {
        "工作管理員已經更新，請關掉再重新開啟後再試。"
    }
    pub fn not_connected() -> &'static str {
        "沒有連線"
    }
    pub fn left_early() -> &'static str {
        "還沒連上就結束了"
    }
    pub fn connect_timeout() -> &'static str {
        "等太久沒有連上"
    }
    pub fn too_big() -> &'static str {
        "訊息太大"
    }
    pub fn bad_pipe_name() -> &'static str {
        "管道名稱不對"
    }
    pub fn no_dump_job() -> &'static str {
        "沒有這個傾印工作"
    }
    pub fn unknown_user() -> &'static str {
        "認不出原本登入的使用者"
    }
    pub fn bad_command() -> &'static str {
        "不認得的指令"
    }
    pub fn no_boot_record() -> &'static str {
        "這個使用者沒有開機紀錄"
    }
    pub fn start_failed(error: &str) -> String {
        format!("無法啟動 tm-admin.exe：{error}")
    }
    pub fn interrupted(error: &str) -> String {
        format!("提權小程式中斷了：{error}")
    }
    pub fn no_pipe(error: &str) -> String {
        format!("建不起管道：{error}")
    }
    pub fn startup_untouched(who: &str) -> String {
        format!("{who}，沒有改他的啟動項目")
    }
    pub fn boot_record_unreadable(error: &str) -> String {
        format!("讀不到開機紀錄（{error}）")
    }
    pub fn mismatch() -> &'static str {
        "tm-admin.exe 跟這個工作管理員不是同一套（檔案不見、壞了或被換過），沒有啟動它。請重新安裝工作管理員。"
    }
}

pub mod dump {
    pub fn bad_args() -> &'static str {
        "參數不對"
    }
    pub fn no_space() -> &'static str {
        "磁碟空間不足"
    }
    pub fn file_exists() -> &'static str {
        "檔案已經存在"
    }
    pub fn dump_failed() -> &'static str {
        "傾印失敗"
    }
    pub fn gone() -> &'static str {
        "程式已經結束"
    }
    pub fn open_failed() -> &'static str {
        "打不開這個程式"
    }
    pub fn no_time() -> &'static str {
        "讀不到建立時間"
    }
    pub fn replaced() -> &'static str {
        "這個 PID 現在是別的程式"
    }
    pub fn denied(what: &str) -> String {
        format!("{what}：存取被拒")
    }
    pub fn failed(what: &str, error: &str, code: u32) -> String {
        format!("{what}：{error}（錯誤 0x{code:08X}）")
    }
    pub fn create_failed(error: &str) -> String {
        format!("建不了傾印檔：{error}")
    }
    pub fn read_failed(error: &str) -> String {
        format!("讀不到傾印檔：{error}")
    }
}

pub mod history {
    pub fn system() -> &'static str {
        "系統"
    }
    pub fn slow() -> &'static str {
        "查詢逾時：Windows 的數據使用量服務還沒回應。不會重送，要等這一次結束才再查。"
    }
    pub fn partial() -> &'static str {
        "有部分資料讀不到，資料不完整。"
    }
    pub fn stale() -> &'static str {
        "目前顯示的是上次查到的資料。"
    }
    pub fn retry(minutes: u64) -> String {
        format!("約 {minutes} 分鐘後再試。")
    }
    pub fn no_profiles(retry: &str) -> String {
        format!("查不到：Windows 沒有給網路連線清單。{retry}")
    }
    pub fn timed_out(total: usize, done: usize, retry: &str) -> String {
        format!("查詢逾時：{total} 個網路連線只查到 {done} 個。{retry}")
    }
    pub fn service_failed(retry: &str) -> String {
        format!("查不到：Windows 的數據使用量服務回報失敗。{retry}")
    }
    pub fn some_missing(count: usize) -> String {
        format!("有 {count} 個網路連線查不到，資料不完整。")
    }
}

pub mod cpu {
    pub fn no_clock() -> &'static str {
        "讀不到處理器時脈，換算不出 CPU 時間"
    }
    pub fn unfinished() -> &'static str {
        "沒有讀完"
    }
    pub fn loading() -> &'static str {
        "系統紀錄的 CPU 時間讀取中。"
    }
    pub fn slow() -> &'static str {
        "系統紀錄的 CPU 時間查詢逾時，Windows 還沒回應。不會重送。"
    }
    pub fn bad_format() -> &'static str {
        "系統紀錄的格式跟預期不同"
    }
    pub fn unknown_user() -> &'static str {
        "認不出目前的使用者"
    }
    pub fn no_srum() -> &'static str {
        "這台電腦沒有 srumapi.dll"
    }
    pub fn old_srum() -> &'static str {
        "這台電腦的 srumapi.dll 沒有需要的功能"
    }
    pub fn stale(why: &str) -> String {
        format!("{why}目前顯示的是上次查到的資料。")
    }
    pub fn failed(why: &str, minutes: u64) -> String {
        format!("讀不到系統紀錄的 CPU 時間：{why}。約 {minutes} 分鐘後再試。")
    }
    pub fn time_failed(error: &str) -> String {
        format!("時間換算失敗（{error}）")
    }
    pub fn com_failed(error: &str) -> String {
        format!("COM 啟動失敗（{error}）")
    }
    pub fn windows_error(code: u32) -> String {
        format!("Windows 回報錯誤 {code:#x}")
    }
}

pub mod occupancy {
    pub fn open_failed(error: &str) -> String {
        format!("打不開這個檔案（{error}）")
    }
    pub fn folders() -> &'static str {
        "只能查檔案，資料夾不支援"
    }
    pub fn changing() -> &'static str {
        "占用的程式一直在變，請再查一次"
    }
    pub fn query_failed(code: u32) -> String {
        format!("系統查詢失敗（錯誤 {code}）")
    }
}

pub mod origin {
    pub fn item(name: &str, kind: &str, state: &str) -> String {
        format!("{name}（{kind}，{state}）")
    }
    pub fn enabled() -> &'static str {
        "已啟用"
    }
    pub fn disabled() -> &'static str {
        "已停用"
    }
    pub fn crash() -> &'static str {
        "當掉"
    }
    pub fn hang() -> &'static str {
        "沒有回應"
    }
    pub fn start_failed() -> &'static str {
        "啟動失敗"
    }
    pub fn start_timeout() -> &'static str {
        "啟動逾時（服務沒有在時間內回應）"
    }
    pub fn control_timeout() -> &'static str {
        "沒有回應（控制要求逾時）"
    }
    pub fn start_hung() -> &'static str {
        "啟動時停住不動"
    }
    pub fn stop_error() -> &'static str {
        "停止時回報錯誤"
    }
    pub fn stop_own_error() -> &'static str {
        "停止時回報服務自己的錯誤碼"
    }
    pub fn stopped() -> &'static str {
        "停止"
    }
    pub fn unexpected() -> &'static str {
        "非預期地終止"
    }
    pub fn crash_code(code: &str) -> String {
        format!("當掉（例外代碼 0x{code}）")
    }
    pub fn event(time: &str, what: &str) -> String {
        format!("{time}　{what}")
    }
}

pub mod ai {
    pub fn off() -> &'static str {
        "「AI 連線」已經關閉。請使用者在工作管理員 TM 打開。"
    }
    pub fn not_ready() -> &'static str {
        "資料還沒準備好，等幾秒再試。"
    }
    pub fn declined() -> &'static str {
        "使用者沒有同意，什麼都沒改。"
    }
    pub fn no_reply() -> &'static str {
        "等太久沒有回應，當作不同意，什麼都沒改。"
    }
    pub fn ask_body() -> &'static str {
        "設定裡打開了「AI 要改東西時先問我」。按取消就什麼都不做。"
    }
    pub fn allow() -> &'static str {
        "允許"
    }
    pub fn bad_priority() -> &'static str {
        "priority 不對。"
    }
    pub fn allow_look() -> &'static str {
        "看電腦狀況"
    }
    pub fn allow_processes() -> &'static str {
        "結束程式、改優先順序"
    }
    pub fn allow_services() -> &'static str {
        "控制服務"
    }
    pub fn allow_startup() -> &'static str {
        "改啟動項目"
    }
    pub fn show_commands() -> &'static str {
        "給 AI 看命令列與視窗標題"
    }
    pub fn not_allowed(what: &str) -> String {
        format!(
            "使用者沒有開放「{what}」，沒有改任何東西。要開放的話，請使用者到工作管理員 TM 的「設定」→「AI 連線」打開。不要重試。"
        )
    }
    pub fn not_shared() -> &'static str {
        "使用者沒有開放"
    }
    pub fn no_startup_item() -> &'static str {
        "找不到 source 與 name 都符合的啟動項目，沒有改任何東西。用 startup 重新查。"
    }
    pub fn service_list() -> &'static str {
        "服務清單"
    }
    pub fn startup_list() -> &'static str {
        "啟動項目"
    }
    pub fn unavailable() -> &'static str {
        "拿不到"
    }
    pub fn bad_pipe() -> &'static str {
        "管道名稱不對。"
    }
    pub fn no_user() -> &'static str {
        "查不到目前使用者。"
    }
    pub fn no_token() -> &'static str {
        "無法建立記號。"
    }
    pub fn no_event() -> &'static str {
        "無法建立事件。"
    }
    pub fn no_thread() -> &'static str {
        "開不了執行緒。"
    }
    pub fn pipe_security(error: &str) -> String {
        format!("建不出管道的權限（{error}）。")
    }
    pub fn pipe_in_use(error: &str) -> String {
        format!("管道名稱可能已經被使用（{error}）。")
    }
    pub fn request_title(what: &str) -> String {
        format!("AI 要求：{what}？")
    }
    pub fn end(name: &str, pid: u64) -> String {
        format!("結束 {name}（PID {pid}）")
    }
    pub fn priority(name: &str, pid: u64, priority: &str) -> String {
        format!("把 {name}（PID {pid}）的優先順序設為{priority}")
    }
    pub fn end_pid(pid: u64) -> String {
        format!("結束 PID {pid}")
    }
    pub fn priority_pid(pid: u64) -> String {
        format!("改 PID {pid} 的優先順序")
    }
    pub fn start_service(name: &str) -> String {
        format!("啟動服務 {name}")
    }
    pub fn stop_service(name: &str) -> String {
        format!("停止服務 {name}")
    }
    pub fn restart_service(name: &str) -> String {
        format!("重新啟動服務 {name}")
    }
    pub fn enable_startup(name: &str) -> String {
        format!("啟用啟動項目 {name}")
    }
    pub fn disable_startup(name: &str) -> String {
        format!("停用啟動項目 {name}")
    }
    pub fn change_startup(name: &str) -> String {
        format!("變更啟動項目 {name}")
    }
    pub fn gone(pid: u64) -> String {
        format!("PID {pid} 的程式已經結束（或不存在）。用 processes 重新查。")
    }
    pub fn replaced(pid: u64, name: &str) -> String {
        format!("PID {pid} 現在是 {name}，建立時間跟給的不一樣，沒有動它。用 processes 重新查。")
    }
    pub fn no_service(name: &str) -> String {
        format!("沒有叫 {name} 的服務。用 services 查服務名稱（不是顯示名稱）。")
    }
    pub fn still_reading(what: &str) -> String {
        format!("{what}還在讀取，等幾秒再試。")
    }
    pub fn cant_read(what: &str, why: &str) -> String {
        format!("讀不到{what}：{why}")
    }
}
