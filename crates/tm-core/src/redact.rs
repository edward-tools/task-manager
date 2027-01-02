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

/// 交給殼層的指令最多往裡看幾層。
const DEPTH: u8 = 2;

pub fn redact(line: &str) -> String {
    apply(line, found(line, 0))
}

/// 整行照 [`masks`] 看一次；交給殼層的指令再把裡面那段照同一套規則看。兩邊找到的都遮，只會多不會少。
fn found(line: &str, depth: u8) -> Vec<Range<usize>> {
    let mut all = masks(line);
    let Some(from) = (depth < DEPTH).then(|| handed_over(line)).flatten() else {
        return all;
    };
    for (body, map) in readings(line, from) {
        // 每個指令的開頭看到整段結尾：認得出那個指令的程式，又不切斷值。
        let after = body.match_indices(['&', '|', ';']).map(|(at, _)| at + 1);
        for start in std::iter::once(0).chain(after) {
            let inner = found(&body[start..], depth + 1);
            all.extend(
                inner
                    .into_iter()
                    .filter(|m| m.start < m.end)
                    .map(|m| map[start + m.start]..map[start + m.end - 1] + 1),
            );
        }
    }
    all
}

/// `cmd /c`、`/k`，PowerShell `-Command`、`-c`，`bash`、`sh` 的 `-c`：指令從第幾個位元組起。
fn handed_over(line: &str) -> Option<usize> {
    let tokens = tokens(line);
    let shell = program(&line[tokens.first()?.clone()]);
    tokens[1..].iter().find_map(|token| {
        let text = line[token.clone()].to_ascii_lowercase();
        match shell.as_str() {
            "cmd" => {
                // `/c"…"` 黏在一起的也算。
                (matches!(text.get(..2), Some("/c" | "/k"))
                    && (text.len() == 2 || text[2..].starts_with('"')))
                .then_some(token.start + 2)
            }
            "powershell" | "pwsh" => (text == "-c" || text == "-command").then_some(token.end),
            // `-lc` 這類併在一起的也是 `-c`。
            "bash" | "sh" => text
                .strip_prefix('-')
                .is_some_and(|f| f.ends_with('c') && f.chars().all(|c| c.is_ascii_alphabetic()))
                .then_some(token.end),
            _ => None,
        }
    })
}

/// 那段指令的每一種拆法，以及每個位元組在原本那一行的位置。
fn readings(line: &str, from: usize) -> Vec<(String, Vec<usize>)> {
    let from = line.len() - line[from..].trim_start().len();
    let rest = line[from..].trim_end();
    let end = rest.len();
    // 原樣。
    let mut cuts = vec![[0..end, end..end]];
    if let Some(quote) = rest.chars().next().filter(|&c| c == '"' || c == '\'') {
        // 第一個參數引號裡面（引號沒收就到結尾）。
        cuts.push([1..closing(rest, quote).unwrap_or(end), end..end]);
        // `cmd` 的規則：拿掉第一個與最後一個引號。
        if let Some(last) = rest.rfind(quote).filter(|&last| last > 0) {
            cuts.push([1..last, last + 1..end]);
        }
    }
    let mut readings = Vec::new();
    for pieces in cuts {
        // 原樣與還原跳脫都看。
        for escapes in [false, true] {
            let mut body = String::new();
            let mut map = Vec::new();
            for piece in pieces.clone() {
                let (text, at) = unescaped(&rest[piece.clone()], from + piece.start, escapes);
                body.push_str(&text);
                map.extend(at);
            }
            if !readings.iter().any(|(other, _)| *other == body) {
                readings.push((body, map));
            }
        }
    }
    readings
}

/// 開頭那個引號在哪裡收掉；雙引號前面有奇數個反斜線的不算。
fn closing(text: &str, quote: char) -> Option<usize> {
    text.match_indices(quote)
        .skip(1)
        .map(|(at, _)| at)
        .find(|&at| {
            quote != '"' || (text[..at].len() - text[..at].trim_end_matches('\\').len()) % 2 == 0
        })
}

