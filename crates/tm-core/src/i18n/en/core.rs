//! core

pub mod action {
    pub fn gone() -> &'static str {
        "This process has already ended"
    }
    pub fn replaced() -> &'static str {
        "This process has ended and its PID now belongs to another process. Nothing was changed"
    }
    pub fn needs_admin() -> &'static str {
        "Administrator permission is required"
    }
    pub fn cancelled() -> &'static str {
        "Canceled"
    }
    pub fn denied() -> &'static str {
        "Windows didn't allow it"
    }
    pub fn unsupported() -> &'static str {
        "This action isn't available yet"
    }
    pub fn interrupted() -> &'static str {
        "The action was interrupted and returned no result"
    }
    pub fn not_supported() -> &'static str {
        "Not supported"
    }
    pub fn this_program() -> &'static str {
        "this program"
    }
    pub fn end() -> &'static str {
        "End"
    }
    pub fn end_tree() -> &'static str {
        "End process tree"
    }
    pub fn change_priority() -> &'static str {
        "Change priority"
    }
    pub fn turn_on_efficiency() -> &'static str {
        "Turn on Efficiency mode"
    }
    pub fn change() -> &'static str {
        "Change"
    }
    pub fn sign_off_user() -> &'static str {
        "Sign out user"
    }
    pub fn disconnect_user() -> &'static str {
        "Disconnect user"
    }
    pub fn end_critical_body() -> &'static str {
        "Ending this process will cause Windows to become unusable or shut down, causing you to lose any data that hasn't been saved."
    }
    pub fn end_tree_body() -> &'static str {
        "Open programs and every process they started will be forced to close, and you will lose any unsaved data."
    }
    pub fn realtime_body() -> &'static str {
        "Realtime priority can make the whole PC stop responding."
    }
    pub fn priority_body() -> &'static str {
        "Changing the priority of some processes can make the system unstable."
    }
    pub fn efficiency_body() -> &'static str {
        "Efficiency mode lowers process priority and reduces power use. Some programs may become unstable."
    }
    pub fn uac_body() -> &'static str {
        "Changing UAC virtualization can make the program stop working correctly."
    }
    pub fn sign_off_body() -> &'static str {
        "This user's unsaved data will be lost."
    }
    pub fn disconnect_body() -> &'static str {
        "Their programs keep running after you disconnect."
    }
    pub fn end_critical_title(name: &str) -> String {
        format!("Do you want to end the system process \"{name}\"?")
    }
    pub fn end_tree_title(name: &str) -> String {
        format!("Do you want to end the process tree of \"{name}\"?")
    }
    pub fn realtime_title(name: &str) -> String {
        format!("Do you want to set \"{name}\" to realtime priority?")
    }
    pub fn priority_title(name: &str) -> String {
        format!("Do you want to change the priority of \"{name}\"?")
    }
    pub fn efficiency_title(name: &str) -> String {
        format!("Do you want to turn on Efficiency mode for \"{name}\"?")
    }
    pub fn uac_title(name: &str) -> String {
        format!("Do you want to change UAC virtualization for \"{name}\"?")
    }
    pub fn sign_off_title(user: &str) -> String {
        format!("Do you want to sign out {user}?")
    }
    pub fn disconnect_title(user: &str) -> String {
        format!("Do you want to disconnect {user}?")
    }
}

