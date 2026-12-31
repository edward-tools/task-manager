//! 效能頁：處理器面板。

use super::*;

impl Main {
    pub(super) fn cpu_panel(&self, colors: Palette, cx: &mut Context<Self>) -> (Div, Div) {
        let cpu = &self.snapshot.perf.cpu;
        let hw = &self.snapshot.hardware;
        let logical = self.perf.logical;
        let count = hw.logical as usize;
        let columns = grid_columns(count);
        let rows = count.div_ceil(columns).max(1) as f32;
        // 格子的高度：平常照視窗高度算；小視窗照扣掉裝置卡片後剩下的高度縮，一次看得到全部。
        let gaps = (rows - 1.) * CELL_GAP;
        let visible_cards = self.visible_devices();
        let cards = visible_cards.len().max(1);
        let card_rows = cards.div_ceil(card_columns(self.perf.width).min(cards));
        // 磁碟卡片多了剩餘空間和溫度，那一列比較高。
        let disk_extra = self
            .snapshot
            .perf
            .disks
            .iter()
            .filter(|d| {
                visible_cards
                    .iter()
                    .any(|c| c.1 == Device::Disk(d.disk_number))
            })
            .map(|d| {
                let bars: f32 = d
                    .volumes
                    .iter()
                    .map(|v| if v.locked { 17. } else { 22. })
                    .sum();
                let rows = 3. + bars + if d.asleep { 17. } else { 0. };
                if self.perf.height < TOP_HEIGHT && !self.settings.hide_graphs {
                    (rows - 30.).max(0.)
                } else {
                    rows
                }
            })
            .fold(0., f32::max);
        let visible = (self.perf.height
            - ABOVE_GRID
            - CARD_ROW * card_rows as f32
            - disk_extra
            - BELOW_GRID
            - gaps)
            / rows;
        let usual = ((self.perf.height - AROUND_GRID - gaps) / rows).max(CELL_MIN);
        let scrolls = visible < CELL_FLOOR;
        let cell = if scrolls { usual } else { usual.min(visible) };
        let mut panel = self.panel("CPU", hw.cpu_name.to_string().into(), colors, cx);
        let numa = self.perf.numa;
        let note = if numa {
            t!(perf::chart::numa_usage).to_owned()
        } else if logical {
            t!(perf::chart::logical_usage(count, scrolls))
        } else {
            t!(perf::chart::usage_percent).to_owned()
        };
        panel = panel.child(self.caption(&note, "100%".to_owned(), colors));
        // 小格之間要分得開。
        let cell_box = |id: ElementId| {
            div()
                .id(id)
                .rounded(px(theme::CHIP_RADIUS))
                .border_1()
                .border_color(colors.border)
                .overflow_hidden()
        };
        if numa {
            let mut nodes = hw.numa_nodes.clone();
            nodes.sort_unstable();
            nodes.dedup();
            let columns = grid_columns(nodes.len());
            let mut grid = div().grid().grid_cols(columns as u16).gap(px(CELL_GAP));
            for (slot, node) in nodes.into_iter().enumerate() {
                let lines = vec![Line::new(
                    t!(perf::label::usage),
                    colors.cpu,
                    true,
                    Metric::Node(node),
                )];
                let graph = self.graph(slot, lines, Some(100.), percent_text, colors, cx);
                grid = grid.child(
                    cell_box(("node", usize::from(node)).into())
                        .test_support()
                        .h(px(self.graph_height(1.)))
                        .tooltip(tip(t!(perf::value::node(node))))
                        .child(graph),
                );
            }
            panel = panel.child(grid);
        } else if logical {
            // 有幾顆畫幾格。
            let mut grid = div().grid().grid_cols(columns as u16).gap(px(CELL_GAP));
            for i in 0..count {
                let lines = vec![Line::new(
                    t!(perf::label::usage),
                    colors.cpu,
                    true,
                    Metric::Logical(i),
                )];
                let now = cpu.logical.get().and_then(|l| l.get(i).copied().flatten());
                let parked = cpu.parked.get().and_then(|p| p.get(i).copied().flatten());
                let mut name = now.map_or_else(
                    || format!("CPU {i}"),
                    |v| format!("CPU {i}{}{}", t!(perf::gap), percent_text(v)),
                );
                if parked == Some(true) {
                    name.push_str(t!(perf::gap));
                    name.push_str(t!(perf::value::parked));
                }
                match cpu.core_ghz.get(i) {
                    Some(Some(ghz)) => name.push_str(&format!("{}{ghz:.2} GHz", t!(perf::gap))),
                    Some(None) => name.push_str(&format!("{}{DASH} GHz", t!(perf::gap))),
                    None => {}
                }
                let graph = self.graph(i, lines, Some(100.), percent_text, colors, cx);
                grid = grid.child(
                    cell_box(("core", i).into())
                        .test_support()
                        .h(px(cell))
                        .tooltip(tip(name))
                        .child(graph),
                );
            }
            panel = panel.child(grid);
        } else {
            let mut lines = vec![Line::new(
                t!(perf::label::usage),
                colors.cpu,
                true,
                Metric::Cpu,
            )];
            if self.perf.kernel {
                lines.push(Line::new(
                    t!(perf::label::kernel_time),
                    colors.memory,
                    true,
                    Metric::Kernel,
                ));
            }
            panel = panel.child(div().h(px(self.graph_height(1.))).child(self.graph(
                0,
                lines,
                Some(100.),
                percent_text,
                colors,
                cx,
            )));
            // 有瓦數的電腦多一條功耗曲線。
            if cpu.package_watts.get().is_some() && self.perf.height >= COMPACT_HEIGHT {
                let lines = vec![Line::new(
                    t!(perf::label::package_power),
                    colors.network,
                    true,
                    Metric::Watts,
                )];
                let peak = self
                    .perf
                    .curve(
                        self.shown_history(),
                        Metric::Watts,
                        self.perf.span_ms(),
                        &self.snapshot.hardware.numa_nodes,
                    )
                    .peak;
                let top = nice_max(peak, 20.);
                panel = panel
                    .child(
                        div()
                            .id("watts-caption")
                            .tooltip(tip(t!(perf::hint::power)))
                            .child(self.caption(
                                t!(perf::label::package_power),
                                watts_text(top),
                                colors,
                            )),
                    )
                    .child(div().h(px(self.graph_height(0.45))).child(self.graph(
                        1,
                        lines,
                        Some(top),
                        watts_text,
                        colors,
                        cx,
                    )));
            }
        }
        let yes = |v: &bool| {
            if *v {
                t!(perf::value::enabled)
            } else {
                t!(perf::value::disabled)
            }
            .to_owned()
        };
        let watts = cpu.package_watts.get().is_some();
        let stats = vec![
            stat(
                t!(perf::label::usage),
                &cpu.total,
                |v| percent_text(*v),
                colors,
            ),
            stat(
                t!(perf::label::speed),
                &cpu.speed_ghz,
                |v| format!("{v:.2} GHz"),
                colors,
            ),
            stat_hint(
                t!(perf::label::power),
                &cpu.package_watts,
                |v| watts_text(*v),
                Some(t!(perf::hint::power)),
                colors,
            ),
            stat(
                t!(perf::label::processes),
                &cpu.processes,
                |v| format::grouped((*v).into()),
                colors,
            ),
            stat(
                t!(perf::label::threads),
                &cpu.threads,
                |v| format::grouped((*v).into()),
                colors,
            ),
            stat(
                t!(perf::label::handles),
                &cpu.handles,
                |v| format::grouped((*v).into()),
                colors,
            ),
            stat(
                t!(perf::label::uptime),
                &cpu.uptime_seconds,
                |v| format::uptime(*v),
                colors,
            ),
        ];
        let mut facts = vec![
            fact_hint(
                t!(perf::label::performance_limit),
                &cpu.performance_limit,
                |v| percent_text(*v),
                Some(t!(perf::hint::performance_limit)),
                colors,
            ),
            fact(
                t!(perf::label::base_speed),
                &hw.base_ghz,
                |v| format!("{v:.2} GHz"),
                colors,
            ),
            fact(
                t!(perf::label::sockets),
                &hw.sockets,
                u32::to_string,
                colors,
            ),
            fact(t!(perf::label::cores), &hw.cores, u32::to_string, colors),
            fact(
                t!(perf::label::logical_processors),
                &Reading::Value(hw.logical),
                u32::to_string,
                colors,
            ),
            fact(
                t!(perf::label::virtualization),
                &hw.virtualization,
                yes,
                colors,
            ),
            fact(t!(perf::label::hyper_v), &hw.hyper_v, yes, colors),
            fact(
                t!(perf::label::parked_cores),
                &cpu.parked,
                |v| v.iter().filter(|p| **p == Some(true)).count().to_string(),
                colors,
            ),
        ];
        if hw.virtual_machine == Reading::Value(true) {
            let is = |v: &bool| {
                if *v {
                    t!(perf::value::yes)
                } else {
                    t!(perf::value::no)
                }
                .to_owned()
            };
            facts.push(fact(
                t!(perf::label::virtual_machine),
                &hw.virtual_machine,
                is,
                colors,
            ));
            facts.push(fact(
                t!(perf::label::virtual_processors),
                &hw.virtual_processors,
                u32::to_string,
                colors,
            ));
        }
        facts.extend([
            fact(
                t!(perf::label::l1_cache),
                &hw.l1_bytes,
                |v| format::bytes(*v),
                colors,
            ),
            fact(
                t!(perf::label::l2_cache),
                &hw.l2_bytes,
                |v| format::bytes(*v),
                colors,
            ),
            fact(
                t!(perf::label::l3_cache),
                &hw.l3_bytes,
                |v| format::bytes(*v),
                colors,
            ),
        ]);
        // 第一份取樣還沒有速率，不急著下結論。
        let no_watts = (!watts && self.samples > 1).then(|| {
            div()
                .id("no-watts")
                .test_support()
                .text_size(px(SMALL))
                .text_color(colors.muted)
                .child(t!(perf::chart::no_power))
        });
        let panel = panel
            .child(self.axis(colors))
            .child(numbers(stats))
            .children(no_watts);
        (panel, specs(facts, t!(perf::width::specs_column)))
    }
}
