//! 效能頁：磁碟面板與剩餘空間。

use super::*;

impl Main {
    pub(super) fn disk_panel(&self, i: u32, colors: Palette, cx: &mut Context<Self>) -> (Div, Div) {
        let Some(disk) = self.snapshot.perf.disks.iter().find(|d| d.disk_number == i) else {
            return (div(), div());
        };
        let active = vec![Line::new(
            t!(perf::label::active_time),
            colors.disk,
            true,
            Metric::DiskActive(i),
        )];
        let rates = vec![
            Line::new(
                t!(perf::label::read),
                colors.disk,
                true,
                Metric::DiskRead(i),
            ),
            Line::new(
                t!(perf::label::write),
                colors.network,
                false,
                Metric::DiskWrite(i),
            ),
        ];
        let first = self.graph(0, active, Some(100.), percent_text, colors, cx);
        let second = self.graph(1, rates, None, rate_text, colors, cx);
        let rate = |v: &u64| t!(perf::value::per_second(&format::bytes(*v)));
        let yes = |v: &bool| {
            if *v {
                t!(perf::value::yes)
            } else {
                t!(perf::value::no)
            }
            .to_owned()
        };
        let stats = vec![
            stat(
                t!(perf::label::active_time),
                &disk.active,
                |v| percent_text(*v),
                colors,
            ),
            stat(
                t!(perf::label::response_time),
                &disk.response_ms,
                |v| t!(perf::value::milliseconds(f64::from(*v))),
                colors,
            ),
            stat(t!(perf::label::read_speed), &disk.read, rate, colors),
            stat(t!(perf::label::write_speed), &disk.write, rate, colors),
        ];
        let mut facts = vec![
            fact(
                t!(perf::label::temperature),
                &disk.temperature_c,
                |t| format!("{t:.0}°C"),
                colors,
            ),
            fact(
                t!(perf::label::capacity),
                &disk.capacity,
                |v| format::bytes(*v),
                colors,
            ),
            fact(
                t!(perf::label::formatted),
                &disk.formatted,
                |v| format::bytes(*v),
                colors,
            ),
            fact(t!(perf::label::system_disk), &disk.system_disk, yes, colors),
            fact(t!(perf::label::page_file), &disk.page_file, yes, colors),
            fact(t!(perf::label::kind), &disk.kind, |v| v.to_string(), colors),
        ];
        if disk.asleep {
            facts.push(fact(
                t!(perf::label::status),
                &Reading::Value(t!(perf::value::asleep)),
                |v| (*v).to_owned(),
                colors,
            ));
        }
        for volume in &disk.volumes {
            facts.push(fact(
                t!(perf::label::free_space),
                &Reading::Value(space_text(volume)),
                String::clone,
                colors,
            ));
        }
        let panel = self
            .panel(
                t!(perf::device::disk),
                disk.model.to_string().into(),
                colors,
                cx,
            )
            .child(self.caption(t!(perf::label::active_time), "100%".to_owned(), colors))
            .child(div().h(px(self.graph_height(0.75))).child(first))
            .child(self.caption(t!(perf::chart::transfer_rate), String::new(), colors))
            .child(div().h(px(self.graph_height(0.45))).child(second))
            .child(self.axis(colors))
            .child(numbers(stats));
        (panel, specs(facts, t!(perf::width::specs_column)))
    }

    /// 可以看的裝置：(名稱, 哪一個)。
    /// 磁碟卡片：每個代號一列剩餘空間加長條，再一行溫度。
    pub(super) fn disk_space(&self, number: u32, color: Hsla, colors: Palette) -> Div {
        let mut rows = div()
            .px(px(10.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .text_size(px(11.))
            .line_height(px(15.))
            .text_color(colors.muted);
        let Some(disk) = self
            .snapshot
            .perf
            .disks
            .iter()
            .find(|d| d.disk_number == number)
        else {
            return rows;
        };
        if disk.asleep {
            rows = rows.child(line(t!(perf::value::asleep)));
        }
        for volume in &disk.volumes {
            let used = 1. - volume.free as f32 / volume.total.max(1) as f32;
            rows = rows.child(line(space_text(volume)));
            if volume.locked {
                continue;
            }
            rows = rows.child(
                div()
                    .h(px(3.))
                    .w_full()
                    .rounded(px(2.))
                    .bg(colors.border)
                    .child(
                        div()
                            .h_full()
                            .w(relative(used.clamp(0., 1.)))
                            .rounded(px(2.))
                            .bg(color),
                    ),
            );
        }
        rows.pb(px(3.))
    }
}
