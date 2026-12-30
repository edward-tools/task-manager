//! 效能頁的 24 小時／7 天／30 天：讀跨日紀錄（背景讀），沒紀錄的時段留空白。

use std::rc::Rc;

use gpui_kit::TestSupportExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::daylog::{MINUTE_MS, Minute, Program};
use tm_core::format;
use tm_core::history::Busy;
use tm_core::reading::DASH;
use tm_core::timeline::{Blank, Range, Timeline, live_record};

use super::performance::{Device, busy_rows};
use super::{Main, Page, now_ms};
use crate::theme::{self, Palette, SMALL};
use crate::ui::chart::{ChartSpec, Curve, Series, chart, nice_max};
use crate::ui::{line, segment};

/// 舊版的紀錄沒有這一項。
const NOT_RECORDED: &str = "當時沒記";
/// 看著長範圍時多久重讀一次。
const RELOAD_MS: u64 = MINUTE_MS;

#[derive(Default)]
pub struct LongState {
    /// （範圍, 讀的時刻, 時間軸）。
    pub data: Option<(Range, u64, Rc<Timeline>)>,
    loading: Option<Range>,
    /// 上次什麼時候去讀哪個範圍（讀失敗也算，才不會每秒重試）。
    pub(super) tried: Option<(Range, u64)>,
    generation: u64,
    pub error: Option<SharedString>,
}

pub(super) fn when(at_ms: u64) -> String {
    tm_win::window::local_time(at_ms).unwrap_or_else(|| "—".to_owned())
}

