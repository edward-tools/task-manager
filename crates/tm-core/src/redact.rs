//! 把命令列、網址裡看得出是密碼、金鑰、token 的值換成 `***`（給 AI 之前用）。
//! 只認常見寫法，不保證全部認得出來。

use std::ops::Range;

const MASK: &str = "***";

/// 常見服務發的金鑰開頭。
const PREFIXES: [&str; 10] = [
    "sk-",
    "ghp_",
    "gho_",
    "ghs_",
    "github_pat_",
    "glpat-",
    "xoxb-",
    "xoxp-",
    "AKIA",
    "AIza",
];

pub fn redact(line: &str) -> String {
    let tokens = tokens(line);
    let program = tokens.first().map(|t| program(&line[t.clone()]));
    let program = program.as_deref().unwrap_or("");
    // `docker login -p` 的 `-p` 是密碼，`docker run -p` 是連接埠。
    let login = tokens
        .iter()
        .any(|t| &line[unquoted(line, t.clone())] == "login");
    let mut masks: Vec<Range<usize>> = Vec::new();
    // 上一個參數說「下一個是密碼」。
    let mut next = Next::Nothing;
    let mut authorization = false;
    for (index, token) in tokens.iter().enumerate() {
        let mut inner = unquoted(line, token.clone());
        let mut text = &line[inner.clone()];
        let mut lower = text.to_ascii_lowercase();
        match std::mem::replace(&mut next, Next::Nothing) {
            Next::Nothing => {}
            Next::Value { slash, long } => {
                // 看還沒剝引號的原文：加了引號的 `-abc` 是值。
                // 長旗標的值就算以 `-` 開頭也是值；只有 `--字母` 是下一個旗標。
                let raw = &line[token.clone()];
                let flag = if long {
                    raw.strip_prefix("--")
                        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_alphabetic()))
                } else {
                    raw.starts_with('-') || slash && raw.starts_with('/')
                };
                if !flag {
                    masks.push(inner);
                    continue;
                }
            }
            Next::User => {
                if let Some(at) = text.find(':') {
                    masks.push(inner.start + at + 1..inner.end);
                }
                continue;
            }
            Next::Header => {
                if ["bearer", "basic", "token"].contains(&lower.as_str()) {
                    next = Next::Value {
                        slash: false,
                        long: false,
                    };
                } else {
                    masks.push(after_scheme(text, inner));
                }
                continue;
            }
        }
        // `--header="…"`、`-H"…"`：標頭黏在旗標後面。
        let attached = if lower.starts_with("--header=") {
            9
        } else if text.starts_with("-H") {
            2
        } else {
            0
        };
        if attached > 0 {
            let rest = &text[attached..];
            let skipped = rest.len() - rest.trim_start_matches(['=', '"', '\'']).len();
            let start = inner.start + attached + skipped;
            if lower[attached + skipped..]
                .split_once(':')
                .is_some_and(|(name, _)| secret_header(name))
            {
                inner = start..inner.end;
                text = &line[inner.clone()];
                lower = text.to_ascii_lowercase();
            }
        }
        if let Some((name, value)) = lower.split_once(':')
            && secret_header(name)
        {
            authorization = true;
            let rest = inner.start + name.len() + 1..inner.end;
            let value = value.trim();
            if value.is_empty() || ["bearer", "basic", "token"].contains(&value) {
                next = if value.is_empty() {
                    Next::Header
                } else {
                    Next::Value {
                        slash: false,
                        long: false,
                    }
                };
            } else {
                let start =
                    rest.start + line[rest.clone()].len() - line[rest.clone()].trim_start().len();
                masks.push(after_scheme(&line[start..inner.end], start..inner.end));
            }
            continue;
        }
        if lower == "bearer" || lower == "basic" && authorization {
            next = Next::Value {
                slash: false,
                long: false,
            };
            continue;
        }
        if index > 0 {
            next = flag(program, login, text, inner.clone(), &mut masks);
        }
        pairs(text, inner.start, &mut masks);
        urls(text, inner.start, &mut masks);
        known(text, inner.start, &mut masks);
    }
    apply(line, masks)
}

enum Next {
    Nothing,
    Value {
        slash: bool,
        long: bool,
    },
    /// `curl -u 帳號:密碼`。
    User,
    Header,
}

fn program(token: &str) -> String {
    let token = token.trim_matches(['"', '\'']);
    let name = token.rsplit(['\\', '/']).next().unwrap_or(token);
    let name = name.to_ascii_lowercase();
    name.strip_suffix(".exe").unwrap_or(&name).to_owned()
}

