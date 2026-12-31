//! Performance page, history graphs, per-program graphs, low-memory window, charts.

/// Space between a name and its value.
pub fn gap() -> &'static str {
    "  "
}

/// Column widths: English labels are longer.
pub mod width {
    pub fn fact_label() -> f32 {
        170.
    }
    pub fn specs_column() -> f32 {
        280.
    }
    pub fn gpu_specs_column() -> f32 {
        340.
    }
    pub fn net_specs_column() -> f32 {
        430.
    }
    pub fn net_table_label() -> f32 {
        260.
    }
    pub fn chart_card() -> f32 {
        200.
    }
    /// Command buttons become icons when the performance page is narrower than this.
    pub fn icon_only_below() -> f32 {
        760.
    }
}

pub mod device {
    pub fn memory() -> &'static str {
        "Memory"
    }
    pub fn battery() -> &'static str {
        "Battery"
    }
    pub fn disk() -> &'static str {
        "Disk"
    }
    pub fn network() -> &'static str {
        "Network"
    }
}

pub mod engine {
    pub fn video_decode() -> &'static str {
        "Video decode"
    }
    pub fn video_encode() -> &'static str {
        "Video encode"
    }
    pub fn video_processing() -> &'static str {
        "Video processing"
    }
    pub fn scene_assembly() -> &'static str {
        "Scene assembly"
    }
    pub fn legacy_overlay() -> &'static str {
        "Legacy overlay"
    }
    pub fn crypto() -> &'static str {
        "Crypto"
    }
    pub fn compute() -> &'static str {
        "Compute"
    }
    pub fn copy() -> &'static str {
        "Copy"
    }
    pub fn media() -> &'static str {
        "Media"
    }
}

