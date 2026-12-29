//! 標題列與搜尋、左側導覽、清單頁的命令列、對話框。

use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Sizable as _, TitleBar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::action::Action;

use super::{Command, Dialog, Main, Page, lists::DataStatus};
use crate::theme::{self, Palette, SMALL};
use crate::ui::popup;
use crate::ui::{icon, line, tip, tool_button};

const NAV_WIDTH: f32 = 204.;
const NAV_NARROW: f32 = 52.;
/// 窄於這個寬度導覽列自動收起。
const AUTO_COLLAPSE: f32 = 900.;
/// 窄於這個寬度命令按鈕只留圖示（字在提示裡）。
const COMPACT_BAR: f32 = 1180.;

impl Main {
    pub(super) fn title_bar(
        &self,
        colors: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let width = f32::from(window.viewport_size().width);
        // 下限要放得下整句提示文字（最小視窗寬 640 仍放得下）。
        let search = (width * 0.38).clamp(360., 480.);
        // 視窗底由根元素塗，標題列不再疊一層。
        TitleBar::new()
            .h(px(theme::TITLE_HEIGHT))
            .bg(transparent_black())
            .border_color(transparent_black())
            .child(
                div()
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .w(px(NAV_WIDTH - 12.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(icon(IconName::Activity, 17., colors.accent))
                            .when(width >= AUTO_COLLAPSE, |this| {
                                this.child(line("工作管理員 TM").font_weight(FontWeight::SEMIBOLD))
                            })
                            .when(width < AUTO_COLLAPSE, |this| this.w(px(36.))),
                    )
                    .child(
                        div().flex_1().min_w_0().flex().justify_center().child(
                            div()
                                .id("search-box")
                                .test_support()
                                .w(px(search))
                                .occlude()
                                // 去打字了：不再等快捷鍵。
                                .capture_any_mouse_down(
                                    cx.listener(|m, _, _, cx| m.end_capture(cx)),
                                )
                                .child(
                                    Input::new(&self.search)
                                        .small()
                                        .prefix(icon(IconName::Search, 13., colors.muted))
                                        .cleanable(true),
                                ),
                        ),
                    )
                    // 右邊是視窗按鈕，左右留一樣寬才置中。
                    .when(width >= AUTO_COLLAPSE, |this| {
                        this.child(div().w(px(60.)).flex_shrink_0())
                    }),
            )
    }

    fn nav_item(
        &self,
        id: &'static str,
        name: IconName,
        label: &'static str,
        picked: bool,
        collapsed: bool,
        colors: Palette,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .relative()
            .h(px(34.))
            .flex_shrink_0()
            .mx(px(8.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(11.))
            .rounded(px(theme::ITEM_RADIUS))
            // 高對比時每一項都有外框，作用中的用重點色。
            .when(colors.contrast, |this| {
                this.border_1()
                    .border_color(if picked { colors.accent } else { colors.border })
            })
            // 作用中：一塊圓角底加左邊 3 px 色條。
            .when(picked, |this| {
                this.bg(colors.pill)
                    .shadow_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px(9.))
                            .bottom(px(9.))
                            .w(px(3.))
                            .rounded(px(2.))
                            .bg(colors.accent),
                    )
            })
            .when(!picked, |this| {
                this.hover(|s| s.bg(colors.hover))
                    .active(|s| s.bg(colors.pressed))
            })
            .when(collapsed, |this| this.tooltip(tip(label)))
            .child(icon(name, 16., colors.text))
            .when(!collapsed, |this| this.child(line(label)))
    }

    fn nav_collapsed(&self, window: &Window) -> bool {
        self.settings.nav_collapsed || f32::from(window.viewport_size().width) < AUTO_COLLAPSE
    }

    pub(super) fn nav_width(&self, window: &Window) -> f32 {
        if self.nav_collapsed(window) {
            NAV_NARROW
        } else {
            NAV_WIDTH
        }
    }

