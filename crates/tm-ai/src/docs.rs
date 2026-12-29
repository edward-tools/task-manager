//! 給人與 AI 看的說明。`agent\` 裡的檔案編進執行檔，跟安裝時附的是同一份來源。

use crate::tools::{Code, TOOLS, flag};

/// `tm-ai guide`。
pub const GUIDE: &str = include_str!("../../../agent/AGENT-GUIDE.md");
/// `tm-ai skill`。
pub const SKILL: &str = include_str!("../../../agent/SKILL.md");
/// 安裝到 AI 工具的說明。
pub const INSTALL: &str = include_str!("../../../agent/安裝到AI工具.md");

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
    let mut out = String::from("| 工具 | 命令列 |\n|---|---|\n");
    for tool in &TOOLS {
        out.push_str(&format!("| `{}` | `{}` |\n", tool.name, usage_of(tool)));
    }
    out
}

/// 三份文件裡的錯誤代碼表（`<!-- errors -->` 之間）。
pub fn error_table() -> String {
    let mut out = String::from("| 代碼 | 意思與下一步 |\n|---|---|\n");
    for code in Code::ALL {
        out.push_str(&format!("| `{}` | {} |\n", code.name(), code.meaning()));
    }
    out
}

/// `tm-ai help`。
pub fn help() -> String {
    let mut out = String::from(
        "tm-ai：經「工作管理員 TM」查看電腦狀態、結束程式、控制服務與啟動項目。\n\
         工作管理員要開著，而且「AI 連線」已打開。輸出一律是一行 UTF-8 JSON。\n\n指令\n",
    );
    for tool in &TOOLS {
        out.push_str(&format!(
            "\n  {}\n      {}\n",
            usage_of(tool),
            tool.description
        ));
        for param in tool.params {
            let need = if param.required { "必填" } else { "選填" };
            out.push_str(&format!(
                "      {}（{need}）{}\n",
                flag(param.name),
                param.help
            ));
        }
    }
    out.push_str(
        "\n  tm-ai mcp       以標準輸入輸出提供 MCP（給 AI 工具啟動）。\
         \n  tm-ai guide     完整的 Agent 說明。\
         \n  tm-ai skill     SKILL.md。\
         \n  tm-ai version   版本。\
         \n  tm-ai help      這份說明。\n\n錯誤代碼（輸出 {\"error\":{\"code\",\"message\"}}）\n",
    );
    for code in Code::ALL {
        out.push_str(&format!("  {:<14} {}\n", code.name(), code.meaning()));
    }
    out.push_str("\n結束代碼：0 成功、1 其他錯誤、2 指令寫錯、3 not_running、4 ai_off。\n");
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

    fn documents() -> [(&'static str, String); 3] {
        [("SKILL", SKILL), ("GUIDE", GUIDE), ("INSTALL", INSTALL)]
            .map(|(name, text)| (name, text.replace("\r\n", "\n")))
    }

    #[test]
    fn the_three_documents_list_the_same_tools_and_codes() {
        for (name, text) in documents() {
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
        let foreign = ["--scope"];
        for (name, text) in documents() {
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
        let guide = GUIDE.replace("\r\n", "\n");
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
