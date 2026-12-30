//! 「您的電腦記憶體不足」的精簡視窗（命令列 `/lowmemory`）。

use gpui_kit::TestSupportExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::action::Action;
use tm_core::format;
use tm_core::rows::image_key;
use tm_core::{Category, ProcessKey, Reading, Text, t};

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
                t!(perf::low_memory::end_one_title(&one.name)),
                t!(perf::low_memory::end_one_body(&one.name)),
            ),
            many => (
                t!(perf::low_memory::end_many_title(many.len())),
                t!(perf::low_memory::end_many_body).to_owned(),
            ),
        };
        let actions = picked
            .into_iter()
            .flat_map(|a| a.keys)
            .map(|key| Action::EndProcess { key })
            .collect();
        self.ask(
            Dialog::new(
                title,
                body,
                t!(perf::low_memory::end_task),
                Command::Do(actions),
            ),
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
                t!(perf::low_memory::relieved_title),
                t!(perf::low_memory::relieved_note),
            )
        } else {
            (t!(perf::low_memory::title), t!(perf::low_memory::note))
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
            list = list.child(t!(perf::low_memory::no_apps));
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
            .child(t!(perf::low_memory::running_apps(apps.len())))
            .child(list)
            .child(
                div().flex().justify_end().child(
                    popup::button(
                        "memory-end",
                        t!(perf::low_memory::end_task),
                        enabled,
                        colors,
                    )
                    .test_support()
                    .on_click(cx.listener(move |m, _, w, cx| {
                        m.end_low_memory(w, cx);
                    })),
                ),
            )
            .into_any_element()
    }
}
