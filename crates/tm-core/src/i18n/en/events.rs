//! Words for the event timeline.

pub mod category {
    pub fn crash() -> &'static str {
        "Crash"
    }
    pub fn disk() -> &'static str {
        "Disk"
    }
    pub fn display() -> &'static str {
        "Graphics"
    }
    pub fn memory() -> &'static str {
        "Memory"
    }
    pub fn program() -> &'static str {
        "Program"
    }
    pub fn service() -> &'static str {
        "Service"
    }
    pub fn ai() -> &'static str {
        "AI action"
    }
    pub fn hardware() -> &'static str {
        "Hardware"
    }
    pub fn update() -> &'static str {
        "Windows Update"
    }
    pub fn install() -> &'static str {
        "Installs and removals"
    }
    pub fn power() -> &'static str {
        "Startup and shutdown"
    }
}

pub mod text {
    pub fn blue_screen(code: u32) -> String {
        format!("Blue screen, code 0x{code:X}")
    }
    pub fn unclean() -> &'static str {
        "The PC did not shut down properly"
    }
    pub fn disk_named(number: u32, model: &str) -> String {
        format!("Disk {number} ({model})")
    }
    pub fn disk_number(number: u32) -> String {
        format!("Disk {number}")
    }
    pub fn disk_raw(raw: &str) -> String {
        format!("Disk controller ({raw})")
    }
    pub fn reset(disk: &str) -> String {
        format!("{disk} stopped responding; Windows reset the connection")
    }
    pub fn controller(disk: &str) -> String {
        format!("{disk}: controller error")
    }
    pub fn bad_block(disk: &str) -> String {
        format!("{disk} has a bad block")
    }
    pub fn paging(disk: &str) -> String {
        format!("{disk}: error while paging")
    }
    pub fn retried(disk: &str) -> String {
        format!("{disk}: read or write failed and was retried")
    }
    pub fn failed(disk: &str) -> String {
        format!("{disk}: read or write failed with a hardware error")
    }
    pub fn display() -> &'static str {
        "The graphics card stopped responding and recovered"
    }
    pub fn memory() -> &'static str {
        "Memory is almost full"
    }
    pub fn program_crash(name: &str) -> String {
        format!("{name} crashed")
    }
    pub fn program_hang(name: &str) -> String {
        format!("{name} stopped responding")
    }
    pub fn service(name: &str) -> String {
        format!("Service \"{name}\" stopped unexpectedly")
    }
    pub fn hardware() -> &'static str {
        "The hardware reported an error (WHEA)"
    }
    pub fn updated(title: &str) -> String {
        format!("Windows update installed: {title}")
    }
    pub fn update_failed(title: &str) -> String {
        format!("Windows update failed: {title}")
    }
    pub fn installed(what: &str) -> String {
        format!("Installed {what}")
    }
    pub fn install_failed(what: &str) -> String {
        format!("Installing {what} did not succeed")
    }
    pub fn removed(what: &str) -> String {
        format!("Removed {what}")
    }
    pub fn remove_failed(what: &str) -> String {
        format!("Removing {what} did not succeed")
    }
    pub fn boot() -> &'static str {
        "The PC started"
    }
    pub fn shutdown() -> &'static str {
        "The PC shut down"
    }
}

pub mod ai {
    pub fn not_agreed() -> &'static str {
        "you didn't allow it"
    }
    pub fn said_yes() -> &'static str {
        "you said yes"
    }
    pub fn not_asked() -> &'static str {
        "not asked"
    }
    pub fn no_answer() -> &'static str {
        "no answer"
    }
    pub fn done(what: &str) -> String {
        format!("AI did: {what}")
    }
    pub fn asked(what: &str, outcome: &str) -> String {
        format!("AI asked: {what} — {outcome}")
    }
    pub fn failed() -> &'static str {
        "it failed"
    }
    pub fn cancelled() -> &'static str {
        "cancelled"
    }
    pub fn declined() -> &'static str {
        "you said no"
    }
    pub fn timeout() -> &'static str {
        "not confirmed in time, not done"
    }
    pub fn not_allowed() -> &'static str {
        "not allowed, not done"
    }
    pub fn unfinished() -> &'static str {
        "not finished when Task Manager closed"
    }
    pub fn refused() -> &'static str {
        "not done"
    }
    pub fn partial() -> &'static str {
        "only partly done"
    }
}

