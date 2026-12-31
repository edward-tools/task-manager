//! win

pub mod names {
    pub fn service_host() -> &'static str {
        "Service Host"
    }
    pub fn idle() -> &'static str {
        "System Idle Process"
    }
    pub fn interrupts() -> &'static str {
        "System interrupts"
    }
    pub fn short_lived() -> &'static str {
        "Short-lived processes"
    }
    pub fn list_join() -> &'static str {
        ", "
    }
}

pub mod roles {
    pub fn service_worker() -> &'static str {
        "Service Worker Host"
    }
    pub fn extension() -> &'static str {
        "Extension"
    }
    pub fn renderer() -> &'static str {
        "Renderer"
    }
    pub fn gpu() -> &'static str {
        "GPU process"
    }
    pub fn plugin() -> &'static str {
        "Plug-in"
    }
    pub fn network() -> &'static str {
        "Utility: Network Service"
    }
    pub fn storage() -> &'static str {
        "Utility: Storage Service"
    }
    pub fn audio() -> &'static str {
        "Utility: Audio Service"
    }
    pub fn video() -> &'static str {
        "Utility: Video Capture"
    }
    pub fn utility() -> &'static str {
        "Utility"
    }
    pub fn child() -> &'static str {
        "Subprocess"
    }
}

pub mod ports {
    pub fn closed() -> &'static str {
        "Closed"
    }
    pub fn listen() -> &'static str {
        "Listening"
    }
    pub fn syn_sent() -> &'static str {
        "SYN sent"
    }
    pub fn syn_received() -> &'static str {
        "SYN received"
    }
    pub fn established() -> &'static str {
        "Established"
    }
    pub fn fin_wait_1() -> &'static str {
        "FIN wait 1"
    }
    pub fn fin_wait_2() -> &'static str {
        "FIN wait 2"
    }
    pub fn close_wait() -> &'static str {
        "Close wait"
    }
    pub fn closing() -> &'static str {
        "Closing"
    }
    pub fn last_ack() -> &'static str {
        "Last ACK"
    }
    pub fn time_wait() -> &'static str {
        "Time wait"
    }
    pub fn delete() -> &'static str {
        "Deleting"
    }
}

pub mod startup {
    pub fn registry() -> &'static str {
        "Registry"
    }
    pub fn folder() -> &'static str {
        "Folder"
    }
    pub fn packaged() -> &'static str {
        "Store app"
    }
}

pub mod disk {
    pub fn virtual_disk() -> &'static str {
        "Virtual"
    }
    pub fn file_backed_virtual() -> &'static str {
        "File-backed virtual"
    }
    pub fn storage_spaces() -> &'static str {
        "Storage Spaces"
    }
    pub fn removable() -> &'static str {
        "Removable"
    }
    pub fn prefix() -> &'static str {
        "Disk "
    }
    pub fn name(index: u32) -> String {
        format!("Disk {index}")
    }
    pub fn name_with_letters(index: u32, letters: &str) -> String {
        format!("Disk {index} ({letters})")
    }
}

pub mod net {
    pub fn cellular() -> &'static str {
        "Cellular"
    }
    pub fn bluetooth() -> &'static str {
        "Bluetooth"
    }
    pub fn ethernet() -> &'static str {
        "Ethernet"
    }
    pub fn querying() -> &'static str {
        "Network usage is still being queried."
    }
}

pub mod form {
    pub fn chip() -> &'static str {
        "Chip"
    }
    pub fn proprietary() -> &'static str {
        "Proprietary card"
    }
    pub fn row_of_chips() -> &'static str {
        "Row of chips"
    }
}

pub mod users {
    pub fn active() -> &'static str {
        "Active"
    }
    pub fn disconnected() -> &'static str {
        "Disconnected"
    }
    pub fn connected() -> &'static str {
        "Connected"
    }
    pub fn idle() -> &'static str {
        "Idle"
    }
    pub fn other() -> &'static str {
        "Other"
    }
    pub fn console() -> &'static str {
        "Console"
    }
}

