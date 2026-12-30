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
            message: tm_core::i18n::Localized::new(|| tm_core::t!(win::dump::bad_args).to_owned()),
        }),
    };
    if let Err(failure) = result {
        // 叫的人設了 `TM_DUMP_BOTH` 才給中英兩份（U+001F 隔開）；1.1.2 照舊只拿中文。
        // 用環境變數：舊的 tm-dump 不認得多的參數，但不管多的環境變數。
        let text = if std::env::var_os("TM_DUMP_BOTH").is_some() {
            format!("{}\u{1f}{}", failure.message.zh, failure.message.en)
        } else {
            failure.message.zh
        };
        let _ = std::io::stderr().write_all(text.as_bytes());
        std::process::exit(failure.code);
    }
}
