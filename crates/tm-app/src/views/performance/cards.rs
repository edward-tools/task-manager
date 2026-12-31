//! 效能頁：左側裝置小卡片：有哪些、順序、藏起來與選單。

use super::*;

impl Main {
    /// 上方的一張裝置小卡片：名稱、數值、一行補充、小曲線。
    #[allow(clippy::too_many_arguments)]
    pub(super) fn device_card(
        &self,
        index: usize,
        device: Device,
        title: SharedString,
        value: String,
        detail: String,
        metric: Metric,
        color: Hsla,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> (Device, AnyElement) {
        let nodes = &self.snapshot.hardware.numa_nodes;
        let curve = self.perf.curve(self.shown_history(), metric, 60_000, nodes);
        let send = match device {
            Device::Network(i) => Some(Series {
                label: t!(perf::label::send).into(),
                color: colors.disk,
                fill: false,
                curve: self
                    .perf
                    .curve(self.shown_history(), Metric::NetSend(i), 60_000, nodes),
            }),
            _ => None,
        };
        let max = match device {
            Device::Network(_) => {
                let peak = send.as_ref().map_or(0., |s| s.curve.peak).max(curve.peak);
                nice_max(peak, 100_000.)
            }
            Device::Memory => (self.snapshot.hardware.memory_total as f64 / format::GIB) as f32,
            _ => 100.,
        };
        let mut series = vec![Series {
            label: title.clone(),
            color,
            fill: true,
            curve,
        }];
        series.extend(send);
        let spec = ChartSpec {
            series,
            max,
            span: 60.,
            format: percent_text,
            phase: 0.,
            grid: false,
            hover: None,
            marker: None,
            selected: None,
            clock: None,
            shades: Vec::new(),
            note: None,
            events: Vec::new(),
            marks: Default::default(),
        };
        let picked = self.perf.device == device;
        // 矮視窗的磁碟卡片用剩餘空間取代小圖，卡片才不會把下面擠出畫面。
        let short = self.perf.height < TOP_HEIGHT && matches!(device, Device::Disk(_));
        // 磁碟溫度；讀不到是「—」。
        let temperature = match device {
            Device::Disk(number) => self
                .snapshot
                .perf
                .disks
                .iter()
                .find(|d| d.disk_number == number)
                .map(|d| d.temperature_c.text(|t| format!("{t:.0}°C"))),
            _ => None,
        };
        let small = |text: String| {
            div()
                .flex_shrink_0()
                .text_size(px(11.5))
                .text_color(colors.muted)
                .child(text)
        };
        let with_picture = !self.settings.hide_graphs && !short;
        // 小圖左邊放溫度，卡片不用多長一行，標題也不會被擠掉。
        let picture = with_picture.then(|| {
            div()
                .flex()
                .items_end()
                .gap(px(6.))
                .w_full()
                .h(px(28.))
                .mt(px(2.))
                .children(temperature.clone().map(|t| small(t).pl(px(10.)).pb(px(2.))))
                .child(div().flex_1().min_w_0().h_full().child(chart(
                    ("mini", index),
                    spec,
                    &self.perf.area(index, true),
                    colors,
                )))
        });
        let card = div()
            .id(("device", index))
            .test_support()
            .min_w_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(theme::CARD_RADIUS))
            // 選到的那張用裝置的顏色框起來；框粗一點，內距少一點，內容不會跳。
            .when(picked, |this| this.border_2().border_color(color))
            .when(!picked, |this| {
                this.border_1()
                    .border_color(colors.border)
                    .p(px(1.))
                    .hover(|s| s.bg(colors.hover))
            })
            .bg(colors.card)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .pt(px(7.))
                    .child(line(title).flex_1().text_color(colors.muted))
                    // 沒有小圖時（矮視窗、關掉圖表），磁碟溫度放在數字左邊。
                    .children(temperature.filter(|_| !with_picture).map(small))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(16.))
                            .line_height(px(22.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(value),
                    ),
            )
            // 通常一行；休眠中的顯示卡分兩行。
            .child(
                div()
                    .when(self.settings.hide_graphs, |this| this.pb(px(7.)))
                    .children(detail.split('\n').map(|text| {
                        line(text.to_owned())
                            .px(px(10.))
                            .text_size(px(11.5))
                            .line_height(px(16.))
                            .text_color(colors.muted)
                    })),
            )
            .children(match device {
                Device::Disk(number) => Some(self.disk_space(number, color, colors)),
                _ => None,
            })
            .children(picture)
            .on_click(cx.listener(move |m, _, w, cx| m.run(Command::Device(device), w, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |m, event: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    let items = m.card_menu(device);
                    m.open_menu(event.position, items, w, cx);
                }),
            )
            .into_any_element();
        (device, card)
    }

    /// 上方的裝置小卡片列；放不下就換行，每個裝置都看得到。
    pub(super) fn device_list(&self, width: f32, colors: Palette, cx: &mut Context<Self>) -> Div {
        let perf = &self.snapshot.perf;
        let total = self.snapshot.hardware.memory_total;
        let gb = |v: u64| v as f64 / format::GIB;
        let mut cards = Vec::new();
        cards.push(self.device_card(
            0,
            Device::Cpu,
            "CPU".into(),
            perf.cpu.total.text(|v| percent_text(*v)),
            match perf.cpu.package_watts.get() {
                Some(watts) => format!(
                    "{}{}{}",
                    perf.cpu.speed_ghz.text(|v| format!("{v:.2} GHz")),
                    t!(perf::gap),
                    watts_text(*watts)
                ),
                None => perf.cpu.speed_ghz.text(|v| format!("{v:.2} GHz")),
            },
            Metric::Cpu,
            colors.cpu,
            colors,
            cx,
        ));
        cards.push(
            self.device_card(
                1,
                Device::Memory,
                t!(perf::device::memory).into(),
                perf.memory
                    .in_use
                    .text(|used| format!("{:.0}%", *used as f64 / total.max(1) as f64 * 100.0)),
                perf.memory
                    .in_use
                    .text(|used| format!("{:.1}/{:.1} GB", gb(*used), gb(total))),
                Metric::Memory,
                colors.memory,
                colors,
                cx,
            ),
        );
        for disk in &perf.disks {
            let i = disk.disk_number;
            let rate = |v: &u64| format!("{:.1}", *v as f64 / format::MIB);
            cards.push(self.device_card(
                cards.len(),
                Device::Disk(i),
                disk.name.to_string().into(),
                disk.active.text(|v| percent_text(*v)),
                t!(perf::value::read_write(
                    &disk.read.text(rate),
                    &disk.write.text(rate)
                )),
                Metric::DiskActive(i),
                colors.disk,
                colors,
                cx,
            ));
        }
        for net in &perf.networks {
            let i = net.interface_id;
            // 卡片窄，兩個方向共用一個單位。
            let short = |v: &u64| format!("{:.1}", *v as f64 / 1_000_000.0);
            let (value, detail) = if net.connected {
                let both = sum_known([
                    net.send_bps.map(|v| v as f64),
                    net.receive_bps.map(|v| v as f64),
                ]);
                (
                    both.text(|v| format::network_rate(*v)),
                    format!(
                        "↑{} ↓{} Mbps",
                        net.send_bps.text(short),
                        net.receive_bps.text(short)
                    ),
                )
            } else {
                (DASH.to_owned(), t!(perf::value::not_connected).to_owned())
            };
            cards.push(self.device_card(
                cards.len(),
                Device::Network(i),
                net.name.to_string().into(),
                value,
                detail,
                Metric::NetReceive(i),
                colors.network,
                colors,
                cx,
            ));
        }
        let accelerators = [(&perf.gpus, false), (&perf.npus, true)];
        for (list, npu) in accelerators {
            for unit in list {
                let i = unit.adapter_id;
                let size = |v: &u64| format::bytes(*v);
                let memory = if unit.dedicated_total.get().is_some() {
                    t!(perf::value::video_memory(&unit.dedicated_used.text(size)))
                } else {
                    t!(perf::value::shared_memory(&unit.shared_used.text(size)))
                };
                let detail = card_detail(unit, memory);
                cards.push(self.device_card(
                    cards.len(),
                    if npu { Device::Npu(i) } else { Device::Gpu(i) },
                    unit.name.to_string().into(),
                    unit.utilization.text(|v| percent_text(*v)),
                    detail,
                    Metric::Accelerator(npu, i, AcceleratorMetric::Usage),
                    if npu { colors.npu } else { colors.gpu },
                    colors,
                    cx,
                ));
            }
        }
        if let Some(battery) = &perf.battery {
            let flow = battery.watts.text(|v| card_watts_flow(*v));
            // 卡片窄：時間寫成「剩 2:57」。
            let time = remaining_text(battery, true);
            cards.push(self.device_card(
                cards.len(),
                Device::Battery,
                t!(perf::device::battery).into(),
                battery.percent.text(|v| percent_text(*v)),
                format!("{flow}{}{time}", t!(perf::gap)),
                Metric::BatteryCharge,
                colors.memory,
                colors,
                cx,
            ));
        }
        // 照使用者排的順序放；收起來的不畫。用裝置認卡片，清單少一張也不會錯位。
        let cards: Vec<AnyElement> = self
            .visible_devices()
            .into_iter()
            .filter_map(|(_, device)| {
                let at = cards.iter().position(|card| card.0 == device)?;
                Some(cards.swap_remove(at).1)
            })
            .collect();
        // 放得下幾張就幾欄；裝置少就把一列撐滿。
        let fit = card_columns(width);
        div()
            .flex_shrink_0()
            .grid()
            .grid_cols(fit.min(cards.len()) as u16)
            .gap(px(10.))
            .px(px(16.))
            .pt(px(12.))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|m, event: &MouseDownEvent, w, cx| {
                    let items = m.sidebar_menu();
                    m.open_menu(event.position, items, w, cx);
                }),
            )
            .children(cards)
    }

    pub(super) fn show_hidden_item(&self) -> Option<Item<Command>> {
        (!self.settings.hidden_devices.is_empty())
            .then(|| Item::new(t!(perf::menu::show_hidden), Command::ShowHiddenDevices))
    }

    pub fn devices(&self) -> Vec<(String, Device)> {
        let mut devices = self.natural_devices();
        let order = &self.settings.device_order;
        devices.sort_by_cached_key(|(_, device)| {
            let key = self.device_key(*device);
            order.iter().position(|k| *k == key).unwrap_or(order.len())
        });
        devices
    }

    /// 存進設定的代號：重開機後還認得。
    pub(super) fn device_key(&self, device: Device) -> String {
        let perf = &self.snapshot.perf;
        let named = |list: &[tm_core::AcceleratorSample], id: u64| {
            list.iter()
                .find(|d| d.adapter_id == id)
                .map_or_else(|| id.to_string(), |d| d.name.to_string())
        };
        match device {
            Device::Cpu => "cpu".to_owned(),
            Device::Memory => "memory".to_owned(),
            // 認磁碟本身，不認編號；讀不到（或兩顆一樣）才用編號。
            Device::Disk(number) => perf
                .disks
                .iter()
                .find(|d| d.disk_number == number)
                .and_then(|d| d.id.as_ref())
                .filter(|id| {
                    perf.disks
                        .iter()
                        .filter(|d| d.id.as_ref() == Some(*id))
                        .count()
                        == 1
                })
                .map_or_else(|| format!("disk:{number}"), |id| format!("disk#{id}")),
            Device::Network(id) => format!(
                "net:{}",
                perf.networks
                    .iter()
                    .find(|d| d.interface_id == id)
                    .map_or_else(|| id.to_string(), |d| d.name.to_string())
            ),
            Device::Gpu(id) => format!("gpu:{}", named(&perf.gpus, id)),
            Device::Npu(id) => format!("npu:{}", named(&perf.npus, id)),
            Device::Battery => "battery".to_owned(),
        }
    }

    /// 效能頁上看得到溫度的顯示卡，以及看不看得到磁碟卡片。
    pub(in crate::views) fn shown_hardware(&self) -> (Vec<u64>, bool) {
        // 圖形摘要、蓋住整頁的網路詳細資料：卡片都不在畫面上。
        let table = self.perf.table && self.perf.summary == Summary::Off;
        if self.perf.summary == Summary::Graph || table {
            return (Vec::new(), false);
        }
        let mut shown: Vec<Device> = self.visible_devices().into_iter().map(|d| d.1).collect();
        shown.push(self.perf.device);
        let gpus = shown
            .iter()
            .filter_map(|d| match d {
                Device::Gpu(id) | Device::Npu(id) => Some(*id),
                _ => None,
            })
            .collect();
        // 剛切過來、磁碟清單還沒到時也算看得到，少等一輪。
        let disks = self.snapshot.perf.disks.is_empty()
            || shown.iter().any(|d| matches!(d, Device::Disk(_)));
        (gpus, disks)
    }

    pub(super) fn visible_devices(&self) -> Vec<(String, Device)> {
        let hidden = &self.settings.hidden_devices;
        let mut devices = self.devices();
        let first = devices.first().cloned();
        devices.retain(|(_, device)| !hidden.contains(&self.device_key(*device)));
        // 拔掉裝置後剩下的全被收起來：露出第一張，不留一片空白。
        if devices.is_empty() {
            devices.extend(first);
        }
        devices
    }

    /// 剩下的卡片全被收起來時，下面的大圖跟著露出的那張走。
    pub(in crate::views) fn keep_a_card_shown(&mut self) {
        let hidden = &self.settings.hidden_devices;
        let devices = self.devices();
        if devices
            .iter()
            .all(|d| hidden.contains(&self.device_key(d.1)))
            && let Some(first) = devices.first()
        {
            self.perf.device = first.1;
        }
    }

    pub(in crate::views) fn choose_device(&mut self, device: Device, cx: &mut Context<Self>) {
        self.perf.select(device);
        self.sync_view();
        self.settings.last_device = Some(self.device_key(device));
        self.save(cx);
    }

    /// 開程式後選回上次看的那張；網路、GPU 這類比較晚出現的，出現了再切過去。
    pub(in crate::views) fn restore_device(&mut self) {
        if self.perf.restored || self.snapshot.at_ms == 0 {
            return;
        }
        // 只在剛開啟時切；之後才插上的裝置不要讓大圖自己跳過去。
        let opened = self.perf.opened_ms.unwrap_or(self.snapshot.at_ms);
        if self.snapshot.at_ms.saturating_sub(opened) > RESTORE_MS {
            self.perf.restored = true;
            return;
        }
        let visible = self.visible_devices();
        let last = self.settings.last_device.as_deref();
        if let Some(found) = visible
            .iter()
            .find(|d| last == Some(self.device_key(d.1).as_str()))
        {
            self.perf.select(found.1);
            return;
        }
        // 沒記過、或那張被收起來了就不用等。
        self.perf.restored =
            last.is_none_or(|last| self.settings.hidden_devices.iter().any(|h| h == last));
        // 預設的 CPU 被收起來的話先看第一張。
        if !visible.iter().any(|d| d.1 == self.perf.device)
            && let Some(first) = visible.first()
        {
            self.perf.device = first.1;
        }
    }

    pub(in crate::views) fn hide_device(&mut self, device: Device, cx: &mut Context<Self>) {
        let key = self.device_key(device);
        if self.visible_devices().len() < 2 || self.settings.hidden_devices.contains(&key) {
            return;
        }
        self.settings.hidden_devices.push(key);
        if self.perf.device == device
            && let Some(first) = self.visible_devices().first().map(|d| d.1)
        {
            self.choose_device(first, cx);
        } else {
            self.save(cx);
        }
    }

    pub(in crate::views) fn move_device(
        &mut self,
        device: Device,
        step: isize,
        cx: &mut Context<Self>,
    ) {
        let visible = self.visible_devices();
        let Some(other) = visible
            .iter()
            .position(|d| d.1 == device)
            .and_then(|at| at.checked_add_signed(step))
            .and_then(|at| visible.get(at))
            .map(|d| d.1)
        else {
            return;
        };
        let mut order: Vec<String> = self
            .devices()
            .into_iter()
            .map(|d| self.device_key(d.1))
            .collect();
        let at = |key: String| order.iter().position(|k| *k == key);
        if let (Some(a), Some(b)) = (at(self.device_key(device)), at(self.device_key(other))) {
            order.swap(a, b);
        }
        // 現在沒接著的裝置（例如拔掉的硬碟）也記著它排過。
        for key in &self.settings.device_order {
            if !order.contains(key) {
                order.push(key.clone());
            }
        }
        self.settings.device_order = order;
        self.save(cx);
    }

    pub(super) fn card_menu(&self, device: Device) -> Vec<Item<Command>> {
        let visible = self.visible_devices();
        let at = visible.iter().position(|d| d.1 == device);
        let mut items = vec![
            Item::new(t!(perf::menu::hide), Command::HideDevice(device)).enabled(visible.len() > 1),
            Item::new(t!(perf::menu::move_up), Command::MoveDevice(device, -1))
                .enabled(at.is_some_and(|i| i > 0)),
            Item::new(t!(perf::menu::move_down), Command::MoveDevice(device, 1))
                .enabled(at.is_some_and(|i| i + 1 < visible.len())),
            Item::Separator,
        ];
        items.extend(self.sidebar_menu());
        items
    }

    pub(super) fn natural_devices(&self) -> Vec<(String, Device)> {
        let perf = &self.snapshot.perf;
        let mut devices = vec![
            ("CPU".to_owned(), Device::Cpu),
            (t!(perf::device::memory).to_owned(), Device::Memory),
        ];
        devices.extend(
            perf.disks
                .iter()
                .filter(|d| !self.disk_waiting(d.disk_number))
                .map(|d| (d.name.to_string(), Device::Disk(d.disk_number))),
        );
        devices.extend(
            perf.networks
                .iter()
                .map(|d| (d.name.to_string(), Device::Network(d.interface_id))),
        );
        devices.extend(
            perf.gpus
                .iter()
                .map(|d| (d.name.to_string(), Device::Gpu(d.adapter_id))),
        );
        devices.extend(
            perf.npus
                .iter()
                .map(|d| (d.name.to_string(), Device::Npu(d.adapter_id))),
        );
        if perf.battery.is_some() {
            devices.push((t!(perf::device::battery).to_owned(), Device::Battery));
        }
        devices
    }

    /// 有藏過或排過磁碟時，序號還沒讀到的那張先不畫，免得閃一下或跳位置。
    /// 暫停更新時等不到下一筆，照畫。
    pub(super) fn disk_waiting(&self, number: u32) -> bool {
        let settings = &self.settings;
        settings.speed != UpdateSpeed::Paused
            && settings
                .hidden_devices
                .iter()
                .chain(&settings.device_order)
                .any(|key| key.starts_with("disk"))
            && self
                .perf
                .unnamed
                .get(&number)
                .is_some_and(|since| self.snapshot.at_ms.saturating_sub(*since) < NAME_WAIT_MS)
    }

    pub(super) fn summary_command(&self, view: Summary) -> Command {
        Command::Summary(if self.perf.summary == view {
            Summary::Off
        } else {
            view
        })
    }

    pub(super) fn sidebar_menu(&self) -> Vec<Item<Command>> {
        let label = if self.settings.hide_graphs {
            t!(perf::menu::show_graphs)
        } else {
            t!(perf::menu::hide_graphs)
        };
        let mut items = vec![
            Item::new(label, Command::Graphs),
            Item::new(
                t!(perf::menu::summary_view),
                self.summary_command(Summary::List),
            )
            .checked(self.perf.summary == Summary::List),
        ];
        items.extend(self.show_hidden_item());
        items.extend([
            Item::Separator,
            Item::new(t!(perf::menu::copy), Command::CopyPerformance).keys("Ctrl+C"),
        ]);
        items
    }
}
