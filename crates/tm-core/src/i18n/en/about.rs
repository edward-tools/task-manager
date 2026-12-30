//! about

pub fn user_placeholder() -> &'static str {
    "<user>"
}
pub fn not_saving() -> &'static str {
    "Not saved this time"
}
pub fn about_text(version: &str, built: &str, folder: &str, data: &str) -> String {
    format!(
        "Version {version} (built {built})\nInstalled in: {folder}\nSettings and history: {data}\nPublisher: Edward    License: MIT"
    )
}
pub fn heading() -> &'static str {
    "Help and about"
}
pub fn manual_title() -> &'static str {
    "User guide"
}
pub fn manual_note() -> &'static str {
    "Or press F1. It's on this PC, so it works offline."
}
pub fn open_manual() -> &'static str {
    "Open user guide"
}
pub fn whats_new() -> &'static str {
    "What's new in this version"
}
pub fn version_line(version: &str) -> String {
    format!("Version {version}")
}
pub fn see_whats_new() -> &'static str {
    "See what's new"
}
pub fn about_title() -> &'static str {
    "About Task Manager TM"
}
pub fn copy_version() -> &'static str {
    "Copy version info"
}
pub fn version_copied() -> &'static str {
    "Version info copied"
}
pub fn project_title() -> &'static str {
    "Project address"
}
pub fn copy_address() -> &'static str {
    "Copy address"
}
pub fn address_copied() -> &'static str {
    "Address copied"
}
pub fn packages_title() -> &'static str {
    "Open source packages"
}
pub fn packages_note() -> &'static str {
    "The packages this program uses and their licenses."
}
pub fn see_licenses() -> &'static str {
    "View licenses"
}
pub fn license_list() -> &'static str {
    "package license list"
}
pub fn report(version: &str, built: &str, build: u32, folder: &str) -> String {
    format!(
        "Task Manager TM {version} (built {built})\nWindows build {build}\nInstalled in {folder}"
    )
}
pub fn document_missing(what: &str, path: &str) -> String {
    format!(
        "Couldn't find the {what}: {path}. Only installed versions have it in the program folder."
    )
}
