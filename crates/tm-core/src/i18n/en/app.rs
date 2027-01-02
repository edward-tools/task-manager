//! app

pub mod cli {
    pub fn app_name() -> &'static str {
        "Task Manager TM"
    }
    pub fn version(version: &str) -> String {
        format!("Task Manager TM {version}")
    }
    pub fn policy_title() -> &'static str {
        "Task Manager TM"
    }
    pub fn policy_body() -> &'static str {
        "Task Manager has been disabled by your administrator."
    }
    pub fn usage() -> &'static str {
        "Command-line options:\n/startup    Open the Startup apps page\n/lowmemory    Open the compact window for low memory\n/memorypressure    Same as above\n/disablexaml    Accepted, has no effect\n--lang zh|en    Use this language for this run (not saved)\n--version    Print the version on the command line\n/?    Show this help"
    }
}

pub mod shell {
    pub fn hotkey_taken() -> &'static str {
        "Another program is already using this shortcut. Pick a different one."
    }
    pub fn hotkey_refused(code: u32) -> String {
        format!("Windows didn't accept this shortcut (error {code}).")
    }
}

pub mod page {
    pub fn processes() -> &'static str {
        "Processes"
    }
    pub fn performance() -> &'static str {
        "Performance"
    }
    pub fn app_history() -> &'static str {
        "App history"
    }
    pub fn startup() -> &'static str {
        "Startup apps"
    }
    pub fn users() -> &'static str {
        "Users"
    }
    pub fn details() -> &'static str {
        "Details"
    }
    pub fn services() -> &'static str {
        "Services"
    }
    pub fn connections() -> &'static str {
        "Connections"
    }
    pub fn local_ai() -> &'static str {
        "Local AI"
    }
    pub fn settings() -> &'static str {
        "Settings"
    }
}

pub mod main {
    pub fn window_title() -> &'static str {
        "Task Manager TM"
    }
    pub fn power_item() -> &'static str {
        "What's keeping the PC awake"
    }
    pub fn cancel() -> &'static str {
        "Cancel"
    }
    pub fn settings_unreadable(error: &str) -> String {
        format!("Couldn't read the settings file, so nothing will be saved this time: {error}")
    }
    pub fn two_notices(first: &str, second: &str) -> String {
        format!("{first}  {second}")
    }
    pub fn search_placeholder() -> &'static str {
        "Type a name, publisher, or PID to search"
    }
    pub fn nobody_using() -> &'static str {
        "Nothing is using it."
    }
    pub fn file_user_ended() -> &'static str {
        "Ended"
    }
    pub fn file_user_unverified() -> &'static str {
        "Identity can't be verified"
    }
    pub fn name_pid(name: &str, pid: u32) -> String {
        format!("{name} (PID {pid})")
    }
    pub fn file_users(lines: &str) -> String {
        format!("Processes using it:\n{lines}")
    }
    pub fn lookup_failed(why: &str) -> String {
        format!("Couldn't find out: {why}")
    }
    pub fn file_users_title() -> &'static str {
        "Who's using this file"
    }
    pub fn ok() -> &'static str {
        "OK"
    }
    pub fn cpu_record_failed(error: &str) -> String {
        format!("Couldn't save the CPU time record: {error}")
    }
    pub fn settings_save_failed(error: &str) -> String {
        format!("Couldn't save settings: {error}")
    }
    pub fn expand_all() -> &'static str {
        "Expand all"
    }
    pub fn collapse_all() -> &'static str {
        "Collapse all"
    }
    pub fn group_by_image() -> &'static str {
        "Group by file name"
    }
    pub fn group_by_type() -> &'static str {
        "Group by type"
    }
    pub fn tree_view() -> &'static str {
        "Tree view"
    }
    pub fn move_left() -> &'static str {
        "Move left"
    }
    pub fn move_right() -> &'static str {
        "Move right"
    }
    pub fn hide_column() -> &'static str {
        "Hide column"
    }
    pub fn percent() -> &'static str {
        "Percentages"
    }
    pub fn values() -> &'static str {
        "Values"
    }
    pub fn full_command_line() -> &'static str {
        "Full command line"
    }
    pub fn copy() -> &'static str {
        "Copy"
    }
    pub fn close() -> &'static str {
        "Close"
    }
    pub fn file_reading(path: &str) -> String {
        format!("{path}\n\nReading…")
    }
    pub fn query() -> &'static str {
        "Check"
    }
    pub fn frozen() -> &'static str {
        "Paused (release Ctrl to resume)"
    }
    pub fn admin_held() -> &'static str {
        "Administrator rights are active"
    }
    pub fn admin_release() -> &'static str {
        "Release now"
    }
}

