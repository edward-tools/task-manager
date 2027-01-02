//! app

pub mod cli {
    pub fn app_name() -> &'static str {
        "工作管理員 TM"
    }
    pub fn version(version: &str) -> String {
        format!("工作管理員 TM {version}")
    }
    pub fn policy_title() -> &'static str {
        "工作管理員"
    }
    pub fn policy_body() -> &'static str {
        "工作管理員已經被您的系統管理員停用。"
    }
    pub fn usage() -> &'static str {
        "命令列參數：\n/startup　直接開啟啟動應用程式頁\n/lowmemory　開啟記憶體不足時的精簡視窗\n/memorypressure　同上\n/disablexaml　接受但沒有作用\n--lang zh|en　這次用指定的語言（不存檔）\n--version　在命令列印出版本\n/?　顯示這個說明"
    }
}

pub mod shell {
    pub fn hotkey_taken() -> &'static str {
        "這組按鍵已經被別的程式占用，請換一組。"
    }
    pub fn hotkey_refused(code: u32) -> String {
        format!("Windows 不接受這組按鍵（錯誤 {code}）。")
    }
}

pub mod page {
    pub fn processes() -> &'static str {
        "處理程序"
    }
    pub fn performance() -> &'static str {
        "效能"
    }
    pub fn app_history() -> &'static str {
        "應用程式歷程記錄"
    }
    pub fn startup() -> &'static str {
        "啟動應用程式"
    }
    pub fn users() -> &'static str {
        "使用者"
    }
    pub fn details() -> &'static str {
        "詳細資料"
    }
    pub fn services() -> &'static str {
        "服務"
    }
    pub fn connections() -> &'static str {
        "連線"
    }
    pub fn local_ai() -> &'static str {
        "本地 AI"
    }
    pub fn settings() -> &'static str {
        "設定"
    }
}

pub mod main {
    pub fn window_title() -> &'static str {
        "工作管理員 TM"
    }
    pub fn power_item() -> &'static str {
        "誰讓電腦不能睡眠"
    }
    pub fn cancel() -> &'static str {
        "取消"
    }
    pub fn settings_unreadable(error: &str) -> String {
        format!("讀不到設定檔，這次不會存檔：{error}")
    }
    pub fn two_notices(first: &str, second: &str) -> String {
        format!("{first}　{second}")
    }
    pub fn search_placeholder() -> &'static str {
        "輸入要搜尋的處理序名稱、應用程式發行者或 PID"
    }
    pub fn nobody_using() -> &'static str {
        "沒有人占用。"
    }
    pub fn file_user_ended() -> &'static str {
        "已結束"
    }
    pub fn file_user_unverified() -> &'static str {
        "身分無法核對"
    }
    pub fn name_pid(name: &str, pid: u32) -> String {
        format!("{name}（PID {pid}）")
    }
    pub fn file_users(lines: &str) -> String {
        format!("占用的處理程序：\n{lines}")
    }
    pub fn lookup_failed(why: &str) -> String {
        format!("查不到：{why}")
    }
    pub fn file_users_title() -> &'static str {
        "誰占用這個檔案"
    }
    pub fn ok() -> &'static str {
        "確定"
    }
    pub fn cpu_record_failed(error: &str) -> String {
        format!("CPU 時間紀錄存不進去：{error}")
    }
    pub fn settings_save_failed(error: &str) -> String {
        format!("設定存不進去：{error}")
    }
    pub fn expand_all() -> &'static str {
        "全部展開"
    }
    pub fn collapse_all() -> &'static str {
        "全部摺疊"
    }
    pub fn group_by_image() -> &'static str {
        "依檔名分組"
    }
    pub fn group_by_type() -> &'static str {
        "依類型分組"
    }
    pub fn tree_view() -> &'static str {
        "樹狀檢視"
    }
    pub fn move_left() -> &'static str {
        "向左移"
    }
    pub fn move_right() -> &'static str {
        "向右移"
    }
    pub fn hide_column() -> &'static str {
        "隱藏欄位"
    }
    pub fn percent() -> &'static str {
        "百分比"
    }
    pub fn values() -> &'static str {
        "數值"
    }
    pub fn full_command_line() -> &'static str {
        "完整命令列"
    }
    pub fn copy() -> &'static str {
        "複製"
    }
    pub fn close() -> &'static str {
        "關閉"
    }
    pub fn file_reading(path: &str) -> String {
        format!("{path}\n\n讀取中")
    }
    pub fn query() -> &'static str {
        "查詢"
    }
    pub fn frozen() -> &'static str {
        "已暫停（放開 Ctrl 繼續）"
    }
    pub fn admin_held() -> &'static str {
        "目前有系統管理員權限"
    }
    pub fn admin_release() -> &'static str {
        "立刻收回"
    }
}

