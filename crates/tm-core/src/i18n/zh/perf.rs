//! 效能頁、跨日紀錄、單一程式曲線、記憶體不足視窗、圖表。

/// 名稱與數值中間的空白。
pub fn gap() -> &'static str {
    "　"
}

/// 欄寬照語言：英文的標籤比較長。
pub mod width {
    pub fn fact_label() -> f32 {
        118.
    }
    pub fn specs_column() -> f32 {
        230.
    }
    pub fn gpu_specs_column() -> f32 {
        300.
    }
    pub fn net_specs_column() -> f32 {
        380.
    }
    pub fn net_table_label() -> f32 {
        230.
    }
    /// 滑鼠提示大約多寬（決定放在線的哪一邊）。
    pub fn chart_card() -> f32 {
        170.
    }
    /// 效能頁內容窄於這個就把命令按鈕收成圖示。
    pub fn icon_only_below() -> f32 {
        0.
    }
}

pub mod device {
    pub fn memory() -> &'static str {
        "記憶體"
    }
    pub fn battery() -> &'static str {
        "電池"
    }
    pub fn disk() -> &'static str {
        "磁碟"
    }
    pub fn network() -> &'static str {
        "網路"
    }
}

pub mod engine {
    pub fn video_decode() -> &'static str {
        "影片解碼"
    }
    pub fn video_encode() -> &'static str {
        "影片編碼"
    }
    pub fn video_processing() -> &'static str {
        "視訊處理"
    }
    pub fn scene_assembly() -> &'static str {
        "場景組件"
    }
    pub fn legacy_overlay() -> &'static str {
        "舊版重疊"
    }
    pub fn crypto() -> &'static str {
        "加密貨幣"
    }
    pub fn compute() -> &'static str {
        "計算"
    }
    pub fn copy() -> &'static str {
        "複製"
    }
    pub fn media() -> &'static str {
        "媒體"
    }
}