pub mod label {
    pub fn usage() -> &'static str {
        "Utilization"
    }
    pub fn speed() -> &'static str {
        "Speed"
    }
    pub fn power() -> &'static str {
        "Power"
    }
    pub fn package_power() -> &'static str {
        "Package power"
    }
    pub fn performance_limit() -> &'static str {
        "Performance limit"
    }
    pub fn processes() -> &'static str {
        "Processes"
    }
    pub fn threads() -> &'static str {
        "Threads"
    }
    pub fn handles() -> &'static str {
        "Handles"
    }
    pub fn uptime() -> &'static str {
        "Uptime"
    }
    pub fn base_speed() -> &'static str {
        "Base speed"
    }
    pub fn sockets() -> &'static str {
        "Sockets"
    }
    pub fn cores() -> &'static str {
        "Cores"
    }
    pub fn logical_processors() -> &'static str {
        "Logical processors"
    }
    pub fn virtualization() -> &'static str {
        "Virtualization"
    }
    pub fn hyper_v() -> &'static str {
        "Hyper-V support"
    }
    pub fn parked_cores() -> &'static str {
        "Parked cores"
    }
    pub fn virtual_machine() -> &'static str {
        "Virtual machine"
    }
    pub fn virtual_processors() -> &'static str {
        "Virtual processors"
    }
    pub fn l1_cache() -> &'static str {
        "L1 cache"
    }
    pub fn l2_cache() -> &'static str {
        "L2 cache"
    }
    pub fn l3_cache() -> &'static str {
        "L3 cache"
    }
    pub fn kernel_time() -> &'static str {
        "Kernel time"
    }
    pub fn in_use() -> &'static str {
        "In use"
    }
    pub fn modified() -> &'static str {
        "Modified"
    }
    pub fn standby() -> &'static str {
        "Standby"
    }
    pub fn free() -> &'static str {
        "Free"
    }
    pub fn available() -> &'static str {
        "Available"
    }
    pub fn hardware_reserved() -> &'static str {
        "Hardware reserved"
    }
    pub fn compressed() -> &'static str {
        "Compressed"
    }
    pub fn compression_saved() -> &'static str {
        "Saved by compression"
    }
    pub fn committed() -> &'static str {
        "Committed"
    }
    pub fn cached() -> &'static str {
        "Cached"
    }
    pub fn paged_pool() -> &'static str {
        "Paged pool"
    }
    pub fn nonpaged_pool() -> &'static str {
        "Non-paged pool"
    }
    pub fn slots_used() -> &'static str {
        "Slots used"
    }
    pub fn form_factor() -> &'static str {
        "Form factor"
    }
    pub fn maximum_memory() -> &'static str {
        "Maximum memory"
    }
    pub fn charge_level() -> &'static str {
        "Charge"
    }
    pub fn time_remaining() -> &'static str {
        "Time remaining"
    }
    pub fn power_flow() -> &'static str {
        "Charge rate"
    }
    pub fn design_capacity() -> &'static str {
        "Design capacity"
    }
    pub fn full_capacity() -> &'static str {
        "Full charge capacity"
    }
    pub fn cycle_count() -> &'static str {
        "Cycle count"
    }
    pub fn status() -> &'static str {
        "Status"
    }
    pub fn charge() -> &'static str {
        "Charging"
    }
    pub fn discharge() -> &'static str {
        "Discharging"
    }
    pub fn active_time() -> &'static str {
        "Active time"
    }
    pub fn response_time() -> &'static str {
        "Average response time"
    }
    pub fn read() -> &'static str {
        "Read"
    }
    pub fn write() -> &'static str {
        "Write"
    }
    pub fn read_speed() -> &'static str {
        "Read speed"
    }
    pub fn write_speed() -> &'static str {
        "Write speed"
    }
    pub fn temperature() -> &'static str {
        "Temperature"
    }
    pub fn capacity() -> &'static str {
        "Capacity"
    }
    pub fn formatted() -> &'static str {
        "Formatted"
    }
    pub fn system_disk() -> &'static str {
        "System disk"
    }
    pub fn page_file() -> &'static str {
        "Page file"
    }
    pub fn kind() -> &'static str {
        "Type"
    }
    pub fn free_space() -> &'static str {
        "Free space"
    }
    pub fn receive() -> &'static str {
        "Receive"
    }
    pub fn send() -> &'static str {
        "Send"
    }
    pub fn adapter_name() -> &'static str {
        "Adapter name"
    }
    pub fn connection_type() -> &'static str {
        "Connection type"
    }
    pub fn domain_name() -> &'static str {
        "Domain name"
    }
    pub fn device_name() -> &'static str {
        "Device name"
    }
    pub fn provider() -> &'static str {
        "Service provider"
    }
    pub fn dns_name() -> &'static str {
        "DNS name"
    }
    pub fn ipv4() -> &'static str {
        "IPv4 address"
    }
    pub fn ipv6() -> &'static str {
        "IPv6 address"
    }
    pub fn signal() -> &'static str {
        "Signal strength"
    }
    pub fn dedicated_memory() -> &'static str {
        "Dedicated memory"
    }
    pub fn shared_memory() -> &'static str {
        "Shared memory"
    }
    pub fn dedicated_usage() -> &'static str {
        "Dedicated memory usage"
    }
    pub fn shared_usage() -> &'static str {
        "Shared memory usage"
    }
    pub fn used() -> &'static str {
        "Used"
    }
    pub fn driver_version() -> &'static str {
        "Driver version"
    }
    pub fn driver_date() -> &'static str {
        "Driver date"
    }
    pub fn directx_version() -> &'static str {
        "DirectX version"
    }
    pub fn location() -> &'static str {
        "Physical location"
    }
    pub fn reserved_memory() -> &'static str {
        "Hardware reserved memory"
    }
}

pub mod hint {
    pub fn power() -> &'static str {
        "Power the whole processor is using now (watts)"
    }
    pub fn performance_limit() -> &'static str {
        "How far above or below base speed Windows lets the processor run; under 100% means it's throttled"
    }
}