pub mod actions {
    pub fn failed_end() -> &'static str {
        "無法結束"
    }
    pub fn failed_restart() -> &'static str {
        "無法重新啟動"
    }
    pub fn failed_window() -> &'static str {
        "無法切換視窗"
    }
    pub fn failed_priority() -> &'static str {
        "無法變更優先順序"
    }
    pub fn failed_affinity() -> &'static str {
        "無法設定親和性"
    }
    pub fn failed_efficiency() -> &'static str {
        "無法設定效率模式"
    }
    pub fn failed_uac() -> &'static str {
        "無法變更 UAC 模擬"
    }
    pub fn failed_debug() -> &'static str {
        "無法偵錯"
    }
    pub fn failed_run() -> &'static str {
        "無法執行"
    }
    pub fn failed_location() -> &'static str {
        "無法開啟檔案位置"
    }
    pub fn failed_properties() -> &'static str {
        "無法開啟內容視窗"
    }
    pub fn failed_search() -> &'static str {
        "無法線上搜尋"
    }
    pub fn failed_open_app() -> &'static str {
        "無法開啟應用程式"
    }
    pub fn failed_open() -> &'static str {
        "無法開啟"
    }
    pub fn failed_relaunch() -> &'static str {
        "無法以系統管理員身分重新開啟"
    }
    pub fn failed_service_start() -> &'static str {
        "無法啟動服務"
    }
    pub fn failed_service_stop() -> &'static str {
        "無法停止服務"
    }
    pub fn failed_service_restart() -> &'static str {
        "無法重新啟動服務"
    }
    pub fn failed_startup() -> &'static str {
        "無法變更啟動項目"
    }
    pub fn failed_disconnect() -> &'static str {
        "無法中斷連線"
    }
    pub fn failed_logoff() -> &'static str {
        "無法登出"
    }
    pub fn failed_message() -> &'static str {
        "無法傳送訊息"
    }
    pub fn failed_connect() -> &'static str {
        "無法連線"
    }
    pub fn failed_elevated_data() -> &'static str {
        "讀不到需要權限的資料"
    }
    pub fn failed_delete_history() -> &'static str {
        "無法刪除使用歷程記錄"
    }
    pub fn failed_export() -> &'static str {
        "匯出失敗"
    }
    pub fn confirm_end_one(name: &str) -> String {
        format!("要結束「{name}」嗎？")
    }
    pub fn confirm_end_many(count: usize) -> String {
        format!("要結束這 {count} 個處理程序嗎？")
    }
    pub fn unsaved_lost() -> &'static str {
        "未儲存的資料會遺失。"
    }
    pub fn end_task() -> &'static str {
        "結束工作"
    }
    pub fn failed_with(what: &str, why: &str) -> String {
        format!("{what}：{why}")
    }
    pub fn reopen_as_admin() -> &'static str {
        "。可以用左下角的「以系統管理員身分執行」重新開啟。"
    }
    pub fn settings_opened() -> &'static str {
        "這個項目要在 Windows 的設定頁改，已經幫你打開。"
    }
    pub fn efficiency_mode() -> &'static str {
        "效率模式"
    }
    pub fn keep_efficient() -> &'static str {
        "在背景時一律使用效率模式"
    }
    pub fn end_failed(why: &str) -> String {
        format!("無法結束：{why}")
    }
    pub fn tree_members(body: &str, count: usize) -> String {
        format!("{body}\n\n會結束 {count} 個處理程序：")
    }
    pub fn indent() -> &'static str {
        "　"
    }
    pub fn member(indent: &str, name: &str, pid: u32) -> String {
        format!("\n{indent}{name}（PID {pid}）")
    }
    pub fn open_location() -> &'static str {
        "開啟檔案位置"
    }
    pub fn open_in_file_manager() -> &'static str {
        "用檔案總管 FM 打開所在資料夾"
    }
    pub fn failed_file_manager() -> &'static str {
        "無法打開檔案總管 FM"
    }
    pub fn file_manager_missing() -> &'static str {
        "找不到 1.6.0 以上的檔案總管 FM"
    }
    pub fn process_gone() -> &'static str {
        "那個程式已經結束"
    }
    pub fn search_online() -> &'static str {
        "線上搜尋"
    }
    pub fn properties() -> &'static str {
        "內容"
    }
    pub fn copy_menu() -> &'static str {
        "複製 ▸"
    }
    pub fn show_command_line() -> &'static str {
        "檢視完整命令列"
    }
    pub fn name() -> &'static str {
        "名稱"
    }
    pub fn path() -> &'static str {
        "路徑"
    }
    pub fn command_line() -> &'static str {
        "命令列"
    }
    pub fn whole_row() -> &'static str {
        "整列"
    }
    pub fn secrets_note() -> &'static str {
        "命令列裡可能有密碼或金鑰，貼給別人前先看一下"
    }
    pub fn collapse() -> &'static str {
        "摺疊"
    }
    pub fn expand() -> &'static str {
        "展開"
    }
    pub fn stop() -> &'static str {
        "停止"
    }
    pub fn open_services() -> &'static str {
        "開啟服務"
    }
    pub fn switch_to() -> &'static str {
        "切換至"
    }
    pub fn bring_to_front() -> &'static str {
        "提到最上層"
    }
    pub fn minimize() -> &'static str {
        "最小化"
    }
    pub fn maximize() -> &'static str {
        "最大化"
    }
    pub fn debug() -> &'static str {
        "偵錯"
    }
    pub fn create_dump() -> &'static str {
        "建立傾印檔案"
    }
    pub fn create_kernel_dump() -> &'static str {
        "建立即時核心記憶體傾印檔案"
    }
    pub fn restart() -> &'static str {
        "重新啟動"
    }
    pub fn memory_as_percent() -> &'static str {
        "資源值：記憶體以百分比顯示"
    }
    pub fn memory_as_value() -> &'static str {
        "資源值：記憶體以值顯示"
    }
    pub fn disk_as_percent() -> &'static str {
        "資源值：磁碟以百分比顯示"
    }
    pub fn disk_as_value() -> &'static str {
        "資源值：磁碟以值顯示"
    }
    pub fn network_as_percent() -> &'static str {
        "資源值：網路以百分比顯示"
    }
    pub fn network_as_value() -> &'static str {
        "資源值：網路以值顯示"
    }
    pub fn feedback() -> &'static str {
        "提供意見反應"
    }
    pub fn go_to_details() -> &'static str {
        "移至詳細資料"
    }
    pub fn show_curve() -> &'static str {
        "看這個程式的曲線"
    }
    pub fn origin() -> &'static str {
        "這是怎麼啟動的"
    }
    pub fn end_tree() -> &'static str {
        "結束處理程序樹狀目錄"
    }
    pub fn set_priority() -> &'static str {
        "設定優先順序"
    }
    pub fn set_affinity() -> &'static str {
        "設定親和性"
    }
    pub fn wait_chain() -> &'static str {
        "分析等待鏈結"
    }
    pub fn uac() -> &'static str {
        "UAC 模擬"
    }
    pub fn go_to_services() -> &'static str {
        "移至服務"
    }
    pub fn enable() -> &'static str {
        "啟用"
    }
    pub fn disable() -> &'static str {
        "停用"
    }
    pub fn connect() -> &'static str {
        "連線"
    }
    pub fn disconnect() -> &'static str {
        "中斷連線"
    }
    pub fn sign_off() -> &'static str {
        "登出"
    }
    pub fn send_message() -> &'static str {
        "傳送訊息"
    }
    pub fn switch_user() -> &'static str {
        "切換使用者帳戶"
    }
    pub fn manage_users() -> &'static str {
        "管理使用者帳戶"
    }
    pub fn start() -> &'static str {
        "啟動"
    }
    pub fn recent_stops() -> &'static str {
        "最近停止或當掉的紀錄"
    }
    pub fn open_app() -> &'static str {
        "開啟應用程式"
    }
    pub fn service_process_gone() -> &'static str {
        "這個服務的處理程序已經不在"
    }
}