/// 數值格、規格列、圖例、「複製」的項目名稱。
pub mod label {
    pub fn usage() -> &'static str {
        "使用率"
    }
    pub fn speed() -> &'static str {
        "速度"
    }
    pub fn power() -> &'static str {
        "功耗"
    }
    pub fn package_power() -> &'static str {
        "封裝功耗"
    }
    pub fn performance_limit() -> &'static str {
        "效能上限"
    }
    pub fn processes() -> &'static str {
        "處理程序"
    }
    pub fn threads() -> &'static str {
        "執行緒"
    }
    pub fn handles() -> &'static str {
        "控制代碼"
    }
    pub fn uptime() -> &'static str {
        "運作時間"
    }
    pub fn base_speed() -> &'static str {
        "基本速度"
    }
    pub fn sockets() -> &'static str {
        "插槽"
    }
    pub fn cores() -> &'static str {
        "核心數目"
    }
    pub fn logical_processors() -> &'static str {
        "邏輯處理器"
    }
    pub fn virtualization() -> &'static str {
        "模擬"
    }
    pub fn hyper_v() -> &'static str {
        "Hyper-V 支援"
    }
    pub fn parked_cores() -> &'static str {
        "已暫止核心"
    }
    pub fn virtual_machine() -> &'static str {
        "虛擬機器"
    }
    pub fn virtual_processors() -> &'static str {
        "虛擬處理器"
    }
    pub fn l1_cache() -> &'static str {
        "L1 快取"
    }
    pub fn l2_cache() -> &'static str {
        "L2 快取"
    }
    pub fn l3_cache() -> &'static str {
        "L3 快取"
    }
    pub fn kernel_time() -> &'static str {
        "核心時間"
    }
    pub fn in_use() -> &'static str {
        "使用中"
    }
    pub fn modified() -> &'static str {
        "已修改"
    }
    pub fn standby() -> &'static str {
        "待命"
    }
    pub fn free() -> &'static str {
        "可用"
    }
    pub fn available() -> &'static str {
        "可用"
    }
    pub fn hardware_reserved() -> &'static str {
        "硬體保留"
    }
    pub fn compressed() -> &'static str {
        "已壓縮"
    }
    pub fn compression_saved() -> &'static str {
        "壓縮節省"
    }
    pub fn committed() -> &'static str {
        "已認可"
    }
    pub fn cached() -> &'static str {
        "已快取"
    }
    pub fn paged_pool() -> &'static str {
        "分頁集區"
    }
    pub fn nonpaged_pool() -> &'static str {
        "非分頁集區"
    }
    pub fn slots_used() -> &'static str {
        "已使用插槽"
    }
    pub fn form_factor() -> &'static str {
        "尺寸"
    }
    pub fn maximum_memory() -> &'static str {
        "最大記憶體"
    }
    pub fn charge_level() -> &'static str {
        "電量"
    }
    pub fn time_remaining() -> &'static str {
        "剩餘時間"
    }
    pub fn power_flow() -> &'static str {
        "充放電"
    }
    pub fn design_capacity() -> &'static str {
        "設計容量"
    }
    pub fn full_capacity() -> &'static str {
        "目前充滿容量"
    }
    pub fn cycle_count() -> &'static str {
        "循環次數"
    }
    pub fn status() -> &'static str {
        "狀態"
    }
    pub fn charge() -> &'static str {
        "充電"
    }
    pub fn discharge() -> &'static str {
        "放電"
    }
    pub fn active_time() -> &'static str {
        "啟用時間"
    }
    pub fn response_time() -> &'static str {
        "平均回應時間"
    }
    pub fn read() -> &'static str {
        "讀取"
    }
    pub fn write() -> &'static str {
        "寫入"
    }
    pub fn read_speed() -> &'static str {
        "讀取速度"
    }
    pub fn write_speed() -> &'static str {
        "寫入速度"
    }
    pub fn temperature() -> &'static str {
        "溫度"
    }
    pub fn capacity() -> &'static str {
        "容量"
    }
    pub fn formatted() -> &'static str {
        "已格式化"
    }
    pub fn system_disk() -> &'static str {
        "系統磁碟"
    }
    pub fn page_file() -> &'static str {
        "分頁檔案"
    }
    pub fn kind() -> &'static str {
        "類型"
    }
    pub fn free_space() -> &'static str {
        "剩餘空間"
    }
    pub fn receive() -> &'static str {
        "接收"
    }
    pub fn send() -> &'static str {
        "傳送"
    }
    pub fn adapter_name() -> &'static str {
        "介面卡名稱"
    }
    pub fn connection_type() -> &'static str {
        "連線類型"
    }
    pub fn domain_name() -> &'static str {
        "網域名稱"
    }
    pub fn device_name() -> &'static str {
        "裝置名稱"
    }
    pub fn provider() -> &'static str {
        "服務提供者"
    }
    pub fn dns_name() -> &'static str {
        "DNS 名稱"
    }
    pub fn ipv4() -> &'static str {
        "IPv4 位址"
    }
    pub fn ipv6() -> &'static str {
        "IPv6 位址"
    }
    pub fn signal() -> &'static str {
        "訊號強度"
    }
    pub fn dedicated_memory() -> &'static str {
        "專屬記憶體"
    }
    pub fn shared_memory() -> &'static str {
        "共用記憶體"
    }
    pub fn dedicated_usage() -> &'static str {
        "專屬記憶體使用量"
    }
    pub fn shared_usage() -> &'static str {
        "共用記憶體使用量"
    }
    pub fn used() -> &'static str {
        "使用量"
    }
    pub fn driver_version() -> &'static str {
        "驅動程式版本"
    }
    pub fn driver_date() -> &'static str {
        "驅動程式日期"
    }
    pub fn directx_version() -> &'static str {
        "DirectX 版本"
    }
    pub fn location() -> &'static str {
        "實體位置"
    }
    pub fn reserved_memory() -> &'static str {
        "硬體保留記憶體"
    }
}

/// 停在名稱上的一句說明。
pub mod hint {
    pub fn power() -> &'static str {
        "整顆處理器現在用多少電（瓦）"
    }
    pub fn performance_limit() -> &'static str {
        "Windows 目前允許處理器跑到基本速度的百分之幾；低於 100% 代表被限速"
    }
}