pub mod value {
    pub fn per_second(amount: &str) -> String {
        format!("{amount}/s")
    }
    pub fn watt_hours(value: f64) -> String {
        format!("{value:.1} Wh")
    }
    pub fn milliseconds(value: f64) -> String {
        format!("{value:.1} ms")
    }
    pub fn enabled() -> &'static str {
        "Enabled"
    }
    pub fn disabled() -> &'static str {
        "Disabled"
    }
    pub fn yes() -> &'static str {
        "Yes"
    }
    pub fn no() -> &'static str {
        "No"
    }
    pub fn connected() -> &'static str {
        "Connected"
    }
    pub fn not_connected() -> &'static str {
        "Not connected"
    }
    pub fn asleep() -> &'static str {
        "Asleep"
    }
    /// 休眠中的顯示卡：`celsius` 是休眠前最後一次查到的。
    pub fn asleep_at(celsius: &str) -> String {
        format!("{celsius} (asleep)")
    }
    pub fn parked() -> &'static str {
        "Parked"
    }
    pub fn plugged_charging() -> &'static str {
        "Plugged in, charging"
    }
    pub fn plugged_in() -> &'static str {
        "Plugged in"
    }
    pub fn on_battery() -> &'static str {
        "On battery"
    }
    pub fn charging(watts: &str) -> String {
        format!("Charging {watts}")
    }
    pub fn discharging(watts: &str) -> String {
        format!("Discharging {watts}")
    }
    pub fn card_charging(watts: &str) -> String {
        format!("+{watts}")
    }
    pub fn card_discharging(watts: &str) -> String {
        format!("-{watts}")
    }
    pub fn remaining(hours: u32, minutes: u32) -> String {
        format!("{hours} hr {minutes} min left")
    }
    pub fn card_remaining(hours: u32, minutes: u32) -> String {
        format!("{hours}:{minutes:02} left")
    }
    pub fn node(node: u16) -> String {
        format!("Node {node}")
    }
    pub fn slot(slot: usize, size: &str, mts: impl std::fmt::Display) -> String {
        format!("Slot {slot}: {size}, {mts} MT/s")
    }
    pub fn slot_empty(slot: usize) -> String {
        format!("Slot {slot}: empty")
    }
    pub fn slots_total(used: impl std::fmt::Display, total: impl std::fmt::Display) -> String {
        format!("{used} of {total}")
    }
    pub fn linked(model: &str, link: impl std::fmt::Display) -> String {
        format!("{model} (link {link})")
    }
    pub fn video_memory(amount: &str) -> String {
        format!("GPU memory {amount}")
    }
    pub fn shared_memory(amount: &str) -> String {
        format!("Shared {amount}")
    }
    pub fn read_write(read: &str, write: &str) -> String {
        format!("R {read}  W {write} MB/s")
    }
    pub fn volume_locked(letter: &str) -> String {
        format!("{letter} Locked")
    }
    pub fn volume_space(letter: &str, free: &str, total: &str) -> String {
        format!("{letter} {free} free of {total}")
    }
}

pub mod chart {
    pub fn minute() -> &'static str {
        "60 seconds"
    }
    pub fn half_hour() -> &'static str {
        "30 minutes (click to see that moment)"
    }
    pub fn usage_percent() -> &'static str {
        "% Utilization"
    }
    pub fn numa_usage() -> &'static str {
        "% Utilization per NUMA node"
    }
    pub fn logical_usage(count: usize, scrolls: bool) -> String {
        let more = if scrolls {
            " (scroll down for more)"
        } else {
            ""
        };
        let processors = if count == 1 {
            "logical processor"
        } else {
            "logical processors"
        };
        format!("% Utilization of {count} {processors}{more}")
    }
    pub fn no_power() -> &'static str {
        "Power use can't be read on this PC"
    }
    pub fn memory_usage() -> &'static str {
        "Memory usage"
    }
    pub fn composition() -> &'static str {
        "Memory composition"
    }
    pub fn charge_rate() -> &'static str {
        "Charge rate (watts)"
    }
    pub fn throughput() -> &'static str {
        "Throughput"
    }
    pub fn transfer_rate() -> &'static str {
        "Disk transfer rate"
    }
    pub fn per_cpu() -> &'static str {
        "Per CPU"
    }
    pub fn more_alerts(count: usize) -> String {
        format!("{count} more (see Past alerts)")
    }
}