    pub(super) fn navigation(
        &self,
        colors: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let collapsed = self.nav_collapsed(window);
        let mut nav = div()
            .id("nav")
            .w(px(self.nav_width(window)))
            .flex_shrink_0()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(2.))
            .pb(px(6.))
            .child(
                self.nav_item("nav-toggle", IconName::Menu, "導覽", false, true, colors)
                    .w(px(36.))
                    .test_support()
                    .on_click(cx.listener(|m, _, _, cx| {
                        m.settings.nav_collapsed = !m.settings.nav_collapsed;
                        m.save(cx);
                    })),
            );
        for (number, &page) in Page::ALL
            .iter()
            .filter(|p| **p != Page::Settings)
            .enumerate()
        {
            nav = nav.child(
                self.nav_item(
                    page.id(),
                    page.icon(),
                    page.label(),
                    self.page == page,
                    collapsed,
                    colors,
                )
                .children(self.access_badge((b'1' + number as u8) as char, colors))
                .test_support()
                .on_click(cx.listener(move |m, _, w, cx| m.show_page(page, w, cx))),
            );
        }
        let page = Page::Settings;
        let admin = if self.elevated {
            self.nav_item(
                "admin-mode",
                IconName::ShieldCheck,
                "系統管理員模式",
                false,
                collapsed,
                colors,
            )
            .text_color(colors.muted)
        } else {
            self.nav_item(
                "run-as-admin",
                IconName::Shield,
                "以系統管理員身分執行",
                false,
                collapsed,
                colors,
            )
            .on_click(cx.listener(|m, _, w, cx| {
                m.run(Command::Request(vec![Action::RelaunchElevated]), w, cx)
            }))
        };
        let ai = self.ai_status_label().map(|label| {
            self.nav_item("ai-status", IconName::Bot, label, false, collapsed, colors)
                .tab_index(0)
                .focus_visible(move |s| s.border_2().border_color(colors.text))
                .test_support()
                .on_click(cx.listener(|m, _, w, cx| m.show_page(Page::Settings, w, cx)))
        });
        nav.child(div().flex_1())
            .child(admin.test_support())
            .children(ai)
            .child(
                self.nav_item(
                    page.id(),
                    page.icon(),
                    page.label(),
                    self.page == page,
                    collapsed,
                    colors,
                )
                .children(self.access_badge('0', colors))
                .test_support()
                .on_click(cx.listener(move |m, _, w, cx| m.show_page(page, w, cx))),
            )
    }

    /// 按著 Alt 時貼在按鈕後面的存取鍵。
    fn access_badge(&self, key: char, colors: Palette) -> Option<Div> {
        self.alt.then(|| {
            div()
                .px(px(4.))
                .rounded(px(3.))
                .border_1()
                .border_color(colors.accent)
                .text_color(colors.accent)
                .text_size(px(SMALL))
                .child(key.to_string())
        })
    }

    /// 頁首：左邊頁名，右邊命令按鈕。
    pub(super) fn command_bar(&self, colors: Palette, buttons: Vec<AnyElement>) -> Div {
        div()
            .h(px(theme::TOOLBAR_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(2.))
            .pl(px(18.))
            .pr(px(10.))
            .border_b_1()
            .border_color(colors.border)
            .child(
                line(self.page.label())
                    .flex_1()
                    .text_size(px(16.))
                    .line_height(px(24.))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .children(buttons)
    }

    /// 一顆命令按鈕：現在能不能按、按了做什麼都問 [`Main::button_command`]。
    fn action_button(
        &self,
        (id, name, label, key): (&'static str, IconName, &'static str, Option<char>),
        compact: bool,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let enabled = self.button_command(id, cx).is_some();
        let button = if compact {
            tool_button(id, name, "", enabled, colors)
                .gap(px(0.))
                .tooltip(tip(label))
        } else {
            tool_button(id, name, label, enabled, colors)
        };
        button
            .children(key.and_then(|key| self.access_badge(key, colors)))
            .test_support()
            .on_click(cx.listener(move |m, _, w, cx| {
                if let Some(command) = m.button_command(id, cx) {
                    m.run(command, w, cx);
                }
            }))
            .into_any_element()
    }

    /// 這一頁的命令按鈕。
    fn page_buttons(
        &self,
        compact: bool,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        type Button = (&'static str, IconName, &'static str, Option<char>);
        const RUN: Button = ("run-new", IconName::SquarePlus, "執行新工作", Some('N'));
        const FILES: Button = ("file-users", IconName::FileSearch, "誰占用檔案", Some('W'));
        const END: Button = ("end-task", IconName::CircleX, "結束工作", Some('E'));
        const EXPORT: Button = ("export", IconName::Download, "匯出 CSV", None);
        const PROPERTIES: Button = ("properties", IconName::Info, "內容", Some('I'));
        const REVEAL: Button = ("reveal", IconName::FolderOpen, "開啟檔案位置", Some('O'));
        const SEARCH: Button = ("search-online", IconName::Search, "線上搜尋", Some('L'));
        let mut list: Vec<Button> = vec![RUN];
        match self.page {
            Page::Processes => list.extend([
                FILES,
                END,
                ("restart", IconName::RotateCw, "重新啟動工作", Some('R')),
                ("efficiency", IconName::Leaf, "效率模式", Some('M')),
            ]),
            Page::Details => list.extend([
                FILES,
                END,
                ("restart", IconName::RotateCw, "重新啟動工作", Some('R')),
                PROPERTIES,
            ]),
            Page::Connections => list.push(FILES),
            Page::Services => list.extend([
                ("start", IconName::Play, "啟動", None),
                ("stop", IconName::Square, "停止", None),
                ("restart", IconName::RotateCw, "重新啟動", None),
                ("open-services", IconName::ExternalLink, "開啟服務", None),
            ]),
            Page::Startup => list.extend([
                ("enable", IconName::Check, "啟用", None),
                ("disable", IconName::Ban, "停用", None),
                REVEAL,
                SEARCH,
                PROPERTIES,
            ]),
            Page::Users => {
                if !self.targets(cx).is_empty() {
                    list.extend([REVEAL, SEARCH]);
                }
                list.extend([
                    ("disconnect", IconName::Unplug, "中斷連線", None),
                    ("accounts", IconName::Users, "管理使用者帳戶", None),
                ]);
            }
            Page::AppHistory => list.extend([
                (
                    "open-app",
                    IconName::ExternalLink,
                    "開啟應用程式",
                    Some('O'),
                ),
                ("clear-history", IconName::Trash, "刪除使用歷程記錄", None),
            ]),
            _ => {}
        }
        list.push(EXPORT);
        let mut buttons: Vec<AnyElement> = list
            .into_iter()
            .map(|button| self.action_button(button, compact, colors, cx))
            .collect();
        if matches!(self.page, Page::Processes | Page::Details) {
            let view = if compact {
                tool_button("view", IconName::LayoutList, "", true, colors)
                    .gap(px(0.))
                    .tooltip(tip("檢視"))
            } else {
                tool_button("view", IconName::LayoutList, "檢視", true, colors)
            };
            buttons.push(
                view.children(self.access_badge('V', colors))
                    .test_support()
                    .on_click(cx.listener(|m, event: &ClickEvent, w, cx| {
                        let items = m.view_items();
                        m.open_menu(event.position(), items, w, cx);
                    }))
                    .into_any_element(),
            );
        }
        buttons
    }

    pub(super) fn table_page(
        &self,
        colors: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let compact = f32::from(window.viewport_size().width) < COMPACT_BAR;
        let buttons = self.page_buttons(compact, colors, cx);
        let bar = self.command_bar(colors, buttons);
        let summary = self.list_header(colors, cx);
        let table = self.table();
        let overlay = self
            .data_status()
            .map(|status| self.data_status_view(status, colors).into_any_element())
            .or_else(|| {
                (!self.query.is_empty()
                    && table.as_ref().is_some_and(|t| t.read(cx).rows.is_empty()))
                .then(|| no_results(colors, cx))
            });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(bar)
            .children(summary)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .children(table)
                    .children(overlay.map(|overlay| {
                        div()
                            .absolute()
                            .inset_0()
                            .bg(colors.content)
                            .occlude()
                            .child(overlay)
                    })),
            )
            .children(
                matches!(self.page, Page::Processes | Page::Details)
                    .then(|| self.curve_panel(colors, cx))
                    .flatten(),
            )
            .into_any_element()
    }

    pub(super) fn data_status_view(
        &self,
        status: DataStatus,
        colors: Palette,
    ) -> impl IntoElement + use<> {
        let (id, text) = match status {
            DataStatus::Loading => ("loading", "讀取中".to_owned()),
            DataStatus::Unavailable(reason) => ("list-unavailable", format!("查不到（{reason}）")),
            DataStatus::ConnectionFailed(code) => (
                "list-unavailable",
                format!("查不到（TCP／UDP 連線表讀取失敗，Windows 錯誤 {code}）"),
            ),
            DataStatus::Empty(id, text) => (id, text.to_owned()),
        };
        div()
            .id("data-status")
            .test_support()
            .p(px(16.))
            .text_color(colors.muted)
            .child(div().id(id).test_support().child(text))
    }

    pub(super) fn notice_bar(&self, colors: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let text = self.notice.clone()?;
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(8.))
                .mx(px(theme::ROW_INSET))
                .mt(px(theme::ROW_INSET))
                .px(px(12.))
                .py(px(5.))
                .rounded(px(theme::ITEM_RADIUS))
                .border_1()
                .border_color(colors.warning)
                .bg(colors.card)
                .child(icon(IconName::TriangleAlert, 14., colors.warning))
                .child(div().flex_1().min_w_0().child(text))
                .child(
                    popup::button("notice-ok", "知道了", false, colors)
                        .h(px(24.))
                        .test_support()
                        .on_click(cx.listener(|m, _, _, cx| {
                            m.notice = None;
                            cx.notify();
                        })),
                ),
        )
    }

    pub(super) fn dialog_card(
        &self,
        dialog: &Dialog,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let command = dialog.command.clone();
        let form = dialog
            .form
            .as_ref()
            .map(|form| self.form_body(form, colors, cx));
        let ok = (!dialog.ok.is_empty()).then(|| {
            popup::button("dialog-ok", dialog.ok, !dialog.default_cancel, colors)
                .tab_index(0)
                .test_support()
                .on_click(cx.listener(move |m, _, w, cx| m.run(command.clone(), w, cx)))
        });
        div()
            .id("dialog")
            .test_support()
            .w(px(440.))
            .max_w_full()
            .max_h_full()
            .flex()
            .flex_col()
            .rounded(px(theme::DIALOG_RADIUS))
            .border_1()
            .border_color(colors.border)
            .bg(colors.menu)
            .shadow_lg()
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .overflow_hidden()
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(22.))
                    .pt(px(22.))
                    .text_size(px(18.))
                    .line_height(px(26.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::ui::clean(dialog.title.clone(), false)),
            )
            // 只有這一層捲動：視窗再小，底下的按鈕也看得到。
            .child(
                div()
                    .id("dialog-content")
                    .min_h_0()
                    .max_h(px(380.))
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .px(px(22.))
                            .pt(px(12.))
                            .pb(px(22.))
                            .child(
                                div()
                                    .line_height(px(20.))
                                    .child(crate::ui::clean(dialog.body.clone(), true)),
                            )
                            .children(form),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .px(px(22.))
                    .py(px(16.))
                    .border_t_1()
                    .border_color(colors.border)
                    .bg(colors.chrome)
                    .rounded_b(px(theme::DIALOG_RADIUS - 1.))
                    .children(ok)
                    // 危險的動作預設是取消（Enter、Esc 都是）。
                    .child(
                        popup::button(
                            "dialog-cancel",
                            dialog.cancel,
                            dialog.default_cancel,
                            colors,
                        )
                        .tab_index(0)
                        .test_support()
                        .on_click(cx.listener(|m, _, w, cx| m.close_overlay(w, cx))),
                    ),
            )
    }
}

fn no_results(colors: Palette, cx: &mut Context<Main>) -> AnyElement {
    div()
        .id("no-results")
        .test_support()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .child(icon(IconName::Search, 32., colors.muted))
        .child(div().text_size(px(16.)).child("沒有篩選結果"))
        .child(
            div()
                .text_color(colors.muted)
                .child("請嘗試輸入不同的名稱、發行者或 PID 進行篩選。"),
        )
        .child(
            popup::button("reset-filter", "重設篩選條件", false, colors)
                .test_support()
                .on_click(cx.listener(|m, _, w, cx| m.clear_search(w, cx))),
        )
        .into_any_element()
}
