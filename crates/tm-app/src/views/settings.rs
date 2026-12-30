//! 設定頁。

use gpui_kit::TestSupportExt as _;
use gpui_kit::component::{Sizable as _, switch::Switch};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::settings::{Settings, Theme, TrayIcon, UpdateSpeed};

use super::{Command, Dialog, Main, Page};
use crate::theme::{self, Palette, SMALL};
use crate::ui::{popup, segment};

/// 開始頁可選的，就是內建那幾頁。
const START_PAGES: [Page; 7] = [
    Page::Processes,
    Page::Performance,
    Page::AppHistory,
    Page::Startup,
    Page::Users,
    Page::Details,
    Page::Services,
];

pub(super) fn card(
    title: &'static str,
    note: impl Into<SharedString>,
    control: impl IntoElement,
    colors: Palette,
) -> Div {
    div()
        .flex_shrink_0()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(12.))
        .px(px(16.))
        .py(px(12.))
        .rounded(px(theme::CARD_RADIUS))
        .border_1()
        .border_color(colors.border)
        .bg(colors.card)
        .child(
            div().flex_1().min_w(px(160.)).child(title).child(
                div()
                    .text_size(px(SMALL))
                    .text_color(colors.muted)
                    .child(note.into()),
            ),
        )
        .child(control)
}