/// 照空白切開；引號裡的空白不切。
fn tokens(line: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut start = None;
    let mut quote = None;
    for (at, c) in line.char_indices() {
        if quote.is_none() && c.is_whitespace() {
            if let Some(from) = start.take() {
                found.push(from..at);
            }
            continue;
        }
        // 單引號只在開頭或 `=`、`:` 後面才算引號（名稱裡常有撇號）。
        if quote == Some(c) {
            quote = None;
        } else if quote.is_none()
            && (c == '"' || c == '\'' && (start.is_none() || line[..at].ends_with(['=', ':'])))
        {
            quote = Some(c);
        }
        start.get_or_insert(at);
    }
    if let Some(from) = start {
        found.push(from..line.len());
    }
    found
}

/// 去掉外層引號。
fn unquoted(line: &str, token: Range<usize>) -> Range<usize> {
    let text = &line[token.clone()];
    let start = token.start + text.len() - text.trim_start_matches(['"', '\'']).len();
    let end = token.start + text.trim_end_matches(['"', '\'']).len();
    start..end.max(start)
}

/// 名稱（參數名、`=` 左邊）是不是在說密碼。
fn secret(name: &str) -> bool {
    // `--no-password` 是開關。
    if name.to_ascii_lowercase().starts_with("no-") {
        return false;
    }
    let name: String = name
        .chars()
        .filter(|c| !matches!(c, '-' | '_' | '.'))
        .flat_map(char::to_lowercase)
        .collect();
    if ["pw", "pwd", "pass", "key", "auth", "sas", "sig", "rp"].contains(&name.as_str()) {
        return true;
    }
    // `--max-tokens`、`tokenizer` 不是密碼。
    let token = name.match_indices("token").any(|(at, _)| {
        let rest = &name[at + 5..];
        !rest.starts_with('s') && !rest.starts_with("iz") && !rest.starts_with("limit")
    });
    token
        || name.ends_with("pwd")
        || [
            "password",
            "passwd",
            "passphrase",
            "secret",
            "apikey",
            "accesskey",
            "accountkey",
            "privatekey",
            "credential",
            "sessionkey",
            "sharedaccesssignature",
        ]
        .iter()
        .any(|word| name.contains(word))
}

fn secret_header(name: &str) -> bool {
    [
        "authorization",
        "proxy-authorization",
        "cookie",
        "x-api-key",
        "api-key",
        "x-auth-token",
        "private-token",
    ]
    .contains(&name)
}

/// `Bearer xxx` 只遮後面的值。
fn after_scheme(text: &str, at: Range<usize>) -> Range<usize> {
    if let Some((scheme, value)) = text.split_once(' ')
        && ["bearer", "basic", "token"].contains(&scheme.to_ascii_lowercase().as_str())
    {
        return at.end - value.trim_start().len()..at.end;
    }
    at
}

/// `--password x`、`/p:x` 這類參數。
fn flag(
    program: &str,
    login: bool,
    text: &str,
    at: Range<usize>,
    masks: &mut Vec<Range<usize>>,
) -> Next {
    let slash = text.starts_with('/');
    if !slash && !text.starts_with('-') {
        return Next::Nothing;
    }
    let body = text.trim_start_matches(['-', '/']);
    let (name, value) = match body.find([':', '=']) {
        Some(split) => (&body[..split], Some(split + 1)),
        None => (body, None),
    };
    let value_at = value.map(|from| at.start + text.len() - body.len() + from);
    // `-uuser:pass` 黏在一起。
    if program == "curl"
        && let Some(user) = text.strip_prefix("-u")
        && !user.is_empty()
    {
        if let Some(colon) = user.find(':') {
            masks.push(at.start + 2 + colon + 1..at.end);
        }
        return Next::Nothing;
    }
    if program == "curl" && ["u", "user"].contains(&name) {
        return match value_at {
            Some(from) => {
                if let Some(colon) = text[from - at.start..].find(':') {
                    masks.push(from + colon + 1..at.end);
                }
                Next::Nothing
            }
            None => Next::User,
        };
    }
    // 單字母 `-p` 常是連接埠：只有知道它是密碼的程式才遮。
    let attached = match program {
        "mysql" | "mysqldump" | "mariadb" | "sshpass" | "7z" | "7za" | "7zr" | "7zg" => "-p",
        "sqlcmd" | "osql" | "bcp" => "-P",
        _ => "",
    };
    if !attached.is_empty() && text.starts_with(attached) && text.len() > 2 {
        masks.push(at.start + 2..at.end);
        return Next::Nothing;
    }
    let single = match program {
        "sshpass" | "psexec" | "psexec64" | "winrs" => name.eq_ignore_ascii_case("p"),
        "docker" | "podman" => login && name == "p",
        "sqlcmd" | "osql" | "bcp" => name == "P",
        _ => false,
    };
    // `/p x` 多半是密碼。
    let p = single || slash && name.eq_ignore_ascii_case("p");
    if !p && !secret(name) {
        return Next::Nothing;
    }
    match value_at {
        Some(from) => {
            let value = &text[from - at.start..];
            // `/p:Configuration=Release` 是屬性，照 `=` 左邊的名稱判斷。
            if !(p && value.trim_end_matches('=').contains('=')) {
                masks.push(unquoted_value(value, from));
            }
            Next::Nothing
        }
        None => Next::Value {
            slash,
            long: text.starts_with("--"),
        },
    }
}