pub mod actions {
    pub fn failed_end() -> &'static str {
        "Couldn't end the process"
    }
    pub fn failed_restart() -> &'static str {
        "Couldn't restart"
    }
    pub fn failed_window() -> &'static str {
        "Couldn't switch windows"
    }
    pub fn failed_priority() -> &'static str {
        "Couldn't change the priority"
    }
    pub fn failed_affinity() -> &'static str {
        "Couldn't set affinity"
    }
    pub fn failed_efficiency() -> &'static str {
        "Couldn't set Efficiency mode"
    }
    pub fn failed_uac() -> &'static str {
        "Couldn't change UAC virtualization"
    }
    pub fn failed_debug() -> &'static str {
        "Couldn't debug"
    }
    pub fn failed_run() -> &'static str {
        "Couldn't run it"
    }
    pub fn failed_location() -> &'static str {
        "Couldn't open the file location"
    }
    pub fn failed_properties() -> &'static str {
        "Couldn't open Properties"
    }
    pub fn failed_search() -> &'static str {
        "Couldn't search online"
    }
    pub fn failed_open_app() -> &'static str {
        "Couldn't open the app"
    }
    pub fn failed_open() -> &'static str {
        "Couldn't open it"
    }
    pub fn failed_relaunch() -> &'static str {
        "Couldn't reopen as administrator"
    }
    pub fn failed_service_start() -> &'static str {
        "Couldn't start the service"
    }
    pub fn failed_service_stop() -> &'static str {
        "Couldn't stop the service"
    }
    pub fn failed_service_restart() -> &'static str {
        "Couldn't restart the service"
    }
    pub fn failed_startup() -> &'static str {
        "Couldn't change the startup item"
    }
    pub fn failed_disconnect() -> &'static str {
        "Couldn't disconnect"
    }
    pub fn failed_logoff() -> &'static str {
        "Couldn't sign out"
    }
    pub fn failed_message() -> &'static str {
        "Couldn't send the message"
    }
    pub fn failed_connect() -> &'static str {
        "Couldn't connect"
    }
    pub fn failed_elevated_data() -> &'static str {
        "Couldn't read the data that needs permission"
    }
    pub fn failed_delete_history() -> &'static str {
        "Couldn't delete the usage history"
    }
    pub fn failed_export() -> &'static str {
        "Export failed"
    }
    pub fn confirm_end_one(name: &str) -> String {
        format!("Do you want to end \"{name}\"?")
    }
    pub fn confirm_end_many(count: usize) -> String {
        if count == 1 {
            "Do you want to end this process?".to_owned()
        } else {
            format!("Do you want to end these {count} processes?")
        }
    }
    pub fn unsaved_lost() -> &'static str {
        "Unsaved data will be lost."
    }
    pub fn end_task() -> &'static str {
        "End task"
    }
    pub fn failed_with(what: &str, why: &str) -> String {
        format!("{what}: {why}")
    }
    pub fn reopen_as_admin() -> &'static str {
        ". You can use \"Run as administrator\" at the bottom left to reopen."
    }
    pub fn settings_opened() -> &'static str {
        "This item is changed in Windows Settings. It has been opened for you."
    }
    pub fn efficiency_mode() -> &'static str {
        "Efficiency mode"
    }
    pub fn keep_efficient() -> &'static str {
        "Always use Efficiency mode in background"
    }
    pub fn end_failed(why: &str) -> String {
        format!("Couldn't end the process: {why}")
    }
    pub fn tree_members(body: &str, count: usize) -> String {
        let processes = if count == 1 { "process" } else { "processes" };
        format!("{body}\n\n{count} {processes} will end:")
    }
    pub fn indent() -> &'static str {
        "  "
    }
    pub fn member(indent: &str, name: &str, pid: u32) -> String {
        format!("\n{indent}{name} (PID {pid})")
    }
    pub fn open_location() -> &'static str {
        "Open file location"
    }
    pub fn open_in_file_manager() -> &'static str {
        "Open folder in File Manager FM"
    }
    pub fn failed_file_manager() -> &'static str {
        "Couldn't open File Manager FM"
    }
    pub fn file_manager_missing() -> &'static str {
        "File Manager FM 1.6.0 or later wasn't found"
    }
    pub fn process_gone() -> &'static str {
        "That program has already exited"
    }
    pub fn search_online() -> &'static str {
        "Search online"
    }
    pub fn properties() -> &'static str {
        "Properties"
    }
    pub fn copy_menu() -> &'static str {
        "Copy ▸"
    }
    pub fn show_command_line() -> &'static str {
        "View full command line"
    }
    pub fn name() -> &'static str {
        "Name"
    }
    pub fn path() -> &'static str {
        "Path"
    }
    pub fn command_line() -> &'static str {
        "Command line"
    }
    pub fn whole_row() -> &'static str {
        "Whole row"
    }
    pub fn secrets_note() -> &'static str {
        "Command lines may contain passwords or keys. Check before you paste them to someone."
    }
    pub fn collapse() -> &'static str {
        "Collapse"
    }
    pub fn expand() -> &'static str {
        "Expand"
    }
    pub fn stop() -> &'static str {
        "Stop"
    }
    pub fn open_services() -> &'static str {
        "Open Services"
    }
    pub fn switch_to() -> &'static str {
        "Switch to"
    }
    pub fn bring_to_front() -> &'static str {
        "Bring to front"
    }
    pub fn minimize() -> &'static str {
        "Minimize"
    }
    pub fn maximize() -> &'static str {
        "Maximize"
    }
    pub fn debug() -> &'static str {
        "Debug"
    }
    pub fn create_dump() -> &'static str {
        "Create memory dump file"
    }
    pub fn create_kernel_dump() -> &'static str {
        "Create live kernel memory dump file"
    }
    pub fn restart() -> &'static str {
        "Restart"
    }
    pub fn memory_as_percent() -> &'static str {
        "Resource values: memory as percentages"
    }
    pub fn memory_as_value() -> &'static str {
        "Resource values: memory as values"
    }
    pub fn disk_as_percent() -> &'static str {
        "Resource values: disk as percentages"
    }
    pub fn disk_as_value() -> &'static str {
        "Resource values: disk as values"
    }
    pub fn network_as_percent() -> &'static str {
        "Resource values: network as percentages"
    }
    pub fn network_as_value() -> &'static str {
        "Resource values: network as values"
    }
    pub fn feedback() -> &'static str {
        "Provide feedback"
    }
    pub fn go_to_details() -> &'static str {
        "Go to details"
    }
    pub fn show_curve() -> &'static str {
        "View this program's graph"
    }
    pub fn origin() -> &'static str {
        "How was this started"
    }
    pub fn end_tree() -> &'static str {
        "End process tree"
    }
    pub fn set_priority() -> &'static str {
        "Set priority"
    }
    pub fn set_affinity() -> &'static str {
        "Set affinity"
    }
    pub fn wait_chain() -> &'static str {
        "Analyze wait chain"
    }
    pub fn uac() -> &'static str {
        "UAC virtualization"
    }
    pub fn go_to_services() -> &'static str {
        "Go to services"
    }
    pub fn enable() -> &'static str {
        "Enable"
    }
    pub fn disable() -> &'static str {
        "Disable"
    }
    pub fn connect() -> &'static str {
        "Connect"
    }
    pub fn disconnect() -> &'static str {
        "Disconnect"
    }
    pub fn sign_off() -> &'static str {
        "Sign out"
    }
    pub fn send_message() -> &'static str {
        "Send message"
    }
    pub fn switch_user() -> &'static str {
        "Switch user"
    }
    pub fn manage_users() -> &'static str {
        "Manage user accounts"
    }
    pub fn start() -> &'static str {
        "Start"
    }
    pub fn recent_stops() -> &'static str {
        "Recent stops and crashes"
    }
    pub fn open_app() -> &'static str {
        "Open app"
    }
    pub fn service_process_gone() -> &'static str {
        "This service's process is no longer running"
    }
}

