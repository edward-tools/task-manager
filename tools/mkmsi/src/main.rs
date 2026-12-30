//! ```text
//! mkmsi build --version 1.0.0 --exe-dir <資料夾> --agent-dir <資料夾>
//!             --manual <安裝與使用說明.html> --licenses <THIRD-PARTY-LICENSES.html> [--manual-en <user-guide.html>]
//!             --icon <tm.ico> --out <資料夾>
//! mkmsi list  --version 1.0.0 --exe-dir <資料夾> --agent-dir <資料夾> --out <資料夾>
//!             --manual <安裝與使用說明.html> --licenses <THIRD-PARTY-LICENSES.html> [--manual-en <user-guide.html>]
//!             --commit <雜湊> [--dirty] [--signed] [--test]
//! ```
//! `list` 要在簽章之後跑：清單記的是最後交出去的檔案。

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use mkmsi::{
    EXECUTABLES, Input, MANUALS, OPTIONAL_MANUALS, Source, Version, build, document_names,
    file_name, sha256_hex,
};

const LIST_NAME: &str = "發佈清單.txt";

struct Args {
    values: HashMap<String, String>,
    flags: Vec<String>,
}

impl Args {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
        let mut parsed = Args {
            values: HashMap::new(),
            flags: Vec::new(),
        };
        while let Some(arg) = args.next() {
            let name = arg
                .strip_prefix("--")
                .ok_or_else(|| format!("看不懂的參數：{arg}"))?;
            if ["dirty", "signed", "test"].contains(&name) {
                parsed.flags.push(name.to_string());
            } else {
                let value = args.next().ok_or_else(|| format!("{arg} 後面要有值"))?;
                parsed.values.insert(name.to_string(), value);
            }
        }
        Ok(parsed)
    }

    fn value(&self, name: &str) -> Result<&str, String> {
        self.values
            .get(name)
            .map(String::as_str)
            .ok_or_else(|| format!("少了 --{name}"))
    }

    fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|f| f == name)
    }
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|error| format!("讀不到 {}：{error}", path.display()))
}

fn sources(dir: &Path, names: &[&str]) -> Result<Vec<Source>, String> {
    names
        .iter()
        .map(|name| {
            Ok(Source {
                name: (*name).to_string(),
                data: read(&dir.join(name))?,
            })
        })
        .collect()
}

/// 使用者說明：來源檔名跟安裝後的不一樣，各自指定。
fn manuals(args: &Args) -> Result<Vec<Source>, String> {
    let english = args.values.contains_key("manual-en");
    ["manual", "licenses"]
        .iter()
        .zip(MANUALS)
        .chain(
            ["manual-en"]
                .iter()
                .zip(OPTIONAL_MANUALS)
                .filter(|_| english),
        )
        .map(|(option, name)| {
            Ok(Source {
                name: name.to_string(),
                data: read(Path::new(args.value(option)?))?,
            })
        })
        .collect()
}

fn build_packages(args: &Args) -> Result<(), Box<dyn Error>> {
    let version: Version = args.value("version")?.parse()?;
    let exe_dir = PathBuf::from(args.value("exe-dir")?);
    let agent_dir = PathBuf::from(args.value("agent-dir")?);
    let out = PathBuf::from(args.value("out")?);
    let icon = read(Path::new(args.value("icon")?))?;
    fs::create_dir_all(&out)?;
    let files = sources(&exe_dir, &EXECUTABLES)?;
    let documents = sources(&agent_dir, &document_names(&agent_dir))?;
    let manuals = manuals(args)?;
    let msi = build(&Input {
        version,
        files: &files,
        documents: &documents,
        manuals: &manuals,
        icon: &icon,
    })?;
    let path = out.join(file_name(version));
    fs::write(&path, msi)?;
    println!("產生 {}", path.display());
    Ok(())
}

/// 說明檔沒有版本號，`version` 給 `None`。
fn entry(text: &mut String, name: &str, version: Option<Version>, data: &[u8]) {
    text.push_str(&format!("{name}\r\n"));
    if let Some(version) = version {
        text.push_str(&format!("  版本：{version}\r\n"));
    }
    text.push_str(&format!(
        "  大小：{} 位元組\r\n  SHA-256：{}\r\n",
        data.len(),
        sha256_hex(data)
    ));
}

fn write_list(args: &Args) -> Result<(), Box<dyn Error>> {
    let version: Version = args.value("version")?.parse()?;
    let exe_dir = PathBuf::from(args.value("exe-dir")?);
    let agent_dir = PathBuf::from(args.value("agent-dir")?);
    let out = PathBuf::from(args.value("out")?);
    let commit = args.value("commit")?;

    let mut text = String::from("工作管理員 TM 發佈清單\r\n\r\n");
    if args.flag("test") {
        text.push_str("!!! 測試用：MSI 版本是指定的，執行檔沒有改版。不可以發給別人。 !!!\r\n");
    }
    text.push_str(&format!(
        "安裝包版本：{version}\r\n原始碼 commit：{commit}\r\n"
    ));
    if args.flag("dirty") {
        text.push_str("!!! 工作區不乾淨：有沒 commit 的改動，這份不能由 commit 重建。 !!!\r\n");
    }
    text.push_str(if args.flag("signed") {
        "簽章：有\r\n"
    } else {
        "簽章：未簽章\r\n"
    });
    text.push_str("\r\n安裝包\r\n");
    let name = file_name(version);
    entry(&mut text, &name, Some(version), &read(&out.join(&name))?);
    text.push_str("\r\n安裝包裡的執行檔\r\n");
    for name in EXECUTABLES {
        entry(&mut text, name, Some(version), &read(&exe_dir.join(name))?);
    }
    text.push_str("\r\n安裝包裡的 AI 工具說明（agent 資料夾）\r\n");
    for name in document_names(&agent_dir) {
        let listed = format!("agent\\{}", name.replace('/', "\\"));
        entry(&mut text, &listed, None, &read(&agent_dir.join(name))?);
    }
    text.push_str("\r\n安裝包裡的使用者說明（docs 資料夾）\r\n");
    for source in manuals(args)? {
        let listed = format!("docs\\{}", source.name);
        entry(&mut text, &listed, None, &source.data);
    }
    // 記事本與舊版工具靠 BOM 認 UTF-8。
    fs::write(out.join(LIST_NAME), format!("\u{feff}{text}"))?;
    println!("產生 {}", out.join(LIST_NAME).display());
    Ok(())
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let command = args.next().ok_or("用法：mkmsi build|list …")?;
    let args = Args::parse(args)?;
    match command.as_str() {
        "build" => build_packages(&args),
        "list" => write_list(&args),
        other => Err(format!("看不懂的指令：{other}").into()),
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("mkmsi 失敗：{error}");
        std::process::exit(1);
    }
}
