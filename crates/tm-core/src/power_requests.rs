//! `powercfg /requests` 的輸出整理成看得懂的清單。

/// 認得的段落標題（這些字不隨系統語言改變）與要顯示的說法。
fn sections_known() -> [(&'static str, &'static str); 6] {
    [
        ("DISPLAY:", crate::t!(core::requests::display)),
        ("SYSTEM:", crate::t!(core::requests::system)),
        ("AWAYMODE:", crate::t!(core::requests::away_mode)),
        ("EXECUTION:", crate::t!(core::requests::execution)),
        ("PERFBOOST:", crate::t!(core::requests::perf_boost)),
        ("ACTIVELOCKSCREEN:", crate::t!(core::requests::lock_screen)),
    ]
}

fn kinds() -> [(&'static str, &'static str); 3] {
    [
        ("[PROCESS]", crate::t!(core::requests::process)),
        ("[SERVICE]", crate::t!(core::requests::service)),
        ("[DRIVER]", crate::t!(core::requests::driver)),
    ]
}

/// 一段一段列出誰提出要求、理由是什麼；看不懂格式就原樣回傳。
pub fn describe(raw: &str) -> String {
    let (known, kinds) = (sections_known(), kinds());
    let mut sections: Vec<(&str, Vec<String>)> = Vec::new();
    for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some((_, name)) = known.iter().find(|s| s.0 == line) {
            sections.push((name, Vec::new()));
            continue;
        }
        // 認不得的段落標題（新版 Windows 可能多）照原文列。
        if line.len() > 1
            && line.ends_with(':')
            && line[..line.len() - 1]
                .chars()
                .all(|c| c.is_ascii_uppercase())
        {
            sections.push((line.trim_end_matches(':'), Vec::new()));
            continue;
        }
        let Some((_, entries)) = sections.last_mut() else {
            return raw.trim().to_owned();
        };
        let entry = kinds
            .iter()
            .find_map(|(tag, kind)| Some((kind, line.strip_prefix(tag)?)));
        match entry {
            Some((kind, who)) => entries.push(crate::t!(core::requests::entry(kind, who.trim()))),
            // 認不得的類型照原文列，不可以被當成「沒有要求」。
            None if line.starts_with('[') => {
                entries.push(crate::t!(core::requests::unknown_entry(line)))
            }
            // 要求下面的行是理由；段落第一行不是要求＝「無。」（隨語言不同）。
            None if !entries.is_empty() => entries.push(crate::t!(core::requests::reason(line))),
            None => {}
        }
    }
    if sections.is_empty() {
        return raw.trim().to_owned();
    }
    let text = sections
        .iter()
        .filter(|(_, entries)| !entries.is_empty())
        .map(|(name, entries)| format!("{name}\n{}", entries.join("\n")))
        .collect::<Vec<_>>()
        .join("\n\n");
    if text.is_empty() {
        crate::t!(core::requests::nobody).to_owned()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_who_asks_and_why() {
        let raw = "DISPLAY:\r\n[PROCESS] \\Device\\HarddiskVolume3\\Apps\\player.exe\r\n\
                   正在播放影片\r\n\r\nSYSTEM:\r\n[DRIVER] Realtek High Definition Audio\r\n\
                   音訊串流使用中。\r\n\r\nAWAYMODE:\r\n無。\r\n\r\nEXECUTION:\r\nNone.\r\n";
        assert_eq!(
            describe(raw),
            "不讓螢幕關閉\n・程式：\\Device\\HarddiskVolume3\\Apps\\player.exe\n　理由：正在播放影片\n\n\
             不讓電腦睡眠\n・驅動程式：Realtek High Definition Audio\n　理由：音訊串流使用中。"
        );
    }

    #[test]
    fn says_so_when_nobody_asks() {
        let raw = "DISPLAY:\r\n無。\r\n\r\nSYSTEM:\r\n無。\r\n";
        assert_eq!(describe(raw), "現在沒有任何程式要求電腦保持清醒。");
    }

    #[test]
    fn unfamiliar_kinds_and_sections_are_listed_as_written() {
        let raw = "SYSTEM:\r\n[LEGACY] 某個東西\r\n\r\nNEWTHING:\r\n[PROCESS] a.exe\r\n";
        assert_eq!(
            describe(raw),
            "不讓電腦睡眠\n・[LEGACY] 某個東西\n\nNEWTHING\n・程式：a.exe"
        );
    }

    #[test]
    fn unknown_output_is_shown_as_is() {
        assert_eq!(describe("  看不懂的內容\r\n"), "看不懂的內容");
        assert_eq!(describe("開頭\r\nSYSTEM:\r\n"), "開頭\r\nSYSTEM:");
    }
}