pub mod model {
    pub fn apps() -> &'static str {
        "Apps"
    }
    pub fn background() -> &'static str {
        "Background processes"
    }
    pub fn windows() -> &'static str {
        "Windows processes"
    }
    pub fn running() -> &'static str {
        "Running"
    }
    pub fn suspended() -> &'static str {
        "Suspended"
    }
    pub fn not_responding() -> &'static str {
        "Not responding"
    }
    pub fn power_very_low() -> &'static str {
        "Very low"
    }
    pub fn power_low() -> &'static str {
        "Low"
    }
    pub fn power_moderate() -> &'static str {
        "Moderate"
    }
    pub fn power_high() -> &'static str {
        "High"
    }
    pub fn power_very_high() -> &'static str {
        "Very high"
    }
    pub fn verified() -> &'static str {
        "Verified"
    }
    pub fn unsigned() -> &'static str {
        "Unsigned"
    }
    pub fn invalid() -> &'static str {
        "Failed verification"
    }
    pub fn unreadable() -> &'static str {
        "Can't read"
    }
    pub fn not_checked_network() -> &'static str {
        "Not checked (network location)"
    }
    pub fn priority_low() -> &'static str {
        "Low"
    }
    pub fn priority_below_normal() -> &'static str {
        "Below normal"
    }
    pub fn priority_normal() -> &'static str {
        "Normal"
    }
    pub fn priority_above_normal() -> &'static str {
        "Above normal"
    }
    pub fn priority_high() -> &'static str {
        "High"
    }
    pub fn priority_realtime() -> &'static str {
        "Realtime"
    }
    pub fn service_running() -> &'static str {
        "Running"
    }
    pub fn service_stopped() -> &'static str {
        "Stopped"
    }
    pub fn service_starting() -> &'static str {
        "Starting"
    }
    pub fn service_stopping() -> &'static str {
        "Stopping"
    }
    pub fn service_continuing() -> &'static str {
        "Resuming"
    }
    pub fn service_pausing() -> &'static str {
        "Pausing"
    }
    pub fn service_paused() -> &'static str {
        "Paused"
    }
    pub fn impact_none() -> &'static str {
        "None"
    }
    pub fn impact_not_measured() -> &'static str {
        "Not measured"
    }
    pub fn impact_low() -> &'static str {
        "Low"
    }
    pub fn impact_medium() -> &'static str {
        "Medium"
    }
    pub fn impact_high() -> &'static str {
        "High"
    }
    pub fn needs_location() -> &'static str {
        "Needs Windows location permission"
    }
    pub fn incomplete() -> &'static str {
        "The query was incomplete"
    }
    pub fn timed_out() -> &'static str {
        "The Windows query timed out"
    }
    pub fn loading() -> &'static str {
        "Loading"
    }
    pub fn needs_admin() -> &'static str {
        "Administrator permission is required"
    }
    pub fn unsupported() -> &'static str {
        "Not provided by Windows, or not supported by this device"
    }
}

