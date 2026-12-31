//! 資安提醒：什麼時候查、總覽那一行與清單、略過、通知。判斷在 `tm_core::security`。
//! 只提醒，不擋、不結束任何程式。沒事的時候畫面上什麼都沒有。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::Snapshot;
use tm_core::security::{Book, FILE_NAME, Finding, Listening, Places, Probe, SystemState, scan};
use tm_core::t;

use super::longview::when;
use super::{Main, Notified};
use crate::theme::{self, Palette, SMALL};
use crate::ui::{clean, icon, popup};

/// 程序清單多久判斷一次。
const SCAN_MS: u64 = 10_000;
/// 接聽者、「執行」紀錄、事件記錄。
const QUICK_MS: u64 = 60_000;
/// 防護狀態與啟動項目、服務、排程。
const SLOW_MS: u64 = 60 * 60_000;
/// 清單最多多高（再多用捲的）。
const LIST_HEIGHT: f32 = 260.;

#[derive(Default)]
pub struct SecurityState {
    probe: Option<Arc<dyn Probe>>,
    places: Option<Places>,
    file: Option<PathBuf>,
    pub book: Book,
    listening: Listening,
    /// 關掉一次加一：關掉前送出去、還沒回來的查詢結果就丟掉。
    epoch: u64,
    /// 上次照開關做到哪一邊。
    was_off: bool,
    loading: bool,
    /// 系統狀態查回來過：在那之前不判斷「第一次出現」的那幾種。
    ready: bool,
    /// 查到過一次誰在接聽。
    listening_read: bool,
    slow_at: Option<u64>,
    quick_at: Option<u64>,
    scanned_at: Option<u64>,
    pub open: bool,
    /// 小寫路徑 → 名稱旁小圖示停上去的字。
    pub flagged: Rc<HashMap<String, SharedString>>,
}

impl SecurityState {
    pub fn new(probe: Option<Arc<dyn Probe>>, config_dir: Option<&Path>, off: bool) -> Self {
        let file = config_dir.map(|folder| folder.join(FILE_NAME));
        let mut book = file.as_deref().map(Book::load).unwrap_or_default();
        // 上次看到的現在不一定還在：重新看。
        book.current.clear();
        Self {
            places: probe.as_ref().map(|p| p.places()),
            probe,
            book,
            file,
            was_off: off,
            ..Self::default()
        }
    }

    /// 讀最新的、改、寫回去；整段鎖著，別的視窗插不進來。
    fn update<T>(&mut self, change: impl FnOnce(&mut Self) -> T) -> T {
        let lock = self.file.as_deref().map(Book::lock);
        // 鎖不到就只改手上的。
        let mut writable = matches!(lock, Some(Ok(_)));
        if let Some(file) = &self.file {
            writable &= self.book.refresh(file);
        }
        let before = self.book.clone();
        let out = change(self);
        if writable
            && let Some(file) = &self.file
            && (before != self.book || !file.exists())
        {
            let _ = self.book.save(file);
        }
        out
    }

    fn index(&mut self) {
        self.flagged = Rc::new(
            self.book
                .current
                .iter()
                .filter(|f| !f.path.is_empty())
                .map(|f| {
                    (
                        f.path.to_lowercase(),
                        SharedString::from(t!(security::row_note(f.kind.title()))),
                    )
                })
                .collect(),
        );
    }
}

impl Main {
    fn security_on(&self) -> bool {
        !self.settings.security_off && self.security.probe.is_some()
    }

    /// 現在要看的。關掉時是空的。
    pub(super) fn findings(&self) -> &[Finding] {
        if self.security_on() {
            &self.security.book.current
        } else {
            &[]
        }
    }

    /// 名稱旁要放小圖示的程式。
    pub(super) fn flagged(&self) -> Rc<HashMap<String, SharedString>> {
        if self.security_on() {
            self.security.flagged.clone()
        } else {
            Rc::default()
        }
    }

