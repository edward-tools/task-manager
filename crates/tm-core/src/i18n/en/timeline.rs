//! 1.3 時間軸畫面的字。

pub fn only_windows() -> &'static str {
    "Windows events only"
}
pub fn only_ai_tm() -> &'static str {
    "TM AI actions only"
}
pub fn only_ai_fm() -> &'static str {
    "FM AI actions only"
}
pub fn task(id: &str, count: usize, first: &str) -> String {
    format!("Same request ({id}) · {count} actions: {first}")
}
pub fn install_note() -> &'static str {
    "Installs and removals cover programs installed with an .msi (Windows Installer); others may not show up."
}
pub fn legend_update() -> &'static str {
    "Windows Update"
}
pub fn legend_install() -> &'static str {
    "Install and remove"
}
pub fn legend_power() -> &'static str {
    "Startup and shutdown"
}
pub fn legend_incident() -> &'static str {
    "Snapshot"
}

pub fn report_recent() -> &'static str {
    "Summarize last 30 minutes"
}
pub fn selected(from: &str, to: &str) -> String {
    format!("Selected {from} – {to}")
}
pub fn report_picked() -> &'static str {
    "Summarize this period"
}
pub fn report_title() -> &'static str {
    "What just happened"
}
pub fn report_loading() -> &'static str {
    "Putting it together…"
}
pub fn report_save() -> &'static str {
    "Save as text"
}
pub fn report_copy() -> &'static str {
    "Copy"
}
pub fn report_copied() -> &'static str {
    "Copied"
}
pub fn report_saved() -> &'static str {
    "Saved as a text file"
}
pub fn report_failed(why: &str) -> String {
    format!("Couldn't put the summary together: {why}")
}
pub fn report_save_failed(why: &str) -> String {
    format!("The text file wasn't saved: {why}")
}
pub fn report_file() -> &'static str {
    "What just happened"
}
pub fn close() -> &'static str {
    "Close"
}

pub fn incidents() -> &'static str {
    "Incident snapshots"
}
pub fn open_incident() -> &'static str {
    "Open snapshot"
}
pub fn open() -> &'static str {
    "Open"
}
pub fn incidents_all(count: usize) -> String {
    format!("Show all snapshots ({count})")
}
pub fn incident_gone() -> &'static str {
    "That snapshot no longer exists"
}
pub fn incident_unreadable(why: &str) -> String {
    format!("Couldn't read that snapshot: {why}")
}
pub fn incident_partial() -> &'static str {
    "The following 2 minutes haven't been collected yet."
}
pub fn incident_usage() -> &'static str {
    "CPU usage, 2 minutes before and after"
}
pub fn incident_no_usage() -> &'static str {
    "No usage was recorded then"
}
pub fn incident_programs() -> &'static str {
    "Busiest programs at that moment"
}
pub fn incident_events() -> &'static str {
    "Events around then"
}
pub fn column_name() -> &'static str {
    "Name"
}
pub fn column_memory() -> &'static str {
    "Memory"
}
pub fn column_disk() -> &'static str {
    "Disk"
}
pub fn column_network() -> &'static str {
    "Network"
}

pub fn incidents_title() -> &'static str {
    "Incident snapshots"
}
pub fn incidents_note(count: usize) -> String {
    format!(
        "When an alert appears, a program crashes or something serious happens, the usage 2 minutes before and after is saved. Up to 50, 30 days, 20 MB in total. Saved now: {count}."
    )
}
pub fn incidents_clear() -> &'static str {
    "Clear snapshots"
}
pub fn incidents_clear_body() -> &'static str {
    "Clear all incident snapshots? They can't be brought back."
}
pub fn incidents_clear_ok() -> &'static str {
    "Clear"
}
pub fn incidents_clear_failed(why: &str) -> String {
    format!("The snapshots weren't cleared: {why}")
}

pub fn serious_title() -> &'static str {
    "Serious event alerts"
}
pub fn serious_note() -> &'static str {
    "Blue screens or unexpected shutdowns, disk errors, hardware errors, and a program crashing 3 or more times in 10 minutes. Each kind at most once every 6 hours."
}
pub fn ignored_crash() -> &'static str {
    "Blue screen and unexpected shutdown alerts"
}
pub fn ignored_disk() -> &'static str {
    "Disk error alerts"
}
pub fn ignored_hardware() -> &'static str {
    "Hardware error alerts"
}
pub fn ignored_program(name: &str) -> String {
    format!("Alerts that \"{name}\" keeps crashing")
}
pub fn dont_again() -> &'static str {
    "Don't alert again"
}

/// 事件清單「類別」那一欄多寬（要放得下最長的那一個）。
pub fn category_width() -> f32 {
    148.
}