pub mod value {
    pub fn per_second(amount: &str) -> String {
        format!("{amount}/秒")
    }
    pub fn watt_hours(value: f64) -> String {
        format!("{value:.1} 瓦時")
    }
    pub fn milliseconds(value: f64) -> String {
        format!("{value:.1} 毫秒")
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
    pub fn no() -> &'static str {
        "否"
    }
    pub fn connected() -> &'static str {
        "已連線"
    }
    pub fn not_connected() -> &'static str {
        "未連線"
    }
    /// 休眠的硬碟不去叫醒它，空間是上次查到的。
    pub fn asleep() -> &'static str {
        "休眠中"
    }
    /// 休眠中的顯示卡：`celsius` 是休眠前最後一次查到的。
    pub fn asleep_at(celsius: &str) -> String {
        format!("{celsius}（休眠中）")
    }
    pub fn parked() -> &'static str {
        "已暫止"
    }
    pub fn plugged_charging() -> &'static str {
        "接著電源，充電中"
    }
    pub fn plugged_in() -> &'static str {
        "接著電源"
    }
    pub fn on_battery() -> &'static str {
        "使用電池"
    }
    pub fn charging(watts: &str) -> String {
        format!("充電 {watts}")
    }
    pub fn discharging(watts: &str) -> String {
        format!("放電 {watts}")
    }
    /// 小卡片上的寫法。
    pub fn card_charging(watts: &str) -> String {
        charging(watts)
    }
    pub fn card_discharging(watts: &str) -> String {
        discharging(watts)
    }
    pub fn remaining(hours: u32, minutes: u32) -> String {
        format!("剩 {hours} 小時 {minutes} 分")
    }
    /// 小卡片窄：「剩 2:57」。
    pub fn card_remaining(hours: u32, minutes: u32) -> String {
        format!("剩 {hours}:{minutes:02}")
    }
    pub fn node(node: u16) -> String {
        format!("節點 {node}")
    }
    pub fn slot(slot: usize, size: &str, mts: impl std::fmt::Display) -> String {
        format!("插槽 {slot}: {size}，{mts} MT/s")
    }
    pub fn slot_empty(slot: usize) -> String {
        format!("插槽 {slot}: 空")
    }
    pub fn slots_total(used: impl std::fmt::Display, total: impl std::fmt::Display) -> String {
        format!("{used} 總共 {total}")
    }
    pub fn linked(model: &str, link: impl std::fmt::Display) -> String {
        format!("{model}（連結 {link}）")
    }
    pub fn video_memory(amount: &str) -> String {
        format!("顯示記憶體 {amount}")
    }
    pub fn shared_memory(amount: &str) -> String {
        format!("共用記憶體 {amount}")
    }
    pub fn read_write(read: &str, write: &str) -> String {
        format!("讀 {read}　寫 {write} MB/秒")
    }
    pub fn volume_locked(letter: &str) -> String {
        format!("{letter} 已鎖定")
    }
    pub fn volume_space(letter: &str, free: &str, total: &str) -> String {
        format!("{letter} 剩 {free}／共 {total}")
    }
}

pub mod chart {
    pub fn minute() -> &'static str {
        "60 秒"
    }
    pub fn half_hour() -> &'static str {
        "30 分鐘（點一下看那一刻）"
    }
    pub fn usage_percent() -> &'static str {
        "使用率 %"
    }
    pub fn numa_usage() -> &'static str {
        "每個 NUMA 節點的使用率 %"
    }
    pub fn logical_usage(count: usize, scrolls: bool) -> String {
        let more = if scrolls { "（往下捲還有）" } else { "" };
        format!("{count} 個邏輯處理器各自的使用率 %{more}")
    }
    pub fn no_power() -> &'static str {
        "這台電腦讀不到功耗"
    }
    pub fn memory_usage() -> &'static str {
        "記憶體使用量"
    }
    pub fn composition() -> &'static str {
        "記憶體組合"
    }
    pub fn charge_rate() -> &'static str {
        "充放電瓦數"
    }
    pub fn throughput() -> &'static str {
        "輸送量"
    }
    pub fn transfer_rate() -> &'static str {
        "磁碟傳輸速率"
    }
    pub fn per_cpu() -> &'static str {
        "每顆 CPU"
    }
    pub fn more_alerts(count: usize) -> String {
        format!("另有 {count} 則（見「過去的提醒」）")
    }
}

