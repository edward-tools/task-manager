//! Security notices. Worded as "worth a look", never as a verdict.

pub fn banner(count: usize) -> String {
    if count == 1 {
        "1 thing to look at".into()
    } else {
        format!("{count} things to look at")
    }
}
pub fn show() -> &'static str {
    "Show"
}
pub fn hide() -> &'static str {
    "Hide"
}
pub fn known() -> &'static str {
    "I know about this"
}
pub fn first_seen(time: &str) -> String {
    format!("First seen {time}")
}
pub fn why_label(why: &str) -> String {
    format!("Why it matters: {why}")
}
pub fn advice_label(advice: &str) -> String {
    format!("What to do: {advice}")
}
pub fn seen_label(what: &str) -> String {
    format!("What was seen: {what}")
}
/// Changes on the timeline: why they are worth a look.
pub mod change_why {
    pub fn startup() -> &'static str {
        "It runs by itself at sign-in; installers add these, and malware often uses one to come back"
    }
    pub fn service() -> &'static str {
        "A service runs in the background, usually with high privileges"
    }
    pub fn task() -> &'static str {
        "A scheduled task can run a program in the background on a timer"
    }
    pub fn exclusion() -> &'static str {
        "Antivirus does not check excluded places"
    }
    pub fn log_cleared() -> &'static str {
        "Clearing a log can be a way to hide what was done"
    }
    pub fn detection() -> &'static str {
        "Defender judged it harmful or unwanted"
    }
}
/// Changes on the timeline: what to do.
pub mod change_advice {
    pub fn startup() -> &'static str {
        "Check the Startup apps page to see whether you know it; if not, disable it and run a scan."
    }
    pub fn service() -> &'static str {
        "Normal right after installing software or a driver; otherwise find it on the Services page and run a scan."
    }
    pub fn task() -> &'static str {
        "Open Task Scheduler to see what it runs; if you don't know it, disable it."
    }
    pub fn exclusion() -> &'static str {
        "If you didn't add it, remove the exclusion in Windows Security and run a scan."
    }
    pub fn log_cleared() -> &'static str {
        "If neither you nor a management tool cleared it, disconnect from the network and run a scan."
    }
}
pub fn row_note(title: &str) -> String {
    format!("Worth a look: {title}")
}
pub fn notification_title() -> &'static str {
    "Something is worth a look"
}
pub fn line(title: &str, subject: &str) -> String {
    format!("{title}: {subject}")
}
pub fn filter() -> &'static str {
    "Security"
}
pub fn setting() -> &'static str {
    "Security notices"
}
pub fn setting_note() -> &'static str {
    "Mentions things that look out of the ordinary. Notices only: nothing is blocked or ended."
}
pub fn ignored_title(count: usize) -> String {
    format!("Dismissed: {count}")
}
pub fn ignored_none() -> &'static str {
    "Nothing dismissed"
}
pub fn restore() -> &'static str {
    "Remind me again"
}

/// 這一類這次沒查到。
pub fn unanswered(category: &str) -> &'static str {
    match category {
        "protection" => "Windows protection status was not read",
        "entries" => "Startup entries, services and scheduled tasks were not read",
        "events" => "Defender and system event logs were not read (fully or partly)",
        _ => "Listening programs were not read",
    }
}
pub fn switched_off() -> &'static str {
    "Security notices are off; nothing was checked"
}