pub mod menu {
    pub fn chart_overall() -> &'static str {
        "Change graph to: Overall utilization"
    }
    pub fn chart_logical() -> &'static str {
        "Change graph to: Logical processors"
    }
    pub fn chart_numa() -> &'static str {
        "Change graph to: NUMA nodes"
    }
    pub fn kernel_times() -> &'static str {
        "Show kernel times"
    }
    pub fn single_engine() -> &'static str {
        "Change graph to: Single engine"
    }
    pub fn multiple_engines() -> &'static str {
        "Change graph to: Multiple engines"
    }
    pub fn view_device(name: &str) -> String {
        format!("View: {name}")
    }
    pub fn network_details() -> &'static str {
        "View network details"
    }
    pub fn graph_summary() -> &'static str {
        "Graph summary view"
    }
    pub fn mini_view() -> &'static str {
        "Mini view"
    }
    pub fn copy() -> &'static str {
        "Copy"
    }
    pub fn show_hidden() -> &'static str {
        "Show hidden devices"
    }
    pub fn hide() -> &'static str {
        "Hide"
    }
    pub fn move_up() -> &'static str {
        "Move up"
    }
    pub fn move_down() -> &'static str {
        "Move down"
    }
    pub fn show_graphs() -> &'static str {
        "Show graphs"
    }
    pub fn hide_graphs() -> &'static str {
        "Hide graphs"
    }
    pub fn summary_view() -> &'static str {
        "Summary view"
    }
    pub fn view() -> &'static str {
        "View"
    }
    pub fn run_new_task() -> &'static str {
        "Run new task"
    }
    pub fn resource_monitor() -> &'static str {
        "Resource Monitor"
    }
    pub fn network_details_button() -> &'static str {
        "Network details"
    }
}

pub mod picked {
    pub fn busiest(ago: &str) -> String {
        format!("Busiest programs, {ago}")
    }
    pub fn no_data() -> &'static str {
        "No data for that moment (over 30 minutes ago, or the PC was asleep or updates were paused)"
    }
    pub fn unreadable(dash: &str) -> String {
        format!("{dash} (per-program numbers weren't readable then)")
    }
    pub fn top_disk() -> &'static str {
        "Most disk activity (all disks)"
    }
    pub fn no_disk_then() -> &'static str {
        "No program was reading or writing disks then."
    }
    pub fn top_network() -> &'static str {
        "Most network activity (all adapters)"
    }
    pub fn no_network_then() -> &'static str {
        "No program was using the network then."
    }
    pub fn top_gpu() -> &'static str {
        "Busiest on GPU"
    }
    pub fn no_gpu_then() -> &'static str {
        "No program was using the GPU then."
    }
}