pub mod query {
    pub fn not_allowed() -> &'static str {
        "Not allowed"
    }
    pub fn disabled() -> &'static str {
        "Disabled"
    }
    pub fn enabled() -> &'static str {
        "Enabled"
    }
    pub fn bits64() -> &'static str {
        "64-bit"
    }
    pub fn bits32() -> &'static str {
        "32-bit"
    }
    pub fn per_monitor_v2() -> &'static str {
        "Per-Monitor (v2)"
    }
    pub fn per_monitor() -> &'static str {
        "Per-Monitor"
    }
    pub fn system() -> &'static str {
        "System"
    }
    pub fn unaware_scaled() -> &'static str {
        "Unaware (GDI scaled)"
    }
    pub fn unaware() -> &'static str {
        "Unaware"
    }
    pub fn all_modules() -> &'static str {
        "All modules"
    }
    pub fn compatible_modules() -> &'static str {
        "Compatible modules"
    }
    pub fn audit() -> &'static str {
        "Audit mode"
    }
}

pub mod tray {
    pub fn tip(cpu: &str, memory: &str, disk: &str, network: &str) -> String {
        format!("CPU {cpu}\nMemory {memory}\nDisk {disk}\nNetwork {network}")
    }
    pub fn restore() -> &'static str {
        "Restore"
    }
    pub fn topmost() -> &'static str {
        "Always on top"
    }
    pub fn close() -> &'static str {
        "Close"
    }
    pub fn app_name() -> &'static str {
        "Task Manager TM"
    }
}

pub mod chain {
    pub fn critical_section() -> &'static str {
        "Critical section"
    }
    pub fn send_message() -> &'static str {
        "SendMessage"
    }
    pub fn thread_wait() -> &'static str {
        "Thread wait"
    }
    pub fn process_wait() -> &'static str {
        "Process wait"
    }
    pub fn thread() -> &'static str {
        "Thread"
    }
    pub fn com() -> &'static str {
        "COM activation"
    }
    pub fn network_io() -> &'static str {
        "Network I/O"
    }
    pub fn unknown() -> &'static str {
        "Unknown"
    }
    pub fn no_access() -> &'static str {
        "No access"
    }
    pub fn running() -> &'static str {
        "Running"
    }
    pub fn blocked() -> &'static str {
        "Blocked"
    }
    pub fn pid_only() -> &'static str {
        "PID only"
    }
    pub fn pid_only_rpc() -> &'static str {
        "PID only (RPC)"
    }
    pub fn owned() -> &'static str {
        "Owned"
    }
    pub fn not_owned() -> &'static str {
        "Not owned"
    }
    pub fn abandoned() -> &'static str {
        "Abandoned"
    }
    pub fn error() -> &'static str {
        "Error"
    }
    pub fn failed() -> &'static str {
        "Couldn't analyze the wait chain"
    }
    pub fn deadlock() -> &'static str {
        "Deadlock"
    }
}