pub mod lists {
    pub fn with_container(name: &str, container: &str) -> String {
        format!("{name} ({container})")
    }
    pub fn table_failed() -> &'static str {
        "Couldn't read the TCP/UDP tables"
    }
    pub fn no_connections() -> &'static str {
        "No connections right now"
    }
    pub fn partial_tables() -> &'static str {
        "Couldn't read part of the connection tables or process list"
    }
    pub fn name() -> &'static str {
        "Name"
    }
    pub fn cpu_time() -> &'static str {
        "CPU time"
    }
    pub fn network() -> &'static str {
        "Network"
    }
    pub fn metered() -> &'static str {
        "Metered network"
    }
    pub fn non_metered() -> &'static str {
        "Non-metered network"
    }
    pub fn notifications() -> &'static str {
        "Notifications"
    }
    pub fn download() -> &'static str {
        "Downloads"
    }
    pub fn upload() -> &'static str {
        "Uploads"
    }
    pub fn publisher() -> &'static str {
        "Publisher"
    }
    pub fn signature() -> &'static str {
        "Signature"
    }
    pub fn status() -> &'static str {
        "Status"
    }
    pub fn impact() -> &'static str {
        "Startup impact"
    }
    pub fn kind() -> &'static str {
        "Startup type"
    }
    pub fn startup_disk() -> &'static str {
        "Disk I/O at startup"
    }
    pub fn startup_cpu() -> &'static str {
        "CPU at startup"
    }
    pub fn running() -> &'static str {
        "Running now"
    }
    pub fn disabled_since() -> &'static str {
        "Disabled time"
    }
    pub fn command_line() -> &'static str {
        "Command line"
    }
    pub fn user() -> &'static str {
        "User"
    }
    pub fn id() -> &'static str {
        "ID"
    }
    pub fn session() -> &'static str {
        "Session"
    }
    pub fn client() -> &'static str {
        "Client name"
    }
    pub fn memory() -> &'static str {
        "Memory"
    }
    pub fn disk() -> &'static str {
        "Disk"
    }
    pub fn gpu_engine() -> &'static str {
        "GPU engine"
    }
    pub fn npu_engine() -> &'static str {
        "NPU engine"
    }
    pub fn description() -> &'static str {
        "Description"
    }
    pub fn group() -> &'static str {
        "Group"
    }
    pub fn process() -> &'static str {
        "Process"
    }
    pub fn protocol() -> &'static str {
        "Protocol"
    }
    pub fn local_address() -> &'static str {
        "Local address"
    }
    pub fn local_port() -> &'static str {
        "Local port"
    }
    pub fn remote_address() -> &'static str {
        "Remote address"
    }
    pub fn remote_port() -> &'static str {
        "Remote port"
    }
    pub fn gpu_memory() -> &'static str {
        "GPU memory"
    }
    pub fn ports() -> &'static str {
        "Ports"
    }
    pub fn tip_cpu_time() -> &'static str {
        "Total processor time used in this period"
    }
    pub fn tip_network() -> &'static str {
        "Total data sent and received in this period"
    }
    pub fn tip_metered() -> &'static str {
        "Data moved over metered connections"
    }
    pub fn tip_non_metered() -> &'static str {
        "Data moved over non-metered connections"
    }
    pub fn tip_notify() -> &'static str {
        "Network data used by notifications"
    }
    pub fn tip_download() -> &'static str {
        "Data downloaded"
    }
    pub fn tip_upload() -> &'static str {
        "Data uploaded"
    }
    pub fn bucket_uninstalled() -> &'static str {
        "Uninstalled processes"
    }
    pub fn bucket_remote() -> &'static str {
        "Remote processes"
    }
    pub fn bucket_system() -> &'static str {
        "System"
    }
    pub fn port_separator() -> &'static str {
        ", "
    }
    pub fn not_measured() -> &'static str {
        "Impact not measured yet. Restart the PC to measure startup impact."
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
    pub fn unknown_owner() -> &'static str {
        "Unknown owner"
    }
    pub fn no_data() -> &'static str {
        "No data available"
    }
    pub fn no_startup() -> &'static str {
        "No startup items to show"
    }
    pub fn network_since(since: &str) -> String {
        format!("Network usage: current user account since {since}. ")
    }
    pub fn fake_data() -> &'static str {
        "This is sample data. "
    }
    pub fn network_failed(why: &str) -> String {
        format!("Couldn't get network usage ({why}). ")
    }
    pub fn cpu_since_windows(since: &str, why: &str) -> String {
        format!(
            "CPU time: from Windows records, current user account since {since}. {why}\nWindows counts the time of programs started by a Store app under that app. "
        )
    }
    pub fn cpu_since_own(since: &str) -> String {
        format!("CPU time: recorded while this program was open, since {since}. ")
    }
    pub fn store_apps_only() -> &'static str {
        "Only Store apps are listed. To see everything, turn on \"Show history for all processes\" in Settings."
    }
    pub fn bios_seconds(s: f32) -> String {
        format!("{s:.1} seconds")
    }
    pub fn startup_incomplete() -> &'static str {
        "  Results incomplete (some registry values could not be read)"
    }
    pub fn impact_unreadable(why: &str) -> String {
        format!("  Couldn't read startup impact: {why}")
    }
    pub fn impact_date(date: &str) -> String {
        format!("  Startup impact measured: {date}")
    }
    pub fn impact_needs_admin() -> &'static str {
        "  Reading startup impact needs administrator permission"
    }
    pub fn bios_note(bios: &str, suffix: &str, impact: &str) -> String {
        format!("Last BIOS time: {bios}{suffix}{impact}")
    }
    pub fn read_impact() -> &'static str {
        "Read startup impact"
    }
    pub fn incomplete() -> &'static str {
        "Results incomplete"
    }
    pub fn card_memory() -> &'static str {
        "Memory"
    }
    pub fn card_system_memory() -> &'static str {
        "System memory"
    }
    pub fn card_unified() -> &'static str {
        "Unified memory"
    }
    pub fn card_shared_with_gpu() -> &'static str {
        "Shared by system and GPU"
    }
    pub fn dedicated_memory(used: &str) -> String {
        format!("Dedicated memory {used}")
    }
    pub fn shared_memory(used: &str) -> String {
        format!("Shared memory {used}")
    }
}