/// 雙引號裡的 `\"` 還原成 `"`（照 Windows 命令列的算法），並記下每個位元組原本的位置。
fn unescaped(text: &str, offset: usize, escapes: bool) -> (String, Vec<usize>) {
    let mut body = String::with_capacity(text.len());
    let mut map = Vec::with_capacity(text.len());
    let mut slashes = 0;
    for (at, c) in text.char_indices() {
        if escapes && c == '"' && slashes > 0 {
            // 引號前的反斜線兩個算一個，落單的那個只是跳脫。
            let keep = body.len() - slashes + slashes / 2;
            body.truncate(keep);
            map.truncate(keep);
        }
        slashes = if c == '\\' { slashes + 1 } else { 0 };
        body.push(c);
        map.extend((0..c.len_utf8()).map(|i| offset + at + i));
    }
    (body, map)
}

/// 一行指令照參數寫法看得出來要遮的地方。
fn masks(line: &str) -> Vec<Range<usize>> {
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
    masks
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
#[path = "redact_baseline.rs"]
mod baseline;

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
    fn commands_handed_to_a_shell_are_masked_too() {
        for (line, expected) in [
            (
                r#"cmd /c "app --password hunter2""#,
                r#"cmd /c "app --password ***""#,
            ),
            (
                r#"powershell -Command "app --token hunter2""#,
                r#"powershell -Command "app --token ***""#,
            ),
            (
                r#"pwsh.exe -NoProfile -c "app --token hunter2""#,
                r#"pwsh.exe -NoProfile -c "app --token ***""#,
            ),
            (
                r#"bash -c "app --secret hunter2""#,
                r#"bash -c "app --secret ***""#,
            ),
            (
                r#""C:\Program Files\Git\bin\sh.exe" -c 'app --secret hunter2'"#,
                r#""C:\Program Files\Git\bin\sh.exe" -c 'app --secret ***'"#,
            ),
            (
                r#"cmd /c "curl -H \"Authorization: Bearer abc\" https://x""#,
                // 跟 1.5.0 一樣多遮到結尾：寧可多遮。
                r#"cmd /c "curl -H \"Authorization: Bearer ***""#,
            ),
            (
                r#"cmd /c "mysql -phunter2 db""#,
                r#"cmd /c "mysql -p*** db""#,
            ),
            (
                r#"C:\Windows\system32\cmd.exe /d /s /k "ping x >nul & rem --password FAKE01 --token FAKE02 --token=FAKE03 /password:FAKE08 Authorization: Bearer FAKE11""#,
                r#"C:\Windows\system32\cmd.exe /d /s /k "ping x >nul & rem --password *** --token *** --token=*** /password:*** Authorization: Bearer ***""#,
            ),
            (
                r#"cmd /c "cd x&&mysql -phunter2|findstr a;sshpass -p hunter3 h""#,
                r#"cmd /c "cd x&&mysql -p*** a;sshpass -p *** h""#,
            ),
            ("cmd /c mysql -phunter2 db", "cmd /c mysql -p*** db"),
            (
                r#"cmd /c ""C:\Program Files\x\mysql.exe" -phunter2 db""#,
                r#"cmd /c ""C:\Program Files\x\mysql.exe" -p*** db""#,
            ),
            (
                r#"bash -c "sh -c \"app --token hunter2\"""#,
                r#"bash -c "sh -c \"app --token ***"""#,
            ),
            (
                r#"cmd /c "app --password \"a b\" -v""#,
                r#"cmd /c "app --password ***" -v""#,
            ),
            (
                r#"cmd /c "git clone https://me:a;b@example.com/r""#,
                r#"cmd /c "git clone https://me:***@example.com/r""#,
            ),
        ] {
            assert_eq!(redact(line), expected, "{line}");
        }
    }

    #[test]
    fn shell_commands_without_secrets_are_left_alone() {
        for line in [
            r#"cmd /c ""C:\Program Files\App\app.exe" --type=renderer""#,
            r#"cmd /c "C:\Program Files\a b\pass word\x.exe""#,
            r#"cmd /c "docker run -p 8080:80 image""#,
            r#"powershell -File a.ps1 -Name "mysql -phunter2""#,
            r#"app -c "mysql -phunter2""#,
            r#"cmd /c "mysql" "#,
            "cmd /c",
            r#"cmd /c ""#,
            r#""C:\Program Files\Google\Chrome\Application\chrome.exe" --type=renderer --lang=zh-TW /prefetch:1"#,
            r"C:\Windows\system32\svchost.exe -k netsvcs -p -s Schedule",
            "python x.py --port 8009 --workers 4",
            "cmd /c python x.py -p 80",
            r#"cmd /c "C:\Windows\system32\svchost.exe -k netsvcs -p""#,
            r#"powershell -NoProfile -Command "Get-Process | Where-Object { $_.CPU -gt 10 }; Start-Sleep 5""#,
            r#"bash -c "ssh -p 22 me@host && tar -czf a.tgz .""#,
            r#"cmd /c "ping -p 80 host && echo done""#,
            r#"cmd /d /s /c ""C:\Program Files\nodejs\npm.cmd" run dev""#,
        ] {
            assert_eq!(redact(line), line, "{line}");
        }
    }

    /// 回報的寫法要遮；分不清楚的多遮，固定下來。
    #[test]
    fn secrets_are_masked_and_everything_else_stays_as_it_was() {
        let masked = [
            // 回報的寫法。
            (
                r#"cmd  /c "ping -n 600 127.0.0.1 >nul & rem --password FAKE01 --token FAKE02 --token=FAKE03 /password:FAKE08 Authorization: Bearer FAKE11""#,
                r#"cmd  /c "ping -n 600 127.0.0.1 >nul & rem --password *** --token *** --token=*** /password:*** Authorization: Bearer ***""#,
            ),
            (
                r#"cmd /c "app --api-key FAKE04 --secret FAKE05""#,
                r#"cmd /c "app --api-key *** --secret ***""#,
            ),
            (
                r#"cmd /c "app --password hunter2""#,
                r#"cmd /c "app --password ***""#,
            ),
            (
                r#"powershell -Command "app --token hunter2""#,
                r#"powershell -Command "app --token ***""#,
            ),
            (
                r#"bash -c "app --secret hunter2""#,
                r#"bash -c "app --secret ***""#,
            ),
            (
                r#"cmd /c "curl -H \"Authorization: Bearer abc\" https://x""#,
                // 跟 1.5.0 一樣多遮到結尾：寧可多遮。
                r#"cmd /c "curl -H \"Authorization: Bearer ***""#,
            ),
            (
                r#"cmd /c "mysql -phunter2 db""#,
                r#"cmd /c "mysql -p*** db""#,
            ),
            // 值後面接著下一個指令：不截短。
            (
                r#"cmd /c "app --token=DEMO|more""#,
                r#"cmd /c "app --token=***""#,
            ),
            ("cmd /c app --token=DEMO|more", "cmd /c app --token=***"),
            (
                r#"cmd /c "app token=DEMO&echo ok""#,
                r#"cmd /c "app token=***&echo ok""#,
            ),
            (
                r#"bash -c "app --password DEMO;echo ok""#,
                r#"bash -c "app --password *** ok""#,
            ),
            (
                r#"cmd /c "app --password=\"a|b\" -v""#,
                r#"cmd /c "app --password=***" -v""#,
            ),
            // 沒有經過殼層的，`|` 就是密碼的一部分。
            ("app --password=a|b;c", "app --password=***"),
            // 整段頭尾一對引號、裡面的引號沒跳脫。
            (
                r#"cmd.exe /d /s /c "app --dir "C:\a b" --token hunter2""#,
                r#"cmd.exe /d /s /c "app --dir "C:\a b" --token ***""#,
            ),
            (
                r#"cmd /c "a.exe" --password "h""#,
                r#"cmd /c "a.exe" --password "***""#,
            ),
            (
                r#"cmd /c "C:\x y\mysql.exe" -phunter2"#,
                r#"cmd /c "C:\x y\mysql.exe" -p***"#,
            ),
            // 殼層裡的 docker 登入、git 提交後面的指令。
            (
                r#"cmd /c "docker -H tcp://h login -u me -p hunter2""#,
                r#"cmd /c "docker -H tcp://h login -u me -p ***""#,
            ),
            (
                r#"cmd /c "git commit -m x && app --password hunter2""#,
                r#"cmd /c "git commit -m x && app --password ***""#,
            ),
            // 引號分不清外層：寧可多遮。
            (
                r#"cmd.exe /d /s /c "git commit -m "fix: remove --password flag"""#,
                r#"cmd.exe /d /s /c "git commit -m "fix: remove --password ***"""#,
            ),
            (
                r#"cmd /d /s /c "jest -t "handles --token refresh"""#,
                r#"cmd /d /s /c "jest -t "handles --token ***"""#,
            ),
            // 連接埠、提交訊息偶爾多遮。
            (
                r#"cmd /c "docker run -p 8080:80 --name login nginx""#,
                r#"cmd /c "docker run -p *** --name login nginx""#,
            ),
            (
                r#"docker run -p 8080:80 --name login nginx"#,
                r#"docker run -p *** --name login nginx"#,
            ),
            (
                r#"git commit -m "document --token=VALUE syntax""#,
                r#"git commit -m "document --token=*** syntax""#,
            ),
            (
                r#"git commit --message="token=VALUE""#,
                r#"git commit --message="token=***""#,
            ),
            (
                r#"cmd /c "git commit -m \"fix the --password handling\"""#,
                r#"cmd /c "git commit -m \"fix the --password ***"""#,
            ),
            (
                r#"git commit -m "Authorization: Bearer ghp_A1b2C3d4E5f6G7h8J9k0""#,
                r#"git commit -m "Authorization: Bearer ***""#,
            ),
            (
                r#"cmd /s /c "sqlcmd -S . -U me -P Ab;12""#,
                r#"cmd /s /c "sqlcmd -S . -U me -P ***""#,
            ),
            (
                r#"powershell -File .\deploy.ps1 -Command Deploy -Password Ab&12"#,
                r#"powershell -File .\deploy.ps1 -Command Deploy -Password ***"#,
            ),
        ];
        for (line, expected) in masked {
            assert_eq!(redact(line), expected, "{line}");
        }
    }

    /// 引號或跳脫分不清楚的寫法：寧可多遮。
    #[test]
    fn awkward_quoting_still_hides_the_secret() {
        for (line, expected) in [
            (
                r#"cmd /c "mysql -phunter2 db" > out.txt"#,
                r#"cmd /c "mysql -p*** db" > out.txt"#,
            ),
            (
                r#"cmd /c "app --password x" && echo ok"#,
                r#"cmd /c "app --password ***" && echo ok"#,
            ),
            (
                r#"cmd /c ""C:\x\tool.exe" --password h" 2>&1"#,
                r#"cmd /c ""C:\x\tool.exe" --password ***" 2>&1"#,
            ),
            (
                r#"git commit -m "see https://me:pw@host""#,
                r#"git commit -m "see https://me:***@host""#,
            ),
            (
                r#"git commit -m "revoke ghp_A1b2C3d4E5f6G7h8J9k0""#,
                r#"git commit -m "revoke ***""#,
            ),
            (
                r#"powershell -File x.ps1 -Password Ab&12xy"#,
                r#"powershell -File x.ps1 -Password ***"#,
            ),
            (
                r#"cmd /c app --password Ab;12"#,
                r#"cmd /c app --password ***"#,
            ),
            (
                r#"cmd /c app --password Ab^&12"#,
                r#"cmd /c app --password ***"#,
            ),
            (
                r#"bash -c "app --password=demo\|tail""#,
                r#"bash -c "app --password=***""#,
            ),
            (
                r#"cmd /d /s /c "app --format " %s" --password DEMO""#,
                r#"cmd /d /s /c "app --format " %s" --password ***""#,
            ),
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
