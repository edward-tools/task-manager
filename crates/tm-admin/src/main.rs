//! `tm-admin.exe --pipe 名稱 --parent PID --parent-created 時間`。
//! 由 `tm.exe` 按了才啟動；沒有這三個參數就直接結束。

#![windows_subsystem = "windows"]

#[cfg(windows)]
fn main() {
    tm_win::system_dlls::system_dlls_only();
    let args = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned());
    let code = match tm_admin::parse_args(args) {
        Some(args) => tm_admin::run(&args, tm_admin::real_platform, Default::default()),
        None => tm_admin::exit::BAD_ARGUMENTS,
    };
    std::process::exit(code);
}

#[cfg(not(windows))]
fn main() {}