pub mod columns {
    pub fn disk_tip() -> &'static str {
        "The header is the average active time of all physical disks. Row percentages are estimates based on read and write volume and may differ from the built-in Task Manager."
    }
    pub fn name() -> &'static str {
        "Name"
    }
    pub fn memory_private() -> &'static str {
        "Memory (active private working set)"
    }
    pub fn no_external_total() -> &'static str {
        "There's no network total without loopback, so a percentage can't be worked out"
    }
    pub fn short_lived_note() -> &'static str {
        "CPU usage attributed to short-lived processes"
    }
    pub fn compression_note() -> &'static str {
        "Windows system process used for memory compression"
    }
}

pub mod table {
    pub fn sorted(descending: bool) -> String {
        let direction = if descending {
            "descending"
        } else {
            "ascending"
        };
        format!("Sorted {direction}. Click to change the sort order.")
    }
    pub fn verified(text: &str) -> String {
        format!("{text} (signature verified)")
    }
}

pub mod popup {
    pub fn more() -> &'static str {
        "More items"
    }
}

pub mod settings {
    pub fn light() -> &'static str {
        "Light"
    }
    pub fn dark() -> &'static str {
        "Dark"
    }
    pub fn system_theme() -> &'static str {
        "Use system setting"
    }
    pub fn general() -> &'static str {
        "General"
    }
    pub fn start_page() -> &'static str {
        "Default start page"
    }
    pub fn start_page_note() -> &'static str {
        "The page you see first next time"
    }
    pub fn speed() -> &'static str {
        "Real time update speed"
    }
    pub fn speed_note() -> &'static str {
        "Press F5 to refresh now"
    }
    pub fn window_management() -> &'static str {
        "Window management"
    }
    pub fn on_top() -> &'static str {
        "Always on top"
    }
    pub fn on_top_note() -> &'static str {
        "Keep the window above other windows"
    }
    pub fn minimize_on_use() -> &'static str {
        "Minimize on use"
    }
    pub fn minimize_on_use_note() -> &'static str {
        "Minimize when you open another app from here"
    }
    pub fn hide_minimized() -> &'static str {
        "Hide when minimized"
    }
    pub fn hide_minimized_note() -> &'static str {
        "Goes to the system tray, off the taskbar. Click the tray icon to bring it back."
    }
    pub fn tray_hidden_only() -> &'static str {
        "Show the tray icon only when the window is hidden"
    }
    pub fn tray_hidden_only_note() -> &'static str {
        "Off (like the built-in one): the icon shows while the program is open"
    }
    pub fn tray_bar() -> &'static str {
        "Tray icon bar"
    }
    pub fn tray_bar_note() -> &'static str {
        "Which usage the icon draws"
    }
    pub fn mini_window() -> &'static str {
        "Mini view"
    }
    pub fn mini_pinned() -> &'static str {
        "Keep the mini view on top"
    }
    pub fn mini_pinned_note() -> &'static str {
        "Applies to graph summary view too"
    }
    pub fn background() -> &'static str {
        "Background Efficiency mode"
    }
    pub fn battery_only() -> &'static str {
        "Only on battery"
    }
    pub fn battery_only_note() -> &'static str {
        "Nothing happens on AC power, and anything turned on is restored"
    }
    pub fn other() -> &'static str {
        "Other options"
    }
    pub fn full_name() -> &'static str {
        "Show full account name"
    }
    pub fn full_name_note() -> &'static str {
        "On the Users page"
    }
    pub fn all_history() -> &'static str {
        "Show history for all processes"
    }
    pub fn all_history_note() -> &'static str {
        "On the App history page. By default only Store apps are listed."
    }
    pub fn ask_efficiency() -> &'static str {
        "Ask me before applying Efficiency mode"
    }
    pub fn confirm_end() -> &'static str {
        "Confirm before ending"
    }
    pub fn confirm_end_note() -> &'static str {
        "Ask before ending a task. When off, only risky ones are asked."
    }
    pub fn appearance() -> &'static str {
        "Appearance"
    }
    pub fn theme() -> &'static str {
        "App theme"
    }
    pub fn language() -> &'static str {
        "Language"
    }
    pub fn language_note() -> &'static str {
        "Takes effect right away. Other open Task Manager TM windows change after you reopen them."
    }
    pub fn language_system() -> &'static str {
        "Same as Windows"
    }
    pub fn reset_section() -> &'static str {
        "Reset settings"
    }
    pub fn reset_title() -> &'static str {
        "Reset all settings to default"
    }
    pub fn reset_note() -> &'static str {
        "Columns, sorting, theme, and other options"
    }
    pub fn reset_button() -> &'static str {
        "Reset settings"
    }
    pub fn reset_ask() -> &'static str {
        "Do you want to reset all settings to default?"
    }
    pub fn ok() -> &'static str {
        "OK"
    }
    pub fn hotkey_retry(problem: &str) -> String {
        format!("{problem} Press another, or Esc to cancel.")
    }
    pub fn hotkey_listening() -> &'static str {
        "Press a key combination (with Ctrl, Alt, or the Windows key). Esc cancels."
    }
    pub fn hotkey_hint() -> &'static str {
        "Brings up this window from any program. Not set by default."
    }
    pub fn hotkey_unset() -> &'static str {
        "Not set"
    }
    pub fn cancel() -> &'static str {
        "Cancel"
    }
    pub fn set() -> &'static str {
        "Set"
    }
    pub fn clear() -> &'static str {
        "Clear"
    }
    pub fn hotkey_title() -> &'static str {
        "Shortcut to show the window"
    }
    pub fn open_mini() -> &'static str {
        "Open mini view"
    }
    pub fn mini_items() -> &'static str {
        "What the mini view shows"
    }
    pub fn mini_items_note() -> &'static str {
        "Highlighted items are shown"
    }
    pub fn none() -> &'static str {
        "None"
    }
    pub fn remove() -> &'static str {
        "Remove"
    }
    pub fn pinned() -> &'static str {
        "Pinned programs"
    }
    pub fn pinned_note() -> &'static str {
        "Listed at the top (by file path)"
    }
    pub fn keep_efficient() -> &'static str {
        "Programs that always use Efficiency mode in the background"
    }
    pub fn keep_efficient_note() -> &'static str {
        "Right-click a process to add it. Restored when it comes to the foreground. Works only while Task Manager TM is open, and only a normal close restores what it turned on."
    }
    pub fn reset_done() -> &'static str {
        "Settings were reset"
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
        "  Deadlock"
    }
    pub fn thread(tid: u32, deadlock: &str) -> String {
        format!("Thread {tid}{deadlock}")
    }
    pub fn pid_thread(pid: u32, tid: u32) -> String {
        format!(" (PID {pid}, thread {tid})")
    }
    pub fn node_status(status: &str) -> String {
        format!(": {status}")
    }
    pub fn wait_ms(ms: u32) -> String {
        format!(" ({ms} ms)")
    }
    pub fn new_task() -> &'static str {
        "Create new task"
    }
    pub fn new_task_body() -> &'static str {
        "Type the name of a program, folder, document, or Internet resource, and Windows will open it for you."
    }
    pub fn message_title() -> &'static str {
        "Message title"
    }
    pub fn message_body() -> &'static str {
        "Message"
    }
    pub fn send_message() -> &'static str {
        "Send message"
    }
    pub fn send_to(user: &str) -> String {
        format!("To {user}")
    }
    pub fn password() -> &'static str {
        "Password"
    }
    pub fn connect() -> &'static str {
        "Connect"
    }
    pub fn password_for(user: &str) -> String {
        format!("Enter the password for {user}")
    }
    pub fn ok() -> &'static str {
        "OK"
    }
    pub fn affinity() -> &'static str {
        "Processor affinity"
    }
    pub fn affinity_body(name: &str) -> String {
        format!("Which processors are allowed to run \"{name}\"?")
    }
    pub fn affinity_failed(why: &str) -> String {
        format!("Couldn't set affinity: {why}")
    }
    pub fn copy() -> &'static str {
        "Copy"
    }
    pub fn close() -> &'static str {
        "Close"
    }
    pub fn power_cancelled() -> &'static str {
        "Without administrator permission, the list can't be shown"
    }
    pub fn lookup_failed(why: &str) -> String {
        format!("Couldn't find out: {why}")
    }
    pub fn about_pid(name: &str, pid: u32) -> String {
        format!("{name} (PID {pid})")
    }
    pub fn service_pair(name: &str, display: &str) -> String {
        format!("{name} ({display})")
    }
    pub fn origin_title() -> &'static str {
        "How was this started"
    }
    pub fn no_events() -> &'static str {
        "No stops, failed starts, or crashes in the last 30 days."
    }
    pub fn event_line(at: &str, what: &str) -> String {
        format!("{at}  {what}")
    }
    pub fn events_unreadable() -> &'static str {
        "Couldn't read the event log."
    }
    pub fn events_about(name: &str, display: &str) -> String {
        format!("{name} ({display})\nOn some PCs, Windows doesn't record normal stops.")
    }
    pub fn events_title() -> &'static str {
        "Recent stops and crashes"
    }
    pub fn wait_chain() -> &'static str {
        "Analyze wait chain"
    }
    pub fn end_process() -> &'static str {
        "End process"
    }
    pub fn wait_failed(why: &str) -> String {
        format!("Couldn't analyze the wait chain: {why}")
    }
    pub fn dumping() -> &'static str {
        "Creating dump file"
    }
    pub fn cancel() -> &'static str {
        "Cancel"
    }
    pub fn dumped() -> &'static str {
        "Dump file created"
    }
    pub fn open_location() -> &'static str {
        "Open file location"
    }
    pub fn dump_failed(why: &str) -> String {
        format!("Couldn't create the dump file: {why}")
    }
    pub fn open() -> &'static str {
        "Open"
    }
    pub fn browse() -> &'static str {
        "Browse…"
    }
    pub fn create_elevated() -> &'static str {
        "Create this task with administrative privileges."
    }
    pub fn written(bytes: &str) -> String {
        format!("{bytes} written")
    }
    pub fn waiting_nothing() -> &'static str {
        "It isn't waiting for anything."
    }
    pub fn end_named(name: &str, pid: u32) -> String {
        format!("End {name} (PID {pid})")
    }
    pub fn processor_group(id: u16) -> String {
        format!("Processor group {id}")
    }
    pub fn all_processors() -> &'static str {
        "<All Processors>"
    }
    pub fn cpu_node(number: u8, node: u16) -> String {
        format!("CPU {number} (node {node})")
    }
}

