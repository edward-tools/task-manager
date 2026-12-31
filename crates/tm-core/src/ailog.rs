//! AI 動作紀錄（設定資料夾的 `ai-log.jsonl`）：一行一筆 JSON，滿了丟最舊的。

use std::fs;
use std::io::{self, BufRead as _, Write as _};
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
    /// AI 給的共用編號（1.3 起）。
    #[serde(default)]
    pub task: Option<String>,
}

/// 共用編號的格式：1～40 個英數字、`-`、`_`。
pub fn valid_task(task: &str) -> bool {
    (1..=40).contains(&task.len())
        && task
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// 檔案總管 FM 的紀錄一行（格式是 FM 的 `fm_core::ai_log`，這裡只讀）。
#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct FmEntry {
    pub time: String,
    #[serde(default)]
    pub at_ms: Option<u64>,
    pub tool: String,
    #[serde(default)]
    pub target: String,
    pub result: String,
    /// 使用者在 FM 的確認視窗按過確定。
    #[serde(default)]
    pub confirmed: bool,
    /// 要寫進「啟動」資料夾、問過使用者（`confirmed` 是允許或沒有）。
    #[serde(default)]
    pub startup: bool,
    #[serde(default)]
    pub task: Option<String>,
}

/// 一行最長讀這麼多；更長的不是紀錄，整行跳過。
const LINE_BYTES: u64 = 64 * 1024;

/// 讀 FM 的紀錄：一行一行看，只留 `keep` 要的（回它算出的值），不整檔載入。看不懂的行
/// 跳過、還沒有檔案是空的。
pub fn try_read_fm<T>(
    file: &Path,
    mut keep: impl FnMut(FmEntry) -> Option<T>,
) -> io::Result<Vec<T>> {
    let mut reader = match fs::File::open(file) {
        Err(why) if why.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        opened => io::BufReader::new(opened?),
    };
    let mut found = Vec::new();
    let mut line = Vec::new();
    let mut too_long = false;
    loop {
        line.clear();
        let read = io::Read::take(&mut reader, LINE_BYTES).read_until(b'\n', &mut line)?;
        if read == 0 {
            return Ok(found);
        }
        let ended = line.ends_with(b"\n");
        if !too_long
            && (ended || (read as u64) < LINE_BYTES)
            && let Ok(entry) = serde_json::from_slice(&line)
        {
            found.extend(keep(entry));
        }
        // 太長的那一行後面幾段也不看。
        too_long = !ended && read as u64 == LINE_BYTES;
    }
}

/// FM 的紀錄檔在哪裡：`%LOCALAPPDATA%\FileManagerFm\ai-log.jsonl`。
pub fn fm_file(local_app_data: &Path) -> std::path::PathBuf {
    local_app_data.join("FileManagerFm").join(FILE_NAME)
}

/// 讀回全部，舊的在前；看不懂的行跳過。
pub fn read(file: &Path) -> Vec<Entry> {
    try_read(file).unwrap_or_default()
}

/// 同 [`read`]，但檔案在卻讀不到時回錯誤（還沒有檔案是空的）。
pub fn try_read(file: &Path) -> io::Result<Vec<Entry>> {
    Ok(lines(file)?
        .split(|&b| b == b'\n')
        .filter_map(|line| serde_json::from_slice(line).ok())
        .collect())
}

/// 整個檔案；還沒有檔案是空的。標準函式庫開檔時允許別的程式同時寫與刪。
fn lines(file: &Path) -> io::Result<Vec<u8>> {
    match fs::read(file) {
        Err(why) if why.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        read => read,
    }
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
    fn fm_lines_old_and_new_are_read_and_junk_is_skipped() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/testdata")
            .join(format!("ailog-fm-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join(FILE_NAME);
        let old = r#"{"time":"2026-12-31 13:45:00","tool":"compress","target":"D:\\a.zip","result":"done","confirmed":true}"#;
        let new = r#"{"time":"x","tool":"propose_trash","target":"b","result":"partial","confirmed":false,"at_ms":5,"task":"t-1","undone":3}"#;
        fs::write(&file, format!("{old}\nbroken\n{new}\n")).unwrap();
        let read = try_read_fm(&file, Some).unwrap();
        assert_eq!(read.len(), 2);
        assert_eq!((read[0].at_ms, read[0].confirmed), (None, true));
        assert_eq!(
            (read[1].at_ms, read[1].task.as_deref()),
            (Some(5), Some("t-1"))
        );
        assert!(try_read_fm(&folder.join("none"), Some).unwrap().is_empty());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn task_numbers_are_short_plain_words() {
        for good in ["a", "slow-0101_2130", &"x".repeat(40)] {
            assert!(valid_task(good), "{good}");
        }
        for bad in ["", " ", "a b", "中文", "a.b", &"x".repeat(41)] {
            assert!(!valid_task(bad), "{bad}");
        }
    }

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

#[cfg(test)]
mod fm_1_6 {
    use super::*;

    /// 檔案總管 1.6 寫的一行（多了 `startup`、`at_ms`、`task`、`undone`）照樣讀得到。
    #[test]
    fn a_line_with_the_new_fields_is_read() {
        let file = std::env::temp_dir().join(format!("tm-fm16-{}.jsonl", std::process::id()));
        std::fs::write(
            &file,
            r#"{"time":"2026-12-31 13:45:00","tool":"undo","target":"","result":"done","confirmed":true,"startup":true,"at_ms":1798695900000,"task":"slow-0101","undone":1798695800000}"#,
        )
        .unwrap();
        let read = try_read_fm(&file, Some).unwrap();
        std::fs::remove_file(file).unwrap();
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].tool, "undo");
        assert_eq!(read[0].at_ms, Some(1_798_695_900_000));
        assert_eq!(read[0].task.as_deref(), Some("slow-0101"));
    }
}

#[cfg(test)]
mod fm_by_line {
    use super::*;

    #[test]
    fn only_what_is_asked_for_is_kept_and_a_huge_line_is_skipped() {
        let file = std::env::temp_dir().join(format!("tm-fm-line-{}.jsonl", std::process::id()));
        let line =
            |at: u64| format!(r#"{{"time":"x","at_ms":{at},"tool":"compress","result":"done"}}"#);
        let huge = "a".repeat(3 * LINE_BYTES as usize);
        fs::write(
            &file,
            format!("{}\n{huge}\n{}\n{}", line(1), line(2), line(3)),
        )
        .unwrap();
        let read = try_read_fm(&file, |e| e.at_ms.filter(|&at| at >= 2)).unwrap();
        fs::remove_file(file).unwrap();
        assert_eq!(read, [2, 3]);
    }
}
