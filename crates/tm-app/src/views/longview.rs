//! 效能頁的 24 小時／7 天／30 天：讀跨日紀錄（背景讀），沒紀錄的時段留空白。

use std::rc::Rc;

use gpui_kit::TestSupportExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::daylog::{MINUTE_MS, Minute, Program};
use tm_core::format;
use tm_core::history::Busy;
use tm_core::i18n;
use tm_core::incident::SPAN_MS;
use tm_core::reading::DASH;
use tm_core::t;
use tm_core::timeline::{Blank, Range, Timeline, live_record};

use super::performance::{Device, busy_rows};
use super::{Main, Page, now_ms};
use crate::theme::{self, Palette, SMALL};
use crate::ui::chart::{ChartSpec, Curve, Series, chart, nice_max};
use crate::ui::{line, segment};

/// 看著長範圍時多久重讀一次。
const RELOAD_MS: u64 = MINUTE_MS;

#[derive(Default)]
pub struct LongState {
    /// （範圍, 讀的時刻, 時間軸）。
    pub data: Option<(Range, u64, Rc<Timeline>)>,
    pub(super) loading: Option<Range>,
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
    t!(perf::value::per_second(
        &format::bytes(value.max(0.) as u64)
    ))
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
        let range = self.long_range();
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
        let power = self.power_log;
        // 正在暫停的這一段還沒寫進檔案。
        let pausing = self.companion.paused_from();
        let read = cx.background_executor().spawn(async move {
            let mut timeline = Timeline::load(folder.as_deref(), &live, range, now)?;
            timeline.pausing(pausing, now);
            if real {
                timeline.apply_power(power());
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
                main.long_ready();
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
            self.perf.unpick();
        }
        self.perf.range = range;
        self.perf.hover = None;
        self.long.error = None;
        if range.is_stored() {
            self.load_long(true, cx);
        }
        self.load_events(cx);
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
                    t!(perf::long::cpu_note),
                    vec![(t!(perf::label::usage), colors.cpu, true, |m| m.cpu_percent)],
                    Some(100.),
                    percent_text,
                ),
                Device::Memory => (
                    t!(perf::device::memory),
                    t!(perf::label::in_use),
                    vec![(t!(perf::label::in_use), colors.memory, true, gib)],
                    Some(total_gb),
                    gib_text,
                ),
                Device::Disk(_) => (
                    t!(perf::device::disk),
                    t!(perf::long::disk_note),
                    vec![
                        (t!(perf::label::read), colors.disk, true, |m| {
                            m.disk_read_bytes_per_second
                        }),
                        (t!(perf::label::write), colors.memory, false, |m| {
                            m.disk_write_bytes_per_second
                        }),
                    ],
                    None,
                    rate_text,
                ),
                Device::Network(_) => (
                    t!(perf::device::network),
                    t!(perf::long::network_note),
                    vec![
                        (t!(perf::label::receive), colors.network, true, |m| {
                            m.network_receive_bits_per_second
                        }),
                        (t!(perf::label::send), colors.disk, false, |m| {
                            m.network_send_bits_per_second
                        }),
                    ],
                    None,
                    bit_text,
                ),
                Device::Gpu(_) => (
                    "GPU",
                    t!(perf::long::gpu_note),
                    vec![(t!(perf::label::usage), colors.gpu, true, |m| m.gpu_percent)],
                    Some(100.),
                    percent_text,
                ),
                Device::Battery => (
                    t!(perf::device::battery),
                    t!(perf::long::battery_note),
                    Vec::new(),
                    Some(100.),
                    percent_text,
                ),
                Device::Npu(_) => (
                    "NPU",
                    t!(perf::long::npu_note),
                    Vec::new(),
                    Some(100.),
                    percent_text,
                ),
            };
        let panel = self.panel(
            title,
            t!(perf::long::past(range.label())).into(),
            colors,
            cx,
        );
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
            return panel.child(message("long-loading", t!(perf::long::loading).into()));
        };
        let panel = panel.when(timeline.warning.is_some(), |panel| {
            panel.child(
                div()
                    .id("long-warning")
                    .test_support()
                    .text_size(px(SMALL))
                    .text_color(colors.warning)
                    .child(t!(perf::long::damaged)),
            )
        });
        let Some(first) = timeline.first_ms else {
            return panel.child(message("long-none", t!(perf::long::none_yet).into()));
        };
        let first = when(first);
        if timeline.is_empty() {
            return panel.child(message("long-empty", t!(perf::long::empty_range(&first))));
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
            selected: self.perf.selection().map(|(from, to)| (age(from), age(to))),
            clock: Some(now),
            shades,
            note: blank_note,
            events: self.alert_marks(now, span),
            marks: self.event_marks(now, span, cx),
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
                if m.perf.dragged {
                    return;
                }
                let age = down.age_at(event.position().x, span);
                m.perf.picked = Some(pointed.at_age(age));
                cx.notify();
            }));
        let dragging = timeline.clone();
        let graph = Self::selectable(graph, &area, span, move |age| dragging.at_age(age), cx);
        let selected = self.selection_card(colors, cx);
        let picked = self.perf.picked.and_then(|at| {
            let (start, record) = timeline.slot_at(at)?;
            let why = timeline.blank_at(at);
            Some(self.picked_slot(start, timeline.slot_end(start), record, why, colors, cx))
        });
        panel
            .child(self.caption(note, unit(max), colors))
            .child(div().h(px(self.graph_height(1.))).child(graph))
            .child(self.caption(
                &t!(perf::long::click_hint(&when(timeline.from_ms))),
                t!(perf::long::now).to_owned(),
                colors,
            ))
            .child(
                div()
                    .id("long-since")
                    .test_support()
                    .text_size(px(SMALL))
                    .text_color(colors.muted)
                    .child(t!(perf::long::since_hint(&first))),
            )
            .children(picked)
            .children(selected)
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
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t!(perf::long::range(&when(start), &when(end)))),
            )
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
                    Some(Blank::Asleep) => t!(perf::long::gap_asleep),
                    Some(Blank::Off) => t!(perf::long::gap_off),
                    Some(Blank::Paused) => t!(perf::long::gap_paused),
                    Some(Blank::Closed) => t!(perf::long::gap_closed),
                    _ => t!(perf::long::gap_unknown),
                }))
                .into_any_element();
        };
        let text = |v: Option<f64>, unit: fn(f32) -> String| {
            v.map_or_else(|| "—".to_owned(), |v| unit(v as f32))
        };
        let values = t!(perf::long::values(
            &text(record.cpu_percent, percent_text),
            &text(gib(record), gib_text),
            &text(record.disk_read_bytes_per_second, rate_text),
            &text(record.disk_write_bytes_per_second, rate_text),
            &text(record.network_receive_bits_per_second, bit_text),
            &text(record.network_send_bits_per_second, bit_text),
            &text(record.gpu_percent, percent_text),
        ));
        type Value = fn(f64) -> String;
        let column = |title: &'static str, list: Option<&[Program]>, value: Value, none: &str| {
            let mut column = div().flex_1().min_w(px(220.)).child(
                div()
                    .text_color(colors.muted)
                    .text_size(px(SMALL))
                    .child(title),
            );
            let Some(list) = list.filter(|l| !l.is_empty()) else {
                let text = if list.is_some() {
                    none
                } else {
                    t!(perf::long::not_recorded)
                };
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
                        .child(line(i18n::relabel_program(&program.name).into_owned()).flex_1())
                        .child(value(program.value)),
                );
            }
            column
        };
        let columns = match self.perf.device {
            Device::Disk(_) => vec![column(
                t!(perf::picked::top_disk),
                record.top_disk.as_deref(),
                format::disk_rate,
                t!(perf::long::no_disk_in_range),
            )],
            Device::Network(_) => vec![column(
                t!(perf::picked::top_network),
                record.top_network.as_deref(),
                format::network_rate,
                t!(perf::long::no_network_in_range),
            )],
            Device::Gpu(_) => vec![column(
                t!(perf::picked::top_gpu),
                record.top_gpu.as_deref(),
                format::percent,
                t!(perf::long::no_gpu_in_range),
            )],
            _ => vec![
                column(
                    t!(perf::long::top_cpu),
                    Some(&record.top_cpu),
                    format::percent,
                    DASH,
                ),
                column(
                    t!(perf::long::top_memory),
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
                    .child(t!(perf::long::covered(minutes))),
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
        // 那一段裡（含前後 2 分鐘）存過證據的，最靠近點的那一份。
        let span = self.picked_span();
        let incident = span.and_then(|(from, to)| {
            let near = from.saturating_sub(SPAN_MS)..=to.saturating_add(SPAN_MS);
            let picked = self.perf.picked.unwrap_or(from + (to - from) / 2);
            self.guard
                .list
                .iter()
                .filter(|i| near.contains(&i.id))
                .min_by_key(|i| i.id.abs_diff(picked))
                .map(|i| i.id)
        });
        div()
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .children(incident.map(|id| {
                segment(
                    "picked-incident",
                    t!(timeline::open_incident),
                    false,
                    colors,
                )
                .test_support()
                .on_click(cx.listener(move |m, _, w, cx| m.open_incident(id, w, cx)))
            }))
            .children(span.map(|(from, to)| {
                segment("picked-report", t!(timeline::report_picked), false, colors)
                    .test_support()
                    .on_click(cx.listener(move |m, _, w, cx| m.open_report(from, to, w, cx)))
            }))
            .children(export.then(|| {
                segment("export-picked", t!(perf::long::export), false, colors)
                    .test_support()
                    .on_click(cx.listener(|m, _, w, cx| m.export_picked(w, cx)))
            }))
            .child(
                segment("unpick", t!(perf::long::clear), false, colors)
                    .test_support()
                    .on_click(cx.listener(|m, _, _, cx| {
                        m.perf.unpick();
                        cx.notify();
                    })),
            )
    }

    /// 拖曳選起來的那一段：起訖時間與「整理這一段」。
    pub(super) fn selection_card(
        &self,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (from, to) = self.perf.selection()?;
        // 30 分鐘的圖可以只選幾十秒，要寫到秒才分得出起訖。
        let stamp = |at| match self.perf.range.is_stored() {
            true => when(at),
            false => tm_win::window::local_time_seconds(at).unwrap_or_else(|| "—".to_owned()),
        };
        Some(
            div()
                .id("selected")
                .test_support()
                .p(px(12.))
                .rounded(px(theme::CARD_RADIUS))
                .border_1()
                .border_color(colors.warning)
                .bg(colors.card)
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .id("selected-range")
                        .test_support()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t!(timeline::selected(&stamp(from), &stamp(to)))),
                )
                .child(self.picked_buttons(false, colors, cx))
                .into_any_element(),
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

    /// 點住的那一段（整理用）：長圖是那一格，30 分鐘是那一刻的前後 5 分鐘。
    fn picked_span(&self) -> Option<(u64, u64)> {
        const AROUND: u64 = 5 * MINUTE_MS;
        if let Some(span) = self.perf.selection() {
            return Some(span);
        }
        let picked = self.perf.picked?;
        if !self.perf.range.is_stored() {
            let to = picked.saturating_add(AROUND).min(now_ms());
            return Some((picked.saturating_sub(AROUND), to.max(picked)));
        }
        let data = self.long.data.as_ref().filter(|d| d.0 == self.perf.range)?;
        let (start, _) = data.2.slot_at(picked)?;
        Some((start, data.2.slot_end(start)))
    }

    /// 匯出點住那一段的 CSV 內容：（表頭, 各列）。
    pub fn picked_table(&self) -> Option<(Vec<String>, Vec<Vec<String>>)> {
        let (start, end, record) = self.picked_record()?;
        let header = [
            t!(perf::csv::start),
            t!(perf::csv::end),
            t!(perf::csv::item),
            t!(perf::csv::program),
            t!(perf::csv::value),
        ]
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
            (
                t!(perf::device::memory),
                record.memory_in_use_bytes,
                format::megabytes,
            ),
            (
                t!(perf::csv::disk_read),
                record.disk_read_bytes_per_second,
                format::disk_rate,
            ),
            (
                t!(perf::csv::disk_write),
                record.disk_write_bytes_per_second,
                format::disk_rate,
            ),
            (
                t!(perf::csv::network_receive),
                record.network_receive_bits_per_second,
                format::network_rate,
            ),
            (
                t!(perf::csv::network_send),
                record.network_send_bits_per_second,
                format::network_rate,
            ),
            ("GPU", record.gpu_percent, format::percent),
        ];
        for (item, value, unit) in whole {
            add(
                item,
                t!(perf::csv::whole_pc),
                value.map_or_else(|| DASH.to_owned(), unit),
            );
        }
        let missing = if self.perf.range.is_stored() {
            t!(perf::long::not_recorded)
        } else {
            t!(perf::csv::unreadable)
        };
        let lists: [(&str, Option<&Vec<Program>>, Unit); 5] = [
            ("CPU", Some(&record.top_cpu), format::percent),
            (
                t!(perf::device::memory),
                Some(&record.top_memory),
                format::megabytes,
            ),
            (
                t!(perf::csv::disk_io),
                record.top_disk.as_ref(),
                format::disk_rate,
            ),
            (
                t!(perf::csv::network_io),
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
                            add(
                                item,
                                &i18n::relabel_program(&program.name),
                                unit(program.value),
                            );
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
            (
                t!(perf::device::memory),
                Some(&point.busy_memory),
                format::megabytes,
            ),
            (
                t!(perf::csv::disk_io),
                point.busy_disk.as_deref(),
                format::disk_rate,
            ),
            (
                t!(perf::csv::network_io),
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
            self.save_csv(t!(perf::csv::file_name), header, rows, window, cx);
        }
    }
}