pub mod ai {
    pub fn status_with_warning(status: &str, warning: &str) -> String {
        format!("{status}. {warning}")
    }
    pub fn admin_warning_short() -> &'static str {
        "Admin: AI doesn't ask first"
    }
    pub fn admin_warning() -> &'static str {
        "Task Manager is running as administrator and \"Ask me before AI changes anything\" is off: actions you allow AI are carried out right away with administrator rights, and Windows will not ask."
    }
    pub fn needs_confirm() -> &'static str {
        "An AI request needs your confirmation"
    }
    pub fn waiting_uac() -> &'static str {
        "Waiting for you to answer the Windows prompt"
    }
    pub fn done() -> &'static str {
        "Done"
    }
    pub fn not_done(why: &str) -> String {
        format!("Not done: {why}")
    }
    pub fn request() -> &'static str {
        "AI request"
    }
    pub fn toast(what: &str, text: &str) -> String {
        format!("{what}: {text}")
    }
    pub fn note(what: &str, text: &str) -> String {
        format!("AI request: {what}  {text}")
    }
    pub fn serving() -> &'static str {
        "AI connected"
    }
    pub fn restarting() -> &'static str {
        "AI starting"
    }
    pub fn other_window() -> &'static str {
        "AI: another window"
    }
    pub fn failed() -> &'static str {
        "AI connection failed"
    }
    pub fn demo() -> &'static str {
        "AI connection (demo)"
    }
    pub fn off_text() -> &'static str {
        "Off now: no AI tool can connect."
    }
    pub fn serving_text() -> &'static str {
        "On now: this window is serving AI tools."
    }
    pub fn restarting_text() -> &'static str {
        "Starting again."
    }
    pub fn other_window_text() -> &'static str {
        "On, but another Task Manager TM window is serving: AI requests and confirmations appear there. This window takes over when that one closes."
    }
    pub fn failed_text(why: &str) -> String {
        format!("On, but it couldn't start: {why}")
    }
    pub fn unavailable_text() -> &'static str {
        "The AI connection isn't opened with sample data or when settings aren't saved."
    }
    pub fn heading() -> &'static str {
        "AI connection"
    }
    pub fn allow_title() -> &'static str {
        "Let AI tools use Task Manager TM"
    }
    pub fn allow_note() -> &'static str {
        "When on, AI tools can see this PC's programs and performance, and can ask to end programs and start or stop services. Risky actions need your confirmation here. Program names, paths, and command lines are sent to the AI tool. Values that look like passwords in command lines are replaced with ***, but not all of them may be recognized."
    }
    pub fn ask_title() -> &'static str {
        "Ask me before AI changes anything"
    }
    pub fn ask_note() -> &'static str {
        "When on, every time AI wants to end a program, change a priority, start or stop a service, or change a startup item, you confirm it here. When off, actions you allow AI (including stopping services and disabling startup items) are carried out right away; Windows still asks when administrator rights need to be obtained again (unless Task Manager itself runs as administrator)."
    }
    pub fn allow_look_note() -> &'static str {
        "Always on while the AI connection is on."
    }
    pub fn allow_processes_note() -> &'static str {
        "When off, AI can only look. It can't end programs or change priority."
    }
    pub fn allow_services_note() -> &'static str {
        "When off, AI can't start, stop, or restart services."
    }
    pub fn allow_startup_note() -> &'static str {
        "When off, AI can't enable or disable startup items."
    }
    pub fn show_commands_note() -> &'static str {
        "When off, AI is told that command lines and window titles are not shared."
    }
    pub fn connect_title() -> &'static str {
        "Connect an AI tool"
    }
    pub fn connect_note(file: &str) -> String {
        format!(
            "Claude Code: paste the line below into the command line. For other tools, see agent\\{file} in the program folder."
        )
    }
    pub fn open_guide() -> &'static str {
        "Open guide"
    }
    pub fn copy_command() -> &'static str {
        "Copy command"
    }
    pub fn command_copied() -> &'static str {
        "Command copied"
    }
    pub fn guide_missing(path: &str) -> String {
        format!(
            "Couldn't find the guide: {path}. Only installed versions have it in the program folder."
        )
    }
    pub fn got_it() -> &'static str {
        "OK"
    }
    pub fn past_alerts() -> &'static str {
        "Past alerts"
    }
    pub fn view() -> &'static str {
        "View"
    }
    pub fn turn_on(what: &str) -> String {
        format!("• Turn on \"{what}\"")
    }
    pub fn turn_off(what: &str) -> String {
        format!("• Turn off \"{what}\"")
    }
    pub fn loosen_title() -> &'static str {
        "Give AI more permissions?"
    }
    pub fn loosen_toast() -> &'static str {
        "The settings file was changed to give AI more permissions."
    }
    pub fn loosen_body(lines: &str) -> String {
        format!(
            "Another program or another Task Manager window changed the settings file to give AI more permissions:\n\n{lines}\n\nIf you did not do this, choose \"Don't apply\"."
        )
    }
    pub fn loosen_apply() -> &'static str {
        "Apply"
    }
    pub fn loosen_keep() -> &'static str {
        "Don't apply"
    }
    pub fn log_title() -> &'static str {
        "AI action log"
    }
    pub fn log_note() -> &'static str {
        "Every AI request to end a program, change priority, control a service or change a startup item is recorded, including ones that were not done. Command lines are not recorded. Up to 1 MB; the oldest entries are dropped."
    }
    pub fn log_open() -> &'static str {
        "Open log"
    }
    pub fn log_clear() -> &'static str {
        "Clear log"
    }
    pub fn log_empty() -> &'static str {
        "There is no AI action log yet"
    }
    pub fn log_cleared() -> &'static str {
        "The AI action log was cleared"
    }
    pub fn log_clear_failed(why: &str) -> String {
        format!("The log could not be cleared: {why}")
    }
}

