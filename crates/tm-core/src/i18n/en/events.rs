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
}

pub mod ai {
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
}

pub mod note {
    pub fn system() -> &'static str {
        "crashes, disks, graphics, memory and services"
    }
    pub fn application() -> &'static str {
        "program crashes"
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
