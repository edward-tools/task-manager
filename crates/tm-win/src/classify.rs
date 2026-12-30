//! 分類、顯示名稱、瀏覽器子程序類型。純規則，不碰 Windows。

use tm_core::Category;

/// 在 Windows 資料夾裡、屬於系統本身的程序。
const SYSTEM_IMAGES: &[&str] = &[
    "csrss.exe",
    "dwm.exe",
    "fontdrvhost.exe",
    "logonui.exe",
    "lsaiso.exe",
    "lsass.exe",
    "services.exe",
    "sihost.exe",
    "smss.exe",
    "svchost.exe",
    "wininit.exe",
    "winlogon.exe",
    "wudfhost.exe",
    "explorer.exe",
];

/// 沒有映像檔的核心程序。
const PSEUDO: &[&str] = &[
    "system",
    "secure system",
    "registry",
    "memory compression",
    "memcompression",
    "vmmem",
    "vmmemwsl",
];

pub struct Subject<'a> {
    pub pid: u32,
    pub parent_pid: u32,
    pub image: &'a str,
    pub path: Option<&'a str>,
    /// 自己（或同一群同名子程序）有看得到的視窗。
    pub has_window: bool,
}

/// `system_root` 例如 `C:\Windows`。
pub fn category(subject: &Subject<'_>, system_root: &str) -> Category {
    if subject.has_window {
        return Category::App;
    }
    let image = subject.image.to_lowercase();
    if subject.pid == 4
        || (subject.path.is_none()
            && (subject.parent_pid <= 4 || PSEUDO.contains(&image.as_str()))
            && (PSEUDO.contains(&image.as_str()) || SYSTEM_IMAGES.contains(&image.as_str())))
    {
        return Category::Windows;
    }
    // 同名但放在別的地方的不算。
    let in_windows = match subject.path {
        Some(path) => {
            let path = path.to_lowercase();
            let root = system_root.trim_end_matches('\\').to_lowercase();
            path.strip_prefix(&root)
                .is_some_and(|rest| rest.starts_with('\\'))
        }
        None => true,
    };
    if in_windows && SYSTEM_IMAGES.contains(&image.as_str()) {
        Category::Windows
    } else {
        Category::Background
    }
}

const BROWSERS: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "msedgewebview2.exe",
    "brave.exe",
    "vivaldi.exe",
    "opera.exe",
];

fn switch<'a>(command_line: &'a str, name: &str) -> Option<&'a str> {
    command_line
        .split_whitespace()
        .find_map(|word| word.trim_matches('"').strip_prefix(name))
}

/// Chromium 系瀏覽器的子程序類型。主程序、不是瀏覽器、看不到命令列回 `None`。
pub fn browser_role(image: &str, command_line: Option<&str>) -> Option<&'static str> {
    if !BROWSERS.iter().any(|b| image.eq_ignore_ascii_case(b)) {
        return None;
    }
    let line = command_line?;
    let kind = switch(line, "--type=")?;
    Some(match kind {
        "renderer" if line.contains("--extension-process") => tm_core::i18n::code::EXTENSION,
        "renderer" => tm_core::i18n::code::RENDERER,
        "gpu-process" => tm_core::i18n::code::GPU_PROCESS,
        "crashpad-handler" => tm_core::i18n::code::CRASHPAD,
        "ppapi" => tm_core::i18n::code::PLUGIN,
        "utility" => match switch(line, "--utility-sub-type=") {
            Some("network.mojom.NetworkService") => tm_core::i18n::code::NETWORK_SERVICE,
            Some("storage.mojom.StorageService") => tm_core::i18n::code::STORAGE_SERVICE,
            Some("audio.mojom.AudioService") => tm_core::i18n::code::AUDIO_SERVICE,
            Some("video_capture.mojom.VideoCaptureService") => tm_core::i18n::code::VIDEO_CAPTURE,
            _ => tm_core::i18n::code::UTILITY,
        },
        "service-worker" => tm_core::i18n::code::SERVICE_WORKER,
        _ => tm_core::i18n::code::CHILD,
    })
}

/// 顯示名稱：版本資訊的描述，沒有就用檔名。
pub fn display_name<'a>(image: &'a str, description: Option<&'a str>) -> &'a str {
    if image.eq_ignore_ascii_case("svchost.exe") {
        return tm_core::t!(win::names::service_host);
    }
    description
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .unwrap_or(image)
}

/// `...\svchost.exe -k netsvcs -p` 的 `netsvcs`。
pub fn service_group(command_line: &str) -> Option<&str> {
    let mut words = command_line.split_whitespace();
    words.find(|w| w.eq_ignore_ascii_case("-k"))?;
    words.next()
}