pub mod lists {
    pub fn with_container(name: &str, container: &str) -> String {
        format!("{name}（{container}）")
    }
    pub fn table_failed() -> &'static str {
        "TCP／UDP 連線表讀取失敗"
    }
    pub fn no_connections() -> &'static str {
        "目前沒有連線"
    }
    pub fn partial_tables() -> &'static str {
        "部分連線表或程序清單讀取失敗"
    }
    pub fn name() -> &'static str {
        "名稱"
    }
    pub fn cpu_time() -> &'static str {
        "CPU 時間"
    }
    pub fn network() -> &'static str {
        "網路"
    }
    pub fn metered() -> &'static str {
        "計量付費網路"
    }
    pub fn non_metered() -> &'static str {
        "非計量付費網路"
    }
    pub fn notifications() -> &'static str {
        "通知"
    }
    pub fn download() -> &'static str {
        "下載"
    }
    pub fn upload() -> &'static str {
        "上傳"
    }
    pub fn publisher() -> &'static str {
        "發行者"
    }
    pub fn signature() -> &'static str {
        "簽章"
    }
    pub fn status() -> &'static str {
        "狀態"
    }
    pub fn impact() -> &'static str {
        "啟動影響"
    }
    pub fn kind() -> &'static str {
        "啟動類型"
    }
    pub fn startup_disk() -> &'static str {
        "啟動時的磁碟 I/O"
    }
    pub fn startup_cpu() -> &'static str {
        "啟動時的 CPU"
    }
    pub fn running() -> &'static str {
        "目前執行中"
    }
    pub fn disabled_since() -> &'static str {
        "已停用的時間"
    }
    pub fn command_line() -> &'static str {
        "命令列"
    }
    pub fn user() -> &'static str {
        "使用者"
    }
    pub fn id() -> &'static str {
        "識別碼"
    }
    pub fn session() -> &'static str {
        "工作階段"
    }
    pub fn client() -> &'static str {
        "用戶端名稱"
    }
    pub fn memory() -> &'static str {
        "記憶體"
    }
    pub fn disk() -> &'static str {
        "磁碟"
    }
    pub fn gpu_engine() -> &'static str {
        "GPU 引擎"
    }
    pub fn npu_engine() -> &'static str {
        "NPU 引擎"
    }
    pub fn description() -> &'static str {
        "描述"
    }
    pub fn group() -> &'static str {
        "群組"
    }
    pub fn process() -> &'static str {
        "處理程序"
    }
    pub fn protocol() -> &'static str {
        "通訊協定"
    }
    pub fn local_address() -> &'static str {
        "本機位址"
    }
    pub fn local_port() -> &'static str {
        "本機連接埠"
    }
    pub fn remote_address() -> &'static str {
        "遠端位址"
    }
    pub fn remote_port() -> &'static str {
        "遠端連接埠"
    }
    pub fn gpu_memory() -> &'static str {
        "GPU 記憶體"
    }
    pub fn ports() -> &'static str {
        "連接埠"
    }
    pub fn tip_cpu_time() -> &'static str {
        "這段期間使用的處理器時間總計"
    }
    pub fn tip_network() -> &'static str {
        "這段期間傳送與接收的資料總量"
    }
    pub fn tip_metered() -> &'static str {
        "透過計量付費連線傳輸的資料量"
    }
    pub fn tip_non_metered() -> &'static str {
        "透過非計量付費連線傳輸的資料量"
    }
    pub fn tip_notify() -> &'static str {
        "通知使用的網路資料量"
    }
    pub fn tip_download() -> &'static str {
        "下載的資料量"
    }
    pub fn tip_upload() -> &'static str {
        "上傳的資料量"
    }
    pub fn bucket_uninstalled() -> &'static str {
        "已解除安裝的處理程序"
    }
    pub fn bucket_remote() -> &'static str {
        "遠端處理程序"
    }
    pub fn bucket_system() -> &'static str {
        "系統"
    }
    pub fn port_separator() -> &'static str {
        "、"
    }
    pub fn not_measured() -> &'static str {
        "尚未測量影響。請重新啟動電腦以測量啟動影響。"
    }
    pub fn enabled() -> &'static str {
        "已啟用"
    }
    pub fn disabled() -> &'static str {
        "已停用"
    }
    pub fn yes() -> &'static str {
        "是"
    }
    pub fn unknown_owner() -> &'static str {
        "擁有者不明"
    }
    pub fn no_data() -> &'static str {
        "沒有可用的資料"
    }
    pub fn no_startup() -> &'static str {
        "沒有可顯示的啟動項目"
    }
    pub fn network_since(since: &str) -> String {
        format!("網路用量：目前使用者帳戶自 {since} 起。")
    }
    pub fn fake_data() -> &'static str {
        "目前是假資料。"
    }
    pub fn network_failed(why: &str) -> String {
        format!("網路用量查不到（{why}）。")
    }
    pub fn cpu_since_windows(since: &str, why: &str) -> String {
        format!(
            "CPU 時間：Windows 系統紀錄，目前使用者帳戶自 {since} 起。{why}\n從市集應用程式開出去的程式，Windows 會把時間算在它頭上。"
        )
    }
    pub fn cpu_since_own(since: &str) -> String {
        format!("CPU 時間：本程式自 {since} 起開著時記到的。")
    }
    pub fn store_apps_only() -> &'static str {
        "只列出市集應用程式；要看全部，到設定開啟「顯示所有處理程序的歷程記錄」。"
    }
    pub fn bios_seconds(s: f32) -> String {
        format!("{s:.1} 秒")
    }
    pub fn startup_incomplete() -> &'static str {
        "　結果不完整（部分登錄值無法讀取）"
    }
    pub fn impact_unreadable(why: &str) -> String {
        format!("　讀不到啟動影響：{why}")
    }
    pub fn impact_date(date: &str) -> String {
        format!("　啟動影響量測時間：{date}")
    }
    pub fn impact_needs_admin() -> &'static str {
        "　啟動影響要系統管理員權限才讀得到"
    }
    pub fn bios_note(bios: &str, suffix: &str, impact: &str) -> String {
        format!("最後一個 BIOS 時間: {bios}{suffix}{impact}")
    }
    pub fn read_impact() -> &'static str {
        "讀取啟動影響"
    }
    pub fn incomplete() -> &'static str {
        "結果不完整"
    }
    pub fn card_memory() -> &'static str {
        "記憶體"
    }
    pub fn card_system_memory() -> &'static str {
        "系統記憶體"
    }
    pub fn card_unified() -> &'static str {
        "統一記憶體"
    }
    pub fn card_shared_with_gpu() -> &'static str {
        "系統與 GPU 共用"
    }
    pub fn dedicated_memory(used: &str) -> String {
        format!("專屬記憶體 {used}")
    }
    pub fn shared_memory(used: &str) -> String {
        format!("共用記憶體 {used}")
    }
}