pub mod action {
    pub fn bad_reply() -> &'static str {
        "Unexpected response"
    }
    pub fn no_debugger() -> &'static str {
        "No debugger is registered"
    }
    pub fn app_not_found() -> &'static str {
        "Couldn't find this app"
    }
    pub fn nothing_to_open() -> &'static str {
        "There's no program to open for this item"
    }
    pub fn dumper_unopened() -> &'static str {
        "Couldn't open tm-dump.exe, so no dump file was created"
    }
    pub fn dumper_mismatch() -> &'static str {
        "tm-dump.exe does not belong to this copy of Task Manager (damaged or replaced), so it was not run and no dump file was created. Reinstall Task Manager."
    }
    pub fn dumper_replaced() -> &'static str {
        "Task Manager TM was updated. Close and reopen it, then create the dump file again."
    }
    pub fn choose_full_path() -> &'static str {
        "Choose a full path to save to"
    }
    pub fn file_exists() -> &'static str {
        "The file already exists"
    }
    pub fn disk_full() -> &'static str {
        "Not enough disk space. The incomplete dump file was deleted"
    }
    pub fn dumper_crashed() -> &'static str {
        "The dump tool ended unexpectedly"
    }
    pub fn member(name: &str, why: &str) -> String {
        format!("{name} ({why})")
    }
    pub fn partly_ended(ended: u32, list: &[String]) -> String {
        let processes = if ended == 1 { "process" } else { "processes" };
        format!(
            "Ended {ended} {processes}, couldn't end {}: {}",
            list.len(),
            list.join(", ")
        )
    }
    pub fn ended_not_restarted(why: &str) -> String {
        format!("Ended, but couldn't restart: {why}")
    }
    pub fn own_path_missing(error: &str) -> String {
        format!("Couldn't find Task Manager TM's own location: {error}")
    }
    pub fn config_unwritable(error: &str) -> String {
        format!("Couldn't write to the settings folder: {error}")
    }
    pub fn export_failed(error: &str) -> String {
        format!("Export failed: {error}")
    }
    pub fn dumper_start_failed(error: &str) -> String {
        format!("Couldn't start tm-dump.exe: {error}")
    }
    pub fn dumper_wait_failed(error: &str) -> String {
        format!("Couldn't wait for tm-dump: {error}")
    }
    pub fn dump_moved(real: &str) -> String {
        format!(
            "The chosen location leads somewhere else ({real}), so no dump file was created. Choose the actual folder."
        )
    }
}

pub mod proc {
    pub fn failed(what: &str, error: &str, code: u32) -> String {
        format!("{what}: {error} (error 0x{code:08X})")
    }
    pub fn no_created_time() -> &'static str {
        "Couldn't read when the process started, so nothing was changed"
    }
    pub fn open_failed() -> &'static str {
        "Couldn't open this process"
    }
    pub fn end_failed() -> &'static str {
        "Couldn't end the process"
    }
    pub fn still_running() -> &'static str {
        "End was requested, but the process is still running after 3 seconds (it may be stuck in a driver)"
    }
    pub fn list_failed() -> &'static str {
        "Couldn't read the process list"
    }
    pub fn priority_unreadable() -> &'static str {
        "Couldn't read the priority"
    }
    pub fn priority_failed() -> &'static str {
        "Couldn't change the priority"
    }
    pub fn efficiency_failed() -> &'static str {
        "Couldn't set Efficiency mode"
    }
    pub fn token_failed() -> &'static str {
        "Couldn't open this process's token"
    }
    pub fn uac_not_allowed() -> &'static str {
        "This process doesn't allow UAC virtualization"
    }
    pub fn uac_failed() -> &'static str {
        "Couldn't change UAC virtualization"
    }
    pub fn uac_unchanged() -> &'static str {
        "UAC virtualization didn't change"
    }
    pub fn groups_unreadable() -> &'static str {
        "Couldn't read processor groups"
    }
    pub fn affinity_unreadable() -> &'static str {
        "Couldn't read affinity"
    }
    pub fn no_group() -> &'static str {
        "There's no such processor group"
    }
    pub fn pick_processor() -> &'static str {
        "Select at least one processor"
    }
    pub fn bad_processor() -> &'static str {
        "A selected processor doesn't exist"
    }
    pub fn group_failed() -> &'static str {
        "Couldn't change the processor group"
    }
    pub fn affinity_failed() -> &'static str {
        "Couldn't set affinity"
    }
    pub fn no_file_path() -> &'static str {
        "Couldn't read this program's file location"
    }
    pub fn priority_clamped(got: &str, wanted: &str) -> String {
        format!("Windows only allowed \"{got}\", not \"{wanted}\"")
    }
}