/// 一條線：名稱、顏色、要不要塗滿、從紀錄讀哪個數字。
type Line = (&'static str, Hsla, bool, fn(&Minute) -> Option<f64>);
/// 匯出表裡數值的寫法。
type Unit = fn(f64) -> String;

fn gib(m: &Minute) -> Option<f64> {
    m.memory_in_use_bytes.map(|v| v / format::GIB)
}

fn percent_text(value: f32) -> String {
    format!("{value:.0}%")
}

fn rate_text(value: f32) -> String {
    format!("{}/秒", format::bytes(value.max(0.) as u64))
}

fn bit_text(value: f32) -> String {
    format::network_rate(f64::from(value))
}

fn gib_text(value: f32) -> String {
    format!("{value:.1} GB")
}

impl Main {
    /// 需要的話在背景讀紀錄；畫面不等。
    pub(super) fn load_long(&mut self, force: bool, cx: &mut Context<Self>) {
        let range = self.perf.range;
        if !range.is_stored() || self.long.loading == Some(range) {
            return;
        }
        // 停住畫面時只讀到停住那一刻。
        let now = self
            .still
            .as_ref()
            .and_then(|h| h.latest())
            .map_or_else(now_ms, |p| p.at_ms);
        // 時鐘往回調（now 比上次早）要重讀，不能一直當成剛讀過。
        let fresh = self.long.tried.is_some_and(|(r, at)| {
            r == range && now.checked_sub(at).is_some_and(|ago| ago < RELOAD_MS)
        });
        if fresh && !force {
            return;
        }
        // 別的視窗記的提醒也跟著讀進來。
        self.load_past_alerts();
        self.long.loading = Some(range);
        self.long.tried = Some((range, now));
        self.long.generation += 1;
        let generation = self.long.generation;
        let folder = self.history_dir.clone();
        let live = self.shown_history().clone();
        let real = self.real_data;
        // 正在暫停的這一段還沒寫進檔案。
        let pausing = self.companion.paused_from();
        let read = cx.background_executor().spawn(async move {
            let mut timeline = Timeline::load(folder.as_deref(), &live, range, now)?;
            timeline.pausing(pausing, now);
            if real {
                timeline.apply_power(tm_win::power_log::read());
            }
            Ok::<_, String>(timeline)
        });
        cx.spawn(async move |this, cx| {
            let loaded = read.await;
            let _ = this.update(cx, |main, cx| {
                // 期間又換了範圍就丟掉。
                if main.long.generation != generation {
                    return;
                }
                main.long.loading = None;
                match loaded {
                    Ok(timeline) => {
                        main.long.error = None;
                        main.long.data = Some((range, now, Rc::new(timeline)));
                    }
                    Err(why) => main.long.error = Some(why.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 暫停或恢復了：讀過的、正在讀的長圖都沒有這一段，要重讀。
    pub(super) fn reload_long(&mut self, cx: &mut Context<Self>) {
        self.long.tried = None;
        self.long.loading = None;
        self.long.generation += 1;
        if self.page == Page::Performance {
            self.load_long(true, cx);
        }
    }

    /// 長範圍圖上那一刻的空白是什麼原因（還沒讀好是 `None`）。
    pub fn long_blank(&self, at_ms: u64) -> Option<Blank> {
        self.long.data.as_ref()?.2.blank_at(at_ms)
    }

    pub(super) fn set_range(&mut self, range: Range, cx: &mut Context<Self>) {
        if self.perf.range != range {
            self.perf.picked = None;
        }
        self.perf.range = range;
        self.perf.hover = None;
        self.long.error = None;
        if range.is_stored() {
            self.load_long(true, cx);
        }
        cx.notify();
    }

    /// 長範圍的大圖與點住那一刻的內容。
    pub(super) fn long_panel(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let range = self.perf.range;
        let total_gb = (self.snapshot.hardware.memory_total as f64 / format::GIB) as f32;
        type Format = fn(f32) -> String;
        let (title, note, lines, max, unit): (_, &str, Vec<Line>, Option<f32>, Format) =
            match self.perf.device {
                Device::Cpu => (
                    "CPU",
                    "整體使用率 %",
                    vec![("使用率", colors.cpu, true, |m| m.cpu_percent)],
                    Some(100.),
                    percent_text,
                ),
                Device::Memory => (
                    "記憶體",
                    "使用中",
                    vec![("使用中", colors.memory, true, gib)],
                    Some(total_gb),
                    gib_text,
                ),
                Device::Disk(_) => (
                    "磁碟",
                    "所有磁碟合計的讀寫速度（紀錄沒有分顆）",
                    vec![
                        ("讀取", colors.disk, true, |m| {
                            m.disk_read_bytes_per_second
                        }),
                        ("寫入", colors.memory, false, |m| {
                            m.disk_write_bytes_per_second
                        }),
                    ],
                    None,
                    rate_text,
                ),
                Device::Network(_) => (
                    "網路",
                    "所有介面卡合計（紀錄沒有分張）",
                    vec![
                        ("接收", colors.network, true, |m| {
                            m.network_receive_bits_per_second
                        }),
                        ("傳送", colors.disk, false, |m| {
                            m.network_send_bits_per_second
                        }),
                    ],
                    None,
                    bit_text,
                ),
                Device::Gpu(_) => (
                    "GPU",
                    "最忙的那張 GPU 的使用率 %（紀錄沒有分張）",
                    vec![("使用率", colors.gpu, true, |m| m.gpu_percent)],
                    Some(100.),
                    percent_text,
                ),
                Device::Battery => (
                    "電池",
                    "跨日紀錄沒有記電池；請看 60 秒或 30 分鐘。",
                    Vec::new(),
                    Some(100.),
                    percent_text,
                ),
                Device::Npu(_) => (
                    "NPU",
                    "跨日紀錄沒有記 NPU；請看 60 秒或 30 分鐘。",
                    Vec::new(),
                    Some(100.),
                    percent_text,
                ),
            };
        let panel = self.panel(title, format!("過去 {}", range.label()).into(), colors, cx);
        if lines.is_empty() {
            return panel;
        }
        let message = |id: &'static str, text: String| {
            div()
                .id(id)
                .test_support()
                .py(px(24.))
                .text_color(colors.muted)
                .child(text)
        };
        if let Some(error) = &self.long.error {
            return panel.child(message("long-error", error.to_string()));
        }
        let Some((_, _, timeline)) = self.long.data.as_ref().filter(|d| d.0 == range) else {
            return panel.child(message("long-loading", "讀取紀錄中…".into()));
        };
        let panel = panel.when(timeline.warning.is_some(), |panel| {
            panel.child(
                div()
                    .id("long-warning")
                    .test_support()
                    .text_size(px(SMALL))
                    .text_color(colors.warning)
                    .child("有一部分舊紀錄壞掉了、讀不出來；其他紀錄照常顯示。"),
            )
        });
        let Some(first) = timeline.first_ms else {
            return panel.child(message(
                "long-none",
                "還沒有跨日紀錄。程式開著時每分鐘記一筆、保留 30 天，從現在開始記。".into(),
            ));
        };
        let since = format!("紀錄從 {} 開始", when(first));
        if timeline.is_empty() {
            return panel.child(message(
                "long-empty",
                format!("這段時間沒有紀錄（{since}）。"),
            ));
        }
        let series: Vec<Series> = lines
            .iter()
            .map(|&(label, color, fill, read)| {
                let points = timeline.series(read);
                Series {
                    label: label.into(),
                    color,
                    fill,
                    curve: Rc::new(
                        Curve::new(points).with_tolerance(timeline.slot_ms as f32 / 2000.),
                    ),
                }
            })
            .collect();
        let max = max.unwrap_or_else(|| {
            let top = series.iter().map(|s| s.curve.peak).fold(0f32, f32::max);
            nice_max(top, 100_000.)
        });
        // 線、游標、點擊都用時間軸自己的起訖。
        let now = timeline.to_ms;
        let span = timeline.span_ms() as f32 / 1000.;
        let slot = 0;
        let area = self.perf.area(slot, false);
        let age = |at: u64| timeline.to_ms.saturating_sub(at) as f32 / 1000.;
        let shades = timeline
            .asleep
            .iter()
            .map(|&(from, to)| (age(from), age(to)))
            .collect();
        let hovered = self.perf.hover.filter(|h| h.0 == slot);
        let blank_note = hovered
            .and_then(|h| timeline.blank_at(timeline.at_age(h.1)))
            .map(|blank| blank.label());
        let spec = ChartSpec {
            series,
            max,
            span,
            format: unit,
            phase: 0.,
            grid: true,
            hover: self.perf.hover.filter(|h| h.0 == slot).map(|h| h.1),
            marker: self
                .perf
                .picked
                .map(|at| now.saturating_sub(at) as f32 / 1000.),
            clock: Some(now),
            shades,
            note: blank_note,
            events: self.alert_marks(now, span),
        };
        let down = area.clone();
        let moved = area.clone();
        let pointed = timeline.clone();
        let graph = chart(("chart", slot), spec, &area, colors)
            .test_support()
            .on_mouse_move(cx.listener(move |m, event: &MouseMoveEvent, _, cx| {
                m.perf.hover = Some((slot, moved.age_at(event.position.x, span)));
                cx.notify();
            }))
            .on_hover(cx.listener(move |m, inside: &bool, _, cx| {
                if !inside && m.perf.hover.is_some_and(|h| h.0 == slot) {
                    m.perf.hover = None;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |m, event: &ClickEvent, _, cx| {
                let age = down.age_at(event.position().x, span);
                m.perf.picked = Some(pointed.at_age(age));
                cx.notify();
            }));
        let picked = self.perf.picked.and_then(|at| {
            let (start, record) = timeline.slot_at(at)?;
            let why = timeline.blank_at(at);
            Some(self.picked_slot(start, timeline.slot_end(start), record, why, colors, cx))
        });
        panel
            .child(self.caption(note, unit(max), colors))
            .child(div().h(px(self.graph_height(1.))).child(graph))
            .child(self.caption(
                &format!("{}（點一下看那一刻）", when(timeline.from_ms)),
                "現在".to_owned(),
                colors,
            ))
            .child(
                div()
                    .id("long-since")
                    .test_support()
                    .text_size(px(SMALL))
                    .text_color(colors.muted)
                    .child(format!("{since}；淡色底是電腦睡眠；空白處停上去看原因。")),
            )
            .children(picked)
    }

    fn picked_slot(
        &self,
        start: u64,
        end: u64,
        record: Option<&Minute>,
        why: Option<Blank>,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(format!(
                "{}～{}",
                when(start),
                when(end)
            )))
            .child(self.picked_buttons(record.is_some(), colors, cx));
        let frame = div()
            .id("picked")
            .test_support()
            .mt(px(6.))
            .p(px(12.))
            .rounded(px(theme::CARD_RADIUS))
            .border_1()
            .border_color(colors.warning)
            .bg(colors.card)
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(header);
        let Some(record) = record else {
            return frame
                .child(div().id("picked-no-data").test_support().child(match why {
                    Some(Blank::Asleep) => "那段時間電腦睡眠。",
                    Some(Blank::Off) => "那段時間電腦關機。",
                    Some(Blank::Paused) => "那段時間暫停紀錄。",
                    Some(Blank::Closed) => "那段時間 TM 沒有開著。",
                    _ => "那段時間沒有紀錄。",
                }))
                .into_any_element();
        };
        let text = |v: Option<f64>, unit: fn(f32) -> String| {
            v.map_or_else(|| "—".to_owned(), |v| unit(v as f32))
        };
        let values = format!(
            "CPU {}　記憶體 {}　磁碟讀 {} 寫 {}　網路收 {} 送 {}　GPU {}",
            text(record.cpu_percent, percent_text),
            text(gib(record), gib_text),
            text(record.disk_read_bytes_per_second, rate_text),
            text(record.disk_write_bytes_per_second, rate_text),
            text(record.network_receive_bits_per_second, bit_text),
            text(record.network_send_bits_per_second, bit_text),
            text(record.gpu_percent, percent_text),
        );
        type Value = fn(f64) -> String;
        let column = |title: &'static str, list: Option<&[Program]>, value: Value, none: &str| {
            let mut column = div().flex_1().min_w(px(220.)).child(
                div()
                    .text_color(colors.muted)
                    .text_size(px(SMALL))
                    .child(title),
            );
            let Some(list) = list.filter(|l| !l.is_empty()) else {
                let text = if list.is_some() { none } else { NOT_RECORDED };
                return column.child(
                    div()
                        .id("picked-none")
                        .test_support()
                        .child(text.to_owned()),
                );
            };
            for program in list {
                column = column.child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(line(program.name.clone()).flex_1())
                        .child(value(program.value)),
                );
            }
            column
        };
        let columns = match self.perf.device {
            Device::Disk(_) => vec![column(
                "讀寫最多的程式（所有磁碟）",
                record.top_disk.as_deref(),
                format::disk_rate,
                "那段時間沒有程式在讀寫磁碟。",
            )],
            Device::Network(_) => vec![column(
                "收送最多的程式（所有介面卡）",
                record.top_network.as_deref(),
                format::network_rate,
                "那段時間沒有程式在用網路。",
            )],
            Device::Gpu(_) => vec![column(
                "GPU 最忙的程式",
                record.top_gpu.as_deref(),
                format::percent,
                "那段時間沒有程式在用 GPU。",
            )],
            _ => vec![
                column(
                    "CPU 最高的程式",
                    Some(&record.top_cpu),
                    format::percent,
                    DASH,
                ),
                column(
                    "記憶體最多的程式",
                    Some(&record.top_memory),
                    format::megabytes,
                    DASH,
                ),
            ],
        };
        let minutes = record.duration_ms().div_ceil(MINUTE_MS);
        frame
            .child(div().child(values))
            .child(
                div()
                    .text_size(px(SMALL))
                    .text_color(colors.muted)
                    .child(format!(
                        "這一段有約 {minutes} 分鐘的紀錄，數值是平均；程式沒進前幾名的時段算 0。"
                    )),
            )
            .child(div().flex().flex_wrap().gap(px(24.)).children(columns))
            .into_any_element()
    }

    /// 點住那一刻右上角的「匯出」「清除」。
    /// `export`：點住的地方有紀錄才給匯出。
    pub(super) fn picked_buttons(
        &self,
        export: bool,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .gap(px(6.))
            .children(export.then(|| {
                segment("export-picked", "匯出", false, colors)
                    .test_support()
                    .on_click(cx.listener(|m, _, w, cx| m.export_picked(w, cx)))
            }))
            .child(
                segment("unpick", "清除", false, colors)
                    .test_support()
                    .on_click(cx.listener(|m, _, _, cx| {
                        m.perf.picked = None;
                        cx.notify();
                    })),
            )
    }

    /// 點住的那一段：（起, 迄, 那一段的彙整）。30 分鐘裡是那一刻。
    fn picked_record(&self) -> Option<(u64, u64, Minute)> {
        let picked = self.perf.picked?;
        if self.perf.range.is_stored() {
            let timeline = &self
                .long
                .data
                .as_ref()
                .filter(|d| d.0 == self.perf.range)?
                .2;
            let (start, record) = timeline.slot_at(picked)?;
            return Some((start, timeline.slot_end(start), record?.clone()));
        }
        let point = self.shown_history().at(picked)?;
        Some((point.at_ms, point.at_ms, live_record(point)))
    }

    /// 匯出點住那一段的 CSV 內容：（表頭, 各列）。
    pub fn picked_table(&self) -> Option<(Vec<String>, Vec<Vec<String>>)> {
        let (start, end, record) = self.picked_record()?;
        let header = ["開始時間", "結束時間", "項目", "程式", "數值"]
            .map(str::to_owned)
            .to_vec();
        // 30 分鐘圖點的是某一秒，同一分鐘裡的兩點要分得出來。
        let point = (!self.perf.range.is_stored())
            .then(|| self.shown_history().at(start))
            .flatten();
        let stamp = |at| match point {
            Some(_) => tm_win::window::local_time_seconds(at).unwrap_or_else(|| "—".to_owned()),
            None => when(at),
        };
        let (from, to) = (stamp(start), stamp(end));
        let mut rows = Vec::new();
        let mut add = |item: &str, program: &str, value: String| {
            rows.push(vec![
                from.clone(),
                to.clone(),
                item.to_owned(),
                program.to_owned(),
                value,
            ]);
        };
        let whole: [(&str, Option<f64>, Unit); 7] = [
            ("CPU", record.cpu_percent, format::percent),
            ("記憶體", record.memory_in_use_bytes, format::megabytes),
            (
                "磁碟讀取",
                record.disk_read_bytes_per_second,
                format::disk_rate,
            ),
            (
                "磁碟寫入",
                record.disk_write_bytes_per_second,
                format::disk_rate,
            ),
            (
                "網路接收",
                record.network_receive_bits_per_second,
                format::network_rate,
            ),
            (
                "網路傳送",
                record.network_send_bits_per_second,
                format::network_rate,
            ),
            ("GPU", record.gpu_percent, format::percent),
        ];
        for (item, value, unit) in whole {
            add(
                item,
                "整台電腦",
                value.map_or_else(|| DASH.to_owned(), unit),
            );
        }
        let missing = if self.perf.range.is_stored() {
            NOT_RECORDED
        } else {
            "讀不到"
        };
        let lists: [(&str, Option<&Vec<Program>>, Unit); 5] = [
            ("CPU", Some(&record.top_cpu), format::percent),
            ("記憶體", Some(&record.top_memory), format::megabytes),
            ("磁碟讀寫", record.top_disk.as_ref(), format::disk_rate),
            (
                "網路收送",
                record.top_network.as_ref(),
                format::network_rate,
            ),
            ("GPU", record.top_gpu.as_ref(), format::percent),
        ];
        let Some(point) = point else {
            for (item, list, unit) in lists {
                match list {
                    Some(list) => {
                        for program in list {
                            add(item, &program.name, unit(program.value));
                        }
                    }
                    None => add(item, missing, DASH.to_owned()),
                }
            }
            return Some((header, rows));
        };
        // 30 分鐘圖：跟畫面列的是同一份。
        let lists: [(&str, Option<&[Busy]>, Unit); 5] = [
            ("CPU", Some(&point.busy_cpu), format::percent),
            ("記憶體", Some(&point.busy_memory), format::megabytes),
            ("磁碟讀寫", point.busy_disk.as_deref(), format::disk_rate),
            (
                "網路收送",
                point.busy_network.as_deref(),
                format::network_rate,
            ),
            ("GPU", point.busy_gpu.as_deref(), format::percent),
        ];
        for (item, list, unit) in lists {
            match list {
                Some(list) => {
                    for (program, value) in busy_rows(list, unit) {
                        add(item, &program, value);
                    }
                }
                None => add(item, missing, DASH.to_owned()),
            }
        }
        Some((header, rows))
    }

    fn export_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((header, rows)) = self.picked_table() {
            self.save_csv("歷史紀錄", header, rows, window, cx);
        }
    }
}