pub mod columns {
    pub fn disk_tip() -> &'static str {
        "欄頭是所有實體磁碟使用中時間的平均。各列切成百分比時是依讀寫量分攤的估計值，跟內建工作管理員可能不同。"
    }
    pub fn name() -> &'static str {
        "名稱"
    }
    pub fn memory_private() -> &'static str {
        "記憶體 (使用中的私人工作集)"
    }
    pub fn no_external_total() -> &'static str {
        "沒有不含本機迴路的網路量，算不出百分比"
    }
    pub fn short_lived_note() -> &'static str {
        "CPU 使用量歸因於短暫執行的程序"
    }
    pub fn compression_note() -> &'static str {
        "用於記憶體壓縮的 Windows 系統處理程序"
    }
}

pub mod table {
    pub fn sorted(descending: bool) -> String {
        let direction = if descending { "遞減" } else { "遞增" };
        format!("已排序 ({direction})；按一下以變更排序。")
    }
    pub fn verified(text: &str) -> String {
        format!("{text}（簽章已驗證）")
    }
}

pub mod popup {
    pub fn more() -> &'static str {
        "還有項目"
    }
}

pub mod settings {
    pub fn light() -> &'static str {
        "淺色"
    }
    pub fn dark() -> &'static str {
        "深色"
    }
    pub fn system_theme() -> &'static str {
        "使用系統設定"
    }
    pub fn general() -> &'static str {
        "一般"
    }
    pub fn start_page() -> &'static str {
        "預設開始網頁"
    }
    pub fn start_page_note() -> &'static str {
        "下次開啟時先看到哪一頁"
    }
    pub fn speed() -> &'static str {
        "即時更新速度"
    }
    pub fn speed_note() -> &'static str {
        "按 F5 立即重新整理"
    }
    pub fn window_management() -> &'static str {
        "視窗管理"
    }
    pub fn on_top() -> &'static str {
        "一律在最上層"
    }
    pub fn on_top_note() -> &'static str {
        "視窗蓋在其他視窗上面"
    }
    pub fn minimize_on_use() -> &'static str {
        "使用時最小化"
    }
    pub fn minimize_on_use_note() -> &'static str {
        "從這裡開啟其他應用程式時，把自己最小化"
    }
    pub fn hide_minimized() -> &'static str {
        "最小化之後隱藏"
    }
    pub fn hide_minimized_note() -> &'static str {
        "縮到系統匣，工作列上不顯示；按系統匣圖示叫回來"
    }
    pub fn tray_hidden_only() -> &'static str {
        "系統匣圖示只在視窗藏起來時顯示"
    }
    pub fn tray_hidden_only_note() -> &'static str {
        "關著（跟內建一樣）：程式開著就顯示圖示"
    }
    pub fn tray_bar() -> &'static str {
        "系統匣圖示的長條"
    }
    pub fn tray_bar_note() -> &'static str {
        "圖示裡畫哪一個用量"
    }
    pub fn mini_window() -> &'static str {
        "小視窗"
    }
    pub fn mini_pinned() -> &'static str {
        "小視窗固定在最上層"
    }
    pub fn mini_pinned_note() -> &'static str {
        "圖形摘要檢視也一樣"
    }
    pub fn background() -> &'static str {
        "背景效率模式"
    }
    pub fn battery_only() -> &'static str {
        "只在用電池時"
    }
    pub fn battery_only_note() -> &'static str {
        "接上電源時不做，自己開過的會還原"
    }
    pub fn other() -> &'static str {
        "其他選項"
    }
    pub fn full_name() -> &'static str {
        "顯示完整的帳戶名稱"
    }
    pub fn full_name_note() -> &'static str {
        "使用者頁"
    }
    pub fn all_history() -> &'static str {
        "顯示所有處理程序的歷程記錄"
    }
    pub fn all_history_note() -> &'static str {
        "應用程式歷程記錄頁；預設只列市集應用程式"
    }
    pub fn ask_efficiency() -> &'static str {
        "套用效率模式前先詢問我"
    }
    pub fn confirm_end() -> &'static str {
        "結束前確認"
    }
    pub fn confirm_end_note() -> &'static str {
        "結束工作之前先問一次；關掉時只有危險的才問"
    }
    pub fn appearance() -> &'static str {
        "外觀"
    }
    pub fn theme() -> &'static str {
        "應用程式佈景主題"
    }
    pub fn language() -> &'static str {
        "語言"
    }
    pub fn language_note() -> &'static str {
        "選了立刻生效；另外開著的工作管理員 TM 視窗要重開才會換"
    }
    pub fn language_system() -> &'static str {
        "跟 Windows 一樣"
    }
    pub fn reset_section() -> &'static str {
        "重設設定"
    }
    pub fn reset_title() -> &'static str {
        "將所有設定重設為預設值"
    }
    pub fn reset_note() -> &'static str {
        "欄位、排序、主題與其他選項"
    }
    pub fn reset_button() -> &'static str {
        "重設設定"
    }
    pub fn reset_ask() -> &'static str {
        "是否要將所有設定重設為預設值?"
    }
    pub fn ok() -> &'static str {
        "確定"
    }
    pub fn hotkey_retry(problem: &str) -> String {
        format!("{problem}可以再按別的，或按 Esc 取消。")
    }
    pub fn hotkey_listening() -> &'static str {
        "請按下組合鍵（要有 Ctrl、Alt 或 Windows 鍵）；按 Esc 取消"
    }
    pub fn hotkey_hint() -> &'static str {
        "不管在用什麼程式，按了就叫出這個視窗。預設不設"
    }
    pub fn hotkey_unset() -> &'static str {
        "未設定"
    }
    pub fn cancel() -> &'static str {
        "取消"
    }
    pub fn set() -> &'static str {
        "設定"
    }
    pub fn clear() -> &'static str {
        "清除"
    }
    pub fn hotkey_title() -> &'static str {
        "叫出視窗的快捷鍵"
    }
    pub fn open_mini() -> &'static str {
        "開啟小視窗"
    }
    pub fn mini_items() -> &'static str {
        "小視窗顯示哪些"
    }
    pub fn mini_items_note() -> &'static str {
        "亮著的會顯示"
    }
    pub fn none() -> &'static str {
        "沒有"
    }
    pub fn remove() -> &'static str {
        "移除"
    }
    pub fn pinned() -> &'static str {
        "釘住的程式"
    }
    pub fn pinned_note() -> &'static str {
        "排在清單最上面（照執行檔路徑）"
    }
    pub fn keep_efficient() -> &'static str {
        "在背景時一律使用效率模式的程式"
    }
    pub fn keep_efficient_note() -> &'static str {
        "在處理程序上按右鍵加入。切到前景就還原；工作管理員開著才有效，正常關閉才會還原自己開過的。"
    }
    pub fn reset_done() -> &'static str {
        "重設完成"
    }
}

