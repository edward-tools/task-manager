//! `tm-dump.exe --pid N --created T --out 路徑`：寫一個傾印檔就結束。

#![windows_subsystem = "windows"]

use std::io::Write;

fn main() {
    // 第一件事：之後載入的 DLL 只從 System32 找（見 `tm_win::system_dlls`）。
    // SAFETY: 只改這個行程的搜尋順序。
    let _ = unsafe {
        use windows::Win32::System::LibraryLoader::*;
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_USER_DIRS)
    };
    let args = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned());
    let result = match tm_dump::parse(args) {
        Some((key, _, true)) => standard_output().and_then(|file| tm_dump::dump_into(key, &file)),
        Some((key, out, false)) => tm_dump::dump(key, std::path::Path::new(&out)),
        None => Err(tm_dump::Failure {
            code: tm_core::dump_exit::OTHER,
            message: tm_core::i18n::Localized::new(|| tm_core::t!(win::dump::bad_args).to_owned()),
        }),
    };
    if let Err(failure) = result.map(drop) {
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

/// 叫的人把建好的傾印檔接在標準輸出上。
fn standard_output() -> Result<std::fs::File, tm_dump::Failure> {
    use std::os::windows::io::AsHandle;

    std::io::stdout()
        .as_handle()
        .try_clone_to_owned()
        .map(std::fs::File::from)
        .map_err(|e| tm_dump::Failure {
            code: tm_core::dump_exit::OTHER,
            message: tm_core::i18n::Localized::new(|| {
                tm_core::t!(win::dump::create_failed(&e.to_string()))
            }),
        })
}