pub mod field {
    pub fn name() -> &'static str {
        "Name"
    }
    pub fn kind() -> &'static str {
        "Type"
    }
    pub fn status() -> &'static str {
        "Status"
    }
    pub fn publisher() -> &'static str {
        "Publisher"
    }
    pub fn signature() -> &'static str {
        "Signature"
    }
    pub fn image() -> &'static str {
        "Process name"
    }
    pub fn package() -> &'static str {
        "Package name"
    }
    pub fn user() -> &'static str {
        "User name"
    }
    pub fn session() -> &'static str {
        "Session ID"
    }
    pub fn job() -> &'static str {
        "Job object ID"
    }
    pub fn cputime() -> &'static str {
        "CPU time"
    }
    pub fn cpuutility() -> &'static str {
        "CPU utility"
    }
    pub fn cycles() -> &'static str {
        "Cycles"
    }
    pub fn workingset() -> &'static str {
        "Working set (memory)"
    }
    pub fn peakws() -> &'static str {
        "Peak working set (memory)"
    }
    pub fn wsdelta() -> &'static str {
        "Working set delta (memory)"
    }
    pub fn memory() -> &'static str {
        "Memory"
    }
    pub fn privatews() -> &'static str {
        "Memory (private working set)"
    }
    pub fn sharedws() -> &'static str {
        "Memory (shared working set)"
    }
    pub fn commit() -> &'static str {
        "Commit size"
    }
    pub fn pagedpool() -> &'static str {
        "Paged pool"
    }
    pub fn nonpagedpool() -> &'static str {
        "NP pool"
    }
    pub fn pagefaults() -> &'static str {
        "Page faults"
    }
    pub fn pfdelta() -> &'static str {
        "PF delta"
    }
    pub fn priority() -> &'static str {
        "Base priority"
    }
    pub fn handles() -> &'static str {
        "Handles"
    }
    pub fn threads() -> &'static str {
        "Threads"
    }
    pub fn userobjects() -> &'static str {
        "User objects"
    }
    pub fn gdiobjects() -> &'static str {
        "GDI objects"
    }
    pub fn ioreads() -> &'static str {
        "I/O reads"
    }
    pub fn iowrites() -> &'static str {
        "I/O writes"
    }
    pub fn ioother() -> &'static str {
        "I/O other"
    }
    pub fn ioreadbytes() -> &'static str {
        "I/O read bytes"
    }
    pub fn iowritebytes() -> &'static str {
        "I/O write bytes"
    }
    pub fn iootherbytes() -> &'static str {
        "I/O other bytes"
    }
    pub fn path() -> &'static str {
        "Image path name"
    }
    pub fn cmdline() -> &'static str {
        "Command line"
    }
    pub fn oscontext() -> &'static str {
        "Operating system context"
    }
    pub fn platform() -> &'static str {
        "Platform"
    }
    pub fn arch() -> &'static str {
        "Architecture"
    }
    pub fn elevated() -> &'static str {
        "Elevated"
    }
    pub fn uac() -> &'static str {
        "UAC virtualization"
    }
    pub fn description() -> &'static str {
        "Description"
    }
    pub fn dep() -> &'static str {
        "Data execution prevention"
    }
    pub fn enterprise() -> &'static str {
        "Enterprise context"
    }
    pub fn throttling() -> &'static str {
        "Power throttling"
    }
    pub fn disk() -> &'static str {
        "Disk"
    }
    pub fn network() -> &'static str {
        "Network"
    }
    pub fn gpuengine() -> &'static str {
        "GPU engine"
    }
    pub fn gpudedicated() -> &'static str {
        "Dedicated GPU memory"
    }
    pub fn gpushared() -> &'static str {
        "Shared GPU memory"
    }
    pub fn stackprotection() -> &'static str {
        "Hardware-enforced Stack Protection"
    }
    pub fn cfg() -> &'static str {
        "Extended Control Flow Guard"
    }
    pub fn dpi() -> &'static str {
        "DPI awareness"
    }
    pub fn isolation() -> &'static str {
        "Isolation"
    }
    pub fn npuengine() -> &'static str {
        "NPU engine"
    }
    pub fn npudedicated() -> &'static str {
        "Dedicated NPU memory"
    }
    pub fn npushared() -> &'static str {
        "Shared NPU memory"
    }
    pub fn power() -> &'static str {
        "Power usage (estimate)"
    }
    pub fn powertrend() -> &'static str {
        "Power usage trend (estimate)"
    }
    pub fn efficiency() -> &'static str {
        "Efficiency mode"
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
        "Yes"
    }
    pub fn no() -> &'static str {
        "No"
    }
    pub fn enabled() -> &'static str {
        "Enabled"
    }
    pub fn disabled() -> &'static str {
        "Disabled"
    }
    pub fn on() -> &'static str {
        "On"
    }
}

pub mod settings {
    pub fn speed_high() -> &'static str {
        "High"
    }
    pub fn speed_normal() -> &'static str {
        "Normal"
    }
    pub fn speed_low() -> &'static str {
        "Low"
    }
    pub fn speed_paused() -> &'static str {
        "Paused"
    }
    pub fn cpu() -> &'static str {
        "CPU"
    }
    pub fn memory() -> &'static str {
        "Memory"
    }
    pub fn disk() -> &'static str {
        "Disk"
    }
    pub fn network() -> &'static str {
        "Network"
    }
    pub fn gpu() -> &'static str {
        "GPU"
    }
    pub fn broken(path: &str) -> String {
        format!(
            "The settings file couldn't be read, so default settings are used. The original file is kept at {path}"
        )
    }
}