pub mod language {
    pub fn chinese() -> &'static str {
        "繁體中文"
    }
    pub fn english() -> &'static str {
        "English"
    }
    pub fn ask_title() -> &'static str {
        "語言 / Language"
    }
    pub fn ask_body() -> &'static str {
        "選擇畫面語言，之後可以在「設定」改。\nChoose the display language. You can change it later in Settings."
    }
    pub fn system_both() -> &'static str {
        "跟 Windows 一樣 / Same as Windows"
    }
}

pub mod dialogs {
    pub fn deadlock() -> &'static str {
        "　鎖死"
    }
    pub fn thread(tid: u32, deadlock: &str) -> String {
        format!("執行緒 {tid}{deadlock}")
    }
    pub fn pid_thread(pid: u32, tid: u32) -> String {
        format!("（PID {pid}，執行緒 {tid}）")
    }
    pub fn node_status(status: &str) -> String {
        format!("：{status}")
    }
    pub fn wait_ms(ms: u32) -> String {
        format!("（{ms} ms）")
    }
    pub fn new_task() -> &'static str {
        "建立新工作"
    }
    pub fn new_task_body() -> &'static str {
        "輸入程式、資料夾、文件或網際網路資源的名稱，Windows 會為您開啟。"
    }
    pub fn message_title() -> &'static str {
        "訊息標題"
    }
    pub fn message_body() -> &'static str {
        "訊息"
    }
    pub fn send_message() -> &'static str {
        "傳送訊息"
    }
    pub fn send_to(user: &str) -> String {
        format!("傳給 {user}")
    }
    pub fn password() -> &'static str {
        "密碼"
    }
    pub fn connect() -> &'static str {
        "連線"
    }
    pub fn password_for(user: &str) -> String {
        format!("輸入 {user} 的密碼")
    }
    pub fn ok() -> &'static str {
        "確定"
    }
    pub fn affinity() -> &'static str {
        "處理器親和性"
    }
    pub fn affinity_body(name: &str) -> String {
        format!("允許「{name}」在哪些處理器上執行？")
    }
    pub fn affinity_failed(why: &str) -> String {
        format!("無法設定親和性：{why}")
    }
    pub fn copy() -> &'static str {
        "複製"
    }
    pub fn close() -> &'static str {
        "關閉"
    }
    pub fn power_cancelled() -> &'static str {
        "沒有取得系統管理員權限，看不到清單"
    }
    pub fn lookup_failed(why: &str) -> String {
        format!("查不到：{why}")
    }
    pub fn about_pid(name: &str, pid: u32) -> String {
        format!("{name}（PID {pid}）")
    }
    pub fn service_pair(name: &str, display: &str) -> String {
        format!("{name}（{display}）")
    }
    pub fn origin_title() -> &'static str {
        "這是怎麼啟動的"
    }
    pub fn no_events() -> &'static str {
        "最近 30 天沒有停止、啟動失敗或當掉的紀錄。"
    }
    pub fn event_line(at: &str, what: &str) -> String {
        format!("{at}　{what}")
    }
    pub fn events_unreadable() -> &'static str {
        "事件記錄讀不到。"
    }
    pub fn events_about(name: &str, display: &str) -> String {
        format!("{name}（{display}）\n有些電腦的 Windows 不記正常的停止。")
    }
    pub fn events_title() -> &'static str {
        "最近停止或當掉的紀錄"
    }
    pub fn wait_chain() -> &'static str {
        "分析等待鏈結"
    }
    pub fn end_process() -> &'static str {
        "結束處理程序"
    }
    pub fn wait_failed(why: &str) -> String {
        format!("無法分析等待鏈結：{why}")
    }
    pub fn dumping() -> &'static str {
        "正在建立傾印檔案"
    }
    pub fn cancel() -> &'static str {
        "取消"
    }
    pub fn dumped() -> &'static str {
        "已建立傾印檔案"
    }
    pub fn open_location() -> &'static str {
        "開啟檔案位置"
    }
    pub fn dump_failed(why: &str) -> String {
        format!("無法建立傾印檔案：{why}")
    }
    pub fn open() -> &'static str {
        "開啟"
    }
    pub fn browse() -> &'static str {
        "瀏覽…"
    }
    pub fn create_elevated() -> &'static str {
        "以系統管理員權限建立此工作。"
    }
    pub fn written(bytes: &str) -> String {
        format!("已寫入 {bytes}")
    }
    pub fn waiting_nothing() -> &'static str {
        "沒有在等任何東西。"
    }
    pub fn end_named(name: &str, pid: u32) -> String {
        format!("結束 {name}（PID {pid}）")
    }
    pub fn processor_group(id: u16) -> String {
        format!("處理器群組 {id}")
    }
    pub fn all_processors() -> &'static str {
        "<所有處理器>"
    }
    pub fn cpu_node(number: u8, node: u16) -> String {
        format!("CPU {number} (節點 {node})")
    }
}