pub mod service {
    pub fn no_service(what: &str) -> String {
        format!("{what}: the service doesn't exist")
    }
    pub fn has_dependents(what: &str) -> String {
        format!("{what}: other running services depend on it")
    }
    pub fn control_failed() -> &'static str {
        "Couldn't control the service"
    }
    pub fn state_unreadable() -> &'static str {
        "Couldn't read the service status"
    }
    pub fn start_failed() -> &'static str {
        "Couldn't start the service"
    }
    pub fn stop_failed() -> &'static str {
        "Couldn't stop the service"
    }
    pub fn bad_name() -> &'static str {
        "The service name isn't valid"
    }
    pub fn wrong_state(wanted: &str, got: &str) -> String {
        format!("The service didn't reach \"{wanted}\"; it's currently \"{got}\"")
    }
    pub fn stopped_not_started(why: &str) -> String {
        format!("The service stopped but didn't start again: {why}")
    }
}

pub mod system {
    pub fn shell_silent() -> &'static str {
        "The Windows shell didn't respond"
    }
    pub fn startup_write_failed() -> &'static str {
        "Couldn't save the startup app setting"
    }
    pub fn disconnect_failed() -> &'static str {
        "Couldn't disconnect"
    }
    pub fn sign_out_failed() -> &'static str {
        "Couldn't sign out"
    }
    pub fn message_failed() -> &'static str {
        "Couldn't send the message"
    }
    pub fn connect_failed() -> &'static str {
        "Couldn't connect"
    }
    pub fn file_not_found() -> &'static str {
        "Couldn't find this file"
    }
    pub fn open_location_failed() -> &'static str {
        "Couldn't open the file location"
    }
    pub fn properties_failed() -> &'static str {
        "Couldn't open the Properties window"
    }
    pub fn open_failed() -> &'static str {
        "Couldn't open it"
    }
    pub fn bad_startup_file() -> &'static str {
        "The startup item's file name isn't valid"
    }
    pub fn startup_unchanged() -> &'static str {
        "The setting didn't change"
    }
    pub fn bad_startup_name() -> &'static str {
        "The startup item's name isn't valid"
    }
    pub fn enter_name() -> &'static str {
        "Type the name of what to run"
    }
    pub fn explorer_not_back() -> &'static str {
        "File Explorer ended but didn't come back. Use Run new task and type explorer"
    }
    pub fn wrong_password(what: &str) -> String {
        format!("{what}: the password is wrong")
    }
    pub fn no_shell(file: &str, code: u32) -> String {
        format!(
            "Couldn't reach File Explorer (it may not be running), so \"{file}\" couldn't be opened with standard permissions and wasn't opened (error {code:#010x})"
        )
    }
    pub fn run_not_found(file: &str) -> String {
        format!("Windows can't find \"{file}\". Make sure you typed the name correctly")
    }
}

pub mod powercfg {
    pub fn no_system_folder() -> &'static str {
        "Couldn't find the system folder"
    }
    pub fn timed_out() -> &'static str {
        "powercfg took too long to respond"
    }
    pub fn failed(why: &str) -> String {
        format!("powercfg failed: {why}")
    }
    pub fn not_run(error: &str) -> String {
        format!("Couldn't run powercfg: {error}")
    }
}

pub mod window {
    pub fn rejected() -> &'static str {
        "Windows didn't accept this window action"
    }
    pub fn no_window() -> &'static str {
        "This process has no window"
    }
    pub fn no_switch() -> &'static str {
        "Windows didn't allow switching to this window"
    }
}

