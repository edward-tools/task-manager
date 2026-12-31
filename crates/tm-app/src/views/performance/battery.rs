//! 效能頁：電池面板。

use super::*;

impl Main {
    pub(super) fn battery_panel(&self, colors: Palette, cx: &mut Context<Self>) -> (Div, Div) {
        let Some(battery) = &self.snapshot.perf.battery else {
            return (div().child(DASH), div());
        };
        let charge = vec![Line::new(
            t!(perf::label::charge_level),
            colors.memory,
            true,
            Metric::BatteryCharge,
        )];
        let flow = vec![
            Line::new(
                t!(perf::label::charge),
                colors.disk,
                true,
                Metric::BatteryCharging,
            ),
            Line::new(
                t!(perf::label::discharge),
                colors.cpu,
                true,
                Metric::BatteryDischarging,
            ),
        ];
        let first = self.graph(0, charge, Some(100.), percent_text, colors, cx);
        // 瓦數的刻度照看得到的最高值（其他速率圖的下限太大）。
        let peak = [Metric::BatteryCharging, Metric::BatteryDischarging]
            .into_iter()
            .map(|metric| {
                self.perf
                    .curve(
                        self.shown_history(),
                        metric,
                        self.perf.span_ms(),
                        &self.snapshot.hardware.numa_nodes,
                    )
                    .peak
            })
            .fold(0f32, f32::max);
        let top = nice_max(peak, 20.);
        let second = self.graph(1, flow, Some(top), watts_text, colors, cx);
        let stats = vec![
            stat(
                t!(perf::label::charge_level),
                &battery.percent,
                |v| percent_text(*v),
                colors,
            ),
            stat(
                t!(perf::label::time_remaining),
                &Reading::Value(remaining_text(battery, false)),
                String::clone,
                colors,
            ),
            stat(
                t!(perf::label::power_flow),
                &battery.watts,
                |v| watts_flow(*v),
                colors,
            ),
        ];
        let plugged = |v: &bool| {
            match (*v, battery.charging) {
                (_, true) => t!(perf::value::plugged_charging),
                (true, false) => t!(perf::value::plugged_in),
                (false, false) => t!(perf::value::on_battery),
            }
            .to_owned()
        };
        let facts = vec![
            fact(t!(perf::label::status), &battery.plugged, plugged, colors),
            fact(
                t!(perf::label::design_capacity),
                &battery.designed_mwh,
                |v| watt_hours(*v),
                colors,
            ),
            fact(
                t!(perf::label::full_capacity),
                &battery.full_mwh,
                |v| watt_hours(*v),
                colors,
            ),
            fact(
                t!(perf::label::cycle_count),
                &battery.cycles,
                ToString::to_string,
                colors,
            ),
        ];
        let panel = self
            .panel(t!(perf::device::battery), "".into(), colors, cx)
            .child(self.caption(t!(perf::label::charge_level), "100%".to_owned(), colors))
            .child(div().h(px(self.graph_height(0.75))).child(first))
            .child(
                // 圖例的顏色跟曲線、滑鼠提示一樣。
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(SMALL))
                    .text_color(colors.muted)
                    .child(
                        [
                            (t!(perf::label::charge), colors.disk),
                            (t!(perf::label::discharge), colors.cpu),
                        ]
                        .into_iter()
                        .fold(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(t!(perf::chart::charge_rate)),
                            |row, (label, color)| {
                                row.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.))
                                        .child(div().size(px(8.)).rounded(px(2.)).bg(color))
                                        .child(label),
                                )
                            },
                        ),
                    )
                    .child(watts_text(top)),
            )
            .child(div().h(px(self.graph_height(0.45))).child(second))
            .child(self.axis(colors))
            .child(numbers(stats));
        (panel, specs(facts, t!(perf::width::specs_column)))
    }
}