/// AI actions of File Manager FM (tool codes as in FM's log).
pub mod fm {
    pub fn line(text: &str) -> String {
        format!("File Manager FM | {text}")
    }
    pub fn tool(code: &str) -> String {
        match code {
            "extract" => "Extract",
            "compress" => "Compress",
            "image" => "Convert image",
            "encode" => "Convert encoding",
            "split" => "Split",
            "join" => "Join",
            "mount" => "Mount",
            "unmount" => "Unmount",
            "remote_add" => "Add remote connection",
            "remote_download" => "Download from remote",
            "remote_upload" => "Upload to remote",
            "remote_rename" => "Rename on remote",
            "remote_delete" => "Delete on remote",
            "remote_move" => "Move on remote",
            "propose_rename" => "Rename",
            "propose_move" => "Move",
            "propose_trash" => "Recycle",
            "download_url" => "Download URL",
            "propose_plan" => "Plan",
            "undo" => "Undo",
            other => other,
        }
        .to_owned()
    }
}

pub mod note {
    pub fn system() -> &'static str {
        "crashes, disks, graphics, memory, services, hardware, updates, startup and shutdown"
    }
    pub fn programs() -> &'static str {
        "program crashes"
    }
    pub fn application() -> &'static str {
        "program crashes, installs and removals"
    }
    pub fn ai_log() -> &'static str {
        "AI action log"
    }
    pub fn only_30_days() -> &'static str {
        "Only the last 30 days are searched"
    }
    pub fn since(what: &str, date: &str) -> String {
        format!("Records of {what} go back only to {date}")
    }
    pub fn unreadable(what: &str) -> String {
        format!("Windows records of {what} could not be read (this does not mean nothing happened)")
    }
}

/// "What just happened".
pub mod report {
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
    pub fn peak(what: &str, value: &str, programs: &[String]) -> String {
        if programs.is_empty() {
            format!("{what} peaked at {value}")
        } else {
            format!(
                "{what} peaked at {value} (top then: {})",
                programs.join(", ")
            )
        }
    }
    pub fn alert(line: &str) -> String {
        format!("Alert: {line}")
    }
    pub fn repeated(text: &str, count: usize) -> String {
        format!("{text} ({count} times)")
    }
    pub fn title(from: &str, to: &str) -> String {
        format!("Task Manager TM | What happened from {from} to {to}")
    }
    pub fn nothing() -> &'static str {
        "Nothing was recorded in this period."
    }
    pub fn no_usage() -> &'static str {
        "There is no usage record for this period"
    }
    pub fn alerts_unreadable(error: &str) -> String {
        format!("Could not read past alerts: {error}")
    }
}

pub mod list {
    pub fn title() -> &'static str {
        "What happened in this period"
    }
    pub fn remark() -> &'static str {
        "These happened around the same time. That does not mean one caused another."
    }
    pub fn none() -> &'static str {
        "No problems were recorded in this period"
    }
    pub fn loading() -> &'static str {
        "Reading the Windows event logs…"
    }
    pub fn not_open() -> &'static str {
        "Task Manager was not open then, so there is no usage record"
    }
    pub fn none_seen() -> &'static str {
        "No problems seen in the part that has records"
    }
    pub fn gap_asleep() -> &'static str {
        "The PC was asleep then, so there is no usage record"
    }
    pub fn gap_off() -> &'static str {
        "The PC was off then, so there is no usage record"
    }
    pub fn gap_paused() -> &'static str {
        "Recording was paused then, so there is no usage record"
    }
    pub fn gap_unknown() -> &'static str {
        "There is no usage record for that moment"
    }
    pub fn times(count: usize) -> String {
        format!("{count} times")
    }
    pub fn between(from: &str, to: &str) -> String {
        format!("{from} – {to}")
    }
    pub fn id(provider: &str, id: u32) -> String {
        format!("Source {provider} · event ID {id}")
    }
    pub fn source(provider: &str) -> String {
        format!("Source {provider}")
    }
    pub fn ai_detail(tool: &str, result: &str) -> String {
        format!("Tool {tool} · result {result}")
    }
    pub fn logged_at_boot() -> &'static str {
        "The time is when Windows recorded it after restarting."
    }
    pub fn copy() -> &'static str {
        "Copy"
    }
    pub fn expand() -> &'static str {
        "Expand"
    }
    pub fn collapse() -> &'static str {
        "Collapse"
    }
    pub fn legend_windows() -> &'static str {
        "Windows event"
    }
    pub fn legend_ai() -> &'static str {
        "AI action"
    }
    pub fn legend_alert() -> &'static str {
        "Alert"
    }
    pub fn show_all(count: usize) -> String {
        format!("Show all ({count})")
    }
    pub fn show_more(count: usize) -> String {
        format!("Show 200 more ({count} in all)")
    }
    pub fn marks(count: usize) -> String {
        format!("{count} more")
    }
}