pub mod admin {
    pub fn unknown_helper() -> &'static str {
        "Couldn't identify the elevated helper that was just started"
    }
    pub fn no_account() -> &'static str {
        "Couldn't read the current account"
    }
    pub fn no_own_time() -> &'static str {
        "Couldn't read Task Manager TM's own start time"
    }
    pub fn updated() -> &'static str {
        "Task Manager TM was updated. Close and reopen it, then try again."
    }
    pub fn not_connected() -> &'static str {
        "not connected"
    }
    pub fn left_early() -> &'static str {
        "it exited before connecting"
    }
    pub fn connect_timeout() -> &'static str {
        "it took too long to connect"
    }
    pub fn too_big() -> &'static str {
        "Message too large"
    }
    pub fn bad_pipe_name() -> &'static str {
        "The pipe name isn't valid"
    }
    pub fn no_dump_job() -> &'static str {
        "There's no such dump job"
    }
    pub fn unknown_user() -> &'static str {
        "Couldn't identify the signed-in user"
    }
    pub fn bad_command() -> &'static str {
        "Unknown command"
    }
    pub fn no_boot_record() -> &'static str {
        "There's no boot record for this user"
    }
    pub fn start_failed(error: &str) -> String {
        format!("Couldn't start tm-admin.exe: {error}")
    }
    pub fn interrupted(error: &str) -> String {
        format!("The elevated helper stopped: {error}")
    }
    pub fn no_pipe(error: &str) -> String {
        format!("Couldn't create the pipe: {error}")
    }
    pub fn startup_untouched(who: &str) -> String {
        format!("{who}, so their startup items weren't changed")
    }
    pub fn boot_record_unreadable(error: &str) -> String {
        format!("Couldn't read the boot record ({error})")
    }
    pub fn mismatch() -> &'static str {
        "tm-admin.exe does not belong to this copy of Task Manager (missing, damaged or replaced), so it was not started. Reinstall Task Manager."
    }
}

pub mod dump {
    pub fn bad_args() -> &'static str {
        "Invalid arguments"
    }
    pub fn no_space() -> &'static str {
        "Not enough disk space"
    }
    pub fn file_exists() -> &'static str {
        "The file already exists"
    }
    pub fn dump_failed() -> &'static str {
        "Dump failed"
    }
    pub fn gone() -> &'static str {
        "The process has ended"
    }
    pub fn open_failed() -> &'static str {
        "Couldn't open this process"
    }
    pub fn no_time() -> &'static str {
        "Couldn't read the start time"
    }
    pub fn replaced() -> &'static str {
        "This PID now belongs to another process"
    }
    pub fn denied(what: &str) -> String {
        format!("{what}: access denied")
    }
    pub fn failed(what: &str, error: &str, code: u32) -> String {
        format!("{what}: {error} (error 0x{code:08X})")
    }
    pub fn create_failed(error: &str) -> String {
        format!("Couldn't create the dump file: {error}")
    }
    pub fn read_failed(error: &str) -> String {
        format!("Couldn't read the dump file: {error}")
    }
}

pub mod history {
    pub fn system() -> &'static str {
        "System"
    }
    pub fn slow() -> &'static str {
        "The query timed out: the Windows Data Usage service hasn't responded. It won't be sent again until this one finishes."
    }
    pub fn partial() -> &'static str {
        "Some data couldn't be read, so this is incomplete."
    }
    pub fn stale() -> &'static str {
        "Showing the results of the last query."
    }
    pub fn retry(minutes: u64) -> String {
        if minutes == 1 {
            "Try again in about 1 minute.".to_owned()
        } else {
            format!("Try again in about {minutes} minutes.")
        }
    }
    pub fn no_profiles(retry: &str) -> String {
        format!("Unavailable: Windows didn't return the list of network connections. {retry}")
    }
    pub fn timed_out(total: usize, done: usize, retry: &str) -> String {
        let connections = if total == 1 {
            "network connection"
        } else {
            "network connections"
        };
        format!("The query timed out: got {done} of {total} {connections}. {retry}")
    }
    pub fn service_failed(retry: &str) -> String {
        format!("Unavailable: the Windows Data Usage service reported a failure. {retry}")
    }
    pub fn some_missing(count: usize) -> String {
        if count == 1 {
            "1 network connection couldn't be queried, so the data is incomplete.".to_owned()
        } else {
            format!("{count} network connections couldn't be queried, so the data is incomplete.")
        }
    }
}

