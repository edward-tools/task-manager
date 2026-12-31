//! 效能頁：記憶體面板。

use super::*;

impl Main {
    pub(super) fn memory_panel(&self, colors: Palette, cx: &mut Context<Self>) -> (Div, Div) {
        let memory = &self.snapshot.perf.memory;
        let hw = &self.snapshot.hardware;
        let total = hw.memory_total;
        let total_gb = (total as f64 / format::GIB) as f32;
        let size = |v: &u64| format::bytes(*v);
        // 記憶體組合：使用中、已修改、待命、可用、硬體保留。整條是裝著的總量。
        let parts = [
            (t!(perf::label::in_use), memory.in_use, 0.85),
            (t!(perf::label::modified), memory.modified, 0.55),
            (t!(perf::label::standby), memory.standby, 0.3),
            (t!(perf::label::free), memory.free, 0.08),
            (t!(perf::label::hardware_reserved), hw.memory_reserved, 0.45),
        ];
        let installed = total + hw.memory_reserved.get().copied().unwrap_or(0);
        let mut composition = div()
            .h(px(28.))
            .flex_shrink_0()
            .flex()
            .rounded(px(theme::CHIP_RADIUS))
            .border_1()
            .border_color(colors.memory)
            .overflow_hidden();
        for (i, (label, reading, shade)) in parts.into_iter().enumerate() {
            let share = reading
                .get()
                .map_or(0., |v| *v as f32 / installed.max(1) as f32);
            let text = format!("{label}: {}", reading.text(size));
            composition = composition.child(
                div()
                    .id(("part", i))
                    .test_support()
                    .h_full()
                    .w(relative(share))
                    .bg(colors.memory.opacity(shade))
                    .border_r_1()
                    .border_color(colors.memory)
                    .tooltip(tip(text)),
            );
        }
        let lines = vec![Line::new(
            t!(perf::label::in_use),
            colors.memory,
            true,
            Metric::Memory,
        )];
        let graph = self.graph(0, lines, Some(total_gb), gib_text, colors, cx);
        let stats = vec![
            stat(t!(perf::label::in_use), &memory.in_use, size, colors),
            stat(
                t!(perf::label::compressed),
                &memory.compressed,
                size,
                colors,
            ),
            stat(
                t!(perf::label::compression_saved),
                &memory.compression_saved,
                size,
                colors,
            ),
            stat(t!(perf::label::available), &memory.available, size, colors),
            stat(
                t!(perf::label::committed),
                &memory.committed,
                |v| format!("{} / {}", format::bytes(*v), memory.commit_limit.text(size)),
                colors,
            ),
            stat(t!(perf::label::cached), &memory.cached, size, colors),
            stat(
                t!(perf::label::paged_pool),
                &memory.paged_pool,
                size,
                colors,
            ),
            stat(
                t!(perf::label::nonpaged_pool),
                &memory.nonpaged_pool,
                size,
                colors,
            ),
        ];
        let slots: Vec<String> = hw
            .memory_modules
            .iter()
            .enumerate()
            .map(|(i, module)| match module {
                Some((bytes, mts)) => {
                    t!(perf::value::slot(i + 1, &format::bytes(*bytes), mts))
                }
                None => t!(perf::value::slot_empty(i + 1)),
            })
            .collect();
        let used = div().id("slots").child(fact(
            t!(perf::label::slots_used),
            &hw.memory_slots,
            |v| t!(perf::value::slots_total(v.0, v.1)),
            colors,
        ));
        let used = if slots.is_empty() {
            used
        } else {
            used.tooltip(tip(slots.join("\n")))
        };
        let facts = vec![
            fact(
                t!(perf::label::speed),
                &hw.memory_speed_mts,
                |v| format!("{v} MT/s"),
                colors,
            ),
            used.into_any_element(),
            fact(
                t!(perf::label::form_factor),
                &coded(&hw.memory_form),
                |v| v.to_string(),
                colors,
            ),
            fact(
                t!(perf::label::hardware_reserved),
                &hw.memory_reserved,
                size,
                colors,
            ),
            fact(
                t!(perf::label::maximum_memory),
                &hw.memory_maximum,
                size,
                colors,
            ),
        ];
        let panel = self
            .panel(
                t!(perf::device::memory),
                format::bytes(total).into(),
                colors,
                cx,
            )
            .child(self.caption(t!(perf::chart::memory_usage), gib_text(total_gb), colors))
            .child(
                div()
                    .h(px(if self.compact() {
                        74.
                    } else {
                        self.graph_height(0.9)
                    }))
                    .child(graph),
            )
            .child(self.axis(colors))
            .child(self.caption(t!(perf::chart::composition), String::new(), colors))
            .child(composition)
            .child(numbers(stats));
        (panel, specs(facts, t!(perf::width::specs_column)))
    }
}