/// 值自己又包了引號：引號留著。
fn unquoted_value(value: &str, from: usize) -> Range<usize> {
    let start = from + value.len() - value.trim_start_matches(['"', '\'']).len();
    let end = from + value.trim_end_matches(['"', '\'']).len();
    start..end.max(start)
}

/// `token=x`、連線字串的 `Password=x;`、網址的 `?key=x&`。
fn pairs(text: &str, offset: usize, masks: &mut Vec<Range<usize>>) {
    for (equals, _) in text.match_indices('=') {
        let name_from = text[..equals]
            .rfind(|c: char| !(c.is_alphanumeric() || "_.-".contains(c)))
            .map_or(0, |i| {
                i + text[i..].chars().next().map_or(1, char::len_utf8)
            });
        let name = text[name_from..equals].trim_start_matches('-');
        if name.is_empty() || !secret(name) {
            continue;
        }
        let value = &text[equals + 1..];
        let (skip, stop) = match value.chars().next() {
            Some(quote @ ('"' | '\'')) => {
                (1, value[1..].find(quote).map_or(value.len(), |i| i + 1))
            }
            _ => (0, value.find([';', '&', '"', ' ']).unwrap_or(value.len())),
        };
        if stop > skip {
            masks.push(offset + equals + 1 + skip..offset + equals + 1 + stop);
        }
    }
}

/// 網址裡的 `帳號:密碼@`。
fn urls(text: &str, offset: usize, masks: &mut Vec<Range<usize>>) {
    for (scheme, _) in text.match_indices("://") {
        let from = scheme + 3;
        let authority = &text[from..];
        let authority = &authority[..authority
            .find(['/', '?', '#', ' '])
            .unwrap_or(authority.len())];
        let Some(at) = authority.rfind('@') else {
            continue;
        };
        let user = &authority[..at];
        match user.find(':') {
            Some(colon) if colon + 1 < user.len() => {
                masks.push(offset + from + colon + 1..offset + from + at);
            }
            // 只有一段又很長的，多半是 token。
            None if user.len() >= 16 => masks.push(offset + from..offset + from + at),
            _ => {}
        }
    }
}

/// 看開頭就知道是金鑰的字串。
fn known(text: &str, offset: usize, masks: &mut Vec<Range<usize>>) {
    let part = |c: char| c.is_ascii_alphanumeric() || "_-.".contains(c);
    let mut from = 0;
    for word in text.split(|c: char| !part(c)) {
        let jwt = word.starts_with("eyJ") && word.matches('.').count() == 2;
        if word.len() >= 20 && (jwt || PREFIXES.iter().any(|p| word.starts_with(p))) {
            masks.push(offset + from..offset + from + word.len());
        }
        from += word.len();
        from += text[from..].chars().next().map_or(0, char::len_utf8);
    }
}

fn apply(line: &str, mut masks: Vec<Range<usize>>) -> String {
    masks.retain(|m| m.start < m.end);
    masks.sort_by_key(|m| (m.start, m.end));
    let mut out = String::with_capacity(line.len());
    let mut done = 0;
    let mut open: Option<Range<usize>> = None;
    for mask in masks {
        match &mut open {
            Some(current) if mask.start <= current.end => current.end = current.end.max(mask.end),
            _ => {
                if let Some(current) = open.replace(mask) {
                    out.push_str(&line[done..current.start]);
                    out.push_str(MASK);
                    done = current.end;
                }
            }
        }
    }
    if let Some(current) = open {
        out.push_str(&line[done..current.start]);
        out.push_str(MASK);
        done = current.end;
    }
    out.push_str(&line[done..]);
    out
}

#[cfg(test)]
mod tests {
    use super::redact;