pub mod menu {
    pub fn chart_overall() -> &'static str {
        "將圖表變更為：整體使用率"
    }
    pub fn chart_logical() -> &'static str {
        "將圖表變更為：邏輯處理器"
    }
    pub fn chart_numa() -> &'static str {
        "將圖表變更為：NUMA 節點"
    }
    pub fn kernel_times() -> &'static str {
        "顯示核心次數"
    }
    pub fn single_engine() -> &'static str {
        "將圖表變更為：單一引擎"
    }
    pub fn multiple_engines() -> &'static str {
        "將圖表變更為：多個引擎"
    }
    pub fn view_device(name: &str) -> String {
        format!("檢視：{name}")
    }
    pub fn network_details() -> &'static str {
        "檢視網路詳細資料"
    }
    pub fn graph_summary() -> &'static str {
        "圖形摘要檢視"
    }
    pub fn mini_view() -> &'static str {
        "小視窗"
    }
    pub fn copy() -> &'static str {
        "複製"
    }
    pub fn show_hidden() -> &'static str {
        "顯示隱藏的裝置"
    }
    pub fn hide() -> &'static str {
        "隱藏"
    }
    pub fn move_up() -> &'static str {
        "上移"
    }
    pub fn move_down() -> &'static str {
        "下移"
    }
    pub fn show_graphs() -> &'static str {
        "顯示圖表"
    }
    pub fn hide_graphs() -> &'static str {
        "隱藏圖表"
    }
    pub fn summary_view() -> &'static str {
        "摘要檢視"
    }
    pub fn view() -> &'static str {
        "檢視"
    }
    pub fn run_new_task() -> &'static str {
        "執行新工作"
    }
    pub fn resource_monitor() -> &'static str {
        "資源監視器"
    }
    pub fn network_details_button() -> &'static str {
        "網路詳細資料"
    }
}

/// 點住某一刻的內容。
pub mod picked {
    pub fn busiest(ago: &str) -> String {
        format!("{ago}最忙的程式")
    }
    pub fn no_data() -> &'static str {
        "那一刻沒有資料（超過 30 分鐘，或當時電腦在睡眠、暫停更新）"
    }
    pub fn unreadable(dash: &str) -> String {
        format!("{dash}（那一刻讀不到各程式的數字）")
    }
    pub fn top_disk() -> &'static str {
        "讀寫最多的程式（所有磁碟）"
    }
    pub fn no_disk_then() -> &'static str {
        "那一刻沒有程式在讀寫磁碟。"
    }
    pub fn top_network() -> &'static str {
        "收送最多的程式（所有介面卡）"
    }
    pub fn no_network_then() -> &'static str {
        "那一刻沒有程式在用網路。"
    }
    pub fn top_gpu() -> &'static str {
        "GPU 最忙的程式"
    }
    pub fn no_gpu_then() -> &'static str {
        "那一刻沒有程式在用 GPU。"
    }
}

pub mod net {
    pub fn title() -> &'static str {
        "網路詳細資料"
    }
    pub fn close() -> &'static str {
        "關閉"
    }
    pub fn property() -> &'static str {
        "屬性"
    }
    pub fn utilization() -> &'static str {
        "網路使用率"
    }
    pub fn link_speed() -> &'static str {
        "連結速度"
    }
    pub fn state() -> &'static str {
        "狀態"
    }
    pub fn sent_throughput() -> &'static str {
        "已傳送位元組輸送量"
    }
    pub fn received_throughput() -> &'static str {
        "已接收位元組輸送量"
    }
    pub fn total_throughput() -> &'static str {
        "合計位元組輸送量"
    }
    pub fn bytes_sent() -> &'static str {
        "已傳送位元組"
    }
    pub fn bytes_received() -> &'static str {
        "已接收位元組"
    }
    pub fn bytes_total() -> &'static str {
        "位元組"
    }
    pub fn sent_per_interval() -> &'static str {
        "每個間隔所傳送位元組數目"
    }
    pub fn received_per_interval() -> &'static str {
        "每個間隔所接收位元組數目"
    }
    pub fn total_per_interval() -> &'static str {
        "每個間隔的合計位元組數目"
    }
    pub fn unicast_sent() -> &'static str {
        "傳送單點傳播"
    }
    pub fn unicast_sent_per_interval() -> &'static str {
        "每個間隔所傳送單點傳播數目"
    }
    pub fn unicast_received() -> &'static str {
        "收到單點傳播"
    }
    pub fn unicast_received_per_interval() -> &'static str {
        "每個間隔所收到單點傳播數目"
    }
    pub fn unicast_total() -> &'static str {
        "合計單點傳播"
    }
    pub fn unicast_total_per_interval() -> &'static str {
        "每個間隔的合計單點傳播數目"
    }
    pub fn non_unicast_sent() -> &'static str {
        "傳送非單點傳播"
    }
    pub fn non_unicast_sent_per_interval() -> &'static str {
        "每個間隔所傳送非單點傳播數目"
    }
    pub fn non_unicast_received() -> &'static str {
        "接收非單點傳播"
    }
    pub fn non_unicast_received_per_interval() -> &'static str {
        "每個間隔所接收非單點傳播數目"
    }
    pub fn non_unicast_total() -> &'static str {
        "合計非單點傳播"
    }
    pub fn non_unicast_total_per_interval() -> &'static str {
        "每個間隔的合計非單點傳播數目"
    }
}