pub mod alerts {
    pub fn cpu_title() -> &'static str {
        "CPU of the whole PC"
    }
    pub fn cpu_note() -> &'static str {
        "Utilization at or above this"
    }
    pub fn memory_title() -> &'static str {
        "Low memory"
    }
    pub fn memory_note() -> &'static str {
        "Memory in use at or above this share. Lists the biggest programs."
    }
    pub fn process_cpu_title() -> &'static str {
        "CPU of one program"
    }
    pub fn process_cpu_note() -> &'static str {
        "Share of the whole PC at or above this"
    }
    pub fn process_memory_title() -> &'static str {
        "Memory of one program"
    }
    pub fn process_memory_note() -> &'static str {
        "Uses this much or more"
    }
    pub fn disk_title() -> &'static str {
        "Free disk space below"
    }
    pub fn disk_note() -> &'static str {
        "Any drive letter has less free space than this"
    }
    pub fn toast_title() -> &'static str {
        "Task Manager TM alert"
    }
    pub fn alert_line(text: &str) -> String {
        format!("Alert: {text}")
    }
    pub fn write_failed(error: &str) -> String {
        format!("Couldn't write past alerts: {error}")
    }
    pub fn none_yet() -> &'static str {
        "No alerts yet."
    }
    pub fn past_line(when: &str, line: &str) -> String {
        format!("{when}  {line}")
    }
    pub fn past_title() -> &'static str {
        "Past alerts"
    }
    pub fn close() -> &'static str {
        "Close"
    }
    pub fn mark(when: &str, line: &str) -> String {
        format!("Alert {when}  {line}")
    }
    pub fn efficiency_on() -> &'static str {
        "Efficiency mode: on"
    }
    pub fn efficiency() -> &'static str {
        "Efficiency mode"
    }
    pub fn end_task() -> &'static str {
        "End task"
    }
    pub fn ignore() -> &'static str {
        "Don't alert for this program"
    }
    pub fn gone() -> &'static str {
        "This program is no longer running"
    }
    pub fn no_path() -> &'static str {
        "Couldn't read this program's path, so it can't be added to the ignore list"
    }
    pub fn off() -> &'static str {
        "Off"
    }
    pub fn plus() -> &'static str {
        "+"
    }
    pub fn heading() -> &'static str {
        "Alerts"
    }
    pub fn enable_title() -> &'static str {
        "Alert me when a limit is passed"
    }
    pub fn enable_note() -> &'static str {
        "Listed at the top of the window, plus a Windows notification (Windows' rules apply in full screen or do not disturb). No alerts while updates are paused."
    }
    pub fn history_title() -> &'static str {
        "Past alerts"
    }
    pub fn history_note() -> &'static str {
        "Kept 30 days, like history"
    }
    pub fn view() -> &'static str {
        "View"
    }
    pub fn seconds_10() -> &'static str {
        "10 seconds"
    }
    pub fn seconds_30() -> &'static str {
        "30 seconds"
    }
    pub fn minute_1() -> &'static str {
        "1 minute"
    }
    pub fn minutes_5() -> &'static str {
        "5 minutes"
    }
    pub fn duration_title() -> &'static str {
        "How long before alerting"
    }
    pub fn duration_note() -> &'static str {
        "Brief spikes don't count"
    }
    pub fn none() -> &'static str {
        "None"
    }
    pub fn remove() -> &'static str {
        "Remove"
    }
    pub fn ignored_title() -> &'static str {
        "Ignored programs"
    }
    pub fn ignored_note() -> &'static str {
        "Per-program alerts skip these (by file path)"
    }
}