    /// 每次取樣叫一次：到時間了就在背景查系統，每 10 秒判斷一次程序。
    pub(super) fn security_sample(&mut self, snapshot: &Arc<Snapshot>, cx: &mut Context<Self>) {
        if !self.security_on() {
            self.security.was_off = self.settings.security_off;
            self.security_switched_off();
            return;
        }
        let Some(probe) = self.security.probe.clone() else {
            return;
        };
        let now = probe.now_ms();
        let due = |at: Option<u64>, every| at.is_none_or(|at| now.saturating_sub(at) >= every);
        if !self.security.loading && due(self.security.quick_at, QUICK_MS) {
            let slow = due(self.security.slow_at, SLOW_MS);
            self.security.loading = true;
            self.security.quick_at = Some(now);
            if slow {
                self.security.slow_at = Some(now);
            }
            let epoch = self.security.epoch;
            let read = cx
                .background_executor()
                .spawn(async move { if slow { probe.slow() } else { probe.quick() } });
            cx.spawn(async move |this, cx| {
                let state = read.await;
                let _ = this.update(cx, |main, cx| {
                    if main.security.epoch != epoch {
                        return;
                    }
                    main.security.loading = false;
                    main.security_state(state, now, cx);
                });
            })
            .detach();
        }
        if self.security.ready && due(self.security.scanned_at, SCAN_MS) {
            self.security.scanned_at = Some(now);
            self.security_judge(snapshot, None, now, cx);
        }
    }

    #[doc(hidden)]
    pub fn flagged_note(&self, path: &str) -> Option<SharedString> {
        self.flagged().get(&path.to_lowercase()).cloned()
    }

    /// 換語言：名稱旁小圖示的字重組。
    pub(super) fn security_language(&mut self) {
        self.security.index();
    }

    /// 開關剛改（這個視窗或別的視窗）：不等下一次取樣，暫停更新時也一樣。
    pub(super) fn security_switch(&mut self, cx: &mut Context<Self>) {
        if self.security.was_off == self.settings.security_off {
            return;
        }
        self.security.was_off = self.settings.security_off;
        // 先把檔案上的開關寫好，時間軸重讀時才讀得到對的（暫停更新時沒有別人會寫）。
        if self.settings.security_off {
            self.security_switched_off();
        } else if self.security.probe.is_some() {
            self.security.update(|security| security.book.off = false);
        }
        self.security_events_changed(cx);
        if !self.settings.security_off {
            let snapshot = self.snapshot.clone();
            self.security_sample(&snapshot, cx);
        }
        self.security_changed(cx);
    }

    /// 關掉之後不查、不記、不通知；記一次讓時間軸與 AI 也知道。
    fn security_switched_off(&mut self) {
        if self.security.probe.is_none() {
            return;
        }
        if !self.security.book.off || !self.security.book.current.is_empty() {
            self.security.update(|security| security.book.switch_off());
            self.security.index();
        }
        // 再打開時從頭查；查到一半的不要了。
        self.security.epoch += 1;
        self.security.loading = false;
        self.security.ready = false;
        self.security.listening_read = false;
        self.security.quick_at = None;
        self.security.slow_at = None;
        self.security.scanned_at = None;
    }

    fn security_state(&mut self, state: SystemState, now: u64, cx: &mut Context<Self>) {
        if !self.security_on() {
            return;
        }
        if let Some(listening) = &state.listening {
            self.security.listening = listening.clone();
            self.security.listening_read = true;
        }
        let snapshot = self.snapshot.clone();
        self.security.ready |= state.entries.is_some() || state.protection.is_some();
        self.security.scanned_at = Some(now);
        self.security_judge(&snapshot, Some(state), now, cx);
    }