pub mod cpu {
    pub fn no_clock() -> &'static str {
        "Couldn't read the processor clock speed, so CPU time can't be calculated"
    }
    pub fn unfinished() -> &'static str {
        "The read didn't finish"
    }
    pub fn loading() -> &'static str {
        "Reading CPU time from the system record."
    }
    pub fn slow() -> &'static str {
        "The system CPU time query timed out; Windows hasn't responded. It won't be sent again."
    }
    pub fn bad_format() -> &'static str {
        "The system record isn't in the expected format"
    }
    pub fn unknown_user() -> &'static str {
        "Couldn't identify the current user"
    }
    pub fn no_srum() -> &'static str {
        "This PC doesn't have srumapi.dll"
    }
    pub fn old_srum() -> &'static str {
        "This PC's srumapi.dll is missing a required function"
    }
    pub fn stale(why: &str) -> String {
        format!("{why} Showing the results of the last query.")
    }
    pub fn failed(why: &str, minutes: u64) -> String {
        if minutes == 1 {
            format!(
                "Couldn't read CPU time from the system record: {why}. Trying again in about 1 minute."
            )
        } else {
            format!(
                "Couldn't read CPU time from the system record: {why}. Trying again in about {minutes} minutes."
            )
        }
    }
    pub fn time_failed(error: &str) -> String {
        format!("Time conversion failed ({error})")
    }
    pub fn com_failed(error: &str) -> String {
        format!("COM failed to start ({error})")
    }
    pub fn windows_error(code: u32) -> String {
        format!("Windows reported error {code:#x}")
    }
}

pub mod occupancy {
    pub fn open_failed(error: &str) -> String {
        format!("Couldn't open this file ({error})")
    }
    pub fn folders() -> &'static str {
        "Only files can be checked; folders aren't supported"
    }
    pub fn changing() -> &'static str {
        "The programs using it keep changing. Check again"
    }
    pub fn query_failed(code: u32) -> String {
        format!("The system query failed (error {code})")
    }
}

pub mod origin {
    pub fn item(name: &str, kind: &str, state: &str) -> String {
        format!("{name} ({kind}, {state})")
    }
    pub fn enabled() -> &'static str {
        "Enabled"
    }
    pub fn disabled() -> &'static str {
        "Disabled"
    }
    pub fn crash() -> &'static str {
        "Crashed"
    }
    pub fn hang() -> &'static str {
        "Not responding"
    }
    pub fn start_failed() -> &'static str {
        "Failed to start"
    }
    pub fn start_timeout() -> &'static str {
        "Start timed out (the service didn't respond in time)"
    }
    pub fn control_timeout() -> &'static str {
        "Not responding (a control request timed out)"
    }
    pub fn start_hung() -> &'static str {
        "Hung while starting"
    }
    pub fn stop_error() -> &'static str {
        "Reported an error when stopping"
    }
    pub fn stop_own_error() -> &'static str {
        "Reported a service-specific error code when stopping"
    }
    pub fn stopped() -> &'static str {
        "Stopped"
    }
    pub fn unexpected() -> &'static str {
        "Terminated unexpectedly"
    }
    pub fn crash_code(code: &str) -> String {
        format!("Crashed (exception code 0x{code})")
    }
    pub fn event(time: &str, what: &str) -> String {
        format!("{time}  {what}")
    }
}

