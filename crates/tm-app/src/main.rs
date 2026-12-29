//! `tm.exe [--config-dir 資料夾] [--dark|--light] [--page 頁面] [--stats 檔案]
//! [--no-activate] [--demo [--procs 500] [--prefill 秒]]`
//!
//! `--demo` 用假資料（測試、截圖用）；`--procs`、`--prefill` 只對假資料有效。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::Arc;

use tm_app::demo::DemoSource;
use tm_app::{DataSource, Options, Page};
use tm_core::Actions;
use tm_core::fake::FakeActions;
use tm_core::settings::Theme;

fn main() {
    let mut args = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned());
    let mut config_dir = None;
    let mut theme = None;
    let mut page = None;
    let mut stats = None;
    let mut procs = 500;
    let mut prefill = 0;
    let mut no_activate = false;
    let mut demo = false;
    let mut low_memory = false;
    while let Some(arg) = args.next() {
        match arg.to_ascii_lowercase().as_str() {
            "/?" | "/help" | "-?" | "--help" => {
                tm_win::window::message_box("工作管理員 TM", USAGE);
                return;
            }
            "--version" => {
                tm_win::window::attach_parent_console();
                println!("工作管理員 TM {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "/startup" => page = Some(Page::Startup),
            "/lowmemory" | "/memorypressure" => low_memory = true,
            // 內建用來停用它自己的畫面框架，這裡沒有對應的東西。
            "/disablexaml" => {}
            "--no-activate" => no_activate = true,
            "--demo" => demo = true,
            "--dark" => theme = Some(Theme::Dark),
            "--light" => theme = Some(Theme::Light),
            "--config-dir" => config_dir = args.next().map(PathBuf::from),
            "--page" => page = args.next().as_deref().and_then(Page::from_id),
            "--stats" => stats = args.next().map(PathBuf::from),
            "--procs" => procs = args.next().and_then(|v| v.parse().ok()).unwrap_or(procs),
            "--prefill" => prefill = args.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            _ => {}
        }
    }
    let config_dir = config_dir.or_else(|| {
        let local = std::env::var_os("LOCALAPPDATA")?;
        Some(PathBuf::from(local).join("TaskManagerTm"))
    });
    // 量測與截圖用的假資料不受原則影響。
    if !demo && tm_win::window::disabled_by_policy() {
        tm_win::window::message_box("工作管理員", "工作管理員已經被您的系統管理員停用。");
        return;
    }
    // 之前「最小化之後隱藏」的那一個叫回來就好。
    if let Some(dir) = &config_dir
        && tm_win::window::restore_hidden(&dir.display().to_string(), !no_activate)
    {
        return;
    }
    // 假資料配假動作：按什麼都不會動到這台電腦。
    let (source, actions): (_, Arc<dyn Actions>) = if demo {
        (
            DataSource::Demo(Box::new(DemoSource::new(procs))),
            Arc::new(FakeActions::new()),
        )
    } else {
        (
            DataSource::Deferred(|| Box::new(tm_win::WinSource::new())),
            Arc::new(tm_win::actions::WinActions::new()),
        )
    };
    tm_app::run(Options {
        source,
        config_dir,
        theme,
        page,
        prefill: prefill.min(1800),
        sample: true,
        stats,
        no_activate,
        low_memory,
        actions,
        elevated: tm_win::window::elevated(),
    });
}

const USAGE: &str = "命令列參數：
/startup　直接開啟啟動應用程式頁
/lowmemory　開啟記憶體不足時的精簡視窗
/memorypressure　同上
/disablexaml　接受但沒有作用
--version　在命令列印出版本
/?　顯示這個說明";
