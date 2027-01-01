//! 給人與 AI 看的說明。`agent\` 裡的檔案編進執行檔，跟安裝時附的是同一份來源。
//! 英文版在 `agent\en\`（安裝說明是 `install-for-ai-tools.md`），照目前語言取。

use tm_core::i18n::{self, Lang};
use tm_core::t;

use crate::tools::{Code, TOOLS, flag};

/// `tm-ai guide`。
pub const GUIDE: &str = include_str!("../../../agent/AGENT-GUIDE.md");
/// `tm-ai skill`。
pub const SKILL: &str = include_str!("../../../agent/SKILL.md");
/// 安裝到 AI 工具的說明。
pub const INSTALL: &str = include_str!("../../../agent/安裝到AI工具.md");
pub const GUIDE_EN: &str = include_str!("../../../agent/en/AGENT-GUIDE.md");
pub const SKILL_EN: &str = include_str!("../../../agent/en/SKILL.md");
pub const INSTALL_EN: &str = include_str!("../../../agent/install-for-ai-tools.md");

/// 目前語言的 `tm-ai guide`。
pub fn guide() -> &'static str {
    match i18n::lang() {
        Lang::Zh => GUIDE,
        Lang::En => GUIDE_EN,
    }
}

/// 目前語言的 `tm-ai skill`。
pub fn skill() -> &'static str {
    match i18n::lang() {
        Lang::Zh => SKILL,
        Lang::En => SKILL_EN,
    }
}

pub const VERSION: &str = concat!("tm-ai ", env!("CARGO_PKG_VERSION"));

/// 工具以外的指令。
pub const EXTRA: [&str; 5] = ["mcp", "guide", "skill", "help", "version"];

/// 一個工具的命令列寫法；選填的放在 `[]`。
pub fn usage_of(tool: &crate::tools::Tool) -> String {
    let mut line = format!("tm-ai {}", tool.command());
    for param in tool.params {
        let part = format!("{} <{}>", flag(param.name), param.name);
        if param.required {
            line.push_str(&format!(" {part}"));
        } else {
            line.push_str(&format!(" [{part}]"));
        }
    }
    line
}

/// 三份文件裡的工具表（`<!-- tools -->` 之間），要跟這個一字不差。
pub fn tool_table() -> String {
    let mut out = String::from(t!(ai::cli::tool_table_head));
    for tool in &TOOLS {
        out.push_str(&format!("| `{}` | `{}` |\n", tool.name, usage_of(tool)));
    }
    out
}

/// 三份文件裡的錯誤代碼表（`<!-- errors -->` 之間）。
pub fn error_table() -> String {
    let mut out = String::from(t!(ai::cli::error_table_head));
    for code in Code::ALL {
        out.push_str(&format!("| `{}` | {} |\n", code.name(), code.meaning()));
    }
    out
}

/// `tm-ai help`。
pub fn help() -> String {
    let mut out = String::from(t!(ai::cli::help_intro));
    for tool in &TOOLS {
        out.push_str(&format!(
            "\n  {}\n      {}\n",
            usage_of(tool),
            (tool.description)()
        ));
        for param in tool.params {
            out.push_str(&t!(ai::cli::help_param(
                &flag(param.name),
                param.required,
                (param.help)()
            )));
        }
    }
    out.push_str(t!(ai::cli::help_others));
    for code in Code::ALL {
        out.push_str(&format!("  {:<14} {}\n", code.name(), code.meaning()));
    }
    out.push_str(t!(ai::cli::help_exit_codes));
    out
}

