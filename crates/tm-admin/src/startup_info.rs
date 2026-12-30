//! Windows 自己記的開機紀錄：`System32\WDI\LogFiles\StartupInfo\<SID>_StartupInfo<n>.xml`
//! （UTF-16）。只讀原本登入者的、最新的那一份。

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use tm_core::elevated::{BootEntry, BootRecord};
use tm_core::i18n::Localized;

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let value = tag.split_once(&format!(" {name}=\""))?.1;
    Some(unescape(value.split('"').next()?))
}

/// `<標籤 Units="單位">數字</標籤>`；單位不是預期的就不採用。
fn number(block: &str, tag: &str, units: &str) -> Option<u64> {
    let rest = &block[block.find(&format!("<{tag}"))?..];
    let (head, body) = rest.split_once('>')?;
    if attribute(head, "Units")? != units {
        return None;
    }
    body.split('<').next()?.trim().parse().ok()
}

fn command_line(block: &str) -> String {
    let Some((_, rest)) = block.split_once("<CommandLine>") else {
        return String::new();
    };
    let body = rest.split("</CommandLine>").next().unwrap_or("");
    match body
        .trim()
        .strip_prefix("<![CDATA[")
        .and_then(|b| b.strip_suffix("]]>"))
    {
        Some(raw) => raw.to_owned(),
        None => unescape(body.trim()),
    }
}

pub fn parse(text: &str) -> Vec<BootEntry> {
    text.split("<Process ")
        .skip(1)
        .filter_map(|block| {
            let block = block.split("</Process>").next()?;
            // 命令列裡可能有 `>`，屬性只在第一個 `>` 之前找（屬性值裡的會被跳脫）。
            let tag = format!(" {}", block.split('>').next()?);
            Some(BootEntry {
                path: attribute(&tag, "Name")?,
                command_line: command_line(block),
                cpu_us: number(block, "CpuUsage", "us")?,
                disk_bytes: number(block, "DiskUsage", "bytes")?,
            })
        })
        .collect()
}

fn decode(bytes: &[u8]) -> String {
    match bytes.strip_prefix(&[0xff, 0xfe]) {
        Some(rest) => String::from_utf16_lossy(
            &rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&b| u16::from_le_bytes(b))
                .collect::<Vec<_>>(),
        ),
        None => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn filetime(time: SystemTime) -> u64 {
    let since = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() / 100);
    since as u64 + 116_444_736_000_000_000
}

pub fn read(folder: &Path, user_sid: &str) -> Result<BootRecord, Localized> {
    let unreadable = |e: std::io::Error| {
        Localized::new(|| tm_core::t!(win::admin::boot_record_unreadable(&e.to_string())))
    };
    let prefix = format!("{}_startupinfo", user_sid.to_lowercase());
    let newest = std::fs::read_dir(folder)
        .map_err(unreadable)?
        .flatten()
        .filter(|f| {
            f.file_name()
                .to_string_lossy()
                .to_lowercase()
                .starts_with(&prefix)
        })
        .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path())))
        .max_by_key(|(time, _)| *time)
        .ok_or_else(|| Localized::new(|| tm_core::t!(win::admin::no_boot_record).to_owned()))?;
    let bytes = std::fs::read(&newest.1).map_err(unreadable)?;
    Ok(BootRecord {
        recorded: filetime(newest.0),
        entries: parse(&decode(&bytes)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-16"?>
<StartupData SubsystemVersion="1.0">
<Process Name="C:\Program Files\A &amp; B\a.exe" PID="10" StartedInTraceSec="1.5">
<StartTime>2026/12/01:10:00:00.0000000</StartTime>
<CommandLine><![CDATA["C:\Program Files\A & B\a.exe" -x > y]]></CommandLine>
<DiskUsage Units="bytes">4096</DiskUsage>
<CpuUsage Units="us">250000</CpuUsage>
<ParentPID>4</ParentPID>
</Process>
<Process Name="C:\b.exe" PID="11" StartedInTraceSec="2">
<DiskUsage Units="pages">1</DiskUsage>
<CpuUsage Units="us">1</CpuUsage>
</Process>
</StartupData>"#;

    #[test]
    fn parses_and_skips_unknown_units() {
        let found = parse(SAMPLE);
        assert_eq!(
            found,
            [BootEntry {
                path: r"C:\Program Files\A & B\a.exe".to_owned(),
                command_line: r#""C:\Program Files\A & B\a.exe" -x > y"#.to_owned(),
                cpu_us: 250_000,
                disk_bytes: 4096,
            }]
        );
    }

    #[test]
    fn reads_the_newest_file_of_this_user_only() {
        let folder = std::env::temp_dir().join(format!("tm-boot-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let utf16: Vec<u8> = [0xff, 0xfe]
            .into_iter()
            .chain(SAMPLE.encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        std::fs::write(folder.join("S-1-5-21-1_StartupInfo3.xml"), &utf16).unwrap();
        std::fs::write(folder.join("S-1-5-21-2_StartupInfo1.xml"), b"junk").unwrap();
        let record = read(&folder, "S-1-5-21-1").unwrap();
        assert_eq!(record.entries.len(), 1);
        assert!(record.recorded > 116_444_736_000_000_000);
        assert!(read(&folder, "S-1-5-21-3").is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