pub mod title {
    pub fn windows_update_old() -> &'static str {
        "Windows hasn't been updated in a long time"
    }
    pub fn webview2_old() -> &'static str {
        "WebView2 hasn't been updated in a long time"
    }
    pub fn wrong_place() -> &'static str {
        "System program name in the wrong place"
    }
    pub fn wrong_parent() -> &'static str {
        "System program started by the wrong program"
    }
    pub fn lookalike() -> &'static str {
        "Name looks like a system program"
    }
    pub fn unsigned_temp() -> &'static str {
        "Unsigned program running from a temporary or download folder"
    }
    pub fn unsigned_admin() -> &'static str {
        "Unsigned program with administrator rights"
    }
    pub fn bad_signature() -> &'static str {
        "Signature does not verify"
    }
    pub fn app_shell() -> &'static str {
        "A document app or browser started a command tool"
    }
    pub fn hidden_powershell() -> &'static str {
        "PowerShell with a hidden window"
    }
    pub fn run_dialog() -> &'static str {
        "Run history holds what looks like a pasted command"
    }
    pub fn antivirus_off() -> &'static str {
        "Virus protection is off or needs attention"
    }
    pub fn firewall_off() -> &'static str {
        "Firewall is off or needs attention"
    }
    pub fn smartscreen_off() -> &'static str {
        "SmartScreen is off"
    }
    pub fn blocklist_off() -> &'static str {
        "The vulnerable driver blocklist is off"
    }
    pub fn memory_integrity_off() -> &'static str {
        "Memory integrity was turned off"
    }
    pub fn detection() -> &'static str {
        "Defender found something"
    }
    pub fn remote_control() -> &'static str {
        "Remote control software appeared"
    }
    pub fn new_listener() -> &'static str {
        "Unsigned program listening on an external network interface"
    }
}

pub mod fact {
    pub fn windows_update_old(date: &str, days: &str) -> String {
        format!("Windows last installed a cumulative update on {date}, {days} days ago")
    }
    pub fn webview2_old(date: &str, days: &str) -> String {
        format!("The WebView2 in use was installed on {date}, {days} days ago")
    }
    pub fn wrong_place(name: &str, path: &str) -> String {
        format!("{name} is at {path}")
    }
    pub fn wrong_parent(name: &str, parent: &str) -> String {
        format!("{name} was started by {parent}")
    }
    pub fn lookalike(name: &str, system: &str, path: &str) -> String {
        format!("{name} is close to the system's {system}; it is at {path}")
    }
    pub fn unsigned_temp(name: &str, path: &str) -> String {
        format!("{name} is unsigned and is at {path}")
    }
    pub fn unsigned_admin(name: &str, path: &str) -> String {
        format!("{name} is unsigned, runs as administrator, and is at {path}")
    }
    pub fn bad_signature(name: &str, path: &str) -> String {
        format!("The signature of {name} is invalid or revoked; it is at {path}")
    }
    pub fn app_shell(parent: &str, name: &str) -> String {
        format!("{parent} started {name}")
    }
    pub fn hidden_powershell(name: &str, how: &str, code: &str) -> String {
        if how == "download" {
            format!(
                "{name} hides its window and its command contains download instructions (command code {code})"
            )
        } else {
            format!("{name} hides its window and its command is encoded (command code {code})")
        }
    }
    pub fn run_dialog(program: &str, code: &str) -> String {
        format!(
            "Run (Win+R) history holds a {program} command written to download from the network or run encoded text (command code {code})"
        )
    }
    pub fn antivirus_off() -> &'static str {
        "Windows Security Center reports virus protection is not healthy"
    }
    pub fn firewall_off() -> &'static str {
        "Windows Security Center reports the firewall is not healthy"
    }
    pub fn smartscreen_off() -> &'static str {
        "The Windows SmartScreen setting is off"
    }
    pub fn blocklist_off() -> &'static str {
        "The Microsoft vulnerable driver blocklist setting is off"
    }
    pub fn memory_integrity_off() -> &'static str {
        "Memory integrity was on before and is off now"
    }
    pub fn detection(name: &str) -> String {
        format!("Defender recorded within the last day: {name}")
    }
    pub fn remote_control(name: &str) -> String {
        format!("{name} is running and was not seen before")
    }
    pub fn new_listener(name: &str, path: &str) -> String {
        format!("{name} is listening on an external network interface; it is at {path}")
    }
}