pub mod chrome {
    pub fn app_title() -> &'static str {
        "Task Manager TM"
    }
    pub fn navigation() -> &'static str {
        "Navigation"
    }
    pub fn admin_mode() -> &'static str {
        "Administrator mode"
    }
    pub fn run_as_admin() -> &'static str {
        "Run as administrator"
    }
    pub fn run_new() -> &'static str {
        "Run new task"
    }
    pub fn file_users() -> &'static str {
        "Who's using a file"
    }
    pub fn end_task() -> &'static str {
        "End task"
    }
    pub fn export() -> &'static str {
        "Export CSV"
    }
    pub fn properties() -> &'static str {
        "Properties"
    }
    pub fn open_location() -> &'static str {
        "Open file location"
    }
    pub fn search_online() -> &'static str {
        "Search online"
    }
    pub fn restart_task() -> &'static str {
        "Restart task"
    }
    pub fn efficiency() -> &'static str {
        "Efficiency mode"
    }
    pub fn start() -> &'static str {
        "Start"
    }
    pub fn stop() -> &'static str {
        "Stop"
    }
    pub fn restart() -> &'static str {
        "Restart"
    }
    pub fn open_services() -> &'static str {
        "Open Services"
    }
    pub fn enable() -> &'static str {
        "Enable"
    }
    pub fn disable() -> &'static str {
        "Disable"
    }
    pub fn disconnect() -> &'static str {
        "Disconnect"
    }
    pub fn manage_users() -> &'static str {
        "Manage user accounts"
    }
    pub fn open_app() -> &'static str {
        "Open app"
    }
    pub fn delete_history() -> &'static str {
        "Delete usage history"
    }
    pub fn view() -> &'static str {
        "View"
    }
    pub fn loading() -> &'static str {
        "Loading…"
    }
    pub fn got_it() -> &'static str {
        "OK"
    }
    pub fn no_results() -> &'static str {
        "No results"
    }
    pub fn no_results_hint() -> &'static str {
        "Try a different name, publisher, or PID."
    }
    pub fn reset_filter() -> &'static str {
        "Clear filter"
    }
    pub fn unavailable(reason: &str) -> String {
        format!("Couldn't get it ({reason})")
    }
    pub fn connection_failed(code: u32) -> String {
        format!("Couldn't get it (failed to read the TCP/UDP tables, Windows error {code})")
    }
}