pub mod alert {
    pub fn cpu(percent: &str, seconds: u32) -> String {
        if seconds == 1 {
            format!("CPU at {percent} for over 1 second")
        } else {
            format!("CPU at {percent} for over {seconds} seconds")
        }
    }
    pub fn memory(percent: &str, seconds: u32) -> String {
        if seconds == 1 {
            format!("Low memory: {percent} in use for over 1 second")
        } else {
            format!("Low memory: {percent} in use for over {seconds} seconds")
        }
    }
    pub fn process_cpu(name: &str, pid: u32, percent: &str, seconds: u32) -> String {
        if seconds == 1 {
            format!("{name} (PID {pid}) using {percent} CPU for over 1 second")
        } else {
            format!("{name} (PID {pid}) using {percent} CPU for over {seconds} seconds")
        }
    }
    pub fn process_memory(name: &str, pid: u32, size: &str, seconds: u32) -> String {
        if seconds == 1 {
            format!("{name} (PID {pid}) using {size} of memory for over 1 second")
        } else {
            format!("{name} (PID {pid}) using {size} of memory for over {seconds} seconds")
        }
    }
    pub fn disk(letter: &str, limit: &str, free: &str, seconds: u64) -> String {
        if seconds == 1 {
            format!("Disk {letter} has less than {limit} free ({free} left) for over 1 second")
        } else {
            format!(
                "Disk {letter} has less than {limit} free ({free} left) for over {seconds} seconds"
            )
        }
    }
    pub fn top(text: &str, list: &[String]) -> String {
        format!("{text}. Top processes: {}", list.join(", "))
    }
    pub fn crashing(name: &str, count: u32) -> String {
        format!("{name} crashed {count} times within 10 minutes")
    }
}

pub mod record {
    pub fn cpu_unreadable(error: &str) -> String {
        format!("Couldn't read the CPU time record; it will be retried at the next save: {error}")
    }
    pub fn busy() -> &'static str {
        "The record file stays locked by another program"
    }
    pub fn write_interrupted() -> &'static str {
        "Writing the file was interrupted"
    }
    pub fn write_unfinished() -> &'static str {
        "The record file couldn't be written in time"
    }
    pub fn cpu_broken(path: &str) -> String {
        format!(
            "The CPU time record couldn't be read, so recording restarted. The original file is kept at {path}"
        )
    }
    pub fn history_broken(path: &str) -> String {
        format!("Some history couldn't be read. The original file is kept at {path}")
    }
    pub fn history_write_failed(error: &str) -> String {
        format!("Couldn't write history: {error}")
    }
    pub fn history_skipped(path: &str) -> String {
        format!("Unreadable records were skipped: {path}")
    }
    pub fn read_failed(error: &str) -> String {
        format!("Couldn't read records: {error}")
    }
}

pub mod format {
    pub fn rate(value: &str) -> String {
        format!("{value} MB/s")
    }
    pub fn now() -> &'static str {
        "now"
    }
    pub fn seconds_ago(seconds: u64) -> String {
        if seconds == 1 {
            "1 second ago".to_owned()
        } else {
            format!("{seconds} seconds ago")
        }
    }
    pub fn minutes_ago(minutes: u64, seconds: u64) -> String {
        format!("{minutes} min {seconds:02} sec ago")
    }
}

pub mod hotkey {
    pub fn builtin() -> &'static str {
        "Ctrl+Shift+Esc belongs to the built-in Task Manager and isn't intercepted."
    }
    pub fn bad_key() -> &'static str {
        "This key can't be a shortcut. Use a letter, number, function key, or arrow key."
    }
    pub fn need_modifier() -> &'static str {
        "Combine it with Ctrl, Alt, or the Windows key."
    }
    pub fn reserved() -> &'static str {
        "Ctrl+Alt+Delete is reserved by Windows."
    }
}