pub mod net {
    pub fn title() -> &'static str {
        "Network details"
    }
    pub fn close() -> &'static str {
        "Close"
    }
    pub fn property() -> &'static str {
        "Property"
    }
    pub fn utilization() -> &'static str {
        "Network utilization"
    }
    pub fn link_speed() -> &'static str {
        "Link speed"
    }
    pub fn state() -> &'static str {
        "State"
    }
    pub fn sent_throughput() -> &'static str {
        "Bytes sent throughput"
    }
    pub fn received_throughput() -> &'static str {
        "Bytes received throughput"
    }
    pub fn total_throughput() -> &'static str {
        "Bytes throughput"
    }
    pub fn bytes_sent() -> &'static str {
        "Bytes sent"
    }
    pub fn bytes_received() -> &'static str {
        "Bytes received"
    }
    pub fn bytes_total() -> &'static str {
        "Bytes"
    }
    pub fn sent_per_interval() -> &'static str {
        "Bytes sent per interval"
    }
    pub fn received_per_interval() -> &'static str {
        "Bytes received per interval"
    }
    pub fn total_per_interval() -> &'static str {
        "Bytes per interval"
    }
    pub fn unicast_sent() -> &'static str {
        "Unicasts sent"
    }
    pub fn unicast_sent_per_interval() -> &'static str {
        "Unicasts sent per interval"
    }
    pub fn unicast_received() -> &'static str {
        "Unicasts received"
    }
    pub fn unicast_received_per_interval() -> &'static str {
        "Unicasts received per interval"
    }
    pub fn unicast_total() -> &'static str {
        "Unicasts"
    }
    pub fn unicast_total_per_interval() -> &'static str {
        "Unicasts per interval"
    }
    pub fn non_unicast_sent() -> &'static str {
        "Non-unicasts sent"
    }
    pub fn non_unicast_sent_per_interval() -> &'static str {
        "Non-unicasts sent per interval"
    }
    pub fn non_unicast_received() -> &'static str {
        "Non-unicasts received"
    }
    pub fn non_unicast_received_per_interval() -> &'static str {
        "Non-unicasts received per interval"
    }
    pub fn non_unicast_total() -> &'static str {
        "Non-unicasts"
    }
    pub fn non_unicast_total_per_interval() -> &'static str {
        "Non-unicasts per interval"
    }
}

pub mod long {
    pub fn cpu_note() -> &'static str {
        "% Overall utilization"
    }
    pub fn disk_note() -> &'static str {
        "Read and write speed of all disks together (history isn't per disk)"
    }
    pub fn network_note() -> &'static str {
        "All adapters together (history isn't per adapter)"
    }
    pub fn gpu_note() -> &'static str {
        "% Utilization of the busiest GPU (history isn't per GPU)"
    }
    pub fn battery_note() -> &'static str {
        "Multi-day history doesn't record the battery; see 60 seconds or 30 minutes."
    }
    pub fn npu_note() -> &'static str {
        "Multi-day history doesn't record the NPU; see 60 seconds or 30 minutes."
    }
    pub fn past(range: &str) -> String {
        format!("Last {range}")
    }
    pub fn loading() -> &'static str {
        "Loading history…"
    }
    pub fn damaged() -> &'static str {
        "Some old history is damaged and can't be read; the rest is shown."
    }
    pub fn none_yet() -> &'static str {
        "No multi-day history yet. While TM is open it records once a minute and keeps 30 days, starting now."
    }
    pub fn empty_range(first: &str) -> String {
        format!("No records in this period (history starts {first}).")
    }
    pub fn click_hint(from: &str) -> String {
        format!("{from} (click to see that moment)")
    }
    pub fn now() -> &'static str {
        "Now"
    }
    pub fn since_hint(first: &str) -> String {
        format!(
            "History starts {first}; shaded areas mean the PC was asleep; point at a gap to see why."
        )
    }
    pub fn range(start: &str, end: &str) -> String {
        format!("{start} – {end}")
    }
    pub fn gap_asleep() -> &'static str {
        "The PC was asleep then."
    }
    pub fn gap_off() -> &'static str {
        "The PC was off then."
    }
    pub fn gap_paused() -> &'static str {
        "Recording was paused then."
    }
    pub fn gap_closed() -> &'static str {
        "TM wasn't running then."
    }
    pub fn gap_unknown() -> &'static str {
        "No records for that time."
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
            "CPU {cpu}  Memory {memory}  Disk read {read} write {write}  Network receive {received} send {sent}  GPU {gpu}"
        )
    }
    pub fn no_disk_in_range() -> &'static str {
        "No program was reading or writing disks then."
    }
    pub fn no_network_in_range() -> &'static str {
        "No program was using the network then."
    }
    pub fn no_gpu_in_range() -> &'static str {
        "No program was using the GPU then."
    }
    pub fn top_cpu() -> &'static str {
        "Highest CPU"
    }
    pub fn top_memory() -> &'static str {
        "Most memory"
    }
    pub fn covered(minutes: u64) -> String {
        let unit = if minutes == 1 { "minute" } else { "minutes" };
        format!(
            "About {minutes} {unit} of records; values are averages, and a program outside the top few counts as 0."
        )
    }
    pub fn export() -> &'static str {
        "Export"
    }
    pub fn clear() -> &'static str {
        "Clear"
    }
    pub fn not_recorded() -> &'static str {
        "Not recorded"
    }
}

