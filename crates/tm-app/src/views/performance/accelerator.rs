//! 效能頁：GPU、NPU 面板。

use super::*;

impl Main {
    /// 單一引擎圖上方的引擎名稱；按了換看哪一個。
    pub(super) fn engine_picker(
        &self,
        npu: bool,
        unit: &AcceleratorSample,
        name: &str,
        current: String,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let names: Vec<tm_core::Text> = unit.engines.iter().map(|e| e.0.clone()).collect();
        let picked = name.to_owned();
        div()
            .flex()
            .justify_between()
            .text_size(px(SMALL))
            .text_color(colors.muted)
            .child(
                div()
                    .id("engine-picker")
                    .test_support()
                    .px(px(4.))
                    .rounded(px(4.))
                    .hover(|s| s.bg(colors.hover))
                    .child(format!("{} ▾", engine_label(name)))
                    .on_click(cx.listener(move |m, event: &ClickEvent, w, cx| {
                        let items = names
                            .iter()
                            .map(|n| {
                                Item::new(engine_label(n), Command::Engine(npu, n.clone()))
                                    .checked(**n == *picked)
                            })
                            .collect();
                        m.open_menu(event.position(), items, w, cx);
                    })),
            )
            .child(current)
            .into_any_element()
    }

    pub(super) fn accelerator_panel(
        &self,
        unit: &AcceleratorSample,
        i: u64,
        npu: bool,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> (Div, Div) {
        let color = if npu { colors.npu } else { colors.gpu };
        let model = match unit.link {
            Some(link) => t!(perf::value::linked(&unit.model, link)),
            None => unit.model.to_string(),
        };
        let mut panel = self.panel(if npu { "NPU" } else { "GPU" }, model.into(), colors, cx);
        let (single, chosen) = if npu {
            (self.settings.npu_single_engine, &self.settings.npu_engine)
        } else {
            (self.settings.gpu_single_engine, &self.settings.gpu_engine)
        };
        // 單一引擎：看選的那一個，沒選或找不到就第一個。
        let first = chosen
            .as_deref()
            .and_then(|name| unit.engines.iter().position(|e| &*e.0 == name))
            .unwrap_or(0);
        let (first, count) = if single {
            (first, unit.engines.len().min(1))
        } else {
            (0, unit.engines.len())
        };
        let mut engines = div()
            .grid()
            .grid_cols(if count > 1 { 2 } else { 1 })
            .gap(px(8.));
        let compact = self.compact();
        let tall = match count {
            0 | 1 => self.graph_height(0.7),
            _ if compact => 36.,
            _ => self.graph_height(0.45),
        };
        for (slot, (name, now, id)) in unit.engines.iter().skip(first).take(count).enumerate() {
            let lines = vec![Line::new(
                t!(perf::label::usage),
                color,
                true,
                Metric::Accelerator(npu, i, AcceleratorMetric::Engine(*id)),
            )];
            let graph = self.graph(slot, lines, Some(100.), percent_text, colors, cx);
            let current = now.text(|v| percent_text(*v));
            let heading = if single {
                self.engine_picker(npu, unit, name, current, colors, cx)
            } else {
                self.caption(&engine_label(name), current, colors)
                    .into_any_element()
            };
            engines = engines.child(div().child(heading).child(div().h(px(tall)).child(graph)));
        }
        panel = panel.child(engines);
        let memory_slot = unit.engines.len().max(8);
        let memory = [
            (
                t!(perf::label::dedicated_usage),
                unit.dedicated_total,
                AcceleratorMetric::Dedicated,
            ),
            (
                t!(perf::label::shared_usage),
                unit.shared_total,
                AcceleratorMetric::Shared,
            ),
        ];
        let mut memory_graphs = Vec::new();
        for (offset, (label, total, metric)) in memory.into_iter().enumerate() {
            let Some(total) = total.get() else {
                continue;
            };
            let total_gb = (*total as f64 / format::GIB) as f32;
            let lines = vec![Line::new(
                t!(perf::label::used),
                color,
                true,
                Metric::Accelerator(npu, i, metric),
            )];
            let graph = self.graph(
                memory_slot + offset,
                lines,
                Some(total_gb),
                gib_text,
                colors,
                cx,
            );
            memory_graphs.push(
                div()
                    .child(self.caption(label, gib_text(total_gb), colors))
                    .child(div().h(px(if compact { 44. } else { 60. })).child(graph)),
            );
        }
        panel = if compact && memory_graphs.len() > 1 {
            panel.child(
                div()
                    .grid()
                    .grid_cols(2)
                    .gap(px(8.))
                    .children(memory_graphs),
            )
        } else {
            panel.children(memory_graphs)
        };
        let size = |v: &u64| format::bytes(*v);
        let text = |v: &tm_core::Text| v.to_string();
        let stats = vec![
            stat(
                t!(perf::label::usage),
                &unit.utilization,
                |v| percent_text(*v),
                colors,
            ),
            stat(
                t!(perf::label::dedicated_memory),
                &unit.dedicated_used,
                size,
                colors,
            ),
            stat(
                t!(perf::label::shared_memory),
                &unit.shared_used,
                size,
                colors,
            ),
            stat(
                t!(perf::label::temperature),
                &match heat(unit, " °C") {
                    Some(heat) => Reading::Value(heat),
                    None => unit.temperature_c.map(|v| format!("{v:.0} °C")),
                },
                String::clone,
                colors,
            ),
        ];
        let facts = vec![
            fact(
                t!(perf::label::driver_version),
                &unit.driver_version,
                text,
                colors,
            ),
            fact(
                t!(perf::label::driver_date),
                &unit.driver_date,
                text,
                colors,
            ),
            fact(
                t!(perf::label::directx_version),
                &unit.directx,
                text,
                colors,
            ),
            fact(t!(perf::label::location), &unit.location, text, colors),
            fact(
                t!(perf::label::reserved_memory),
                &unit.reserved_memory,
                size,
                colors,
            ),
        ];
        let panel = panel.child(self.axis(colors)).child(numbers(stats));
        (panel, specs(facts, t!(perf::width::gpu_specs_column)))
    }
}
