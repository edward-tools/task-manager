//! 顏色、字型、圓角與間距。深淺色各一組；元件不寫死顏色。

use gpui_kit::component::{ActiveTheme as _, Theme, ThemeMode};
use gpui_kit::*;
use tm_core::settings::Theme as ThemeChoice;

pub const UI_FONT: &str = "Microsoft JhengHei UI";

pub const ROW_HEIGHT: f32 = 32.;
pub const TEXT: f32 = 13.;
pub const SMALL: f32 = 12.;

/// 圓角。
pub const CARD_RADIUS: f32 = 10.;
pub const ITEM_RADIUS: f32 = 8.;
pub const ROW_RADIUS: f32 = 7.;
pub const CHIP_RADIUS: f32 = 6.;
pub const MENU_RADIUS: f32 = 12.;
pub const DIALOG_RADIUS: f32 = 12.;

/// 內容卡片跟視窗邊留的距離。
pub const CARD_GAP: f32 = 10.;
pub const TITLE_HEIGHT: f32 = 44.;
pub const TOOLBAR_HEIGHT: f32 = 50.;
/// 清單選取列左右留的距離。
pub const ROW_INSET: f32 = 8.;

/// 會決定底色能不能半透明的系統狀態。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Effects {
    /// Windows 的「透明效果」開著。
    pub transparency: bool,
    pub high_contrast: bool,
    /// Windows 組建編號；Mica 要 22621 以上。
    pub build: u32,
}

impl Effects {
    pub const MICA_BUILD: u32 = 22621;

    pub fn allows_mica(self) -> bool {
        self.transparency && !self.high_contrast && self.build >= Self::MICA_BUILD
    }
}

#[derive(Clone, Copy, Default)]
struct Look {
    effects: Effects,
    /// 視窗底現在是不是半透明的 Mica。
    mica: bool,
}

impl Global for Look {}

fn look(cx: &App) -> Look {
    cx.try_global::<Look>().copied().unwrap_or_default()
}

/// 系統的透明效果、高對比改了。沒有呼叫過（例如測試）就一直用不透明的底色。
pub fn set_effects(effects: Effects, cx: &mut App) {
    let mut now = look(cx);
    now.effects = effects;
    cx.set_global(now);
}

pub fn apply(choice: ThemeChoice, window: &mut Window, cx: &mut App) {
    match choice {
        ThemeChoice::System => Theme::sync_system_appearance(Some(window), cx),
        ThemeChoice::Light => Theme::change(ThemeMode::Light, Some(window), cx),
        ThemeChoice::Dark => Theme::change(ThemeMode::Dark, Some(window), cx),
    }
    let dark = cx.theme().mode.is_dark();
    let system_dark = matches!(
        window.appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    );
    let mut now = look(cx);
    // Mica 的深淺跟著系統走；程式指定了另一邊就用不透明底，字才不會糊在灰底上。
    now.mica = now.effects.allows_mica() && dark == system_dark;
    cx.set_global(now);
    let colors = palette(cx);
    Theme::update(cx, |theme| {
        theme.font_family = UI_FONT.into();
        theme.font_size = px(TEXT + 1.);
        theme.radius = px(ITEM_RADIUS);
        // 元件自己畫的東西（打字框、提示、捲軸）跟著同一組顏色。
        theme.colors.background = colors.content;
        theme.colors.foreground = colors.text;
        theme.colors.muted_foreground = colors.muted;
        theme.colors.border = colors.border;
        theme.colors.input = colors.border;
        theme.colors.popover = colors.menu;
        theme.colors.popover_foreground = colors.text;
        theme.colors.ring = colors.accent;
        // 開關打開時的顏色。
        theme.colors.primary = colors.accent;
        theme.colors.primary_foreground = colors.accent_text;
        // 關著的開關：深色底上圓鈕也要看得到。
        theme.colors.switch = switch_track(colors);
        theme.colors.switch_thumb = hex(0xffffff);
        theme.colors.caret = colors.text;
        theme.colors.selection = colors.accent.opacity(0.3);
        theme.colors.scrollbar = transparent_black();
        theme.colors.scrollbar_thumb = colors.muted.opacity(0.35);
        theme.colors.scrollbar_thumb_hover = colors.muted.opacity(0.6);
    });
    backdrop(window, cx);
}

/// 關著的開關的底色。
fn switch_track(colors: Palette) -> Hsla {
    // 高對比的停用色本來就半透明，再乘一次會看不見。
    if colors.contrast {
        colors.disabled
    } else {
        colors.disabled.opacity(0.6)
    }
}

