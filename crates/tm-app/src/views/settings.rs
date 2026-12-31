//! 設定頁。

use gpui_kit::TestSupportExt as _;
use gpui_kit::component::{Sizable as _, switch::Switch};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::settings::{Settings, Theme, TrayIcon, UpdateSpeed};
use tm_core::t;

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
            (Theme::Light, t!(app::settings::light)),
            (Theme::Dark, t!(app::settings::dark)),
            (Theme::System, t!(app::settings::system_theme)),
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
            .child(heading(t!(app::settings::general)))
            .child(card(
                t!(app::settings::start_page),
                t!(app::settings::start_page_note),
                start,
                colors,
            ))
            .child(card(
                t!(app::settings::speed),
                t!(app::settings::speed_note),
                speed,
                colors,
            ))
            .child(heading(t!(app::settings::window_management)))
            .child(card(
                t!(app::settings::on_top),
                t!(app::settings::on_top_note),
                self.toggle("on-top", s.always_on_top, |s, v| s.always_on_top = v, cx),
                colors,
            ))
            .child(card(
                t!(app::settings::minimize_on_use),
                t!(app::settings::minimize_on_use_note),
                self.toggle(
                    "min-use",
                    s.minimize_on_use,
                    |s, v| s.minimize_on_use = v,
                    cx,
                ),
                colors,
            ))
            .child(card(
                t!(app::settings::hide_minimized),
                t!(app::settings::hide_minimized_note),
                self.toggle(
                    "min-hide",
                    s.hide_when_minimized,
                    |s, v| s.hide_when_minimized = v,
                    cx,
                ),
                colors,
            ))
            .child(card(
                t!(app::settings::tray_hidden_only),
                t!(app::settings::tray_hidden_only_note),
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
                card(
                    t!(app::settings::tray_bar),
                    t!(app::settings::tray_bar_note),
                    choices,
                    colors,
                )
            })
            .child(self.hotkey_card(colors, cx))
            .child(heading(t!(app::settings::mini_window)))
            .child(card(
                t!(app::settings::mini_pinned),
                t!(app::settings::mini_pinned_note),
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
            .child(heading(t!(app::settings::background)))
            .child(self.background_card(colors, cx))
            .child(card(
                t!(app::settings::battery_only),
                t!(app::settings::battery_only_note),
                self.toggle(
                    "background-battery",
                    self.settings.background_efficiency_battery_only,
                    |s, on| s.background_efficiency_battery_only = on,
                    cx,
                ),
                colors,
            ))
            .child(heading(t!(app::settings::other)))
            .child(self.security_card(colors, cx))
            .child(card(
                t!(app::settings::full_name),
                t!(app::settings::full_name_note),
                self.toggle(
                    "full-name",
                    s.full_account_name,
                    |s, v| s.full_account_name = v,
                    cx,
                ),
                colors,
            ))
            .child(card(
                t!(app::settings::all_history),
                t!(app::settings::all_history_note),
                self.toggle("all-history", s.all_history, |s, v| s.all_history = v, cx),
                colors,
            ))
            .child(card(
                t!(app::settings::ask_efficiency),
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
                t!(app::settings::confirm_end),
                t!(app::settings::confirm_end_note),
                self.toggle("confirm-end", s.confirm_end, |s, v| s.confirm_end = v, cx),
                colors,
            ))
            .child(heading(t!(app::settings::appearance)))
            .child(card(t!(app::settings::theme), "", themes, colors))
            .child(self.language_card(colors, cx))
            .children(self.alert_settings(colors, cx))
            .children(self.ai_settings(colors, cx))
            .child(heading(t!(app::settings::reset_section)))
            .child(card(
                t!(app::settings::reset_title),
                t!(app::settings::reset_note),
                popup::button("reset", t!(app::settings::reset_button), false, colors)
                    .test_support()
                    .on_click(cx.listener(|m, _, w, cx| {
                        m.ask(
                            Dialog::new(
                                t!(app::settings::reset_button),
                                t!(app::settings::reset_ask),
                                t!(app::settings::ok),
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
                t!(app::settings::hotkey_retry(problem)).into()
            }
            None if self.capture.is_some() => t!(app::settings::hotkey_listening).into(),
            Some(problem) => problem.clone(),
            None => t!(app::settings::hotkey_hint).into(),
        }
    }

    fn hotkey_card(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let capturing = self.capture.is_some();
        let note = self.hotkey_note();
        let current = self
            .settings
            .hotkey
            .clone()
            .unwrap_or_else(|| t!(app::settings::hotkey_unset).into());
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
                    if capturing {
                        t!(app::settings::cancel)
                    } else {
                        t!(app::settings::set)
                    },
                    false,
                    colors,
                )
                .test_support()
                .on_click(cx.listener(|m, _, w, cx| m.toggle_capture(w, cx))),
            )
            .when(self.settings.hotkey.is_some(), |this| {
                this.child(
                    popup::button("hotkey-clear", t!(app::settings::clear), false, colors)
                        .test_support()
                        .on_click(cx.listener(|m, _, _, cx| m.choose_hotkey(None, cx))),
                )
            });
        card(t!(app::settings::hotkey_title), note, control, colors)
    }

    fn mini_card(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let mut items = div().flex().flex_wrap().gap(px(6.));
        for (id, label) in tm_core::settings::mini_items() {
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
            popup::button("mini-show", t!(app::settings::open_mini), false, colors)
                .h(px(26.))
                .test_support()
                .on_click(cx.listener(|m, _, w, cx| m.run(Command::MiniOpen, w, cx))),
        );
        card(
            t!(app::settings::mini_items),
            t!(app::settings::mini_items_note),
            items,
            colors,
        )
    }

    fn pinned_card(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let mut rows = div().flex().flex_col().gap(px(4.)).max_w(px(460.));
        if self.settings.pinned.is_empty() {
            rows = rows.child(
                div()
                    .text_color(colors.muted)
                    .child(t!(app::settings::none)),
            );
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
                        popup::button(("unpin", index), t!(app::settings::remove), false, colors)
                            .h(px(24.))
                            .min_w(px(56.))
                            .tab_index(0)
                            .test_support()
                            .on_click(cx.listener(move |m, _, _, cx| m.unpin(&remove, cx))),
                    ),
            );
        }
        card(
            t!(app::settings::pinned),
            t!(app::settings::pinned_note),
            rows,
            colors,
        )
    }

    /// 資安提醒的開關，下面列出按過「這個我知道」的。
    fn security_card(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let on = !self.settings.security_off;
        let ignored = &self.security.book.ignored;
        let title = if ignored.is_empty() {
            t!(security::ignored_none).to_owned()
        } else {
            t!(security::ignored_title(ignored.len()))
        };
        let mut rows = div()
            .id("security-ignored")
            .flex()
            .flex_col()
            .gap(px(4.))
            .w_full()
            .max_h(px(200.))
            .overflow_y_scroll()
            .child(
                div()
                    .id("security-ignored-count")
                    .test_support()
                    .text_size(px(SMALL))
                    .text_color(colors.muted)
                    .child(title),
            );
        for (index, item) in ignored.iter().enumerate() {
            let key = item.key.clone();
            let line = t!(security::line(item.kind.title(), &item.label()));
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(crate::ui::clean(line, false)),
                    )
                    .child(
                        popup::button(
                            ("security-restore", index),
                            t!(security::restore),
                            false,
                            colors,
                        )
                        .h(px(24.))
                        .min_w(px(56.))
                        .tab_index(0)
                        .test_support()
                        .on_click(cx.listener(move |m, _, _, cx| m.restore_finding(&key, cx))),
                    ),
            );
        }
        let toggle = self.toggle("security", on, |s, v| s.security_off = !v, cx);
        card(
            t!(security::setting),
            t!(security::setting_note),
            toggle,
            colors,
        )
        .child(rows)
    }

    fn background_card(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let mut rows = div().flex().flex_col().gap(px(4.)).max_w(px(460.));
        if self.settings.background_efficiency.is_empty() {
            rows = rows.child(
                div()
                    .text_color(colors.muted)
                    .child(t!(app::settings::none)),
            );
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
                        popup::button(
                            ("background-remove", index),
                            t!(app::settings::remove),
                            false,
                            colors,
                        )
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
            t!(app::settings::keep_efficient),
            t!(app::settings::keep_efficient_note),
            rows,
            colors,
        )
    }

    pub(super) fn reset_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 語言不跟著重設：選過的照舊，重開也不用再問。
        let language = self.settings.language;
        self.settings = Settings {
            language,
            ..Settings::fresh()
        };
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
        self.notice = Some(t!(app::settings::reset_done).into());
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
