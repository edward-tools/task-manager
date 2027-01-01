//! 工作管理員的畫面。只透過 `tm_core::Source` 拿資料。

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::TitleBar;
use gpui_kit::*;
use tm_core::settings::{Store, Theme, WindowPlace};
use tm_core::{Actions, Source};

pub mod companion;
pub mod demo;
pub mod evidence;
pub mod keys;
pub mod language;
pub mod shell;
pub mod theme;
pub mod ui;
pub mod views;

pub use views::{Main, Page};

/// 跟 FM 互通的啟動參數：開好之後選哪個程式、接不接別的 `tm.exe` 轉來的。
#[derive(Default)]
pub struct Handover {
    pub select: Option<tm_core::ProcessKey>,
    /// `tm_win::handoff::identity`；沒有就不接。
    pub id: Option<String>,
}

pub enum DataSource {
    Live(Box<dyn Source>),
    /// 在取樣執行緒上才建立（建立要花時間，不擋視窗出現）。
    Deferred(fn() -> Box<dyn Source>),
    Demo(Box<demo::DemoSource>),
}

pub struct Options {
    pub source: DataSource,
    /// `None`：不讀也不寫設定。
    pub config_dir: Option<PathBuf>,
    /// 命令列指定的主題，不存檔。
    pub theme: Option<Theme>,
    pub page: Option<Page>,
    /// 開啟時先補這麼多秒的假歷史（示範與截圖用）。
    pub prefill: u64,
    /// 定期取樣；關閉時仍可切頁與手動更新。
    pub sample: bool,
    /// 量用量用：定期寫下取樣與重畫次數。
    pub stats: Option<PathBuf>,
    /// 開視窗時不搶焦點（截圖與量測用）。
    pub no_activate: bool,
    /// 開成「記憶體不足」的精簡視窗。
    pub low_memory: bool,
    /// 動作的實作：真的、或只記下被叫了什麼的假的。
    pub actions: Arc<dyn Actions>,
    /// 這個程式本身是系統管理員身分。
    pub elevated: bool,
    /// 資安提醒要查系統的部分；`None`＝不做資安提醒。
    pub security: Option<Arc<dyn tm_core::security::Probe>>,
}

/// 全域初始化：元件與快速鍵。測試也用它。
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    keys::bind(cx);
}

pub fn run(options: Options, language: language::LanguageContext, handover: Handover) {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            init(cx);
            cx.set_global(language);
            let watcher = follow_system_look(cx);
            let activate = !options.no_activate;
            let saved = options
                .config_dir
                .as_ref()
                // 只看不改：壞檔留給主畫面處理，它才說得出提醒。
                .and_then(|dir| Store::new(dir.clone()).peek())
                .and_then(|settings| settings.window);
            let config = options
                .config_dir
                .as_ref()
                .map(|dir| dir.display().to_string());
            let folder = options.config_dir.clone();
            let window_options = WindowOptions {
                window_bounds: Some(restored_bounds(saved, cx)),
                window_min_size: Some(size(px(640.), px(420.))),
                focus: activate,
                ..TitleBar::window_options()
            };
            let window = gpui_kit::open_window(window_options, cx, move |window, cx| {
                let native = native_handle(window);
                cx.new(|cx| {
                    let mut main = Main::new(options, window, cx);
                    if let Some(native) = native {
                        main.attach_window(native, config.as_deref(), window, cx);
                        attach_tray(&mut main, folder.as_deref(), window, cx);
                    }
                    main
                })
            });
            if activate {
                cx.activate(true);
            }
            cx.spawn(async move |cx| {
                let Ok((handle, main)) = window.await else {
                    std::process::exit(4);
                };
                // 關掉主視窗就整個結束（小視窗不自己留著）。
                cx.update(|cx| {
                    let main_window = handle.window_id();
                    cx.on_window_closed(move |cx, closed| {
                        if closed == main_window {
                            cx.quit();
                        }
                    })
                    .detach();
                });
                // 視窗開好、根元件在了，才塗得到底色。
                let _ = handle.update(cx, |_, window, cx| theme::backdrop(window, cx));
                let _ = handle.update(cx, |_, window, cx| {
                    main.update(cx, |main, cx| {
                        if let Some(id) = &handover.id {
                            main.listen_for_selects(id, !activate, window, cx);
                        }
                        if let Some(key) = handover.select {
                            main.select_process(key, window, cx);
                        }
                    });
                });
                #[cfg(windows)]
                if let Some(watcher) = watcher {
                    // 視窗一關就不用再等通知，監看跟著放掉。
                    let changes = watcher.changes.clone();
                    let _closed = cx.update(|cx| {
                        cx.on_window_closed(move |_, id| {
                            if id == handle.window_id() {
                                changes.close();
                            }
                        })
                    });
                    while watcher.changes.recv().await.is_ok() {
                        let applied = handle.update(cx, |_, window, cx| {
                            theme::set_effects(current_effects(), cx);
                            let choice = main.read(cx).theme();
                            theme::apply(choice, window, cx);
                        });
                        if applied.is_err() {
                            break;
                        }
                    }
                }
            })
            .detach();
        });
}

/// 系統現在的透明效果與高對比。`TM_LOOK=opaque|contrast` 是檢查畫面用的：只影響這個程式。
#[cfg(windows)]
fn current_effects() -> theme::Effects {
    let look = tm_win::appearance::system_look();
    let forced = std::env::var("TM_LOOK").unwrap_or_default();
    theme::Effects {
        transparency: look.transparency && forced != "opaque",
        high_contrast: look.high_contrast || forced == "contrast",
        build: look.build,
    }
}

#[cfg(windows)]
fn follow_system_look(cx: &mut App) -> Option<tm_win::appearance::LookWatcher> {
    theme::set_effects(current_effects(), cx);
    tm_win::appearance::watch_look()
}

#[cfg(not(windows))]
fn follow_system_look(_: &mut App) -> Option<()> {
    None
}

/// 上次的位置還落在某個螢幕上才照舊，不然置中。
fn restored_bounds(saved: Option<WindowPlace>, cx: &App) -> WindowBounds {
    let fallback = || WindowBounds::Windowed(Bounds::centered(None, size(px(1280.), px(800.)), cx));
    let Some(place) = saved else {
        return fallback();
    };
    let bounds = Bounds::new(
        point(px(place.x as f32), px(place.y as f32)),
        size(px(place.width as f32), px(place.height as f32)),
    );
    // 標題列要抓得到：上緣中段要在某個螢幕裡。
    let grip = point(bounds.center().x, bounds.top() + px(10.));
    if !cx.displays().iter().any(|d| d.bounds().contains(&grip)) {
        return fallback();
    }
    if place.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

/// 系統匣圖示與快捷鍵；起不來就沒有，其他照常。
#[cfg(windows)]
fn attach_tray(
    main: &mut Main,
    config: Option<&std::path::Path>,
    window: &mut Window,
    cx: &mut Context<Main>,
) {
    let (sender, events) = async_channel::unbounded();
    if let Some(tray) = tm_win::tray::Tray::start(sender) {
        let shell = shell::TrayShell::new(tray, config);
        main.attach_shell(Box::new(shell), events, window, cx);
    }
}

#[cfg(not(windows))]
fn attach_tray(_: &mut Main, _: Option<&std::path::Path>, _: &mut Window, _: &mut Context<Main>) {}

pub(crate) fn native_handle(window: &Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}
