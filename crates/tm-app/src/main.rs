//! `tm.exe [--config-dir 資料夾] [--dark|--light] [--page 頁面] [--stats 檔案]
//! [--lang zh|en] [--no-activate] [--demo [--procs 500] [--prefill 秒]]
//! [--select-process pid 建立時間]`
//!
//! `--select-process`：選好這個程式（FILETIME 建立時間，認得編號被重用）；已經開著的
//! 工作管理員會接過去。
//!
//! `--demo` 用假資料（測試、截圖用）；`--procs`、`--prefill` 只對假資料有效。
//! `--lang` 只管這次，不存檔。`--ask-language`（沒列在說明裡）：強制出現第一次開啟的
//! 語言詢問，截圖用。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::Arc;

use tm_app::demo::DemoSource;
use tm_app::language::{self, LanguageContext};
use tm_app::{DataSource, Handover, Options, Page};
use tm_core::action::{Action, ActionError, Done};
use tm_core::fake::FakeActions;
use tm_core::i18n::Lang;
use tm_core::settings::{Store, Theme};
use tm_core::{Actions, ProcessKey, t};

fn main() {
    tm_win::system_dlls::system_dlls_only();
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
    let mut lang = None;
    let mut ask_language = false;
    let mut select = None;
    let (mut help, mut version) = (false, false);
    while let Some(arg) = args.next() {
        match arg.to_ascii_lowercase().as_str() {
            "/?" | "/help" | "-?" | "--help" => {
                help = true;
                break;
            }
            "--version" => {
                version = true;
                break;
            }
            "--lang" => {
                lang = args
                    .next()
                    .and_then(|v| match v.to_ascii_lowercase().as_str() {
                        "zh" => Some(Lang::Zh),
                        "en" => Some(Lang::En),
                        _ => None,
                    });
            }
            "--ask-language" => ask_language = true,
            "--select-process" => {
                select = process_key(args.next(), args.next());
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
            // 測試用：FM 的 AI 動作紀錄改讀指定的檔。
            "--fm-ai-log" if cfg!(debug_assertions) => {
                if let Some(file) = args.next() {
                    tm_win::events::use_fm_log(file.into());
                }
            }
            "--page" => page = args.next().as_deref().and_then(Page::from_id),
            "--stats" => stats = args.next().map(PathBuf::from),
            "--procs" => procs = args.next().and_then(|v| v.parse().ok()).unwrap_or(procs),
            "--prefill" => prefill = args.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            _ => {}
        }
    }
    // 示範資料而且沒指定設定資料夾：不要跟使用者開著的那一個互相轉送。
    let own_dir = config_dir.is_some();
    let config_dir = config_dir.or_else(|| {
        let local = std::env::var_os("LOCALAPPDATA")?;
        Some(PathBuf::from(local).join("TaskManagerTm"))
    });
    // `/?` 與 `--version` 前面的參數不影響語言以外的事；之後的 `--lang` 也要認得。
    if help || version {
        lang = lang.or_else(|| {
            args.find(|a| a.eq_ignore_ascii_case("--lang"))?;
            match args.next()?.to_ascii_lowercase().as_str() {
                "zh" => Some(Lang::Zh),
                "en" => Some(Lang::En),
                _ => None,
            }
        });
    }
    // 任何訊息框出現之前先把語言定下來。只看不改：壞檔留給主畫面處理。
    let chosen = config_dir
        .as_ref()
        .and_then(|dir| Store::new(dir.clone()).peek())
        .and_then(|settings| settings.language);
    let installed = tm_win::locale::installed();
    let mut context = LanguageContext {
        installer: installed.then(tm_win::locale::installer_language).flatten(),
        windows: tm_win::locale::windows_language(),
        forced: lang,
        ask: false,
    };
    // 免安裝版沒選過、也沒指定：第一次開啟問一次。
    context.ask = ask_language || (!installed && !demo && lang.is_none() && chosen.is_none());
    language::apply(context.effective(chosen));
    if help {
        tm_win::window::message_box(t!(app::cli::app_name), t!(app::cli::usage));
        return;
    }
    if version {
        tm_win::window::attach_parent_console();
        println!("{}", t!(app::cli::version(env!("CARGO_PKG_VERSION"))));
        return;
    }
    // 量測與截圖用的假資料不受原則影響。
    if !demo && tm_win::window::disabled_by_policy() {
        tm_win::window::message_box(t!(app::cli::policy_title), t!(app::cli::policy_body));
        return;
    }
    let select_id = config_dir
        .as_ref()
        .filter(|_| own_dir || !demo)
        .map(|dir| tm_win::handoff::identity(dir));
    // 要選程式：已經開著就交給它（藏在系統匣的也會叫出來）。
    if let (Some(key), Some(id)) = (select, &select_id)
        && tm_win::handoff::forward(id, key)
    {
        return;
    }
    // 之前「最小化之後隱藏」的那一個叫回來就好。
    if select.is_none()
        && let Some(dir) = &config_dir
        && tm_win::window::restore_hidden(&dir.display().to_string(), !no_activate)
    {
        return;
    }
    // 假資料配假動作：按什麼都不會動到這台電腦。
    let (source, actions): (_, Arc<dyn Actions>) = if demo {
        let actions = FakeActions::new();
        // 截圖用：開 FM 時當作它已經不能用了。
        if std::env::var_os("TM_DEMO_FM_GONE").is_some() {
            actions.answer_with(|action| match action {
                Action::OpenInFileManager { .. } => Err(ActionError::failed(|| {
                    tm_core::t!(app::actions::file_manager_missing).to_owned()
                })),
                _ => Ok(Done::Ok),
            });
        }
        // 示範的事件；截「沒有事件」「紀錄只剩一部分」的圖用環境變數切。
        let now = tm_app::views::now_ms();
        match std::env::var("TM_DEMO_EVENTS").as_deref() {
            Ok("none") => {}
            Ok("partial") => actions.set_events(tm_core::events::demo(now, true)),
            _ => actions.set_events(tm_core::events::demo(now, false)),
        }
        (
            DataSource::Demo(Box::new(
                if std::env::var_os("TM_DEMO_SECURITY").is_some_and(|v| v == "none") {
                    DemoSource::new(procs).with_ai_left()
                } else {
                    DemoSource::new(procs).with_ai_left().with_security_sample()
                },
            )),
            Arc::new(actions),
        )
    } else {
        (
            DataSource::Deferred(|| Box::new(tm_win::WinSource::new())),
            Arc::new(tm_win::actions::WinActions::installed(
                // black_box：這串字要原樣留在執行檔裡，打包腳本會找它。
                tm_win::admin::admin_hash(std::hint::black_box(env!("TM_ADMIN_SHA256_MARK"))),
                tm_win::admin::dump_hash(std::hint::black_box(env!("TM_DUMP_SHA256_MARK"))),
            )),
        )
    };
    // 示範模式放幾件假的；`TM_DEMO_SECURITY=none` 不放（截別的圖用）。
    let security: Option<Arc<dyn tm_core::security::Probe>> = if !demo {
        Some(Arc::new(tm_win::security::WinProbe))
    } else if std::env::var_os("TM_DEMO_SECURITY").is_some_and(|v| v == "none") {
        None
    } else {
        Some(Arc::new(tm_app::demo::DemoProbe::default()))
    };
    let options = Options {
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
        security,
    };
    let handover = Handover {
        select,
        id: select_id,
    };
    tm_app::run(options, context, handover);
}

/// 兩個十進位數字都要對，不然當作沒給。
fn process_key(pid: Option<String>, created: Option<String>) -> Option<ProcessKey> {
    let pid = pid?.parse().ok().filter(|&pid| pid != 0)?;
    Some(ProcessKey {
        pid,
        created: created?.parse().ok()?,
    })
}