/// 視窗底：Mica 時讓系統的底透出來，否則塗不透明的顏色。視窗開好之後要再叫一次。
pub fn backdrop(window: &mut Window, cx: &mut App) {
    let now = look(cx);
    window.set_background_appearance(if now.mica {
        WindowBackgroundAppearance::MicaBackdrop
    } else {
        WindowBackgroundAppearance::Opaque
    });
    // 根元件預設塗滿卡片色；Mica 時拿掉，底色只由主畫面塗一層半透明的。
    let clear = now.mica.then(|| transparent_black().into());
    if let Some(Some(root)) = window.root::<gpui_kit::base::Root>() {
        root.update(cx, |root, cx| {
            root.style().background = clear;
            cx.notify();
        });
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    /// 視窗底（標題列、側欄直接放在上面）。Mica 時是半透明的。
    pub window: Hsla,
    /// 內容卡片實際塗的顏色。Mica 時略透。
    pub surface: Hsla,
    /// 內容卡片的不透明版本。
    pub content: Hsla,
    /// 卡片裡稍微深一點的區塊（對話框的按鈕列）。
    pub chrome: Hsla,
    /// 卡片裡的小卡片、區塊。
    pub card: Hsla,
    pub border: Hsla,
    /// 格線與欄位分隔。
    pub grid: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    /// 停用的選項與按鈕。
    pub disabled: Hsla,
    pub accent: Hsla,
    pub accent_text: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    pub selected: Hsla,
    /// 作用中的側欄項目、分段按鈕。
    pub pill: Hsla,
    /// 分段按鈕的凹槽。
    pub field: Hsla,
    pub menu: Hsla,
    pub danger: Hsla,
    pub warning: Hsla,
    /// 效率模式的葉子。
    pub leaf: Hsla,
    /// 熱度底色由淺到深。
    pub heat: [Hsla; 6],
    pub cpu: Hsla,
    pub memory: Hsla,
    pub disk: Hsla,
    pub network: Hsla,
    pub gpu: Hsla,
    pub npu: Hsla,
    /// 高對比：小元件也要畫外框。
    pub contrast: bool,
}

fn hex(value: u32) -> Hsla {
    rgb(value).into()
}

fn alpha(value: u32, a: f32) -> Hsla {
    hex(value).opacity(a)
}

pub fn is_dark(cx: &App) -> bool {
    cx.theme().mode.is_dark()
}

pub fn palette(cx: &App) -> Palette {
    let now = look(cx);
    let mut colors = colors_for(is_dark(cx), now.mica);
    if now.effects.high_contrast {
        colors = high_contrast_colors(colors);
    }
    colors
}

fn high_contrast_colors(mut colors: Palette) -> Palette {
    colors.muted = colors.text;
    colors.border = colors.text.opacity(0.45);
    colors.grid = colors.text.opacity(0.3);
    // 停用的項目仍要看得清楚，只是比可以按的淡。
    colors.disabled = colors.text.opacity(0.6);
    colors.contrast = true;
    colors
}

/// 分段切換選中那格的底色。
pub fn segment_on(colors: Palette) -> Hsla {
    // 深色的淡白底跟旁邊分不出來，改用藍底。
    if colors.content.l < 0.5 {
        hex(0x2f5597)
    } else {
        colors.pill
    }
}

fn colors_for(dark: bool, mica: bool) -> Palette {
    if dark {
        let content = hex(0x171a22);
        let heat = |a| alpha(0x6aa7ff, a);
        Palette {
            window: if mica {
                alpha(0x1c2029, 0.55)
            } else {
                hex(0x1b1f2a)
            },
            surface: if mica { content.opacity(0.88) } else { content },
            content,
            chrome: hex(0x1f232d),
            card: hex(0x1c2029),
            border: alpha(0xffffff, 0.085),
            grid: alpha(0xffffff, 0.075),
            text: hex(0xe8ecf3),
            muted: hex(0xa4aec0),
            disabled: hex(0x6d7688),
            accent: hex(0x6aa7ff),
            accent_text: hex(0x0b1220),
            hover: alpha(0xffffff, 0.055),
            pressed: alpha(0xffffff, 0.10),
            selected: hex(0x213f6d),
            pill: alpha(0xffffff, 0.10),
            field: alpha(0xffffff, 0.055),
            menu: hex(0x252933),
            danger: hex(0xf07178),
            warning: hex(0xe3b341),
            leaf: hex(0x6ccb5f),
            heat: [
                heat(0.07),
                heat(0.13),
                heat(0.20),
                heat(0.28),
                heat(0.36),
                heat(0.42),
            ],
            cpu: hex(0x4a90f7),
            memory: hex(0xb070f8),
            disk: hex(0x2cc38d),
            network: hex(0xee6aa7),
            gpu: hex(0xf5a623),
            npu: hex(0x2dd4bf),
            contrast: false,
        }
    } else {
        let content = hex(0xfdfeff);
        let heat = |a| alpha(0x2470e6, a);
        Palette {
            window: if mica {
                alpha(0xeef3fb, 0.55)
            } else {
                hex(0xe6eefa)
            },
            surface: if mica { content.opacity(0.90) } else { content },
            content,
            chrome: hex(0xf3f6fa),
            card: hex(0xf7f9fc),
            border: alpha(0x14233c, 0.10),
            grid: alpha(0x14233c, 0.09),
            text: hex(0x1b2430),
            muted: hex(0x56627a),
            disabled: hex(0x98a0ae),
            accent: hex(0x1f66d8),
            accent_text: hex(0xffffff),
            hover: alpha(0x142850, 0.055),
            pressed: alpha(0x142850, 0.11),
            selected: hex(0xdbe9ff),
            pill: alpha(0xffffff, 0.95),
            field: alpha(0x142850, 0.05),
            menu: hex(0xfcfdff),
            danger: hex(0xb42a32),
            warning: hex(0x8a5a00),
            leaf: hex(0x0f7b0f),
            heat: [
                heat(0.06),
                heat(0.11),
                heat(0.18),
                heat(0.25),
                heat(0.33),
                heat(0.43),
            ],
            cpu: hex(0x2470e6),
            memory: hex(0x9444d6),
            disk: hex(0x15875f),
            network: hex(0xc7387a),
            gpu: hex(0xb36b00),
            npu: hex(0x0d8a7a),
            contrast: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Effects, colors_for, high_contrast_colors, segment_on, switch_track};
    use gpui_kit::{Hsla, Rgba, rgb};

    /// 把半透明色疊在不透明色上。
    fn over(top: Hsla, under: Rgba) -> Rgba {
        let top: Rgba = top.into();
        let mix = |a: f32, b: f32| a * top.a + b * (1. - top.a);
        Rgba {
            r: mix(top.r, under.r),
            g: mix(top.g, under.g),
            b: mix(top.b, under.b),
            a: 1.,
        }
    }

    fn luminance(color: Rgba) -> f32 {
        let linear = |c: f32| {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
    }

    fn contrast(a: Rgba, b: Rgba) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// 內文與次要文字對背景（含選取列、色塊上）4.5:1 以上。
    #[test]
    fn text_is_readable_on_every_surface() {
        for dark in [false, true] {
            for mica in [false, true] {
                let c = colors_for(dark, mica);
                // Mica 底下是系統的淺灰或深灰（加一點桌布色）。
                let system = rgb(if dark { 0x202020 } else { 0xf3f3f3 });
                let window = over(c.window, system);
                let card = over(c.surface, window);
                let menu = over(c.menu, card);
                let surfaces = [
                    ("window", window),
                    ("card", card),
                    ("menu", menu),
                    ("chrome", over(c.chrome, card)),
                    ("tile", over(c.card, card)),
                    ("selected", over(c.selected, card)),
                    ("hover", over(c.hover, card)),
                    ("field", over(c.field, card)),
                    ("window hover", over(c.hover, window)),
                    ("pill", over(c.pill, window)),
                    ("menu selected", over(c.selected, menu)),
                ];
                for (name, under) in surfaces {
                    for (what, color) in [("text", c.text), ("muted", c.muted)] {
                        let ratio = contrast(over(color, under), under);
                        assert!(
                            ratio >= 4.5,
                            "dark={dark} mica={mica} {what} on {name}: {ratio:.2}"
                        );
                    }
                }
                // 用量色塊上只有內文色的數字。
                for (level, heat) in c.heat.into_iter().enumerate() {
                    for base in [card, over(c.selected, card), over(c.hover, card)] {
                        let under = over(heat, base);
                        let ratio = contrast(over(c.text, under), under);
                        assert!(
                            ratio >= 4.5,
                            "dark={dark} mica={mica} heat {level}: {ratio:.2}"
                        );
                    }
                }
                // 分組標題用重點色。
                let group = contrast(c.accent.into(), card);
                assert!(group >= 4.5, "dark={dark} mica={mica} accent: {group:.2}");
                let on_accent = contrast(c.accent_text.into(), c.accent.into());
                assert!(on_accent >= 4.5, "dark={dark} accent_text: {on_accent:.2}");
            }
        }
    }

    /// 深色的分段切換：選中那格跟沒選的要一眼分得出來。
    #[test]
    fn the_picked_segment_stands_out_in_dark() {
        for mica in [false, true] {
            let c = colors_for(true, mica);
            let card = over(c.card, over(c.surface, over(c.window, rgb(0x202020))));
            let off = over(c.field, card);
            let on = over(segment_on(c), card);
            let ratio = contrast(on, off);
            assert!(ratio >= 1.6, "mica={mica} {ratio:.2}");
            let text = contrast(over(c.text, on), on);
            assert!(text >= 4.5, "mica={mica} text {text:.2}");
        }
    }

    /// 高對比：關著的開關在卡片上看得清楚。
    #[test]
    fn a_switch_that_is_off_is_visible_in_high_contrast() {
        for dark in [false, true] {
            let c = high_contrast_colors(colors_for(dark, false));
            let card = over(c.card, c.content.into());
            let ratio = contrast(over(switch_track(c), card), card);
            assert!(ratio >= 3., "dark={dark} {ratio:.2}");
        }
    }

    #[test]
    fn mica_needs_windows_11_transparency_and_normal_contrast() {
        let ok = Effects {
            transparency: true,
            high_contrast: false,
            build: Effects::MICA_BUILD,
        };
        assert!(ok.allows_mica());
        for not in [
            Effects {
                transparency: false,
                ..ok
            },
            Effects {
                high_contrast: true,
                ..ok
            },
            Effects { build: 19045, ..ok },
        ] {
            assert!(!not.allows_mica(), "{not:?}");
        }
    }
}