/// 24 小時／7 天／30 天。
pub mod long {
    pub fn cpu_note() -> &'static str {
        "整體使用率 %"
    }
    pub fn disk_note() -> &'static str {
        "所有磁碟合計的讀寫速度（紀錄沒有分顆）"
    }
    pub fn network_note() -> &'static str {
        "所有介面卡合計（紀錄沒有分張）"
    }
    pub fn gpu_note() -> &'static str {
        "最忙的那張 GPU 的使用率 %（紀錄沒有分張）"
    }
    pub fn battery_note() -> &'static str {
        "跨日紀錄沒有記電池；請看 60 秒或 30 分鐘。"
    }
    pub fn npu_note() -> &'static str {
        "跨日紀錄沒有記 NPU；請看 60 秒或 30 分鐘。"
    }
    pub fn past(range: &str) -> String {
        format!("過去 {range}")
    }
    pub fn loading() -> &'static str {
        "讀取紀錄中…"
    }
    pub fn damaged() -> &'static str {
        "有一部分舊紀錄壞掉了、讀不出來；其他紀錄照常顯示。"
    }
    pub fn none_yet() -> &'static str {
        "還沒有跨日紀錄。程式開著時每分鐘記一筆、保留 30 天，從現在開始記。"
    }
    pub fn empty_range(first: &str) -> String {
        format!("這段時間沒有紀錄（紀錄從 {first} 開始）。")
    }
    pub fn click_hint(from: &str) -> String {
        format!("{from}（點一下看那一刻）")
    }
    pub fn now() -> &'static str {
        "現在"
    }
    pub fn since_hint(first: &str) -> String {
        format!("紀錄從 {first} 開始；淡色底是電腦睡眠；空白處停上去看原因。")
    }
    pub fn range(start: &str, end: &str) -> String {
        format!("{start}～{end}")
    }
    pub fn gap_asleep() -> &'static str {
        "那段時間電腦睡眠。"
    }
    pub fn gap_off() -> &'static str {
        "那段時間電腦關機。"
    }
    pub fn gap_paused() -> &'static str {
        "那段時間暫停紀錄。"
    }
    pub fn gap_closed() -> &'static str {
        "那段時間 TM 沒有開著。"
    }
    pub fn gap_unknown() -> &'static str {
        "那段時間沒有紀錄。"
    }
    #[allow(clippy::too_many_arguments)]
    pub fn values(
        cpu: &str,
        memory: &str,
        read: &str,
        write: &str,
        received: &str,
        sent: &str,
        gpu: &str,
    ) -> String {
        format!(
            "CPU {cpu}　記憶體 {memory}　磁碟讀 {read} 寫 {write}　網路收 {received} 送 {sent}　GPU {gpu}"
        )
    }
    pub fn no_disk_in_range() -> &'static str {
        "那段時間沒有程式在讀寫磁碟。"
    }
    pub fn no_network_in_range() -> &'static str {
        "那段時間沒有程式在用網路。"
    }
    pub fn no_gpu_in_range() -> &'static str {
        "那段時間沒有程式在用 GPU。"
    }
    pub fn top_cpu() -> &'static str {
        "CPU 最高的程式"
    }
    pub fn top_memory() -> &'static str {
        "記憶體最多的程式"
    }
    pub fn covered(minutes: u64) -> String {
        format!("這一段有約 {minutes} 分鐘的紀錄，數值是平均；程式沒進前幾名的時段算 0。")
    }
    pub fn export() -> &'static str {
        "匯出"
    }
    pub fn clear() -> &'static str {
        "清除"
    }
    /// 舊版的紀錄沒有這一項。
    pub fn not_recorded() -> &'static str {
        "當時沒記"
    }
}

