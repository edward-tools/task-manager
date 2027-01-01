//! `tm-ai <指令>`：有哪些指令見 `tm-ai help`。
//! 輸出一律 UTF-8 的 JSON；`help`、`guide`、`skill`、`version` 是純文字。
//! 語言跟工作管理員一樣（見 `tm_ai::language`）；`--lang zh|en` 只管這一次。

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    // 第一件事：之後載入的 DLL 只從 System32 找（見 `tm_win::system_dlls`）。
    // SAFETY: 只改這個行程的搜尋順序。
    let _ = unsafe {
        use windows::Win32::System::LibraryLoader::*;
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_USER_DIRS)
    };
    cli::run()
}

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
mod cli {
    use std::io::{self, BufReader, Write};
    use std::process::ExitCode;

    use tm_core::i18n::{self, Lang};
    use tm_core::t;

    use tm_ai::client::Client;
    use tm_ai::docs;
    use tm_ai::language;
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
            return Err(t!(ai::cli::no_command).to_owned());
        };
        let text = |text: &str| Ok(Command::Text(text.to_owned()));
        match (first.as_str(), rest) {
            ("mcp", []) => return Ok(Command::Mcp),
            ("help" | "--help" | "-h", []) => return Ok(Command::Text(docs::help())),
            ("version" | "--version", []) => return text(docs::VERSION),
            ("guide", []) => return text(docs::guide()),
            ("skill", []) => return text(docs::skill()),
            _ => {}
        }
        let tool = tools::TOOLS
            .iter()
            .find(|t| t.command() == *first)
            .ok_or_else(|| t!(ai::cli::unknown_command(first)))?;
        Ok(Command::Ask(Ask {
            tool: tool.name.to_owned(),
            args: tools::from_command_line(tool, rest)?,
        }))
    }

    pub fn run() -> ExitCode {
        let (forced, args) = take_language(
            std::env::args_os()
                .skip(1)
                .map(|a| a.to_string_lossy().into_owned()),
        );
        // 任何訊息之前先定語言。
        let refresh = move || i18n::set(language::resolve(forced));
        refresh();
        let command = match parse(&args) {
            Ok(command) => command,
            Err(message) => {
                eprintln!("{}", t!(ai::cli::see_help(&message)));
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
            Command::Ask(mut ask) => {
                let wanted = tm_ai::fields::take(&mut ask.args);
                let answer = tm_ai::wait::ask(&ask, &mut |a| client.ask(a), || false);
                let answer = tm_ai::fields::apply(&ask.tool, answer, &wanted);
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
                match tm_ai::mcp::serve_in(input, io::stdout().lock(), connect, refresh) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(error) => {
                        eprintln!("{error}");
                        ExitCode::FAILURE
                    }
                }
            }
        }
    }

    /// 把 `--lang zh|en` 從參數裡拿出來。接在工具參數後面的那一個是它的值，不算。
    fn take_language(args: impl Iterator<Item = String>) -> (Option<Lang>, Vec<String>) {
        let mut args = args.peekable();
        let (mut lang, mut rest) = (None, Vec::<String>::new());
        while let Some(arg) = args.next() {
            let is_value = rest.last().is_some_and(|last| {
                tools::TOOLS
                    .iter()
                    .flat_map(|t| t.params)
                    .any(|p| tools::flag(p.name) == *last)
            });
            let asked = match args.peek().map(String::as_str) {
                Some("zh") => Some(Lang::Zh),
                Some("en") => Some(Lang::En),
                _ => None,
            };
            if arg == "--lang" && !is_value && asked.is_some() {
                lang = asked;
                args.next();
            } else {
                rest.push(arg);
            }
        }
        (lang, rest)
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
        fn the_language_switch_is_taken_out_wherever_it_is() {
            let take = |line: &str| take_language(line.split_whitespace().map(str::to_owned));
            let kept = |words: &str| -> Vec<String> {
                words.split_whitespace().map(str::to_owned).collect()
            };
            assert_eq!(take("--lang en mcp"), (Some(Lang::En), kept("mcp")));
            assert_eq!(take("help --lang zh"), (Some(Lang::Zh), kept("help")));
            // 工具參數的值不動；看不懂的語言留著，照指令寫錯回。
            let value = "processes --filter --lang en";
            assert_eq!(take(value), (None, kept(value)));
            assert_eq!(take("help --lang fr"), (None, kept("help --lang fr")));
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
                        tools::Type::Choice(c) | tools::Type::Fields(c) => c[0].into(),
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