    fn security_judge(
        &mut self,
        snapshot: &Snapshot,
        state: Option<SystemState>,
        now: u64,
        cx: &mut Context<Self>,
    ) {
        let Some(places) = self.security.places.clone() else {
            return;
        };
        let first_run = self.security.probe.as_ref().map(|p| p.first_run_ms());
        // 畫面上現在照著的那份：要在讀檔之前記下。
        let shown = (
            self.security.book.current.clone(),
            self.security.book.ignored.clone(),
        );
        let news = self.security.update(|security| {
            security.book.off = false;
            if security.book.since_ms == 0 {
                security.book.since_ms = first_run.unwrap_or(now);
            }
            let mut system = Vec::new();
            let mut protection = false;
            if let Some(state) = &state {
                protection = state.protection.is_some();
                system = security.book.take_state(state, &snapshot.processes, now);
            }
            if security.listening_read {
                security
                    .book
                    .seed_listeners(&security.listening, &snapshot.processes);
            }
            let processes = if security.ready {
                let book = &security.book;
                scan(
                    &snapshot.processes,
                    &places,
                    &security.listening,
                    // 還沒記下本來就在的，先不提接聽。
                    |path| !book.listeners_seeded || book.listeners.contains(path),
                    |name| book.remote.contains(name),
                )
            } else {
                Vec::new()
            };
            security.book.merge(processes, system, protection, now)
        });
        if shown.0 != self.security.book.current || shown.1 != self.security.book.ignored {
            self.security.index();
            self.security_changed(cx);
        }
        if !news.is_empty() {
            let body: Vec<String> = news
                .iter()
                .take(3)
                .map(|f| t!(security::line(f.kind.title(), &f.fact())))
                .collect();
            self.notify(
                Notified::Security,
                t!(security::notification_title),
                &body.join("\n"),
            );
        }
    }

    fn security_changed(&mut self, cx: &mut Context<Self>) {
        if self.security.book.current.is_empty() {
            self.security.open = false;
        }
        if self.visible {
            self.refresh_view(cx);
        }
        cx.notify();
    }

    pub(super) fn ignore_finding(&mut self, key: &str, cx: &mut Context<Self>) {
        self.security.update(|security| {
            let found = security.book.current.iter().find(|f| f.key() == key);
            if let Some(finding) = found.cloned() {
                security.book.ignore(&finding);
            }
        });
        self.security.index();
        self.security_changed(cx);
    }

    #[doc(hidden)]
    pub fn restore_finding(&mut self, key: &str, cx: &mut Context<Self>) {
        self.security.update(|security| security.book.restore(key));
        // 下一次取樣就重新看。
        self.security.quick_at = None;
        self.security.slow_at = None;
        self.security.scanned_at = None;
        cx.notify();
    }

    /// 內容最上面那一行「有 N 件要看」；按「看看」列出來。沒事時不畫。
    pub(super) fn security_bar(&self, colors: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let findings = self.findings();
        if findings.is_empty() {
            return None;
        }
        let open = self.security.open;
        let head = div()
            .id("security-bar")
            .test_support()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(icon(IconName::Shield, 14., colors.warning))
            .child(
                div()
                    .id("security-count")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .child(t!(security::banner(findings.len()))),
            )
            .child(
                popup::button(
                    "security-show",
                    if open {
                        t!(security::hide)
                    } else {
                        t!(security::show)
                    },
                    false,
                    colors,
                )
                .h(px(24.))
                .test_support()
                .on_click(cx.listener(|m, _, _, cx| {
                    m.security.open = !m.security.open;
                    cx.notify();
                })),
            );
        let items = findings.iter().enumerate().map(|(at, finding)| {
            let key = finding.key();
            let small = |text: String| {
                div()
                    .text_size(px(SMALL))
                    .text_color(colors.muted)
                    .child(clean(text, false))
            };
            div()
                .id(("finding", at))
                .test_support()
                .flex()
                .items_start()
                .gap(px(10.))
                .py(px(6.))
                .border_t_1()
                .border_color(colors.border)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(finding.kind.title()),
                        )
                        .child(div().child(clean(finding.fact(), false)))
                        .child(small(t!(security::why_label(finding.kind.why()))))
                        .child(small(t!(security::advice_label(finding.kind.advice()))))
                        .child(small(t!(security::first_seen(&when(
                            finding.first_seen_ms
                        ))))),
                )
                .child(
                    popup::button(("finding-known", at), t!(security::known), false, colors)
                        .h(px(24.))
                        .flex_shrink_0()
                        .test_support()
                        .on_click(cx.listener(move |m, _, _, cx| m.ignore_finding(&key, cx))),
                )
        });
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(4.))
                .mx(px(theme::ROW_INSET))
                .mt(px(theme::ROW_INSET))
                .px(px(12.))
                .py(px(5.))
                .rounded(px(theme::ITEM_RADIUS))
                .border_1()
                .border_color(colors.warning)
                .bg(colors.card)
                .child(head)
                .when(open, |this| {
                    this.child(
                        div()
                            .id("security-list")
                            .max_h(px(LIST_HEIGHT))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .children(items),
                    )
                }),
        )
    }
}