pub mod ai {
    pub fn status_with_warning(status: &str, warning: &str) -> String {
        format!("{status}；{warning}")
    }
    pub fn admin_warning_short() -> &'static str {
        "管理員身分，AI 不先問"
    }
    pub fn admin_warning() -> &'static str {
        "提醒：工作管理員正以系統管理員身分執行，「AI 要改東西時先問我」關著，開放給 AI 的動作會直接用系統管理員權限做，Windows 不會再詢問。"
    }
    pub fn needs_confirm() -> &'static str {
        "AI 要求需要你確認"
    }
    pub fn waiting_uac() -> &'static str {
        "等使用者按 Windows 的確認視窗"
    }
    pub fn done() -> &'static str {
        "已完成"
    }
    pub fn not_done(why: &str) -> String {
        format!("沒有做：{why}")
    }
    pub fn request() -> &'static str {
        "AI 要求"
    }
    pub fn toast(what: &str, text: &str) -> String {
        format!("{what}：{text}")
    }
    pub fn note(what: &str, text: &str) -> String {
        format!("AI 要求：{what}　{text}")
    }
    pub fn serving() -> &'static str {
        "AI 連線中"
    }
    pub fn restarting() -> &'static str {
        "AI 開啟中"
    }
    pub fn other_window() -> &'static str {
        "AI：另一個視窗"
    }
    pub fn failed() -> &'static str {
        "AI 連線失敗"
    }
    pub fn demo() -> &'static str {
        "AI 連線（示範）"
    }
    pub fn off_text() -> &'static str {
        "現在關著：任何 AI 工具都連不到。"
    }
    pub fn serving_text() -> &'static str {
        "現在開著，由這個視窗服務 AI 工具。"
    }
    pub fn restarting_text() -> &'static str {
        "正在重新開啟。"
    }
    pub fn other_window_text() -> &'static str {
        "開著，但由另一個工作管理員視窗服務：AI 的要求和確認框會出現在那一個。那個視窗關掉後由這個視窗接手。"
    }
    pub fn failed_text(why: &str) -> String {
        format!("開著，但開不起來：{why}")
    }
    pub fn unavailable_text() -> &'static str {
        "示範資料或不存設定時不開 AI 連線。"
    }
    pub fn heading() -> &'static str {
        "AI 連線"
    }
    pub fn allow_title() -> &'static str {
        "讓 AI 工具使用工作管理員"
    }
    pub fn allow_note() -> &'static str {
        "開著時 AI 工具可以看這台電腦的程式與效能，也可以要求結束程式、啟停服務；危險的要在這裡按確認。程式名稱、路徑與命令列會送給 AI 工具（命令列裡看得出是密碼的值會換成 ***，不保證全部認得出來）。"
    }
    pub fn ask_title() -> &'static str {
        "AI 要改東西時先問我"
    }
    pub fn ask_note() -> &'static str {
        "打開後，AI 要結束程式、改優先順序、啟停服務、改啟動項目時，每次都要在這裡按確認。關著時，開放給 AI 的動作（包括停止服務、停用啟動項目）會直接做；需要重新取得系統管理員權限時，Windows 仍會詢問（工作管理員本身以系統管理員身分執行時不會）。"
    }
    pub fn allow_look_note() -> &'static str {
        "AI 連線打開就看得到，不能單獨關。"
    }
    pub fn allow_processes_note() -> &'static str {
        "關掉後，AI 只能看，不能結束程式或改優先順序。"
    }
    pub fn allow_services_note() -> &'static str {
        "關掉後，AI 不能啟動、停止或重新啟動服務。"
    }
    pub fn allow_startup_note() -> &'static str {
        "關掉後，AI 不能啟用或停用開機啟動項目。"
    }
    pub fn show_commands_note() -> &'static str {
        "關掉時，AI 查到的命令列與視窗標題欄位會是「使用者沒有開放」。"
    }
    pub fn connect_title() -> &'static str {
        "怎麼接到 AI 工具"
    }
    pub fn connect_note(file: &str) -> String {
        format!("Claude Code：把下面這行貼到命令列。其他工具看程式資料夾裡的 agent\\{file}。")
    }
    pub fn open_guide() -> &'static str {
        "開啟說明"
    }
    pub fn copy_command() -> &'static str {
        "複製指令"
    }
    pub fn command_copied() -> &'static str {
        "已複製指令"
    }
    pub fn guide_missing(path: &str) -> String {
        format!("找不到說明檔：{path}。用安裝包裝好的版本，程式資料夾裡才有。")
    }
    pub fn got_it() -> &'static str {
        "知道了"
    }
    pub fn past_alerts() -> &'static str {
        "過去的提醒"
    }
    pub fn view() -> &'static str {
        "查看"
    }
    pub fn turn_on(what: &str) -> String {
        format!("・打開「{what}」")
    }
    pub fn turn_off(what: &str) -> String {
        format!("・關掉「{what}」")
    }
    pub fn loosen_title() -> &'static str {
        "要放寬 AI 的權限嗎？"
    }
    pub fn loosen_toast() -> &'static str {
        "設定檔被改過，要放寬 AI 的權限。"
    }
    pub fn loosen_body(lines: &str) -> String {
        format!(
            "設定檔被別的程式或另一個工作管理員視窗改過，要放寬 AI 的權限：\n\n{lines}\n\n不是你自己改的，請按「不套用」。"
        )
    }
    pub fn loosen_apply() -> &'static str {
        "套用"
    }
    pub fn loosen_keep() -> &'static str {
        "不套用"
    }
    pub fn log_title() -> &'static str {
        "AI 動作紀錄"
    }
    pub fn log_note() -> &'static str {
        "AI 要求結束程式、改優先順序、控制服務、改啟動項目，每一次都記下來（包括沒做的）。不記命令列，最多 1 MB，滿了丟最舊的。"
    }
    pub fn log_open() -> &'static str {
        "開啟紀錄"
    }
    pub fn log_clear() -> &'static str {
        "清除紀錄"
    }
    pub fn log_empty() -> &'static str {
        "還沒有 AI 動作紀錄"
    }
    pub fn log_cleared() -> &'static str {
        "已清除 AI 動作紀錄"
    }
    pub fn log_clear_failed(why: &str) -> String {
        format!("清除不了紀錄：{why}")
    }
}

