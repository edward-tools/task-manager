//! 「您的電腦記憶體不足」的精簡視窗（命令列 `/lowmemory`）。

use gpui_kit::TestSupportExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::action::Action;
use tm_core::format;
use tm_core::rows::image_key;
use tm_core::{Category, ProcessKey, Reading, Text};

use super::{Command, Dialog, Main};
use crate::theme::{self, Palette, SMALL};
use crate::ui::popup;

/// 可用記憶體回到這個比例以上，就說已經不再不足。
const ENOUGH: f64 = 0.2;

struct App {
    image: Text,
    name: String,
    memory: u64,
    keys: Vec<ProcessKey>,
}

impl Main {
    /// 同一個執行檔的應用程式併成一筆，用得多的在前。
    fn memory_apps(&self) -> Vec<App> {
        let mut apps: Vec<App> = Vec::new();
        for p in &self.snapshot.processes {
            if p.info.category != Category::App {
                continue;
            }
            let image = image_key(&p.info.image);
            let memory = p.memory.get().copied().unwrap_or(0);
            match apps.iter_mut().find(|a| a.image == image) {
                Some(app) => {
                    app.memory += memory;
                    app.keys.push(p.key);
                }
                None => apps.push(App {
                    image,
                    name: p.info.display_name().into_owned(),
                    memory,
                    keys: vec![p.key],
                }),
            }
        }
        apps.sort_by_key(|a| std::cmp::Reverse(a.memory));
        apps
    }

    fn end_low_memory(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked: Vec<App> = self
            .memory_apps()
            .into_iter()
            .filter(|a| self.memory_picked.contains(&a.image))
            .collect();
        let (title, body) = match picked.as_slice() {
            [] => return,
            [one] => (
                format!("結束 {} 嗎?", one.name),
                format!(
                    "{} 將立即強制關閉，並且此應用程式中任何未儲存的工作可能會遺失。繼續之前，請考慮盡可能儲存您的工作。",
                    one.name
                ),
            ),
            many => (
                format!("要結束選取的 {} 個工作嗎?", many.len()),
                "這些應用程式將立即強制關閉，而且這些應用程式中任何未儲存的工作可能會遺失。繼續之前，請考慮盡可能儲存您的工作。".to_owned(),
            ),
        };
        let actions = picked
            .into_iter()
            .flat_map(|a| a.keys)
            .map(|key| Action::EndProcess { key })
            .collect();
        self.ask(
            Dialog::new(title, body, "結束工作", Command::Do(actions)),
            window,
            cx,
        );
    }

    pub(super) fn low_memory_view(&self, colors: Palette, cx: &mut Context<Self>) -> AnyElement {
        let apps = self.memory_apps();
        let total = self.snapshot.hardware.memory_total;
        let relieved = matches!(
            self.snapshot.perf.memory.available,
            Reading::Value(free) if total > 0 && free as f64 / total as f64 > ENOUGH
        );
        let (title, note) = if relieved {
            (
                "您的電腦已不再處於記憶體不足狀態",
                "您現在可以關閉此視窗，或繼續關閉應用程式以釋放更多記憶體。選取下方的應用程式並選擇 [結束工作] 將會強制關閉應用程式。",
            )
        } else {
            (
                "您的電腦記憶體不足",
                "為避免電腦發生問題，請立即關閉應用程式以釋放記憶體。如果應用程式速度緩慢或沒有回應，請在下方選取該應用程式並選擇 [結束工作]，以強制關閉該應用程式。",
            )
        };
        let picked = apps.iter().any(|a| self.memory_picked.contains(&a.image));
        let mut list = div()
            .id("memory-apps")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(2.));
        if apps.is_empty() {
            list = list.child(
                "沒有正在執行的應用程式。請考慮重新啟動您的電腦，以釋放剩餘處理序中的記憶體。",
            );
        }
        for (i, app) in apps.iter().enumerate() {
            let image = app.image.clone();
            let on = self.memory_picked.contains(&image);
            list = list.child(
                div()
                    .id(("memory-app", i))
                    .flex_shrink_0()
                    .flex()
                    .justify_between()
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(theme::ROW_RADIUS))
                    .border_1()
                    .border_color(if on {
                        colors.accent.opacity(0.6)
                    } else {
                        transparent_black()
                    })
                    .when(on, |this| this.bg(colors.selected))
                    .when(!on, |this| this.hover(|s| s.bg(colors.hover)))
                    .child(crate::ui::clean(app.name.clone(), false))
                    .child(format::megabytes(app.memory as f64))
                    .test_support()
                    .on_click(cx.listener(move |m, _, _, cx| {
                        if !m.memory_picked.remove(&image) {
                            m.memory_picked.insert(image.clone());
                        }
                        cx.notify();
                    })),
            );
        }
        let enabled = picked;
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(20.))
            .mx(px(theme::CARD_GAP))
            .mb(px(theme::CARD_GAP))
            .rounded(px(theme::CARD_RADIUS))
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface)
            .child(
                div()
                    .text_size(px(20.))
                    .line_height(px(26.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(SMALL))
                    .text_color(colors.muted)
                    .child(note),
            )
            .child(format!("執行中的應用程式 ({})", apps.len()))
            .child(list)
            .child(
                div().flex().justify_end().child(
                    popup::button("memory-end", "結束工作", enabled, colors)
                        .test_support()
                        .on_click(cx.listener(move |m, _, w, cx| {
                            m.end_low_memory(w, cx);
                        })),
                ),
            )
            .into_any_element()
    }
}