pub mod mini {
    pub fn top() -> &'static str {
        "Top 3 busiest programs"
    }
    pub fn pinned() -> &'static str {
        "Pinned programs"
    }
    pub fn busiest() -> &'static str {
        "Busiest programs"
    }
    pub fn nothing_pinned() -> &'static str {
        "No pinned programs yet"
    }
    pub fn view_item(name: &str) -> String {
        format!("View: {name}")
    }
    pub fn on_top() -> &'static str {
        "Always on top"
    }
    pub fn open_main() -> &'static str {
        "Open main window"
    }
    pub fn full_view() -> &'static str {
        "Back to full view"
    }
    pub fn close_mini() -> &'static str {
        "Close mini view"
    }
    pub fn window_title() -> &'static str {
        "Task Manager TM mini view"
    }
    pub fn cannot_open() -> &'static str {
        "Couldn't open the mini view"
    }
    pub fn title() -> &'static str {
        "Task Manager TM"
    }
    pub fn graph_title(name: &str, value: &str) -> String {
        format!("{name}  {value}")
    }
    pub fn back_to_main() -> &'static str {
        "Back to main window"
    }
    pub fn close() -> &'static str {
        "Close"
    }
    pub fn right_click_hint() -> &'static str {
        "Right-click to choose what to show"
    }
}

pub mod top {
    pub fn usage(cpu: &str, memory: &str) -> String {
        format!("{cpu}  {memory}")
    }
    pub fn not_running() -> &'static str {
        "Not running"
    }
    pub fn heading() -> &'static str {
        "Top programs"
    }
    pub fn gone() -> &'static str {
        "This process is no longer running"
    }
}

pub mod shelled {
    pub fn hotkey_failed(problem: &str) -> String {
        format!("The shortcut didn't take effect: {problem}")
    }
    pub fn hotkey_owned_elsewhere() -> &'static str {
        "Another Task Manager TM window handles the shortcut and will apply it in a few seconds. If it can't, that window says why."
    }
}

pub mod ai_left {
    pub fn terminal() -> &'static str {
        "; in a terminal tab, may be yours"
    }
    pub fn view() -> &'static str {
        "Left by AI"
    }
    pub fn back() -> &'static str {
        "Show all"
    }
    pub fn keep() -> &'static str {
        "Keep"
    }
    pub fn name() -> &'static str {
        "Name"
    }
    pub fn by() -> &'static str {
        "Started by"
    }
    pub fn age() -> &'static str {
        "Running for"
    }
    pub fn memory() -> &'static str {
        "Memory"
    }
    pub fn recent() -> &'static str {
        "Activity"
    }
    pub fn why() -> &'static str {
        "Why it is listed"
    }
    pub fn maybe(tool: &str) -> String {
        format!("Probably {tool}")
    }
    pub fn ended() -> &'static str {
        "Parent tool ended"
    }
    pub fn idle() -> &'static str {
        "Idle for a long time"
    }
    pub fn listening() -> &'static str {
        "; has open ports, may be needed"
    }
    pub fn quiet() -> &'static str {
        "Almost none"
    }
    pub fn busy() -> &'static str {
        "Active"
    }
    pub fn with_children(name: &str, more: usize) -> String {
        format!("{name} (+{more} below)")
    }
    pub fn duration(hours: u64, minutes: u64) -> String {
        format!("{hours} h {minutes} min")
    }
    pub fn summary(rows: usize, processes: usize, memory: &str) -> String {
        let s = |n: usize, one: &'static str, many: &'static str| if n == 1 { one } else { many };
        format!(
            "Left by AI: {rows} {} ({processes} {}), using {memory} of memory. Click to select or unselect; End task and Keep apply to the selection",
            s(rows, "item", "items"),
            s(processes, "process", "processes")
        )
    }
    pub fn empty() -> &'static str {
        "No background programs left by AI right now."
    }
    pub fn line(name: &str, pid: u32) -> String {
        format!("{name} (PID {pid})")
    }
}