pub(super) fn heading(text: &'static str) -> Div {
    div()
        .flex_shrink_0()
        .pt(px(10.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

impl Main {
    fn toggle(
        &self,
        id: &'static str,
        on: bool,
        set: fn(&mut Settings, bool),
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let this = cx.weak_entity();
        Switch::new(id)
            .small()
            .checked(on)
            .on_click(move |value: &bool, _, cx| {
                let value = *value;
                let _ = this.update(cx, |main, cx| {
                    set(&mut main.settings, value);
                    main.apply_window_settings();
                    main.apply_mini_pin(cx);
                    main.notify_mini(cx);
                    main.sync_shell(cx);
                    main.save(cx);
                    main.apply_background_efficiency();
                    main.refresh_view(cx);
                });
            })
    }

    pub(super) fn settings_page(&self, colors: Palette, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.settings;
        let row = || div().flex().flex_wrap().gap(px(6.));
        let mut start = row();
        let current = s.start_page.as_deref().unwrap_or(Page::Processes.id());
        for page in START_PAGES {
            start = start.child(
                segment(
                    SharedString::from(format!("start-{}", page.id())),
                    page.label(),
                    current == page.id(),
                    colors,
                )
                .on_click(cx.listener(move |m, _, _, cx| {
                    m.settings.start_page = Some(page.id().to_owned());
                    m.save(cx);
                })),
            );
        }
        let mut speed = row();
        for value in UpdateSpeed::ALL {
            speed = speed.child(
                segment(
                    SharedString::from(format!("speed-{value:?}")),
                    value.label(),
                    s.speed == value,
                    colors,
                )
                .test_support()
                .on_click(cx.listener(move |m, _, _, cx| m.set_speed(value, cx))),
            );
        }
        let mut themes = row();
        for (value, label) in [
            (Theme::Light, "淺色"),
            (Theme::Dark, "深色"),
            (Theme::System, "使用系統設定"),
        ] {
            themes = themes.child(
                segment(
                    SharedString::from(format!("theme-{value:?}")),
                    label,
                    self.theme() == value,
                    colors,
                )
                .test_support()
                .on_click(cx.listener(move |m, _, w, cx| {
                    m.theme_override = None;
                    m.settings.theme = value;
                    theme::apply(value, w, cx);
                    m.save(cx);
                })),
            );
        }
        let body = div()
            .id("settings-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(16.))
            .child(heading("一般"))
            .child(card(
                "預設開始網頁",
                "下次開啟時先看到哪一頁",
                start,
                colors,
            ))
            .child(card("即時更新速度", "按 F5 立即重新整理", speed, colors))
            .child(heading("視窗管理"))
            .child(card(
                "一律在最上層",
                "視窗蓋在其他視窗上面",
                self.toggle("on-top", s.always_on_top, |s, v| s.always_on_top = v, cx),
                colors,
            ))
            .child(card(
                "使用時最小化",
                "從這裡開啟其他應用程式時，把自己最小化",
                self.toggle(
                    "min-use",
                    s.minimize_on_use,
                    |s, v| s.minimize_on_use = v,
                    cx,
                ),
                colors,
            ))
            .child(card(
                "最小化之後隱藏",
                "縮到系統匣，工作列上不顯示；按系統匣圖示叫回來",
                self.toggle(
                    "min-hide",
                    s.hide_when_minimized,
                    |s, v| s.hide_when_minimized = v,
                    cx,
                ),
                colors,
            ))
            .child(card(
                "系統匣圖示只在視窗藏起來時顯示",
                "關著（跟內建一樣）：程式開著就顯示圖示",
                self.toggle(
                    "tray-hidden-only",
                    s.tray_only_when_hidden,
                    |s, v| s.tray_only_when_hidden = v,
                    cx,
                ),
                colors,
            ))
            .child({
                let mut choices = row();
                for value in TrayIcon::ALL {
                    choices = choices.child(
                        segment(
                            SharedString::from(format!("tray-icon-{value:?}")),
                            value.label(),
                            s.tray_icon == value,
                            colors,
                        )
                        .test_support()
                        .on_click(cx.listener(move |m, _, _, cx| m.set_tray_icon(value, cx))),
                    );
                }
                card("系統匣圖示的長條", "圖示裡畫哪一個用量", choices, colors)
            })
            .child(self.hotkey_card(colors, cx))
            .child(heading("小視窗"))
            .child(card(
                "小視窗固定在最上層",
                "圖形摘要檢視也一樣",
                self.toggle(
                    "mini-pinned",
                    !s.mini.unpinned,
                    |s, v| s.mini.unpinned = !v,
                    cx,
                ),
                colors,
            ))
            .child(self.mini_card(colors, cx))
            .child(self.pinned_card(colors, cx))
            .child(heading("背景效率模式"))
            .child(self.background_card(colors, cx))
            .child(card(
                "只在用電池時",
                "接上電源時不做，自己開過的會還原",
                self.toggle(
                    "background-battery",
                    self.settings.background_efficiency_battery_only,
                    |s, on| s.background_efficiency_battery_only = on,
                    cx,
                ),
                colors,
            ))
            .child(heading("其他選項"))
            .child(card(
                "顯示完整的帳戶名稱",
                "使用者頁",
                self.toggle(
                    "full-name",
                    s.full_account_name,
                    |s, v| s.full_account_name = v,
                    cx,
                ),
                colors,
            ))
            .child(card(
                "顯示所有處理程序的歷程記錄",
                "應用程式歷程記錄頁；預設只列市集應用程式",
                self.toggle("all-history", s.all_history, |s, v| s.all_history = v, cx),
                colors,
            ))
            .child(card(
                "套用效率模式前先詢問我",
                "",
                self.toggle(
                    "ask-efficiency",
                    !s.efficiency_without_asking,
                    |s, v| s.efficiency_without_asking = !v,
                    cx,
                ),
                colors,
            ))
            .child(card(
                "結束前確認",
                "結束工作之前先問一次；關掉時只有危險的才問",
                self.toggle("confirm-end", s.confirm_end, |s, v| s.confirm_end = v, cx),
                colors,
            ))
            .child(heading("外觀"))
            .child(card("應用程式佈景主題", "", themes, colors))
            .children(self.alert_settings(colors, cx))
            .children(self.ai_settings(colors, cx))
            .child(heading("重設設定"))
            .child(card(
                "將所有設定重設為預設值",
                "欄位、排序、主題與其他選項",
                popup::button("reset", "重設設定", false, colors)
                    .test_support()
                    .on_click(cx.listener(|m, _, w, cx| {
                        m.ask(
                            Dialog::new(
                                "重設設定",
                                "是否要將所有設定重設為預設值?",
                                "確定",
                                Command::ResetSettings,
                            ),
                            w,
                            cx,
                        );
                    })),
                colors,
            ))
            .children(self.about_settings(colors, cx));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.command_bar(colors, Vec::new()))
            .child(body)
            .into_any_element()
    }

    /// 快捷鍵那一列下面的說明。
    pub fn hotkey_note(&self) -> SharedString {
        match &self.hotkey_problem {
            // 錄製中按到不能用的組合：先講原因，仍可以接著按。
            Some(problem) if self.capture.is_some() => {
                format!("{problem}可以再按別的，或按 Esc 取消。").into()
            }
            None if self.capture.is_some() => {
                "請按下組合鍵（要有 Ctrl、Alt 或 Windows 鍵）；按 Esc 取消".into()
            }
            Some(problem) => problem.clone(),
            None => "不管在用什麼程式，按了就叫出這個視窗。預設不設".into(),
        }
    }

    fn hotkey_card(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let capturing = self.capture.is_some();
        let note = self.hotkey_note();
        let current = self
            .settings
            .hotkey
            .clone()
            .unwrap_or_else(|| "未設定".into());
        let control = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .id("hotkey-value")
                    .test_support()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(current),
            )
            .child(
                popup::button(
                    "hotkey-set",
                    if capturing { "取消" } else { "設定" },
                    false,
                    colors,
                )
                .test_support()
                .on_click(cx.listener(|m, _, w, cx| m.toggle_capture(w, cx))),
            )
            .when(self.settings.hotkey.is_some(), |this| {
                this.child(
                    popup::button("hotkey-clear", "清除", false, colors)
                        .test_support()
                        .on_click(cx.listener(|m, _, _, cx| m.choose_hotkey(None, cx))),
                )
            });
        card("叫出視窗的快捷鍵", note, control, colors)
    }

    fn mini_card(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let mut items = div().flex().flex_wrap().gap(px(6.));
        for (id, label) in tm_core::settings::MINI_ITEMS {
            let shown = !self.settings.mini.hidden.iter().any(|h| h == id);
            items = items.child(
                segment(
                    SharedString::from(format!("mini-item-{id}")),
                    label,
                    shown,
                    colors,
                )
                .test_support()
                .on_click(cx.listener(move |m, _, _, cx| m.toggle_mini_item(id, cx))),
            );
        }
        for (id, label, shown) in self.mini_extras() {
            items = items.child(
                segment(
                    SharedString::from(format!("mini-extra-{id}")),
                    label,
                    shown,
                    colors,
                )
                .test_support()
                .on_click(cx.listener(move |m, _, _, cx| m.toggle_mini_extra(id, cx))),
            );
        }
        items = items.child(
            popup::button("mini-show", "開啟小視窗", false, colors)
                .h(px(26.))
                .test_support()
                .on_click(cx.listener(|m, _, w, cx| m.run(Command::MiniOpen, w, cx))),
        );
        card("小視窗顯示哪些", "亮著的會顯示", items, colors)
    }

    fn pinned_card(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let mut rows = div().flex().flex_col().gap(px(4.)).max_w(px(460.));
        if self.settings.pinned.is_empty() {
            rows = rows.child(div().text_color(colors.muted).child("沒有"));
        }
        for (index, path) in self.settings.pinned.iter().enumerate() {
            let remove = path.clone();
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(crate::ui::clean(path.clone(), false)),
                    )
                    .child(
                        popup::button(("unpin", index), "移除", false, colors)
                            .h(px(24.))
                            .min_w(px(56.))
                            .tab_index(0)
                            .test_support()
                            .on_click(cx.listener(move |m, _, _, cx| m.unpin(&remove, cx))),
                    ),
            );
        }
        card("釘住的程式", "排在清單最上面（照執行檔路徑）", rows, colors)
    }

    fn background_card(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let mut rows = div().flex().flex_col().gap(px(4.)).max_w(px(460.));
        if self.settings.background_efficiency.is_empty() {
            rows = rows.child(div().text_color(colors.muted).child("沒有"));
        }
        for (index, path) in self.settings.background_efficiency.iter().enumerate() {
            let remove = path.clone();
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(crate::ui::clean(path.clone(), false)),
                    )
                    .child(
                        popup::button(("background-remove", index), "移除", false, colors)
                            .h(px(24.))
                            .min_w(px(56.))
                            .tab_index(0)
                            .test_support()
                            .on_click(cx.listener(move |m, _, _, cx| {
                                m.toggle_background_efficiency(remove.clone(), cx);
                            })),
                    ),
            );
        }
        card(
            "在背景時一律使用效率模式的程式",
            "在處理程序上按右鍵加入。切到前景就還原；工作管理員開著才有效，正常關閉才會還原自己開過的。",
            rows,
            colors,
        )
    }

    pub(super) fn reset_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = Settings::default();
        self.perf.logical = false;
        self.perf.numa = false;
        self.theme_override = None;
        self.set_speed(self.settings.speed, cx);
        self.reset_tables(cx);
        theme::apply(self.theme(), window, cx);
        self.apply_window_settings();
        self.apply_hotkey(cx);
        self.apply_mini_pin(cx);
        // 提示文字可能沒變，圖示的長條還是要重畫。
        self.sent.2 = None;
        self.sync_shell(cx);
        self.curve_open = None;
        self.curve_drawn.take();
        let snapshot = self.latest_snapshot();
        self.record_curves(&snapshot);
        self.refresh_view(cx);
        self.notify_mini(cx);
        self.notice = Some("重設完成".into());
        self.overwrite_settings();
        self.apply_background_efficiency();
        self.sync_ai(cx);
        cx.notify();
    }

    fn reset_tables(&mut self, cx: &mut Context<Self>) {
        for (page, table) in self.tables.clone() {
            if let Some((columns, sort)) = super::table_columns(page) {
                table.update(cx, |table, cx| {
                    table.columns = columns;
                    table.sort = sort;
                    cx.notify();
                });
            }
        }
    }
}
