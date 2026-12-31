//! 跟檔案總管 FM 互通（1.3 做法第 1、2 節）：背景找 FM、右鍵開它所在的資料夾；
//! 接 `tm.exe --select-process` 轉過來的要求，到詳細資料頁選好那個程式。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui_kit::*;
use tm_core::{ProcessKey, t};

use super::{Main, now_ms};

/// 找過一次之後，至少隔這麼久才再找。
const LOOK_AGAIN: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(super) struct Peers {
    /// 找到的 `fm.exe`；沒有就不出現任何跟 FM 有關的項目。
    pub file_manager: Option<PathBuf>,
    looked: Option<Instant>,
    looking: Option<Task<()>>,
    listener: Option<tm_win::handoff::Listener>,
    listening: Option<Task<()>>,
    /// 要選的程式與要求的時刻：等一份這之後的快照。
    pending: Option<(ProcessKey, u64, AnyWindowHandle)>,
    /// 轉來要求時要不要把視窗拉到最前面（量測與截圖不搶焦點）。
    quiet: bool,
}

impl Main {
    /// 在背景找 FM。開視窗與視窗回到前面時叫；示範資料不找。
    pub(super) fn look_for_file_manager(&mut self, cx: &mut Context<Self>) {
        if self.demo {
            // 截圖用：示範資料不找，環境變數指定一個才顯示跟 FM 有關的項目。
            if let Some(file) = std::env::var_os("TM_DEMO_FM") {
                self.peers.file_manager = Some(file.into());
            }
            return;
        }
        let now = cx.background_executor().now();
        if self
            .peers
            .looked
            .is_some_and(|at| now.saturating_duration_since(at) < LOOK_AGAIN)
        {
            return;
        }
        self.peers.looked = Some(now);
        let find = cx
            .background_executor()
            .spawn(async { tm_win::peer::find_file_manager() });
        self.peers.looking = Some(cx.spawn(async move |this, cx| {
            let found = find.await;
            let _ = this.update(cx, |main, cx| {
                if main.peers.file_manager != found {
                    main.peers.file_manager = found;
                    cx.notify();
                }
            });
        }));
    }

    /// 開它的時候發現不能用了：拿掉那一項，重新找。
    pub(super) fn forget_file_manager(&mut self, cx: &mut Context<Self>) {
        self.peers.file_manager = None;
        self.peers.looked = None;
        self.look_for_file_manager(cx);
        cx.notify();
    }

    #[doc(hidden)]
    pub fn use_file_manager(&mut self, manager: Option<PathBuf>) {
        self.peers.file_manager = manager;
    }

    /// 開始接別的 `tm.exe` 轉過來的要求。`quiet`：不搶焦點。
    pub fn listen_for_selects(
        &mut self,
        id: &str,
        quiet: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(native) = self.native else {
            return;
        };
        let Some(listener) = tm_win::handoff::listen(native, id) else {
            return;
        };
        let requests = listener.requests.clone();
        self.peers.listener = Some(listener);
        self.peers.quiet = quiet;
        self.peers.listening = Some(cx.spawn_in(window, async move |this, cx| {
            while let Ok(key) = requests.recv().await {
                if this
                    .update_in(cx, |main, window, cx| {
                        main.show_main(!main.peers.quiet, cx);
                        main.select_process(key, window, cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    /// 這個視窗剛被使用：下一個 `--select-process` 優先給它。
    pub(super) fn mark_used(&self) {
        if let Some(listener) = &self.peers.listener {
            listener.used();
        }
    }

    /// 到詳細資料頁選好這個程式；已經結束就說一聲。只選取，不結束、不執行。
    pub fn select_process(&mut self, key: ProcessKey, window: &mut Window, cx: &mut Context<Self>) {
        self.peers.pending = Some((key, now_ms(), window.window_handle()));
        self.low_memory = false;
        self.menu = None;
        self.refresh_now(cx);
        cx.notify();
    }

    /// 新的一份資料到了：要求之後取的才算數（之前的可能已經過時）。
    pub(super) fn finish_select(&mut self, at_ms: u64, cx: &mut Context<Self>) {
        let Some((key, asked, window)) = self.peers.pending else {
            return;
        };
        if at_ms < asked {
            return;
        }
        self.peers.pending = None;
        let gone: SharedString = t!(app::actions::process_gone).into();
        let main = cx.entity();
        // 這裡沒有視窗，換頁要在視窗裡做。
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                main.update(cx, |main, cx| {
                    if main.process(key).is_some() {
                        // 上一次「已經結束」那句這次不成立了。
                        if main.notice.as_ref() == Some(&gone) {
                            main.notice = None;
                        }
                        main.show_details(key, window, cx);
                    } else {
                        main.notice = Some(gone);
                        cx.notify();
                    }
                });
            });
        });
    }
}
