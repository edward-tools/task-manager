//! 多語系的兩個把關：程式裡沒有寫死的中文字，`zh`、`en` 兩邊的函式一一對應。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// 整個檔不掃：示範與假資料。
const DEMO_FILES: [&str; 2] = ["demo.rs", "fake.rs"];

/// 整個檔不掃：(檔, 理由)。
const WHOLE_FILES: [(&str, &str); 3] = [
    ("tm-ai/src/tools.rs", "給 AI 的工具說明與欄位，先維持中文"),
    ("tm-ai/src/docs.rs", "給 AI 的說明文件"),
    ("tm-ai/src/mcp.rs", "給 AI 的 MCP 回覆"),
];

/// 一行一行放行：(檔, 字面值裡的一段, 理由)。
const LINES: [(&str, &str, &str); 62] = [
    // 給 AI（或跑 tm-ai 的工具）的回覆，固定中文。
    (
        "tm-ai/src/client.rs",
        "工作管理員 TM 沒有開",
        "給 AI 的回覆",
    ),
    (
        "tm-ai/src/client.rs",
        "但「AI 連線」沒有打開",
        "給 AI 的回覆",
    ),
    (
        "tm-ai/src/client.rs",
        "管道另一端不是目前使用者",
        "給 AI 的回覆",
    ),
    ("tm-ai/src/client.rs", "工作管理員已經更新", "給 AI 的回覆"),
    ("tm-ai/src/client.rs", "工作管理員沒有回覆", "給 AI 的回覆"),
    ("tm-ai/src/client.rs", "不是本機管道名稱", "給 AI 的回覆"),
    ("tm-ai/src/client.rs", "查不到目前使用者", "給 AI 的回覆"),
    ("tm-ai/src/client.rs", "要求無法編碼", "給 AI 的回覆"),
    ("tm-ai/src/client.rs", "要求太大", "給 AI 的回覆"),
    ("tm-ai/src/client.rs", "超過時間沒有回應", "給 AI 的回覆"),
    ("tm-ai/src/client.rs", "連線中斷了", "給 AI 的回覆"),
    (
        "tm-ai/src/client.rs",
        "看不懂工作管理員的回覆",
        "給 AI 的回覆",
    ),
    ("tm-ai/src/client.rs", "同時連線已達上限", "給 AI 的回覆"),
    (
        "tm-ai/src/client.rs",
        "沒有權限連到工作管理員",
        "給 AI 的回覆",
    ),
    ("tm-ai/src/client.rs", "連不上工作管理員", "給 AI 的回覆"),
    ("tm-ai/src/client.rs", "無法建立連線", "給 AI 的回覆"),
    (
        "tm-ai/src/feed.rs",
        "來源只建一次",
        "程式出錯時的 panic 訊息",
    ),
    ("tm-ai/src/feed.rs", "剛建好", "程式出錯時的 panic 訊息"),
    ("tm-ai/src/main.rs", "沒有給指令", "tm-ai 給 AI 的回覆"),
    ("tm-ai/src/main.rs", "這個指令", "tm-ai 給 AI 的回覆"),
    (
        "tm-ai/src/main.rs",
        "詳細說明：tm-ai help",
        "tm-ai 給 AI 的回覆",
    ),
    ("tm-ai/src/server.rs", "看不懂這個要求", "給 AI 的回覆"),
    ("tm-ai/src/server.rs", "要求太大", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "讀取啟動影響", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "這次讀不到", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "拿不到", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "請使用者在那裡改", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "視窗按確認", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "確認視窗", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "完成。", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "這個工具", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "還沒有做", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "顯示卡休眠中", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "from_unix_ms", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "這段時間沒有紀錄", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "讀不到：", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "查不到連線清單", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "擁有者已經結束", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "path 要給完整路徑", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "找不到這個檔案", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "查不到：", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "沒有工作 {id}", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "讀不到跨日歷史", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "那時沒有讀到", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "當時沒記", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "那一刻沒有紀錄", "給 AI 的回覆"),
    // 檔名（磁碟上就叫這樣）。
    ("tm-app/src/views/about.rs", "使用說明.html", "手冊檔名"),
    ("tm-app/src/views/ai.rs", "安裝到AI工具.md", "說明檔名"),
    // 縮排用的全形空格，兩種語言都一樣。
    ("tm-core/src/origin.rs", "\u{3000}{none}", "縮排"),
    ("tm-core/src/origin.rs", "\u{3000}{line}", "縮排"),
    // 取樣各段的代號（只進量測工具的輸出）。
    ("tm-win/src/lib.rs", "程序清單", "量測代號"),
    ("tm-win/src/lib.rs", "視窗", "量測代號"),
    ("tm-win/src/lib.rs", "CPU／記憶體／磁碟", "量測代號"),
    ("tm-win/src/lib.rs", "網路", "量測代號"),
    ("tm-win/src/lib.rs", "GPU／連接埠", "量測代號"),
    ("tm-win/src/lib.rs", "程序屬性／服務／分類", "量測代號"),
    ("tm-win/src/lib.rs", "組裝", "量測代號"),
    // 比對 Windows 事件記錄的原文。
    ("tm-win/src/origin.rs", "停止", "比對 Windows 事件的字"),
    (
        "tm-ai/src/service.rs",
        "Windows 查詢超過時間",
        "給 AI 的回覆",
    ),
    (
        "tm-ai/src/service.rs",
        "Windows 查不到連線清單",
        "給 AI 的回覆",
    ),
    ("tm-ai/src/service.rs", "不要重做", "給 AI 的回覆"),
    ("tm-ai/src/service.rs", "AI 連線", "給 AI 的回覆"),
];

fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("tm-core 在 crates 底下")
        .to_path_buf()
}

fn rust_files(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).expect("讀得到原始碼資料夾") {
        let path = entry.expect("讀得到原始碼資料夾").path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

#[derive(Debug, PartialEq)]
enum Token {
    /// 字串或字元字面值（跳脫的 `\u{…}` 已還原），第幾行。
    Text(String, usize),
    Word(String),
    Mark(char),
}

/// 只分得出掃描需要的東西；註解丟掉。
fn tokens(source: &str) -> Vec<Token> {
    let chars: Vec<char> = source.chars().collect();
    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');
    let (mut out, mut i, mut line) = (Vec::new(), 0, 1);
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            line += 1;
            i += 1;
        } else if c == '/' && at(i + 1) == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && at(i + 1) == '*' {
            let mut depth = 0;
            while i < chars.len() {
                if chars[i] == '\n' {
                    line += 1;
                }
                if chars[i] == '/' && at(i + 1) == '*' {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && at(i + 1) == '/' {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
        } else if c.is_alphanumeric() || c == '_' {
            let start = i;
            while at(i).is_alphanumeric() || at(i) == '_' {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            // 原始字串：r"…"、r#"…"#、br"…"。
            let mut hashes = 0;
            while at(i + hashes) == '#' {
                hashes += 1;
            }
            if (word == "r" || word == "br" || word == "cr") && at(i + hashes) == '"' {
                i += hashes + 1;
                let (begin, started) = (i, line);
                while i < chars.len()
                    && !(chars[i] == '"' && (1..=hashes).all(|n| at(i + n) == '#'))
                {
                    if chars[i] == '\n' {
                        line += 1;
                    }
                    i += 1;
                }
                out.push(Token::Text(chars[begin..i].iter().collect(), started));
                i += hashes + 1;
            } else {
                out.push(Token::Word(word));
            }
        } else if c == '"' || (c == '\'' && (at(i + 1) == '\\' || at(i + 2) == '\'')) {
            let (mut text, started) = (String::new(), line);
            i += 1;
            while i < chars.len() && chars[i] != c {
                if chars[i] == '\\' {
                    if at(i + 1) == 'u' && at(i + 2) == '{' {
                        let digits: String =
                            chars[i + 3..].iter().take_while(|d| **d != '}').collect();
                        text.extend(
                            u32::from_str_radix(&digits, 16)
                                .ok()
                                .and_then(char::from_u32),
                        );
                        i += 4 + digits.len();
                    } else {
                        if at(i + 1) == '\n' {
                            line += 1;
                        }
                        text.push('\\');
                        text.push(at(i + 1));
                        i += 2;
                    }
                } else {
                    if chars[i] == '\n' {
                        line += 1;
                    }
                    text.push(chars[i]);
                    i += 1;
                }
            }
            i += 1;
            out.push(Token::Text(text, started));
        } else {
            if !c.is_whitespace() {
                out.push(Token::Mark(c));
            }
            i += 1;
        }
    }
    out
}

/// 去掉 `#[cfg(test)]` 底下的那一項。
fn without_tests(tokens: Vec<Token>) -> Vec<Token> {
    let word = |w: &str| Token::Word(w.to_owned());
    let marker = [
        Token::Mark('#'),
        Token::Mark('['),
        word("cfg"),
        Token::Mark('('),
        word("test"),
        Token::Mark(')'),
        Token::Mark(']'),
    ];
    let mut out = Vec::new();
    let mut rest = tokens.into_iter().peekable();
    while let Some(token) = rest.next() {
        out.push(token);
        if !out.ends_with(&marker) {
            continue;
        }
        let mut depth = 0;
        for token in rest.by_ref() {
            match token {
                Token::Mark('{') => depth += 1,
                Token::Mark('}') => {
                    depth -= 1;
                    if depth <= 0 {
                        break;
                    }
                }
                Token::Mark(';') if depth == 0 => break,
                _ => {}
            }
        }
    }
    out
}

/// 中文字與全形標點。
fn chinese(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c, '\u{2E80}'..='\u{9FFF}' | '\u{FF00}'..='\u{FFEF}'))
}

fn literals(path: &Path) -> Vec<(String, usize)> {
    let source = fs::read_to_string(path).expect("讀得到原始碼");
    without_tests(tokens(&source))
        .into_iter()
        .filter_map(|t| match t {
            Token::Text(text, line) if chinese(&text) => Some((text, line)),
            _ => None,
        })
        .collect()
}

#[test]
fn no_chinese_outside_the_language_files() {
    let root = crates();
    let mut files = Vec::new();
    for member in fs::read_dir(&root).expect("讀得到 crates") {
        let source = member.expect("讀得到 crates").path().join("src");
        if source.is_dir() {
            rust_files(&source, &mut files);
        }
    }
    let mut left = Vec::new();
    for path in files {
        let name = path
            .strip_prefix(&root)
            .expect("在 crates 底下")
            .to_string_lossy()
            .replace('\\', "/");
        if name.starts_with("tm-core/src/i18n/")
            || path
                .file_name()
                .is_some_and(|f| DEMO_FILES.iter().any(|d| f == *d))
            || WHOLE_FILES.iter().any(|(file, _)| *file == name)
        {
            continue;
        }
        for (text, line) in literals(&path) {
            let allowed = LINES
                .iter()
                .any(|(file, part, _)| *file == name && text.contains(part));
            if !allowed {
                left.push(format!("{name}:{line}: {text}"));
            }
        }
    }
    assert!(
        left.is_empty(),
        "這些字沒有放進語言檔（或要在例外清單寫理由）：\n{}",
        left.join("\n")
    );
}

/// `模組::函式(參數) -> 型別` 的清單。
fn functions(path: &Path) -> BTreeSet<String> {
    let source = fs::read_to_string(path).expect("讀得到語言檔");
    let tokens = tokens(&source);
    let mut out = BTreeSet::new();
    let (mut modules, mut depth) = (Vec::<(String, i32)>::new(), 0);
    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            Token::Word(w) if w == "mod" => {
                if let Some(Token::Word(name)) = tokens.get(i + 1) {
                    modules.push((name.clone(), depth));
                }
            }
            Token::Word(w) if w == "fn" => {
                let mut signature = modules
                    .iter()
                    .map(|(name, _)| format!("{name}::"))
                    .collect::<String>();
                for token in &tokens[i + 1..] {
                    match token {
                        Token::Mark('{') => break,
                        Token::Word(w) => signature.push_str(&format!("{w} ")),
                        Token::Mark(c) => signature.push(*c),
                        Token::Text(..) => {}
                    }
                }
                out.insert(signature);
            }
            Token::Mark('{') => depth += 1,
            Token::Mark('}') => {
                depth -= 1;
                if modules.last().is_some_and(|(_, at)| *at == depth) {
                    modules.pop();
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// 英文檔裡可以有中文的函式：語言名稱照原文、第一次開啟的詢問兩種語言並列。
const BOTH_LANGUAGES: [&str; 4] = ["chinese", "ask_title", "ask_body", "system_both"];

/// 全形空白與全形標點（U+3000、U+3001–303F、U+FF00–FF65）。
fn full_width(c: char) -> bool {
    matches!(c, '\u{3000}'..='\u{303f}' | '\u{ff00}'..='\u{ff65}')
}

/// 英文語言檔與英文輸出都不可以有全形空白或全形標點。
#[test]
fn english_has_no_full_width_space_or_punctuation() {
    let mut files = Vec::new();
    rust_files(&crates().join("tm-core/src/i18n/en"), &mut files);
    for path in files {
        let text = fs::read_to_string(&path).expect("讀得到");
        for (at, line) in text.lines().enumerate() {
            // 第一次開啟的詢問兩種語言並列，裡面的中文句子本來就用全形標點。
            if line.trim_start().starts_with("//") || line.contains("選擇畫面語言") {
                continue;
            }
            assert!(
                !line.contains(full_width),
                "{}:{}：{line}",
                path.display(),
                at + 1
            );
        }
    }
    // 在程式裡組起來的幾行。
    let _en = tm_core::i18n::pin(tm_core::i18n::Lang::En);
    let facts = tm_core::origin::OriginFacts::default();
    let parents = vec!["a.exe (PID 1)".to_owned()];
    for line in tm_core::origin::report(&parents, &[], &facts) {
        assert!(!line.contains(full_width), "{line}");
    }
    let requests = tm_core::power_requests::describe("SYSTEM:\r\n[PROCESS] a.exe\r\nplaying\r\n");
    assert!(!requests.contains(full_width), "{requests}");
}

#[test]
fn both_languages_have_the_same_functions_and_english_has_no_chinese() {
    let folder = crates().join("tm-core/src/i18n");
    let mut files = Vec::new();
    rust_files(&folder.join("zh"), &mut files);
    assert!(!files.is_empty());
    let mut english = Vec::new();
    rust_files(&folder.join("en"), &mut english);
    assert_eq!(files.len(), english.len(), "zh 與 en 的檔案數不同");
    for path in files {
        let other = folder.join("en").join(path.file_name().expect("是檔案"));
        let (zh, en) = (functions(&path), functions(&other));
        assert_eq!(
            zh.difference(&en).collect::<Vec<_>>(),
            Vec::<&String>::new(),
            "{} 只有中文有",
            path.display()
        );
        assert_eq!(
            en.difference(&zh).collect::<Vec<_>>(),
            Vec::<&String>::new(),
            "{} 只有英文有",
            other.display()
        );
        let source = fs::read_to_string(&other).expect("讀得到語言檔");
        let mut current = String::new();
        let mut rest = tokens(&source).into_iter();
        while let Some(token) = rest.next() {
            match token {
                Token::Word(w) if w == "fn" => {
                    if let Some(Token::Word(name)) = rest.next() {
                        current = name;
                    }
                }
                Token::Text(text, line) => assert!(
                    // 全形空格是清單的縮排，不算字。
                    !chinese(&text.replace('\u{3000}', ""))
                        || BOTH_LANGUAGES.contains(&current.as_str()),
                    "{}:{line}: 英文裡有中文字：{text}",
                    other.display()
                ),
                _ => {}
            }
        }
    }
}

#[test]
fn the_scanner_skips_comments_and_test_blocks() {
    let source = r##"
        // "註解"
        /* "區塊" */
        fn a() -> &'static str { '中'; r#"原始"# }
        #[cfg(test)]
        mod tests { fn b() { "測試{}"; } }
        fn c() { "\u{3000}" }
    "##;
    let found: Vec<String> = without_tests(tokens(source))
        .into_iter()
        .filter_map(|t| match t {
            Token::Text(text, _) if chinese(&text) => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(found, ["中", "原始", "\u{3000}"]);
}
