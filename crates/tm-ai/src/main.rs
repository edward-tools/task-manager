//! `tm-ai <指令>`：有哪些指令見 `tm-ai help`。
//! 輸出一律 UTF-8 的 JSON；`help`、`guide`、`skill`、`version` 是純文字。

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    cli::run()
}

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
mod cli {
    use std::io::{self, BufReader, Write};
    use std::process::ExitCode;

    use tm_ai::client::Client;
    use tm_ai::docs;
    use tm_ai::service::{Answer, Ask};
    use tm_ai::tools::{self, Code};

    /// 測試用（只有偵錯版看）：改連別的本機管道。只收 `\\.\pipe\` 開頭的名稱。
    const PIPE_VARIABLE: &str = "TM_AI_PIPE";

    enum Command {
        Ask(Ask),
        Mcp,
        /// 直接印出的文字，不用連工作管理員。
        Text(String),
    }

    fn parse(args: &[String]) -> Result<Command, String> {
        let Some((first, rest)) = args.split_first() else {
            return Err("沒有給指令。".to_owned());
        };
        let text = |text: &str| Ok(Command::Text(text.to_owned()));
        match (first.as_str(), rest) {
            ("mcp", []) => return Ok(Command::Mcp),
            ("help" | "--help" | "-h", []) => return Ok(Command::Text(docs::help())),
            ("version" | "--version", []) => return text(docs::VERSION),
            ("guide", []) => return text(docs::GUIDE),
            ("skill", []) => return text(docs::SKILL),
            _ => {}
        }
        let tool = tools::TOOLS
            .iter()
            .find(|t| t.command() == *first)
            .ok_or_else(|| format!("沒有 {first} 這個指令。"))?;
        Ok(Command::Ask(Ask {
            tool: tool.name.to_owned(),
            args: tools::from_command_line(tool, rest)?,
        }))
    }

    pub fn run() -> ExitCode {
        let args: Vec<String> = std::env::args_os()
            .skip(1)
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let command = match parse(&args) {
            Ok(command) => command,
            Err(message) => {
                eprintln!("{message}\n詳細說明：tm-ai help");
                // 指令對、參數不對：標準輸出照樣給 AI 看得懂的 JSON。
                if args
                    .first()
                    .is_some_and(|a| tools::TOOLS.iter().any(|t| t.command() == *a))
                {
                    let _ = write(&encode(&Answer::error(Code::BadRequest, message)));
                }
                return ExitCode::from(2);
            }
        };
        if let Command::Text(text) = &command {
            return write(text.trim_end());
        }
        let pipe = std::env::var(PIPE_VARIABLE)
            .ok()
            .filter(|_| cfg!(debug_assertions));
        let mut client = match Client::new(pipe.clone()) {
            Ok(client) => client,
            Err(message) => {
                // 查詢照樣在標準輸出回 JSON；`mcp` 的標準輸出只能有協定訊息。
                if matches!(command, Command::Ask(_)) {
                    let _ = write(&encode(&Answer::error(Code::Failed, message)));
                } else {
                    eprintln!("{message}");
                }
                return ExitCode::FAILURE;
            }
        };
        match command {
            Command::Text(text) => write(&text),
            Command::Ask(ask) => {
                let answer = client.ask(&ask);
                let written = write(&encode(&answer));
                match answer {
                    Answer::Error { code, .. } => ExitCode::from(docs::exit_code(code)),
                    Answer::Data(_) => written,
                }
            }
            Command::Mcp => {
                let input = BufReader::new(io::stdin());
                // 取消掉一個呼叫之後要另開一條連線；名稱上面已經檢查過。
                let connect = move || {
                    let mut client = Client::new(pipe.clone());
                    move |ask: &Ask| match &mut client {
                        Ok(client) => client.ask(ask),
                        Err(message) => Answer::error(Code::Failed, message.clone()),
                    }
                };
                match tm_ai::mcp::serve(input, io::stdout().lock(), connect) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(error) => {
                        eprintln!("{error}");
                        ExitCode::FAILURE
                    }
                }
            }
        }
    }

    fn encode(answer: &Answer) -> String {
        serde_json::to_string(answer).unwrap_or_default()
    }

    fn write(text: &str) -> ExitCode {
        match writeln!(io::stdout().lock(), "{text}") {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn line(words: &[&str]) -> Result<Command, String> {
            parse(&words.iter().map(|s| s.to_string()).collect::<Vec<_>>())
        }

        #[test]
        fn every_tool_has_a_command_with_its_flags() {
            for tool in &tools::TOOLS {
                let mut words = vec![tool.command()];
                for param in tool.params {
                    words.push(tools::flag(param.name));
                    words.push(match param.kind {
                        tools::Type::Integer => "1".into(),
                        tools::Type::Boolean => "true".into(),
                        tools::Type::Text => "x".into(),
                        tools::Type::Choice(c) => c[0].into(),
                    });
                }
                let Ok(Command::Ask(ask)) = parse(&words) else {
                    panic!("{words:?}");
                };
                assert_eq!(ask.tool, tool.name);
                assert_eq!(ask.args.len(), tool.params.len());
            }
            for extra in docs::EXTRA {
                assert!(line(&[extra]).is_ok(), "{extra}");
            }
            for bad in [&[][..], &["kill"], &["end-process", "--pid", "1"]] {
                assert!(line(bad).is_err(), "{bad:?}");
            }
        }
    }
}
