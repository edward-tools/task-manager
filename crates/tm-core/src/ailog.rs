//! AI 動作紀錄（設定資料夾的 `ai-log.jsonl`）：一行一筆 JSON，滿了丟最舊的。

use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

pub const FILE_NAME: &str = "ai-log.jsonl";
/// 檔案上限。
pub const MAX_BYTES: usize = 1024 * 1024;

/// 同一個行程裡好幾條執行緒都可能在寫。
static WRITING: Mutex<()> = Mutex::new(());

/// 一行紀錄。
#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct Entry {
    /// 本地時間（給人看的）。
    pub time: String,
    /// Unix 毫秒；1.1.5 記的沒有。
    #[serde(default)]
    pub at_ms: Option<u64>,
    pub tool: String,
    #[serde(default)]
    pub target: String,
    pub result: String,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub confirmation: String,
}

/// 讀回全部，舊的在前；看不懂的行跳過。
pub fn read(file: &Path) -> Vec<Entry> {
    try_read(file).unwrap_or_default()
}

/// 同 [`read`]，但檔案在卻讀不到時回錯誤（還沒有檔案是空的）。
pub fn try_read(file: &Path) -> io::Result<Vec<Entry>> {
    let data = match fs::read(file) {
        Err(why) if why.kind() == io::ErrorKind::NotFound => Vec::new(),
        read => read?,
    };
    Ok(data
        .split(|&b| b == b'\n')
        .filter_map(|line| serde_json::from_slice(line).ok())
        .collect())
}

/// 加一行（`line` 不含換行）。
pub fn append(file: &Path, line: &str) -> io::Result<()> {
    append_capped(file, line, MAX_BYTES)
}

fn append_capped(file: &Path, line: &str, cap: usize) -> io::Result<()> {
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let add = line.len() + 1;
    let size = fs::metadata(file).map_or(0, |m| m.len()) as usize;
    if size + add <= cap {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut log = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(file)?;
        return log.write_all(format!("{line}\n").as_bytes());
    }
    // 一次多丟一些（留九成），之後不用每一筆都整份重寫。
    let old = fs::read(file)?;
    let keep = (cap / 10 * 9).saturating_sub(add);
    let mut from = old.len().saturating_sub(keep);
    // 從完整的一行開始。
    if from > 0 && old[from - 1] != b'\n' {
        from += old[from..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(old.len() - from, |at| at + 1);
    }
    let mut kept = old[from..].to_vec();
    kept.extend_from_slice(line.as_bytes());
    kept.push(b'\n');
    let temp = file.with_extension(format!("jsonl.{}.tmp", std::process::id()));
    fs::write(&temp, kept)?;
    fs::rename(&temp, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_log_drops_the_oldest_whole_lines() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/testdata")
            .join(format!("ailog-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let file = folder.join(FILE_NAME);
        for n in 0..100 {
            append_capped(&file, &format!("{{\"n\":{n:03}}}"), 200).unwrap();
            assert!(fs::metadata(&file).unwrap().len() <= 200);
        }
        let text = fs::read_to_string(&file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.last(), Some(&"{\"n\":099}"));
        assert!(lines.len() > 10);
        for line in lines {
            assert!(line.starts_with("{\"n\":") && line.ends_with('}'), "{line}");
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
