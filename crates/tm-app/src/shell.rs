//! 畫面跟系統匣、快捷鍵之間的那一層。測試換成假的。

use std::path::Path;
use tm_core::t;

use tm_core::Snapshot;
use tm_core::hotkey::Hotkey;
use tm_win::recorder::Recorder;
use tm_win::tray::{Status, Tray};

pub trait Shell {
    /// 只有一個視窗負責圖示與快捷鍵；試著當那一個。
    fn claim(&mut self) -> bool;
    fn icon(&mut self, visible: bool);
    /// 提示文字與圖示裡的 CPU。
    fn status(&mut self, tip: String, cpu: Option<f32>);
    fn topmost(&mut self, on: bool);
    /// 換快捷鍵（`None`＝解除）；錯誤是要給使用者看的話。
    fn hotkey(&mut self, hotkey: Option<Hotkey>) -> Result<(), String>;
    /// 從圖示跳通知；被按時會送 `tm_win::tray::Event::Notification`。圖示要掛著才看得到。
    fn notify(&mut self, title: &str, text: &str);
}

pub struct TrayShell {
    tray: Tray,
    role: Option<Recorder>,
}

impl TrayShell {
    /// `config`＝設定資料夾；同一個資料夾的視窗只有一個掛圖示。
    pub fn new(tray: Tray, config: Option<&Path>) -> Self {
        Self {
            tray,
            role: config.map(|folder| Recorder::role(folder, "tray")),
        }
    }
}

impl Shell for TrayShell {
    fn claim(&mut self) -> bool {
        self.role.as_mut().is_none_or(Recorder::claim)
    }

    fn icon(&mut self, visible: bool) {
        self.tray.show(visible);
    }

    fn status(&mut self, tip: String, cpu: Option<f32>) {
        self.tray.update(tip, cpu);
    }

    fn topmost(&mut self, on: bool) {
        self.tray.set_topmost_checked(on);
    }

    fn hotkey(&mut self, hotkey: Option<Hotkey>) -> Result<(), String> {
        self.tray.set_hotkey(hotkey).map_err(|code| match code {
            // ERROR_HOTKEY_ALREADY_REGISTERED
            1409 => t!(app::shell::hotkey_taken).to_owned(),
            _ => t!(app::shell::hotkey_refused(code)),
        })
    }

    fn notify(&mut self, title: &str, text: &str) {
        // 名稱裡看不見的控制字元跟畫面一樣處理。
        self.tray.notify(
            &crate::ui::clean(title.to_owned(), false),
            &crate::ui::clean(text.to_owned(), true),
        );
    }
}

/// 圖示提示要的四個百分比：磁碟取最忙的一顆、網路取最忙的一張。
pub fn status(snapshot: &Snapshot) -> Status {
    let perf = &snapshot.perf;
    let total = snapshot.hardware.memory_total;
    Status {
        cpu: perf.cpu.total.get().copied(),
        memory: perf
            .memory
            .in_use
            .get()
            .filter(|_| total > 0)
            .map(|used| (*used as f64 / total as f64 * 100.0) as f32),
        disk: perf
            .disks
            .iter()
            .filter_map(|d| d.active.get().copied())
            .reduce(f32::max),
        network: tm_core::counted(&perf.networks, |n| n.is_virtual)
            .filter_map(|n| n.details.utilization.get().copied())
            .reduce(f32::max),
    }
}
