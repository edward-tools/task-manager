//! `tm-dump.exe --pid N --created T --out 路徑`：寫一個傾印檔就結束。

#![windows_subsystem = "windows"]

use std::io::Write;

fn main() {
    let args = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned());
    let result = match tm_dump::parse(args) {
        Some((key, out)) => tm_dump::dump(key, std::path::Path::new(&out)).map(drop),
        None => Err(tm_dump::Failure {
            code: tm_core::dump_exit::OTHER,
            message: "參數不對".to_owned(),
        }),
    };
    if let Err(failure) = result {
        let _ = std::io::stderr().write_all(failure.message.as_bytes());
        std::process::exit(failure.code);
    }
}