pub mod alerts {
    pub fn cpu_title() -> &'static str {
        "整台電腦的 CPU"
    }
    pub fn cpu_note() -> &'static str {
        "使用率到這個數字以上"
    }
    pub fn memory_title() -> &'static str {
        "記憶體不足"
    }
    pub fn memory_note() -> &'static str {
        "已使用到這個比例以上，並列出占最多的程式"
    }
    pub fn process_cpu_title() -> &'static str {
        "單一程式的 CPU"
    }
    pub fn process_cpu_note() -> &'static str {
        "占整台電腦到這個比例以上"
    }
    pub fn process_memory_title() -> &'static str {
        "單一程式的記憶體"
    }
    pub fn process_memory_note() -> &'static str {
        "用到這麼多以上"
    }
    pub fn disk_title() -> &'static str {
        "磁碟剩不到"
    }
    pub fn disk_note() -> &'static str {
        "任何一個磁碟代號的剩餘空間比這個少"
    }
    pub fn toast_title() -> &'static str {
        "工作管理員 TM 提醒"
    }
    pub fn alert_line(text: &str) -> String {
        format!("提醒：{text}")
    }
    pub fn write_failed(error: &str) -> String {
        format!("過去的提醒寫不進去：{error}")
    }
    pub fn none_yet() -> &'static str {
        "還沒有提醒過。"
    }
    pub fn past_line(when: &str, line: &str) -> String {
        format!("{when}　{line}")
    }
    pub fn past_title() -> &'static str {
        "過去的提醒"
    }
    pub fn close() -> &'static str {
        "關閉"
    }
    pub fn mark(when: &str, line: &str) -> String {
        format!("提醒 {when}　{line}")
    }
    pub fn efficiency_on() -> &'static str {
        "效率模式：已開啟"
    }
    pub fn efficiency() -> &'static str {
        "效率模式"
    }
    pub fn end_task() -> &'static str {
        "結束工作"
    }
    pub fn ignore() -> &'static str {
        "這個程式別再提醒"
    }
    pub fn gone() -> &'static str {
        "這個程式已經不在"
    }
    pub fn no_path() -> &'static str {
        "讀不到這個程式的路徑，沒辦法加進忽略清單"
    }
    pub fn off() -> &'static str {
        "不看"
    }
    pub fn plus() -> &'static str {
        "＋"
    }
    pub fn heading() -> &'static str {
        "提醒"
    }
    pub fn enable_title() -> &'static str {
        "超過門檻時提醒我"
    }
    pub fn enable_note() -> &'static str {
        "列在視窗上方，另外發 Windows 通知（全螢幕或勿擾時照 Windows 的規則）。暫停更新時不提醒。"
    }
    pub fn history_title() -> &'static str {
        "過去的提醒"
    }
    pub fn history_note() -> &'static str {
        "跟歷史紀錄一樣留 30 天"
    }
    pub fn view() -> &'static str {
        "查看"
    }
    pub fn seconds_10() -> &'static str {
        "10 秒"
    }
    pub fn seconds_30() -> &'static str {
        "30 秒"
    }
    pub fn minute_1() -> &'static str {
        "1 分鐘"
    }
    pub fn minutes_5() -> &'static str {
        "5 分鐘"
    }
    pub fn duration_title() -> &'static str {
        "持續多久才提醒"
    }
    pub fn duration_note() -> &'static str {
        "短暫衝高不算"
    }
    pub fn none() -> &'static str {
        "沒有"
    }
    pub fn remove() -> &'static str {
        "移除"
    }
    pub fn ignored_title() -> &'static str {
        "不再提醒的程式"
    }
    pub fn ignored_note() -> &'static str {
        "單一程式的提醒不算這些（照執行檔路徑）"
    }
}

