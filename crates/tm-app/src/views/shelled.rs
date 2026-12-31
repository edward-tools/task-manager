//! 系統匣圖示、藏起來與叫回、圖形摘要切換、全域快捷鍵。

use gpui_kit::*;
use tm_core::hotkey::Hotkey;
use tm_core::settings::TrayIcon;
use tm_core::t;
use tm_win::tray::{Event, tooltip};

use super::mini::MiniKind;
use super::performance::Summary;
use super::sampler::Request;
use super::{Main, Notified, Page};
use crate::shell::{Shell, status};

/// 多久再試一次當圖示的負責人（原本那個視窗關掉了就接手）。
const CLAIM_EVERY: std::time::Duration = std::time::Duration::from_secs(2);
/// 螢幕改變後等 Windows 自己挪完視窗再看。
const SETTLE: std::time::Duration = std::time::Duration::from_millis(500);

impl Main {
    /// 有真的視窗時接上系統匣；`events` 是圖示、選單、快捷鍵送來的事。
    pub fn attach_shell(
        &mut self,
        shell: Box<dyn Shell>,
        events: async_channel::Receiver<Event>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shell = Some(shell);
        self.owns_tray = false;
        self.sent = Default::default();
        self.sync_shell(cx);
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this
                    .update_in(cx, |main, window, cx| main.tray_event(event, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CLAIM_EVERY).await;
                if this.update(cx, |main, cx| main.sync_shell(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// 把圖示該有的樣子告訴系統匣；沒變的不重送。
    pub(super) fn sync_shell(&mut self, cx: &mut Context<Self>) {
        let waiting = self.ai_waiting();
        let Some(shell) = &mut self.shell else {
            return;
        };
        let owner = shell.claim();
        let took_over = owner && !self.owns_tray;
        self.owns_tray = owner;
        // 接手時先看最後存的值：原本那個視窗可能剛改完就關了。
        if took_over && self.follow_tray_settings() {
            self.refresh_view(cx);
            self.notify_mini(cx);
            cx.notify();
        }
        let Some(shell) = &mut self.shell else {
            return;
        };
        // 「只在藏起來時顯示」：藏著的是哪個視窗，就由它自己掛圖示。
        // AI 在等確認時一直掛著，通知晚點按也到得了。
        let visible = waiting
            || if self.settings.tray_only_when_hidden {
                self.hidden
            } else {
                owner
            };
        if self.sent.1 != Some(self.settings.always_on_top) {
            self.sent.1 = Some(self.settings.always_on_top);
            shell.topmost(self.settings.always_on_top);
        }
        if visible && self.samples > 0 {
            let now = status(&self.snapshot);
            let mut tip = tooltip(now);
            let bar = match self.settings.tray_icon {
                TrayIcon::Cpu => now.cpu,
                TrayIcon::Memory => now.memory,
                TrayIcon::Gpu => {
                    let gpus = self.snapshot.perf.gpus.iter();
                    let gpu = gpus
                        .filter_map(|g| g.utilization.get().copied())
                        .reduce(f32::max);
                    // 提示本來沒有 GPU 這一行，圖示畫它的時候才加。
                    let text = gpu.map_or_else(|| "—".to_owned(), |v| format!("{v:.0}%"));
                    tip.push_str(&format!("\nGPU {text}"));
                    gpu
                }
            };
            if self.sent.2.as_ref() != Some(&tip) {
                shell.status(tip.clone(), bar);
                self.sent.2 = Some(tip);
            }
        }
        if self.sent.0 != Some(visible) {
            self.sent.0 = Some(visible);
            shell.icon(visible);
        }
        if took_over {
            self.apply_hotkey(cx);
        }
    }

    /// 別的視窗改了快捷鍵或「只在藏起來時顯示」：照最後存的；回傳有沒有變。
    pub(super) fn follow_tray_settings(&mut self) -> bool {
        let Some(found) = self.store.as_ref().and_then(|store| store.peek()) else {
            return false;
        };
        let mut changed = false;
        if found.pinned != self.saved.pinned {
            self.settings.pinned = found.pinned.clone();
            self.saved.pinned = found.pinned.clone();
            changed = true;
        }
        if found.hotkey != self.saved.hotkey {
            self.settings.hotkey = found.hotkey.clone();
            self.saved.hotkey = found.hotkey;
            changed = true;
        }
        if found.tray_only_when_hidden != self.saved.tray_only_when_hidden {
            self.settings.tray_only_when_hidden = found.tray_only_when_hidden;
            self.saved.tray_only_when_hidden = found.tray_only_when_hidden;
            changed = true;
        }
        if found.tray_icon != self.saved.tray_icon {
            self.settings.tray_icon = found.tray_icon;
            self.saved.tray_icon = found.tray_icon;
            // 提示文字可能沒變，圖示還是要重畫。
            self.sent.2 = None;
            changed = true;
        }
        changed
    }

    pub fn set_tray_icon(&mut self, choice: TrayIcon, cx: &mut Context<Self>) {
        self.settings.tray_icon = choice;
        self.sent.2 = None;
        self.sync_shell(cx);
        self.save(cx);
        cx.notify();
    }

    /// 登記設定裡的快捷鍵（只有圖示負責人做）。
    pub(super) fn apply_hotkey(&mut self, cx: &mut Context<Self>) {
        let Some(shell) = &mut self.shell else {
            return;
        };
        if !self.owns_tray {
            return;
        }
        let wanted = self.settings.hotkey.as_deref().and_then(Hotkey::parse);
        let problem = shell.hotkey(wanted).err().map(SharedString::from);
        if problem != self.hotkey_problem {
            cx.notify();
        }
        self.hotkey_problem = problem;
        if let Some(problem) = &self.hotkey_problem {
            self.notice = Some(t!(app::shelled::hotkey_failed(problem)).into());
            cx.notify();
        }
    }

    /// 設定頁換快捷鍵。登記不成就保留原來那組並說原因。
    pub fn choose_hotkey(&mut self, wanted: Option<Hotkey>, cx: &mut Context<Self>) {
        // 按「清除」也結束錄製。
        self.capture = None;
        self.hotkey_problem = None;
        if let Some(shell) = &mut self.shell
            && self.owns_tray
            && let Err(problem) = shell.hotkey(wanted)
        {
            let old = self.settings.hotkey.as_deref().and_then(Hotkey::parse);
            let _ = shell.hotkey(old);
            self.hotkey_problem = Some(problem.into());
            cx.notify();
            return;
        }
        if self.shell.is_some() && !self.owns_tray {
            self.hotkey_problem = Some(t!(app::shelled::hotkey_owned_elsewhere).into());
        }
        self.settings.hotkey = wanted.map(|h| h.to_string());
        self.save(cx);
    }

    /// 開始或取消「按下組合鍵」。
    pub(super) fn toggle_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.capture.is_some() {
            self.end_capture(cx);
            return;
        }
        self.hotkey_problem = None;
        let this = cx.weak_entity();
        let here = window.window_handle();
        // 攔在按鍵對應之前，Ctrl+F、F5 這些也收得到。
        self.capture = Some(cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != here {
                return;
            }
            cx.stop_propagation();
            let pressed = event.keystroke.clone();
            let _ = this.update(cx, |main, cx| main.captured(&pressed, cx));
        }));
        cx.notify();
    }

    /// 不等組合鍵了（取消、換頁、去打字、視窗失去焦點）。沒在等就什麼都不做。
    pub(super) fn end_capture(&mut self, cx: &mut Context<Self>) {
        if self.capture.take().is_some() {
            // 錄製中的拒絕原因只在錄製時有意義。
            self.hotkey_problem = None;
            cx.notify();
        }
    }

    fn captured(&mut self, pressed: &Keystroke, cx: &mut Context<Self>) {
        let held = pressed.modifiers;
        if pressed.key == "escape" && !held.control && !held.shift {
            self.end_capture(cx);
            return;
        }
        match Hotkey::new(
            &pressed.key,
            held.control,
            held.alt,
            held.shift,
            held.platform,
        ) {
            Ok(hotkey) => {
                self.capture = None;
                self.choose_hotkey(Some(hotkey), cx);
            }
            // 繼續等下一組。
            Err(why) => self.hotkey_problem = Some(why.into()),
        }
        cx.notify();
    }

    pub fn tray_event(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Open | Event::Hotkey => self.show_main(true, cx),
            Event::Notification => self.notification_clicked(window, cx),
            Event::Quit => cx.quit(),
            Event::ToggleTopmost => {
                self.settings.always_on_top = !self.settings.always_on_top;
                self.apply_window_settings();
                self.save(cx);
                self.sync_shell(cx);
            }
            Event::DisplayChanged => {
                let native = self.native;
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(SETTLE).await;
                    let _ = this.update(cx, |main, cx| {
                        if let Some(native) = native
                            && !main.hidden
                        {
                            tm_win::window::keep_on_screen(native);
                        }
                        main.mini_keep_on_screen(cx);
                    });
                })
                .detach();
            }
        }
    }

    /// 發 Windows 通知（掛在系統匣圖示上）；`about` 決定按了它去哪。
    pub(super) fn notify(&mut self, about: Notified, title: &str, body: &str) {
        self.notified = Some(about);
        if let Some(shell) = &mut self.shell {
            shell.notify(title, body);
        }
    }

    fn notification_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_main(true, cx);
        match self.notified {
            // 使用者的對話框或 AI 的確認框開著時只叫出視窗，不換頁把它弄掉。
            Some(Notified::Alert(target)) if self.dialog.is_none() && self.menu.is_none() => {
                self.go_to_alert(target, window, cx);
            }
            Some(Notified::Ai) => self.pump_ai(window, cx),
            Some(Notified::Security) => {
                self.security.open = true;
                cx.notify();
            }
            _ => {}
        }
    }

    /// 叫出主視窗（系統匣、快捷鍵、小視窗）。圖形摘要開著就收掉。
    pub(super) fn show_main(&mut self, activate: bool, cx: &mut Context<Self>) {
        if let Some(native) = self.native {
            tm_win::window::show(native, activate);
            // 同一份設定的其他藏起來的視窗一起叫回來（它們沒有自己的圖示）。
            if let Some(config) = &self.config {
                for _ in 0..8 {
                    if !tm_win::window::restore_hidden(config, activate) {
                        break;
                    }
                }
            }
        }
        self.window_back(cx);
    }

    /// 主視窗又看得到了。
    pub(super) fn window_back(&mut self, cx: &mut Context<Self>) {
        self.hidden = false;
        if self.mini_kind == Some(MiniKind::Graph) {
            self.perf.summary = Summary::Off;
            self.close_mini(cx);
        }
        self.sync_shell(cx);
        cx.notify();
    }

    /// 圖形摘要是一個只剩圖的小視窗，主視窗先藏起來。
    pub(super) fn set_summary(&mut self, view: Summary, cx: &mut Context<Self>) {
        let was = self.perf.summary;
        self.perf.summary = view;
        self.perf.hover = None;
        if view == Summary::Graph {
            if self.page != Page::Performance {
                return;
            }
            self.open_mini(MiniKind::Graph, cx);
            if let Some(native) = self.native {
                tm_win::window::hide(native);
                self.hidden = true;
                self.sync_shell(cx);
            }
        } else if was == Summary::Graph {
            self.close_mini(cx);
            self.show_main(true, cx);
        }
        cx.notify();
    }

    /// 小視窗開著時，看不到主視窗也照樣每秒取樣。
    pub(super) fn send_mini(&self, open: bool) {
        let _ = self.requests.send(Request::Mini(open));
    }
}
