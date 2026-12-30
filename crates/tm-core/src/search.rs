//! 一個搜尋框：名稱、發行者、PID、路徑、命令列、連接埠一起找。

use crate::i18n::{self, Lang};
use crate::model::Process;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    /// 空白分開的詞，全部都要符合。
    words: Vec<String>,
}

impl Query {
    pub fn new(text: &str) -> Self {
        Self {
            words: text.split_whitespace().map(str::to_lowercase).collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// 一般清單（服務、啟動項目……）：任一欄含有就算。
    pub fn matches_texts(&self, texts: &[&str]) -> bool {
        self.words.iter().all(|word| {
            texts
                .iter()
                .any(|text| text.to_lowercase().contains(word.as_str()))
        })
    }

    pub fn matches(&self, process: &Process) -> bool {
        let command = process.info.command_line.get().map(|c| &**c);
        self.words
            .iter()
            .all(|word| word_matches(word, process, command))
    }

    /// 命令列改用 `command`（給 AI 的搜尋用遮過的，才不能靠搜尋猜出密碼）。
    /// 名稱與身分中英文都找得到：AI 可能照使用者畫面上看到的字來搜。
    pub fn matches_with(&self, process: &Process, command: Option<&str>) -> bool {
        self.words.iter().all(|word| {
            [Lang::Zh, Lang::En].into_iter().any(|lang| {
                let _pin = i18n::pin(lang);
                word_matches(word, process, command)
            })
        })
    }
}

fn word_matches(word: &str, process: &Process, command: Option<&str>) -> bool {
    let info = &process.info;
    // `:8080` 或 `port:8080` 只找連接埠。
    if let Some(port) = word
        .strip_prefix("port:")
        .or_else(|| word.strip_prefix(':'))
    {
        return port
            .parse::<u16>()
            .is_ok_and(|port| process.ports.contains(&port));
    }
    if let Ok(number) = word.parse::<u32>()
        && (process.display_pid() == Some(number)
            || process.ports.iter().any(|p| u32::from(*p) == number))
    {
        return true;
    }
    let contains = |text: &str| text.to_lowercase().contains(word);
    contains(&i18n::relabel_program(&info.name))
        || contains(&info.image)
        || info.role.is_some() && contains(&info.display_name())
        || [&info.publisher, &info.path]
            .iter()
            .any(|value| value.get().is_some_and(|text| contains(text)))
        || command.is_some_and(contains)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rows::tests::process;

    #[test]
    fn finds_by_name_pid_path_and_port() {
        let mut p = process(4321, 1, None, "記事本");
        p.ports = [8080u16].into();
        for text in [
            "記事",
            "NOTE",
            "4321",
            "8080",
            ":8080",
            "port:8080",
            r"c:\demo",
        ] {
            assert!(Query::new(text).matches(&p), "{text}");
        }
        for text in ["432", ":80", "chrome", "記事 chrome"] {
            assert!(!Query::new(text).matches(&p), "{text}");
        }
        assert!(Query::new("  ").is_empty());
    }
}
