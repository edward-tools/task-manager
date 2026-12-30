//! 右鍵選單與確認對話框的外觀。指令由呼叫端的型別決定。

use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::t;

use super::{icon, line};
use crate::theme::{self, Palette, SMALL, TEXT};

const WIDTH: f32 = 260.;
/// 英文的選單字比較長。
const WIDTH_EN: f32 = 350.;
const ROW: f32 = 32.;
/// 分隔線連上下空白的高度。
const RULE: f32 = 9.;
/// 選單框的內距加框線。
const FRAME: f32 = 14.;

#[derive(Clone, Debug)]
pub enum Item<C> {
    Command {
        label: SharedString,
        keys: &'static str,
        enabled: bool,
        checked: Option<bool>,
        command: C,
    },
    Separator,
}

impl<C> Item<C> {
    pub fn new(label: impl Into<SharedString>, command: C) -> Self {
        Self::Command {
            label: label.into(),
            keys: "",
            enabled: true,
            checked: None,
            command,
        }
    }

    pub fn keys(mut self, text: &'static str) -> Self {
        if let Self::Command { keys, .. } = &mut self {
            *keys = text;
        }
        self
    }

    pub fn enabled(mut self, value: bool) -> Self {
        if let Self::Command { enabled, .. } = &mut self {
            *enabled = value;
        }
        self
    }

    pub fn checked(mut self, value: bool) -> Self {
        if let Self::Command { checked, .. } = &mut self {
            *checked = Some(value);
        }
        self
    }
}

/// 選單本體，放在滑鼠位置、不超出視窗；太高就自己捲動。
pub fn menu<C: Clone + 'static, V: 'static>(
    at: Point<Pixels>,
    items: &[Item<C>],
    scroll: &ScrollHandle,
    colors: Palette,
    window: &Window,
    cx: &mut Context<V>,
    run: fn(&mut V, C, &mut Window, &mut Context<V>),
) -> impl IntoElement + use<C, V> {
    let mut width = match tm_core::i18n::lang() {
        tm_core::i18n::Lang::Zh => WIDTH,
        tm_core::i18n::Lang::En => WIDTH_EN,
    };
    let full: f32 = items
        .iter()
        .map(|item| match item {
            Item::Command { .. } => ROW,
            Item::Separator => RULE,
        })
        .sum::<f32>()
        + FRAME;
    let view = window.viewport_size();
    // 小視窗比英文選單窄：英文版縮到視窗裡。
    if tm_core::i18n::lang() == tm_core::i18n::Lang::En {
        width = width.min(f32::from(view.width) - 8.);
    }
    let height = full.min(f32::from(view.height) - 8.);
    // 上下各還藏著多少。
    let above = -f32::from(scroll.offset().y);
    let below = full - height - above;
    let x = f32::from(at.x).min(f32::from(view.width) - width - 4.);
    let y = f32::from(at.y).min(f32::from(view.height) - height - 4.);
    let mut list = div()
        .id("context-menu")
        .w(px(width))
        .max_h(px(height))
        .overflow_y_scroll()
        .track_scroll(scroll)
        .py(px(6.))
        .rounded(px(theme::MENU_RADIUS))
        .border_1()
        .border_color(colors.border)
        .bg(colors.menu)
        .shadow_lg()
        .text_size(px(TEXT))
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation());
    for item in items {
        match item {
            Item::Separator => {
                list = list.child(div().flex_shrink_0().my(px(4.)).h(px(1.)).bg(colors.border));
            }
            Item::Command {
                label,
                keys,
                enabled,
                checked,
                command,
            } => {
                let enabled = *enabled;
                let command = command.clone();
                list = list.child(
                    div()
                        .id(label.clone())
                        .test_support()
                        .flex_shrink_0()
                        .h(px(ROW))
                        .mx(px(6.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .rounded(px(theme::ROW_RADIUS))
                        .when(enabled, |this| {
                            this.hover(|s| s.bg(colors.selected))
                                .active(|s| s.bg(colors.pressed))
                        })
                        .when(!enabled, |this| this.text_color(colors.disabled))
                        .when_some(*checked, |this, checked| {
                            this.child(div().w(px(14.)).flex_shrink_0().when(checked, |d| {
                                d.child(icon(IconName::Check, 14., colors.accent))
                            }))
                        })
                        .when(enabled, |this| {
                            this.on_click(
                                cx.listener(move |v, _, w, cx| run(v, command.clone(), w, cx)),
                            )
                        })
                        .child(line(label.clone()).flex_1())
                        .child(
                            div()
                                .text_size(px(SMALL))
                                .text_color(colors.muted)
                                .child(*keys),
                        ),
                );
            }
        }
    }
    // 太長要捲時，上下緣標出還有項目。
    let more = |id: &'static str, arrow: IconName| {
        div()
            .id(id)
            .test_support()
            .absolute()
            .left(px(1.))
            .right(px(1.))
            .h(px(18.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(4.))
            .rounded(px(theme::MENU_RADIUS))
            .bg(colors.menu)
            .border_color(colors.border)
            .text_size(px(SMALL))
            .text_color(colors.muted)
            .child(icon(arrow, 12., colors.muted))
            .child(t!(app::popup::more))
    };
    div()
        .absolute()
        .left(px(x.max(0.)))
        .top(px(y.max(0.)))
        .child(list.test_support())
        .children((above > 1.).then(|| {
            more("menu-more-up", IconName::ChevronUp)
                .top(px(1.))
                .border_b_1()
        }))
        .children((below > 1.).then(|| {
            more("menu-more-down", IconName::ChevronDown)
                .bottom(px(1.))
                .border_t_1()
        }))
}

/// 對話框上的按鈕。
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    colors: Palette,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(32.))
        .min_w(px(96.))
        .px(px(14.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(theme::ITEM_RADIUS))
        .border_1()
        .border_color(if primary {
            colors.accent
        } else {
            colors.border
        })
        .when(primary, |this| {
            this.bg(colors.accent)
                .text_color(colors.accent_text)
                .hover(|s| s.opacity(0.9))
                .active(|s| s.opacity(0.8))
        })
        .when(!primary, |this| {
            this.bg(colors.field)
                .hover(|s| s.bg(colors.hover))
                .active(|s| s.bg(colors.pressed))
        })
        // 鍵盤走到這顆時加粗外框。
        .focus_visible(move |s| s.border_2().border_color(colors.text))
        .child(line(label))
}