pub mod why {
    pub fn windows_update_old() -> &'static str {
        "Monthly cumulative updates carry security fixes; without them known holes stay open"
    }
    pub fn webview2_old() -> &'static str {
        "Many programs use it to show web content, and old versions keep known holes"
    }
    pub fn wrong_place() -> &'static str {
        "Some malware hides elsewhere under a system program's name"
    }
    pub fn wrong_parent() -> &'static str {
        "Windows always starts it from one particular program"
    }
    pub fn lookalike() -> &'static str {
        "A near-identical name is a common disguise"
    }
    pub fn unsigned_temp() -> &'static str {
        "Downloaded programs that nobody signed often run from these places"
    }
    pub fn unsigned_admin() -> &'static str {
        "It can change the whole computer and nobody is named as responsible"
    }
    pub fn bad_signature() -> &'static str {
        "The file may have been altered, or the publisher's certificate withdrawn"
    }
    pub fn app_shell() -> &'static str {
        "Malicious documents and pages often use command tools for their next step"
    }
    pub fn hidden_powershell() -> &'static str {
        "Hiding both the window and the command is a common trick; management tools sometimes do it too"
    }
    pub fn run_dialog() -> &'static str {
        "Fake verification pages trick people into pasting a command into Win+R"
    }
    pub fn antivirus_off() -> &'static str {
        "Without real-time protection new files are not checked"
    }
    pub fn firewall_off() -> &'static str {
        "Other computers on the same network may connect in directly"
    }
    pub fn smartscreen_off() -> &'static str {
        "Unknown downloaded programs run without a warning"
    }
    pub fn blocklist_off() -> &'static str {
        "Attackers often bring a vulnerable driver to switch protection off"
    }
    pub fn memory_integrity_off() -> &'static str {
        "One layer against malicious drivers is gone"
    }
    pub fn detection() -> &'static str {
        "Windows' virus protection considers it a problem"
    }
    pub fn remote_control() -> &'static str {
        "Scammers often ask people to install remote control software"
    }
    pub fn new_listener() -> &'static str {
        "Other computers can reach it if the firewall allows"
    }
}

pub mod advice {
    pub fn windows_update() -> &'static str {
        "Go to Settings → Windows Update and choose Check for updates, then restart when it is done."
    }
    pub fn webview2() -> &'static str {
        "It normally updates itself: restart the PC, leave it online for a while, and look again. If it still has not changed, install the latest version from Microsoft's WebView2 download page."
    }
    pub fn impostor() -> &'static str {
        "Open the file location and check you recognize it; if not, scan the computer."
    }
    pub fn unsigned() -> &'static str {
        "Check that you downloaded it and meant to run it; if so, press \"I know about this\"."
    }
    pub fn shell() -> &'static str {
        "Think whether you or a tool you installed did this; if not, disconnect and scan."
    }
    pub fn run_dialog() -> &'static str {
        "If you pasted it because a web page told you to: disconnect, scan, and change important passwords."
    }
    pub fn protection() -> &'static str {
        "If you did not turn it off, turn it back on in Windows Security."
    }
    pub fn detection() -> &'static str {
        "See what was done under Protection history in Windows Security."
    }
    pub fn remote_control() -> &'static str {
        "If you did not install it, or a caller asked you to, close and remove it."
    }
    pub fn listener() -> &'static str {
        "Check that it is a service you set up; if not, end it and find where it came from."
    }
}

pub mod change {
    pub fn startup(name: &str) -> String {
        format!("New startup entry: {name}")
    }
    pub fn service(name: &str) -> String {
        format!("New service: {name}")
    }
    pub fn task(name: &str) -> String {
        format!("New scheduled task: {name}")
    }
    pub fn startup_replaced(name: &str) -> String {
        format!("Startup entry now runs something else: {name}")
    }
    pub fn service_replaced(name: &str) -> String {
        format!("Service now runs something else: {name}")
    }
    pub fn task_replaced(name: &str) -> String {
        format!("Scheduled task now runs something else: {name}")
    }
    pub fn exclusion(name: &str) -> String {
        format!("Defender scan exclusions changed: {name}")
    }
    pub fn log_cleared() -> &'static str {
        "The system event log was cleared"
    }
    pub fn detection(name: &str) -> String {
        format!("Defender found: {name}")
    }
}