pub mod ai {
    pub fn off() -> &'static str {
        "AI connection is off. Turn it on in Task Manager TM."
    }
    pub fn not_ready() -> &'static str {
        "The data isn't ready yet. Try again in a few seconds."
    }
    pub fn declined() -> &'static str {
        "You didn't allow it. Nothing was changed."
    }
    pub fn no_reply() -> &'static str {
        "No response in time, so it was treated as declined. Nothing was changed."
    }
    pub fn ask_body() -> &'static str {
        "\"Ask me before AI changes anything\" is on in Settings. Select Cancel to do nothing."
    }
    pub fn allow() -> &'static str {
        "Allow"
    }
    pub fn bad_priority() -> &'static str {
        "The priority isn't valid."
    }
    pub fn allow_look() -> &'static str {
        "See how the computer is doing"
    }
    pub fn allow_processes() -> &'static str {
        "End programs and change priority"
    }
    pub fn allow_services() -> &'static str {
        "Control services"
    }
    pub fn allow_startup() -> &'static str {
        "Change startup items"
    }
    pub fn show_commands() -> &'static str {
        "Show AI command lines and window titles"
    }
    pub fn not_allowed(what: &str) -> String {
        format!(
            "You haven't allowed \"{what}\", so nothing was changed. To allow it, turn it on in Task Manager TM under Settings → AI connection."
        )
    }
    pub fn not_shared() -> &'static str {
        "Not shared by the user"
    }
    pub fn no_startup_item() -> &'static str {
        "No startup item matches both source and name. Nothing was changed."
    }
    pub fn service_list() -> &'static str {
        "the list of services"
    }
    pub fn startup_list() -> &'static str {
        "the list of startup apps"
    }
    pub fn unavailable() -> &'static str {
        "unavailable"
    }
    pub fn bad_pipe() -> &'static str {
        "The pipe name isn't valid."
    }
    pub fn no_user() -> &'static str {
        "Couldn't identify the current user."
    }
    pub fn no_token() -> &'static str {
        "Couldn't create the marker."
    }
    pub fn no_event() -> &'static str {
        "Couldn't create an event."
    }
    pub fn no_thread() -> &'static str {
        "Couldn't start a thread."
    }
    pub fn pipe_security(error: &str) -> String {
        format!("Couldn't create the pipe permissions ({error}).")
    }
    pub fn pipe_in_use(error: &str) -> String {
        format!("The pipe name may already be in use ({error}).")
    }
    pub fn request_title(what: &str) -> String {
        format!("AI request: {what}?")
    }
    pub fn end(name: &str, pid: u64) -> String {
        format!("End {name} (PID {pid})")
    }
    pub fn priority(name: &str, pid: u64, priority: &str) -> String {
        format!("Set the priority of {name} (PID {pid}) to {priority}")
    }
    pub fn end_pid(pid: u64) -> String {
        format!("End PID {pid}")
    }
    pub fn priority_pid(pid: u64) -> String {
        format!("Change the priority of PID {pid}")
    }
    pub fn start_service(name: &str) -> String {
        format!("Start service {name}")
    }
    pub fn stop_service(name: &str) -> String {
        format!("Stop service {name}")
    }
    pub fn restart_service(name: &str) -> String {
        format!("Restart service {name}")
    }
    pub fn enable_startup(name: &str) -> String {
        format!("Enable startup app {name}")
    }
    pub fn disable_startup(name: &str) -> String {
        format!("Disable startup app {name}")
    }
    pub fn change_startup(name: &str) -> String {
        format!("Change startup app {name}")
    }
    pub fn gone(pid: u64) -> String {
        format!("The process with PID {pid} has ended (or doesn't exist).")
    }
    pub fn replaced(pid: u64, name: &str) -> String {
        format!("PID {pid} is now {name}, and its start time doesn't match. Nothing was changed.")
    }
    pub fn no_service(name: &str) -> String {
        format!("There's no service named {name}.")
    }
    pub fn still_reading(what: &str) -> String {
        format!("Still reading {what}. Try again in a few seconds.")
    }
    pub fn cant_read(what: &str, why: &str) -> String {
        format!("Couldn't read {what}: {why}")
    }
}
