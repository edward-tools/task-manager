//! 效能頁：網路面板與網路詳細資料表。

use super::*;

impl Main {
    pub(super) fn network_panel(
        &self,
        i: u64,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> (Div, Div) {
        let Some(net) = self
            .snapshot
            .perf
            .networks
            .iter()
            .find(|d| d.interface_id == i)
        else {
            return (div(), div());
        };
        let lines = vec![
            Line::new(
                t!(perf::label::receive),
                colors.network,
                true,
                Metric::NetReceive(i),
            ),
            Line::new(
                t!(perf::label::send),
                colors.disk,
                false,
                Metric::NetSend(i),
            ),
        ];
        let graph = self.graph(0, lines, None, bit_text, colors, cx);
        let bits = |v: &u64| format::network_rate(*v as f64);
        let text = |v: &tm_core::Text| v.to_string();
        let stats = vec![
            stat(t!(perf::label::send), &net.send_bps, bits, colors),
            stat(t!(perf::label::receive), &net.receive_bps, bits, colors),
        ];
        let mut facts = vec![
            fact(
                t!(perf::label::adapter_name),
                &Reading::Value(net.name.clone()),
                text,
                colors,
            ),
            fact(
                t!(perf::label::connection_type),
                &coded(&net.connection_type),
                text,
                colors,
            ),
        ];
        if !net.connected {
            facts.push(fact(
                t!(perf::label::status),
                &Reading::Value(t!(perf::value::not_connected)),
                |v| (*v).to_owned(),
                colors,
            ));
        }
        // 只有藍牙、行動網路這類才有的項目，沒有就不占一列。
        facts.extend(
            [
                (t!(perf::label::domain_name), &net.domain_name),
                (t!(perf::label::device_name), &net.device_name),
                (t!(perf::label::provider), &net.provider),
            ]
            .into_iter()
            .filter(|(_, value)| value.get().is_some())
            .map(|(label, value)| fact(label, value, text, colors)),
        );
        facts.extend([
            fact("SSID", &net.ssid, text, colors),
            fact(t!(perf::label::dns_name), &net.dns_name, text, colors),
            fact(t!(perf::label::ipv4), &net.ipv4, text, colors),
            fact(t!(perf::label::ipv6), &net.ipv6, text, colors),
            fact(
                t!(perf::label::signal),
                &net.signal_percent,
                |v| format!("{v}%"),
                colors,
            ),
        ]);
        let panel = self
            .panel(
                t!(perf::device::network),
                net.adapter.to_string().into(),
                colors,
                cx,
            )
            .child(self.caption(t!(perf::chart::throughput), net.name.to_string(), colors))
            .child(div().h(px(self.graph_height(1.))).child(graph))
            .child(self.axis(colors))
            .child(numbers(stats));
        // IPv6 位址很長，欄位要寬。
        (panel, specs(facts, t!(perf::width::net_specs_column)))
    }

    /// 網路詳細資料：一列一個屬性、一欄一張介面卡。
    pub(super) fn network_table(&self, colors: Palette, cx: &mut Context<Self>) -> AnyElement {
        let networks = &self.snapshot.perf.networks;
        let size = |v: Reading<u64>| v.text(|v| format::grouped(*v));
        let share = |v: Reading<f32>| v.text(|v| format!("{v:.1}%"));
        let both = |a: Reading<u64>, b: Reading<u64>| sum_known([a, b]);
        let both_share = |a: Reading<f32>, b: Reading<f32>| sum_known([a, b]);
        let mut rows: Vec<(&str, Vec<String>)> = Vec::new();
        {
            let mut row = |label, value: &dyn Fn(&NetworkDetails) -> String| {
                rows.push((label, networks.iter().map(|n| value(&n.details)).collect()));
            };
            row(t!(perf::net::utilization), &|d| share(d.utilization));
            row(t!(perf::net::link_speed), &|d| {
                d.link_bps.text(|v| format::network_rate(*v as f64))
            });
            row(t!(perf::net::state), &|d| {
                d.state.text(|v| {
                    if *v {
                        t!(perf::value::connected)
                    } else {
                        t!(perf::value::not_connected)
                    }
                    .to_owned()
                })
            });
            row(t!(perf::net::sent_throughput), &|d| {
                share(d.bytes.sent_throughput)
            });
            row(t!(perf::net::received_throughput), &|d| {
                share(d.bytes.received_throughput)
            });
            row(t!(perf::net::total_throughput), &|d| {
                share(both_share(
                    d.bytes.sent_throughput,
                    d.bytes.received_throughput,
                ))
            });
            row(t!(perf::net::bytes_sent), &|d| size(d.bytes.sent));
            row(t!(perf::net::bytes_received), &|d| size(d.bytes.received));
            row(t!(perf::net::bytes_total), &|d| {
                size(both(d.bytes.sent, d.bytes.received))
            });
            row(t!(perf::net::sent_per_interval), &|d| {
                size(d.bytes.sent_per_interval)
            });
            row(t!(perf::net::received_per_interval), &|d| {
                size(d.bytes.received_per_interval)
            });
            row(t!(perf::net::total_per_interval), &|d| {
                size(both(
                    d.bytes.sent_per_interval,
                    d.bytes.received_per_interval,
                ))
            });
            row(t!(perf::net::unicast_sent), &|d| size(d.unicast.sent));
            row(t!(perf::net::unicast_sent_per_interval), &|d| {
                size(d.unicast.sent_per_interval)
            });
            row(t!(perf::net::unicast_received), &|d| {
                size(d.unicast.received)
            });
            row(t!(perf::net::unicast_received_per_interval), &|d| {
                size(d.unicast.received_per_interval)
            });
            row(t!(perf::net::unicast_total), &|d| {
                size(both(d.unicast.sent, d.unicast.received))
            });
            row(t!(perf::net::unicast_total_per_interval), &|d| {
                size(both(
                    d.unicast.sent_per_interval,
                    d.unicast.received_per_interval,
                ))
            });
            row(t!(perf::net::non_unicast_sent), &|d| {
                size(d.non_unicast.sent)
            });
            row(t!(perf::net::non_unicast_sent_per_interval), &|d| {
                size(d.non_unicast.sent_per_interval)
            });
            row(t!(perf::net::non_unicast_received), &|d| {
                size(d.non_unicast.received)
            });
            row(t!(perf::net::non_unicast_received_per_interval), &|d| {
                size(d.non_unicast.received_per_interval)
            });
            row(t!(perf::net::non_unicast_total), &|d| {
                size(both(d.non_unicast.sent, d.non_unicast.received))
            });
            row(t!(perf::net::non_unicast_total_per_interval), &|d| {
                size(both(
                    d.non_unicast.sent_per_interval,
                    d.non_unicast.received_per_interval,
                ))
            });
        }
        let line_of = |label: String, values: Vec<String>, head: bool| {
            let mut row = div()
                .flex()
                .flex_shrink_0()
                .py(px(5.))
                .border_b_1()
                .border_color(colors.grid)
                .when(head, |this| this.font_weight(FontWeight::SEMIBOLD))
                .child(
                    div()
                        .w(px(t!(perf::width::net_table_label)))
                        .flex_shrink_0()
                        .child(label),
                );
            for value in values {
                row = row.child(
                    div()
                        .w(px(180.))
                        .flex_shrink_0()
                        .flex()
                        .justify_end()
                        .px(px(6.))
                        .child(line(value)),
                );
            }
            row
        };
        div()
            .id("net-table")
            .test_support()
            .flex_1()
            .min_h_0()
            .overflow_scroll()
            .flex()
            .flex_col()
            .mx(px(16.))
            .my(px(theme::CARD_GAP))
            .px(px(14.))
            .py(px(14.))
            .rounded(px(theme::CARD_RADIUS))
            .border_1()
            .border_color(colors.border)
            .bg(colors.card)
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(div().text_size(px(20.)).child(t!(perf::net::title)))
                    .child(
                        segment("net-close", t!(perf::net::close), false, colors)
                            .test_support()
                            .on_click(
                                cx.listener(|m, _, w, cx| m.run(Command::NetworkDetails, w, cx)),
                            ),
                    ),
            )
            .child(line_of(
                t!(perf::net::property).to_owned(),
                networks.iter().map(|n| n.name.to_string()).collect(),
                true,
            ))
            .children(
                rows.into_iter()
                    .map(|(label, values)| line_of(label.to_owned(), values, false)),
            )
            .into_any_element()
    }
}
