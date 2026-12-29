//! 匯出 CSV：UTF-8（帶 BOM，Excel 才認得中文）、CRLF。

/// 開頭是公式字元又不是數字的格子加一個單引號，試算表才不會把命令列當公式執行。
fn cell(value: &str) -> String {
    let formula = value.starts_with(['=', '+', '-', '@', '\t', '\r'])
        && value.replace(',', "").parse::<f64>().is_err();
    let value = if formula {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    if value.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

pub fn csv(header: &[String], rows: &[Vec<String>]) -> String {
    let mut out = String::from('\u{feff}');
    for row in std::iter::once(header).chain(rows.iter().map(Vec::as_slice)) {
        let line: Vec<String> = row.iter().map(|v| cell(v)).collect();
        out.push_str(&line.join(","));
        out.push_str("\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_and_formulas() {
        let header = vec!["名稱".to_owned(), "值".to_owned()];
        let rows = vec![
            vec!["a,b".to_owned(), "說\"話\"".to_owned()],
            vec!["=cmd()".to_owned(), "-12.5".to_owned()],
        ];
        assert_eq!(
            csv(&header, &rows),
            "\u{feff}名稱,值\r\n\"a,b\",\"說\"\"話\"\"\"\r\n'=cmd(),-12.5\r\n"
        );
    }
}