/// 失敗時的結束代碼。0 是成功、2 是指令寫錯。
pub fn exit_code(code: Code) -> u8 {
    match code {
        Code::NotRunning => 3,
        Code::AiOff => 4,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn block<'a>(text: &'a str, name: &str) -> &'a str {
        let start = format!("<!-- {name} -->\n");
        let end = format!("<!-- /{name} -->");
        let from = text.find(&start).unwrap_or_else(|| panic!("缺 {name}")) + start.len();
        let to = from + text[from..].find(&end).expect("缺結尾");
        &text[from..to]
    }

    fn documents() -> [(&'static str, Lang, String); 6] {
        [
            ("SKILL", Lang::Zh, SKILL),
            ("GUIDE", Lang::Zh, GUIDE),
            ("INSTALL", Lang::Zh, INSTALL),
            ("en SKILL", Lang::En, SKILL_EN),
            ("en GUIDE", Lang::En, GUIDE_EN),
            ("en INSTALL", Lang::En, INSTALL_EN),
        ]
        .map(|(name, lang, text)| (name, lang, text.replace("\r\n", "\n")))
    }

    /// 說明裡每個 `fields` 的範例，照著傳都不會被退回。
    #[test]
    fn every_fields_example_is_accepted() {
        for (name, lang, text) in documents() {
            let _pin = i18n::pin(lang);
            let mut tool = None;
            for line in text.lines() {
                if let Some(heading) = line.strip_prefix("### ") {
                    tool = crate::tools::find(heading.trim());
                }
                let Some(tool) = tool.filter(|_| line.starts_with("- `fields`")) else {
                    continue;
                };
                let mut examples: Vec<serde_json::Value> = Vec::new();
                if let Some((_, rest)) = line.split_once("`[\"") {
                    let list = rest.split_once("\"]`").expect("範例沒結束").0;
                    examples.push(list.split("\",\"").collect::<Vec<_>>().into());
                }
                if let Some((_, rest)) = line.split_once("`--fields ") {
                    examples.push(rest.split('`').next().unwrap().into());
                }
                for example in examples {
                    let mut args = serde_json::Map::new();
                    args.insert("fields".into(), example.clone());
                    // 必填的參數給個合型別的值。
                    for param in tool.params.iter().filter(|p| p.required) {
                        let value = match param.kind {
                            crate::tools::Type::Integer => 1.into(),
                            _ => "x".into(),
                        };
                        args.insert(param.name.into(), value);
                    }
                    let checked = crate::tools::check(tool, args);
                    assert!(
                        checked.is_ok(),
                        "{name} {}: {example} {checked:?}",
                        tool.name
                    );
                }
            }
        }
    }

    #[test]
    fn the_three_documents_list_the_same_tools_and_codes() {
        for (name, lang, text) in documents() {
            let _pin = i18n::pin(lang);
            assert_eq!(block(&text, "tools"), tool_table(), "{name} 工具表");
            assert_eq!(block(&text, "errors"), error_table(), "{name} 錯誤表");
        }
    }

    /// 文件別處提到的 `--參數`、錯誤代碼、工具名稱都要是真的。
    #[test]
    fn nothing_made_up_is_mentioned_anywhere_else() {
        let flags: BTreeSet<String> = TOOLS
            .iter()
            .flat_map(|t| t.params.iter().map(|p| flag(p.name)))
            .collect();
        // 別的程式的旗標（安裝說明裡接 MCP 的指令）。
        // `--lang` 不屬於任何工具。
        let foreign = ["--scope", "--lang"];
        for (name, _, text) in documents() {
            for word in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')) {
                if word.len() > 2 && word.starts_with("--") && !foreign.contains(&word) {
                    let word = word.trim_end_matches('-');
                    assert!(word.is_empty() || flags.contains(word), "{name}: {word}");
                }
            }
        }
    }

    #[test]
    fn the_guide_explains_every_parameter() {
        for guide in [GUIDE, GUIDE_EN] {
            explains(&guide.replace("\r\n", "\n"));
        }
    }

    fn explains(guide: &str) {
        for tool in &TOOLS {
            let head = format!("\n### {}\n", tool.name);
            let from = guide
                .find(&head)
                .unwrap_or_else(|| panic!("缺 {}", tool.name))
                + head.len();
            let section = &guide[from..];
            let section = &section[..section.find("\n##").unwrap_or(section.len())];
            let listed: BTreeSet<&str> = section
                .lines()
                .filter_map(|line| line.strip_prefix("- `")?.split('`').next())
                .collect();
            let wanted: BTreeSet<&str> = tool.params.iter().map(|p| p.name).collect();
            assert_eq!(listed, wanted, "{}", tool.name);
        }
    }

    /// 英文版沒有中文；文件開頭的技能名稱兩邊相同。
    #[test]
    fn english_documents_have_no_chinese() {
        for (name, text) in [("SKILL", SKILL_EN), ("GUIDE", GUIDE_EN)] {
            let found = text
                .lines()
                .find(|l| l.chars().any(|c| ('\u{2E80}'..='\u{9FFF}').contains(&c)));
            assert_eq!(found, None, "{name}");
        }
        let name = |text: &str| text.lines().nth(1).map(str::to_owned);
        assert_eq!(name(SKILL), name(SKILL_EN));
    }

    #[test]
    fn help_covers_everything() {
        let help = help();
        for tool in &TOOLS {
            assert!(help.contains(&usage_of(tool)), "{}", tool.name);
        }
        for code in Code::ALL {
            assert!(help.contains(code.name()));
        }
    }

    /// 改了工具表之後用它重印三份文件要貼的內容。
    #[test]
    #[ignore = "只在改工具表時手動跑"]
    fn print_tables() {
        println!("{}\n{}", tool_table(), error_table());
    }
}