    #[test]
    fn common_ways_of_passing_a_secret_are_masked() {
        for (line, expected) in [
            ("a.exe --password hunter2 -v", "a.exe --password *** -v"),
            ("a.exe --password=hunter2", "a.exe --password=***"),
            (
                r#"a.exe --password="hu nter2""#,
                r#"a.exe --password="***""#,
            ),
            (
                r#"a.exe --client-secret "a b c""#,
                r#"a.exe --client-secret "***""#,
            ),
            ("tool /p:hunter2", "tool /p:***"),
            ("tool /P hunter2", "tool /P ***"),
            ("schtasks /create /rp hunter2", "schtasks /create /rp ***"),
            ("app token=abc123 x", "app token=*** x"),
            (r#"app "API_KEY=abc""#, r#"app "API_KEY=***""#),
            ("app -DdbPassword=abc", "app -DdbPassword=***"),
            (
                r#"app "Server=x;User Id=me;Password=p@ss;Db=y""#,
                r#"app "Server=x;User Id=me;Password=***;Db=y""#,
            ),
            (
                r#"curl -H "Authorization: Bearer abc.def" https://x"#,
                r#"curl -H "Authorization: Bearer ***" https://x"#,
            ),
            (
                "curl -H Authorization:Bearer abc https://x",
                "curl -H Authorization:Bearer *** https://x",
            ),
            (
                "app --header Authorization: Basic dXNlcg==",
                "app --header Authorization: Basic ***",
            ),
            (r#"app -H "X-Api-Key: abc""#, r#"app -H "X-Api-Key: ***""#),
            (
                "git clone https://me:hunter2@example.com/r.git",
                "git clone https://me:***@example.com/r.git",
            ),
            (
                "git clone https://abcdefghijklmnop1234@example.com/r",
                "git clone https://***@example.com/r",
            ),
            (
                "app https://x.test/a?user=me&access_token=abc&n=1",
                "app https://x.test/a?user=me&access_token=***&n=1",
            ),
            ("curl -u me:hunter2 https://x", "curl -u me:*** https://x"),
            ("mysql -uroot -phunter2 db", "mysql -uroot -p*** db"),
            ("sshpass -p hunter2 ssh h", "sshpass -p *** ssh h"),
            (
                "app --config x sk-ant-api03-abcdefghijklmnop",
                "app --config x ***",
            ),
            ("app --token 中文密碼 尾", "app --token *** 尾"),
            (r#"a.exe --password "-abc""#, r#"a.exe --password "***""#),
            ("a.exe --password -abc -v", "a.exe --password *** -v"),
            (r#"a.exe --password "--abc""#, r#"a.exe --password "***""#),
            ("a.exe --password='a b' x", "a.exe --password='***' x"),
            ("tool /p:abc=", "tool /p:***"),
            (
                r#"app --header="Authorization: Bearer x" u"#,
                r#"app --header="Authorization: Bearer ***" u"#,
            ),
            (
                r#"curl -H"Authorization: Bearer x" u"#,
                r#"curl -H"Authorization: Bearer ***" u"#,
            ),
            ("curl -uuser:pass https://x", "curl -uuser:*** https://x"),
            ("mysqldump -phunter2 db", "mysqldump -p*** db"),
            ("sqlcmd -S s -U me -P hunter2", "sqlcmd -S s -U me -P ***"),
            ("sqlcmd -Phunter2", "sqlcmd -P***"),
            (r#"docker login -p "-abc""#, r#"docker login -p "***""#),
            (
                r#""docker" "login" -u me -p hunter2"#,
                r#""docker" "login" -u me -p ***"#,
            ),
            (r#"tool /p "/abc""#, r#"tool /p "***""#),
            ("docker login -u me -p hunter2", "docker login -u me -p ***"),
            ("plink -pw hunter2 h", "plink -pw *** h"),
            ("pscp -pw hunter2 -P 22 a h:", "pscp -pw *** -P 22 a h:"),
            ("sshpass -phunter2 ssh h", "sshpass -p*** ssh h"),
            ("7z a -phunter2 out.7z dir", "7z a -p*** out.7z dir"),
        ] {
            assert_eq!(redact(line), expected, "{line}");
        }
    }

    #[test]
    fn ordinary_command_lines_are_left_alone() {
        for line in [
            r#""C:\Program Files\App\app.exe" --type=renderer --max-tokens 100"#,
            "ssh -p 22 me@host",
            "docker run -p 8080:80 image",
            "npm -p 80",
            "app --no-password file",
            "app --password --verbose",
            "app --no-password=false",
            "docker run -u 1000:1000 image",
            "msbuild /p:Configuration=Release",
            "app --no-password --verbose",
            "git clone git@example.com:me/r.git",
            "https://user@example.com/x",
            r"C:\Users\me\token\a.exe",
            "",
            "\"",
        ] {
            assert_eq!(redact(line), line, "{line}");
        }
    }
}