/// 匯出的 CSV。
pub mod csv {
    pub fn file_name() -> &'static str {
        "歷史紀錄"
    }
    pub fn start() -> &'static str {
        "開始時間"
    }
    pub fn end() -> &'static str {
        "結束時間"
    }
    pub fn item() -> &'static str {
        "項目"
    }
    pub fn program() -> &'static str {
        "程式"
    }
    pub fn value() -> &'static str {
        "數值"
    }
    pub fn whole_pc() -> &'static str {
        "整台電腦"
    }
    pub fn unreadable() -> &'static str {
        "讀不到"
    }
    pub fn disk_read() -> &'static str {
        "磁碟讀取"
    }
    pub fn disk_write() -> &'static str {
        "磁碟寫入"
    }
    pub fn network_receive() -> &'static str {
        "網路接收"
    }
    pub fn network_send() -> &'static str {
        "網路傳送"
    }
    pub fn disk_io() -> &'static str {
        "磁碟讀寫"
    }
    pub fn network_io() -> &'static str {
        "網路收送"
    }
}

/// 單一程式的曲線。
pub mod curve {
    pub fn gone() -> &'static str {
        "這個處理程序已經不在"
    }
    pub fn ended() -> &'static str {
        "這個程式已經結束。"
    }
    pub fn no_path() -> &'static str {
        "讀不到執行檔路徑：只記這一次執行，不能釘住。"
    }
    pub fn not_running() -> &'static str {
        "現在沒有在執行；重新開啟後接著記。"
    }
    pub fn total(processes: u32) -> String {
        format!("{processes} 個程序合計")
    }
    pub fn title(name: &str) -> String {
        format!("{name} 的曲線")
    }
    pub fn pin() -> &'static str {
        "釘住"
    }
    pub fn unpin() -> &'static str {
        "取消釘住"
    }
    pub fn close() -> &'static str {
        "關閉"
    }
    /// 畫了多長：「最近 1 分 00 秒」。
    pub fn recent(seconds: u64) -> String {
        match seconds {
            0..60 => format!("最近 {seconds} 秒"),
            _ => format!("最近 {} 分 {:02} 秒", seconds / 60, seconds % 60),
        }
    }
}

pub mod low_memory {
    pub fn end_task() -> &'static str {
        "結束工作"
    }
    pub fn end_one_title(name: &str) -> String {
        format!("結束 {name} 嗎?")
    }
    pub fn end_one_body(name: &str) -> String {
        format!(
            "{name} 將立即強制關閉，並且此應用程式中任何未儲存的工作可能會遺失。繼續之前，請考慮盡可能儲存您的工作。"
        )
    }
    pub fn end_many_title(count: usize) -> String {
        format!("要結束選取的 {count} 個工作嗎?")
    }
    pub fn end_many_body() -> &'static str {
        "這些應用程式將立即強制關閉，而且這些應用程式中任何未儲存的工作可能會遺失。繼續之前，請考慮盡可能儲存您的工作。"
    }
    pub fn relieved_title() -> &'static str {
        "您的電腦已不再處於記憶體不足狀態"
    }
    pub fn relieved_note() -> &'static str {
        "您現在可以關閉此視窗，或繼續關閉應用程式以釋放更多記憶體。選取下方的應用程式並選擇 [結束工作] 將會強制關閉應用程式。"
    }
    pub fn title() -> &'static str {
        "您的電腦記憶體不足"
    }
    pub fn note() -> &'static str {
        "為避免電腦發生問題，請立即關閉應用程式以釋放記憶體。如果應用程式速度緩慢或沒有回應，請在下方選取該應用程式並選擇 [結束工作]，以強制關閉該應用程式。"
    }
    pub fn no_apps() -> &'static str {
        "沒有正在執行的應用程式。請考慮重新啟動您的電腦，以釋放剩餘處理序中的記憶體。"
    }
    pub fn running_apps(count: usize) -> String {
        format!("執行中的應用程式 ({count})")
    }
}

pub mod file_users {
    pub fn interrupted() -> &'static str {
        "背景查詢中斷"
    }
    pub fn timed_out() -> &'static str {
        "Windows 查詢逾時"
    }
}