pub mod chrome {
    pub fn app_title() -> &'static str {
        "工作管理員 TM"
    }
    pub fn navigation() -> &'static str {
        "導覽"
    }
    pub fn admin_mode() -> &'static str {
        "系統管理員模式"
    }
    pub fn run_as_admin() -> &'static str {
        "以系統管理員身分執行"
    }
    pub fn run_new() -> &'static str {
        "執行新工作"
    }
    pub fn file_users() -> &'static str {
        "誰占用檔案"
    }
    pub fn end_task() -> &'static str {
        "結束工作"
    }
    pub fn export() -> &'static str {
        "匯出 CSV"
    }
    pub fn properties() -> &'static str {
        "內容"
    }
    pub fn open_location() -> &'static str {
        "開啟檔案位置"
    }
    pub fn search_online() -> &'static str {
        "線上搜尋"
    }
    pub fn restart_task() -> &'static str {
        "重新啟動工作"
    }
    pub fn efficiency() -> &'static str {
        "效率模式"
    }
    pub fn start() -> &'static str {
        "啟動"
    }
    pub fn stop() -> &'static str {
        "停止"
    }
    pub fn restart() -> &'static str {
        "重新啟動"
    }
    pub fn open_services() -> &'static str {
        "開啟服務"
    }
    pub fn enable() -> &'static str {
        "啟用"
    }
    pub fn disable() -> &'static str {
        "停用"
    }
    pub fn disconnect() -> &'static str {
        "中斷連線"
    }
    pub fn manage_users() -> &'static str {
        "管理使用者帳戶"
    }
    pub fn open_app() -> &'static str {
        "開啟應用程式"
    }
    pub fn delete_history() -> &'static str {
        "刪除使用歷程記錄"
    }
    pub fn view() -> &'static str {
        "檢視"
    }
    pub fn loading() -> &'static str {
        "讀取中"
    }
    pub fn got_it() -> &'static str {
        "知道了"
    }
    pub fn no_results() -> &'static str {
        "沒有篩選結果"
    }
    pub fn no_results_hint() -> &'static str {
        "請嘗試輸入不同的名稱、發行者或 PID 進行篩選。"
    }
    pub fn reset_filter() -> &'static str {
        "重設篩選條件"
    }
    pub fn unavailable(reason: &str) -> String {
        format!("查不到（{reason}）")
    }
    pub fn connection_failed(code: u32) -> String {
        format!("查不到（TCP／UDP 連線表讀取失敗，Windows 錯誤 {code}）")
    }
}

pub mod mini {
    pub fn top() -> &'static str {
        "最忙的 3 個程式"
    }
    pub fn pinned() -> &'static str {
        "釘住的程式"
    }
    pub fn busiest() -> &'static str {
        "最忙的程式"
    }
    pub fn nothing_pinned() -> &'static str {
        "還沒有釘住的程式"
    }
    pub fn view_item(name: &str) -> String {
        format!("檢視：{name}")
    }
    pub fn on_top() -> &'static str {
        "最上層顯示"
    }
    pub fn open_main() -> &'static str {
        "開啟主視窗"
    }
    pub fn full_view() -> &'static str {
        "回到完整畫面"
    }
    pub fn close_mini() -> &'static str {
        "關閉小視窗"
    }
    pub fn window_title() -> &'static str {
        "工作管理員 TM 小視窗"
    }
    pub fn cannot_open() -> &'static str {
        "小視窗開不起來"
    }
    pub fn title() -> &'static str {
        "工作管理員 TM"
    }
    pub fn graph_title(name: &str, value: &str) -> String {
        format!("{name}　{value}")
    }
    pub fn back_to_main() -> &'static str {
        "回到主視窗"
    }
    pub fn close() -> &'static str {
        "關閉"
    }
    pub fn right_click_hint() -> &'static str {
        "按右鍵選要看哪些項目"
    }
}

pub mod top {
    pub fn usage(cpu: &str, memory: &str) -> String {
        format!("{cpu}　{memory}")
    }
    pub fn not_running() -> &'static str {
        "沒在執行"
    }
    pub fn heading() -> &'static str {
        "最耗資源的程式"
    }
    pub fn gone() -> &'static str {
        "這個處理程序已經不在"
    }
}

pub mod shelled {
    pub fn hotkey_failed(problem: &str) -> String {
        format!("快捷鍵沒有生效：{problem}")
    }
    pub fn hotkey_owned_elsewhere() -> &'static str {
        "快捷鍵由另一個工作管理員 TM 視窗負責，幾秒後由它換上；換不上時那個視窗會說原因。"
    }
}

pub mod ai_left {
    pub fn terminal() -> &'static str {
        "；在終端機分頁裡，可能是你自己開的"
    }
    pub fn view() -> &'static str {
        "AI 留下的"
    }
    pub fn back() -> &'static str {
        "回到全部"
    }
    pub fn keep() -> &'static str {
        "留著"
    }
    pub fn name() -> &'static str {
        "名稱"
    }
    pub fn by() -> &'static str {
        "誰開的"
    }
    pub fn age() -> &'static str {
        "跑多久"
    }
    pub fn memory() -> &'static str {
        "記憶體"
    }
    pub fn recent() -> &'static str {
        "最近有沒有動"
    }
    pub fn why() -> &'static str {
        "為什麼列出來"
    }
    pub fn maybe(tool: &str) -> String {
        format!("可能是 {tool}")
    }
    pub fn ended() -> &'static str {
        "主程式已結束"
    }
    pub fn idle() -> &'static str {
        "很久沒動"
    }
    pub fn listening() -> &'static str {
        "；有在接受連線，可能是你要留著的"
    }
    pub fn quiet() -> &'static str {
        "幾乎沒動"
    }
    pub fn busy() -> &'static str {
        "有在動"
    }
    pub fn with_children(name: &str, more: usize) -> String {
        format!("{name}（底下還有 {more} 個）")
    }
    pub fn duration(hours: u64, minutes: u64) -> String {
        format!("{hours} 小時 {minutes} 分")
    }
    pub fn summary(rows: usize, processes: usize, memory: &str) -> String {
        format!(
            "AI 留下的：{rows} 項（{processes} 個處理程序），占記憶體 {memory}。點一下可選或取消；結束和留著會套用到選取的"
        )
    }
    pub fn empty() -> &'static str {
        "目前沒有 AI 留下的背景程式。"
    }
    pub fn line(name: &str, pid: u32) -> String {
        format!("{name}（PID {pid}）")
    }
}