pub mod origin {
    pub fn indent() -> &'static str {
        "    "
    }
    pub fn unreadable() -> &'static str {
        "    Can't read"
    }
    pub fn parents() -> &'static str {
        "Parent programs"
    }
    pub fn none() -> &'static str {
        "None"
    }
    pub fn services() -> &'static str {
        "Services"
    }
    pub fn not_service() -> &'static str {
        "Not a service"
    }
    pub fn late() -> &'static str {
        "Took too long; not finished this time"
    }
    pub fn startup() -> &'static str {
        "Startup apps (matched by path; may have started it)"
    }
    pub fn no_startup() -> &'static str {
        "None point to this file"
    }
    pub fn tasks() -> &'static str {
        "Scheduled tasks (matched by path; may have started it)"
    }
    pub fn no_tasks() -> &'static str {
        "None run this file"
    }
    pub fn crashes() -> &'static str {
        "Crashes of the same file name in the last 30 days"
    }
    pub fn partial() -> &'static str {
        "Some items couldn't be read without permission, so this may be incomplete"
    }
    pub fn source_startup() -> &'static str {
        "Startup apps"
    }
    pub fn source_tasks() -> &'static str {
        "Scheduled tasks"
    }
    pub fn source_crashes() -> &'static str {
        "Crash records"
    }
    pub fn parent(name: &str, pid: u32) -> String {
        format!("{name} (PID {pid})")
    }
    pub fn parent_ended(pid: u32) -> String {
        format!("PID {pid} (ended)")
    }
}

pub mod requests {
    pub fn display() -> &'static str {
        "Keeping the screen on"
    }
    pub fn system() -> &'static str {
        "Keeping the PC awake"
    }
    pub fn away_mode() -> &'static str {
        "Using away mode (looks asleep but is still awake)"
    }
    pub fn execution() -> &'static str {
        "Keeping programs running"
    }
    pub fn perf_boost() -> &'static str {
        "Requesting a performance boost"
    }
    pub fn lock_screen() -> &'static str {
        "Keeping the lock screen on"
    }
    pub fn process() -> &'static str {
        "Program"
    }
    pub fn service() -> &'static str {
        "Service"
    }
    pub fn driver() -> &'static str {
        "Driver"
    }
    pub fn nobody() -> &'static str {
        "No program is asking the PC to stay awake right now."
    }
    pub fn entry(kind: &str, who: &str) -> String {
        format!("• {kind}: {who}")
    }
    pub fn unknown_entry(line: &str) -> String {
        format!("• {line}")
    }
    pub fn reason(line: &str) -> String {
        format!("    Reason: {line}")
    }
}

pub mod slow {
    pub fn recovering() -> &'static str {
        " (recovering)"
    }
    pub fn memory_left(percent: &str) -> String {
        format!("{percent} memory left")
    }
    pub fn cpu_usage(percent: &str) -> String {
        format!("CPU at {percent}")
    }
    pub fn disk_name(number: u32) -> String {
        format!("Disk {number}")
    }
    pub fn disk_busy(name: &str, percent: &str) -> String {
        format!("{name} {percent} busy")
    }
    pub fn cpu_limit(percent: &str) -> String {
        format!("CPU performance limit {percent} (reported by Windows)")
    }
    pub fn top() -> &'static str {
        "Top process"
    }
    pub fn busiest() -> &'static str {
        "Most read and write"
    }
    pub fn busiest_all_disks() -> &'static str {
        "Most read and write (all disks combined)"
    }
    pub fn with_top(head: &str, verb: &str, name: &str, amount: &str) -> String {
        format!("{head}. {verb}: {name} {amount}")
    }
}

pub mod timeline {
    pub fn minute() -> &'static str {
        "60 seconds"
    }
    pub fn half_hour() -> &'static str {
        "30 minutes"
    }
    pub fn day() -> &'static str {
        "24 hours"
    }
    pub fn week() -> &'static str {
        "7 days"
    }
    pub fn month() -> &'static str {
        "30 days"
    }
    pub fn asleep() -> &'static str {
        "PC asleep"
    }
    pub fn off() -> &'static str {
        "PC off"
    }
    pub fn paused() -> &'static str {
        "Recording paused"
    }
    pub fn closed() -> &'static str {
        "TM wasn't running"
    }
    pub fn unknown() -> &'static str {
        "No records"
    }
}

pub mod source {
    pub fn demo_unsupported() -> &'static str {
        "Not supported with demo data"
    }
}
