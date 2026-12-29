//! 共用的小元件。

pub mod chart;
pub mod icons;
pub mod popup;
pub mod table;

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, IconNamed};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{self, Palette, TEXT};

pub fn icon(name: impl IconNamed, pixels: f32, color: Hsla) -> Icon {
    Icon::new(name)
        .size(px(pixels))
        .text_color(color)
        .flex_shrink_0()
}

/// 別人取的名稱要顯示前先洗過：看不見、又能把字左右反轉的控制字元換成看得見的標記
/// （不然「名稱裡夾反轉字元」的檔案看起來像 PDF），其他控制字元也一樣；換行、定位換成空白
/// （`lines`：說明文字的換行留著）。只影響畫面與複製出去的字，不改資料。
pub fn clean(text: impl Into<SharedString>, lines: bool) -> SharedString {
    let text: SharedString = text.into();
    match scrub(&text, if lines { "\n" } else { "" }) {
        Some(washed) => washed.into(),
        None => text,
    }
}

/// 複製出去的字：分欄、分列用的定位與換行要留著。
pub fn for_copy(text: &str) -> String {
    scrub(text, "\t\r\n").unwrap_or_else(|| text.to_owned())
}

/// 沒有要改的是 `None`。
fn scrub(text: &str, keep: &str) -> Option<String> {
    // 只是不可見、不會反轉順序的方向記號：拿掉就好（Windows 自己的字串裡也有）。
    let mark = |c| matches!(c, '\u{61C}' | '\u{200E}' | '\u{200F}');
    let flips = |c| matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    let breaks = |c| matches!(c, '\t' | '\r' | '\n' | '\u{2028}' | '\u{2029}');
    let odd = |c: char| mark(c) || flips(c) || c.is_control() || breaks(c);
    if !text.chars().any(|c| odd(c) && !keep.contains(c)) {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if keep.contains(c) || !odd(c) {
            out.push(c);
        } else if breaks(c) {
            out.push(' ');
        } else if !mark(c) {
            out.push_str(&format!("[U+{:04X}]", u32::from(c)));
        }
    }
    Some(out)
}

#[cfg(test)]
#[core::prelude::v1::test]
fn names_cannot_disguise_their_extension_or_break_the_row() {
    assert_eq!(clean("發票\u{202E}fdp.exe", false), "發票[U+202E]fdp.exe");
    assert_eq!(
        clean("第一行\r\n第二行\t\u{7}.exe", false),
        "第一行  第二行 [U+0007].exe"
    );
    assert_eq!(clean("甲\n乙", true), "甲\n乙");
    assert_eq!(clean("\u{200E}2026", false), "2026");
    assert_eq!(for_copy("甲\t乙\u{2066}\r\n丙"), "甲\t乙[U+2066]\r\n丙");
}

/// 單行、超出以刪節號收尾。
pub fn line(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .child(clean(text, false))
}

pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = clean(text, true);
    move |window, cx| Tooltip::new(text.clone()).build(window, cx)
}

/// 工具列按鈕：圖示加文字。
pub fn tool_button(
    id: &'static str,
    name: impl IconNamed,
    label: &'static str,
    enabled: bool,
    colors: Palette,
) -> Stateful<Div> {
    let color = if enabled {
        colors.text
    } else {
        colors.disabled
    };
    div()
        .id(id)
        .h(px(32.))
        .px(px(10.))
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(6.))
        .rounded(px(theme::ITEM_RADIUS))
        .text_size(px(TEXT))
        .text_color(color)
        .when(enabled, |this| {
            this.hover(|s| s.bg(colors.hover))
                .active(|s| s.bg(colors.pressed))
        })
        // 高對比時按鈕要有外框。
        .when(colors.contrast, |this| {
            this.border_1()
                .border_color(if enabled { colors.border } else { colors.grid })
        })
        .child(icon(name, 15., color))
        .child(label)
}

/// 分段切換的一格。
pub fn segment(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    picked: bool,
    colors: Palette,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(26.))
        .px(px(12.))
        .flex()
        .flex_shrink_0()
        .items_center()
        .rounded(px(theme::CHIP_RADIUS))
        // 高對比時每一格都要有外框，選中的那格用重點色。
        .when(colors.contrast, |this| {
            this.border_1()
                .border_color(if picked { colors.accent } else { colors.border })
        })
        .when(picked, |this| {
            this.bg(theme::segment_on(colors))
                .shadow_sm()
                .font_weight(FontWeight::SEMIBOLD)
        })
        .when(!picked, |this| {
            this.bg(colors.field)
                .hover(|s| s.bg(colors.hover))
                .active(|s| s.bg(colors.pressed))
        })
        .child(label.into())
}