/// 命令列的第一段（執行檔）。沒有引號時取到第一個 `.exe` 為止。
pub fn command_target(command_line: &str) -> Option<(String, String)> {
    let line = command_line.trim();
    if let Some(rest) = line.strip_prefix('"') {
        let (path, arguments) = rest.split_once('"')?;
        return Some((path.to_owned(), arguments.trim().to_owned()));
    }
    let lower = line.to_ascii_lowercase();
    let end = [".exe", ".cmd", ".bat", ".com", ".vbs"]
        .iter()
        .filter_map(|ext| {
            lower
                .match_indices(ext)
                .map(|(at, _)| at + ext.len())
                .find(|&end| lower[end..].chars().next().is_none_or(char::is_whitespace))
        })
        .min()
        .or_else(|| line.find(char::is_whitespace))
        .unwrap_or(line.len());
    let (path, arguments) = line.split_at(end);
    (!path.is_empty()).then(|| (path.to_owned(), arguments.trim().to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(pid: u32, parent: u32, image: &str, path: Option<&str>, window: bool) -> Category {
        category(
            &Subject {
                pid,
                parent_pid: parent,
                image,
                path,
                has_window: window,
            },
            r"C:\Windows",
        )
    }

    #[test]
    fn groups() {
        let system32 = r"C:\WINDOWS\system32\svchost.exe";
        assert_eq!(of(4, 0, "System", None, false), Category::Windows);
        assert_eq!(of(120, 4, "Registry", None, false), Category::Windows);
        assert_eq!(
            of(900, 800, "svchost.exe", Some(system32), false),
            Category::Windows
        );
        assert_eq!(
            of(
                901,
                800,
                "svchost.exe",
                Some(r"C:\Users\x\svchost.exe"),
                false
            ),
            Category::Background
        );
        assert_eq!(
            of(
                901,
                800,
                "svchost.exe",
                Some(r"C:\WindowsFake\svchost.exe"),
                false
            ),
            Category::Background
        );
        assert_eq!(of(50, 1, "chrome.exe", None, true), Category::App);
        // 檔案總管開著視窗是應用程式，沒有視窗是 Windows。
        let explorer = Some(r"C:\Windows\explorer.exe");
        assert_eq!(of(60, 1, "explorer.exe", explorer, true), Category::App);
        assert_eq!(
            of(60, 1, "explorer.exe", explorer, false),
            Category::Windows
        );
        assert_eq!(
            of(70, 60, "ollama.exe", Some(r"C:\a\ollama.exe"), false),
            Category::Background
        );
    }

    #[test]
    fn browser_children() {
        let role = |line| browser_role("chrome.exe", Some(line));
        assert_eq!(role(r#""C:\chrome.exe""#), None);
        assert_eq!(
            role("chrome.exe --type=renderer --x"),
            Some(tm_core::i18n::code::RENDERER)
        );
        assert_eq!(
            role("chrome.exe --type=renderer --extension-process"),
            Some(tm_core::i18n::code::EXTENSION)
        );
        assert_eq!(
            role("chrome.exe --type=gpu-process"),
            Some(tm_core::i18n::code::GPU_PROCESS)
        );
        assert_eq!(
            role("chrome.exe --type=utility --utility-sub-type=network.mojom.NetworkService"),
            Some(tm_core::i18n::code::NETWORK_SERVICE)
        );
        assert_eq!(browser_role("notepad.exe", Some("--type=renderer")), None);
        assert_eq!(browser_role("msedge.exe", None), None);
    }

    #[test]
    fn names_and_commands() {
        assert_eq!(
            display_name("chrome.exe", Some("Google Chrome")),
            "Google Chrome"
        );
        assert_eq!(display_name("a.exe", Some("  ")), "a.exe");
        assert_eq!(
            display_name("svchost.exe", Some("Host Process")),
            "服務主機"
        );
        assert_eq!(
            service_group(r"C:\x\svchost.exe -k netsvcs -p"),
            Some("netsvcs")
        );
        assert_eq!(service_group(r"C:\x\a.exe"), None);
        let target = |line| command_target(line).unwrap();
        assert_eq!(
            target(r#""C:\a b\x.exe" -s"#),
            (r"C:\a b\x.exe".into(), "-s".into())
        );
        assert_eq!(
            target(r"C:\a b\x.EXE /min"),
            (r"C:\a b\x.EXE".into(), "/min".into())
        );
        assert_eq!(
            target("rundll32 foo,bar"),
            ("rundll32".into(), "foo,bar".into())
        );
        assert_eq!(command_target(""), None);
    }
}