pub mod csv {
    pub fn file_name() -> &'static str {
        "History"
    }
    pub fn start() -> &'static str {
        "Start time"
    }
    pub fn end() -> &'static str {
        "End time"
    }
    pub fn item() -> &'static str {
        "Item"
    }
    pub fn program() -> &'static str {
        "Program"
    }
    pub fn value() -> &'static str {
        "Value"
    }
    pub fn whole_pc() -> &'static str {
        "Whole PC"
    }
    pub fn unreadable() -> &'static str {
        "Can't read"
    }
    pub fn disk_read() -> &'static str {
        "Disk read"
    }
    pub fn disk_write() -> &'static str {
        "Disk write"
    }
    pub fn network_receive() -> &'static str {
        "Network receive"
    }
    pub fn network_send() -> &'static str {
        "Network send"
    }
    pub fn disk_io() -> &'static str {
        "Disk read/write"
    }
    pub fn network_io() -> &'static str {
        "Network send/receive"
    }
}

pub mod curve {
    pub fn gone() -> &'static str {
        "This process is gone"
    }
    pub fn ended() -> &'static str {
        "This program has ended."
    }
    pub fn no_path() -> &'static str {
        "The program's path can't be read: only this run is recorded, and it can't be pinned."
    }
    pub fn not_running() -> &'static str {
        "Not running now; recording continues when it starts again."
    }
    pub fn total(processes: u32) -> String {
        if processes == 1 {
            "1 process".to_owned()
        } else {
            format!("{processes} processes combined")
        }
    }
    pub fn title(name: &str) -> String {
        format!("{name} graphs")
    }
    pub fn pin() -> &'static str {
        "Pin"
    }
    pub fn unpin() -> &'static str {
        "Unpin"
    }
    pub fn close() -> &'static str {
        "Close"
    }
    pub fn recent(seconds: u64) -> String {
        match seconds {
            0..60 => format!("Last {seconds} sec"),
            _ => format!("Last {} min {:02} sec", seconds / 60, seconds % 60),
        }
    }
}

pub mod low_memory {
    pub fn end_task() -> &'static str {
        "End task"
    }
    pub fn end_one_title(name: &str) -> String {
        format!("Do you want to end {name}?")
    }
    pub fn end_one_body(name: &str) -> String {
        format!(
            "{name} will be forced to close immediately and any unsaved work in this app may be lost. Before continuing, consider saving your work where possible."
        )
    }
    pub fn end_many_title(count: usize) -> String {
        let tasks = if count == 1 { "task" } else { "tasks" };
        format!("Do you want to end the {count} selected {tasks}?")
    }
    pub fn end_many_body() -> &'static str {
        "These apps will be forced to close immediately and any unsaved work in these apps may be lost. Before continuing, consider saving your work where possible."
    }
    pub fn relieved_title() -> &'static str {
        "Your PC is no longer low on memory"
    }
    pub fn relieved_note() -> &'static str {
        "You can close this window, or keep closing apps to free more memory. Selecting an app below and choosing End task will force it to close."
    }
    pub fn title() -> &'static str {
        "Your PC is low on memory"
    }
    pub fn note() -> &'static str {
        "To prevent problems, close apps now to free memory. If an app is slow or not responding, select it below and choose End task to force it to close."
    }
    pub fn no_apps() -> &'static str {
        "No apps are running. Consider restarting your PC to free memory used by the remaining processes."
    }
    pub fn running_apps(count: usize) -> String {
        format!("Running apps ({count})")
    }
}

pub mod file_users {
    pub fn interrupted() -> &'static str {
        "The background query stopped"
    }
    pub fn timed_out() -> &'static str {
        "The Windows query timed out"
    }
}
