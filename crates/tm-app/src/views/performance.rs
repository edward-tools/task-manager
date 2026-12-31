//! 效能頁：上面每個裝置一張小卡片，下面大圖、數值、前 5 名；可看 30 分鐘並點某一刻。

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::action::{Action, Tool};
use tm_core::format;
use tm_core::history::{Busy, History, SPAN_MS, Trace};
use tm_core::i18n;
use tm_core::layout::grid_columns;
use tm_core::reading::{DASH, sum_known};
use tm_core::settings::UpdateSpeed;
use tm_core::timeline::Range;
use tm_core::{AcceleratorSample, GpuEngineId, NetworkDetails, Reading, Snapshot, t};

use super::top::Program;
use super::{Command, Main};
use crate::theme::{self, Palette, SMALL};
use crate::ui::chart::{ChartArea, ChartSpec, Curve, Series, chart, nice_max};
use crate::ui::popup::Item;
use crate::ui::{line, segment, tip, tool_button};

/// 邏輯處理器格子以外占掉的高度：標題列、命令列、圖的上下說明、下面的數值。
const AROUND_GRID: f32 = 480.;
/// 裝置小卡片最窄多寬。
const TILE_WIDTH: f32 = 160.;
/// 英文卡片裡的字比較長（GPU memory、free of），最窄要再寬一點。
const TILE_WIDTH_EN: f32 = 176.;
/// 視窗矮於這個就收起「最耗資源的程式」（大圖已經先縮到最小）。
const TOP_HEIGHT: f32 = 640.;
/// 視窗矮於這個就把圖壓矮、收起功耗曲線只留數字：下面的「最耗資源的程式」要看得到至少四列。
const COMPACT_HEIGHT: f32 = 900.;
const CELL_GAP: f32 = 4.;
const CELL_MIN: f32 = 52.;
/// 為了一次看到全部，最矮可以縮到這樣；再放不下才往下捲。
const CELL_FLOOR: f32 = 24.;
/// 邏輯處理器格子上面固定占掉的高度、裝置小卡片一列多高、格子下面的時間軸。
const ABOVE_GRID: f32 = 178.;
const CARD_ROW: f32 = 89.;
const BELOW_GRID: f32 = 24.;
/// 一條線最多幾個點；30 分鐘的資料分桶取最大值。
const MAX_POINTS: usize = 600;
/// 開程式後多久以內，晚出現的「上次那張」還會自己切過去。
const RESTORE_MS: u64 = 10_000;
/// 磁碟序號最多等多久。
const NAME_WAIT_MS: u64 = 5_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Device {
    #[default]
    Cpu,
    Memory,
    Disk(u32),
    Network(u64),
    Gpu(u64),
    Npu(u64),
    Battery,
}

/// 摘要檢視：只留圖，或只留裝置清單。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Summary {
    #[default]
    Off,
    Graph,
    List,
}

pub struct PerfState {
    pub summary: Summary,
    /// 網路詳細資料表格開著。
    pub table: bool,
    pub device: Device,
    pub logical: bool,
    /// 每個 NUMA 節點一張圖。
    pub numa: bool,
    pub kernel: bool,
    /// 時間範圍。
    pub range: Range,
    /// 滑鼠停在哪張圖、幾秒前。
    pub hover: Option<(usize, f32)>,
    /// 往回看時點住的時刻。
    pub picked: Option<u64>,
    /// 視窗高度；邏輯處理器的格子照它放大。
    height: f32,
    /// 效能頁內容大約多寬。
    width: f32,
    /// 上次看的那張已經選回來了。
    restored: bool,
    /// 第一筆資料的時間。
    opened_ms: Option<u64>,
    /// 序號還沒讀到的磁碟：(編號, 第一次看到的時間)。
    unnamed: HashMap<u32, u64>,
    /// 每張圖畫在哪裡；要幾張就長幾張（邏輯處理器可能很多）。
    areas: RefCell<Vec<ChartArea>>,
    mini_areas: RefCell<Vec<ChartArea>>,
    curves: RefCell<HashMap<(Metric, u64), Rc<Curve>>>,
    /// 前 5 名（照哪一欄排的、名單）；跟曲線一樣每份取樣算一次。
    pub(super) top: RefCell<Option<(tm_core::rows::Field, Rc<Vec<Program>>)>>,
}

impl Default for PerfState {
    fn default() -> Self {
        Self {
            summary: Summary::Off,
            table: false,
            device: Device::Cpu,
            logical: false,
            numa: false,
            kernel: false,
            range: Range::Minute,
            hover: None,
            picked: None,
            height: 0.,
            width: 0.,
            restored: false,
            opened_ms: None,
            unnamed: HashMap::new(),
            areas: RefCell::default(),
            mini_areas: RefCell::default(),
            curves: RefCell::default(),
            top: RefCell::default(),
        }
    }
}

impl PerfState {
    pub fn new(logical: bool) -> Self {
        Self {
            logical,
            ..Self::default()
        }
    }

    pub(super) fn note_disks(&mut self, snapshot: &Snapshot) {
        if snapshot.at_ms == 0 {
            return;
        }
        self.opened_ms.get_or_insert(snapshot.at_ms);
        let unread = || {
            snapshot
                .perf
                .disks
                .iter()
                .filter(|d| d.id.is_none() && d.model.is_empty())
                .map(|d| d.disk_number)
        };
        self.unnamed.retain(|n, _| unread().any(|u| u == *n));
        for number in unread() {
            self.unnamed.entry(number).or_insert(snapshot.at_ms);
        }
    }

    pub(super) fn area(&self, slot: usize, mini: bool) -> ChartArea {
        let mut areas = if mini { &self.mini_areas } else { &self.areas }.borrow_mut();
        if areas.len() <= slot {
            areas.resize_with(slot + 1, ChartArea::default);
        }
        areas[slot].clone()
    }

    /// 每個快照有自己的曲線。切換裝置或時間範圍時再建立需要的線。
    pub(super) fn invalidate_curves(&mut self) {
        self.curves.get_mut().clear();
        *self.top.get_mut() = None;
    }

    fn curve(&self, history: &History, metric: Metric, span_ms: u64, nodes: &[u16]) -> Rc<Curve> {
        self.curves
            .borrow_mut()
            .entry((metric, span_ms))
            .or_insert_with(|| {
                let points = history.series(span_ms, |p| metric.read(p, nodes));
                let compressed = points.len() > MAX_POINTS;
                // 充電、放電只有一邊有值，提示不列沒有值的那邊。
                let optional =
                    matches!(metric, Metric::BatteryCharging | Metric::BatteryDischarging);
                Rc::new(
                    Curve::new(thin(points))
                        .with_compression(compressed)
                        .optional(optional),
                )
            })
            .clone()
    }

    pub fn select(&mut self, device: Device) {
        // 自己點過了，晚出現的「上次那張」就不要再跳過去。
        self.restored = true;
        self.table = false;
        self.device = device;
        self.hover = None;
    }

    pub fn span_ms(&self) -> u64 {
        self.range.span_ms().min(SPAN_MS)
    }
}

fn pick_time(history: &History, peak: Option<f32>, now: u64, age: f32, span: f32) -> u64 {
    let time = |age: f32| now.saturating_sub((age * 1000.).round() as u64);
    let target = time(age);
    // 壓縮後可以選到顯示的取樣點，原本的空白區仍留空。
    let picked = match peak.map(time) {
        Some(peak) if history.at(target).is_some() && !history.crosses_gap(target, peak) => peak,
        _ => target,
    };
    // 左邊緣那段線是從畫面外的前一點接進來的，點到時算畫面內的第一點。
    let oldest = time(span);
    if history.at(picked).is_some_and(|p| p.at_ms < oldest) {
        history
            .points()
            .find(|p| p.at_ms >= oldest)
            .map_or(picked, |p| p.at_ms)
    } else {
        picked
    }
}

fn percent_text(value: f32) -> String {
    format!("{value:.0}%")
}

fn watts_text(value: f32) -> String {
    format!("{value:.0} W")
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

fn thin(points: Vec<(f32, Option<f32>)>) -> Vec<(f32, Option<f32>)> {
    let size = points.len().div_ceil(MAX_POINTS);
    if size <= 1 {
        return points;
    }
    // 有空白段的那一桶保留空白。
    points
        .chunks(size)
        .map(|chunk| {
            if let Some(gap) = chunk.iter().find(|p| p.1.is_none()) {
                return *gap;
            }
            *chunk
                .iter()
                .max_by(|a, b| a.1.unwrap_or_default().total_cmp(&b.1.unwrap_or_default()))
                .expect("chunks are nonempty")
        })
        .collect()
}

#[derive(Clone, Copy, Eq, PartialEq, Hash)]
enum AcceleratorMetric {
    Usage,
    Engine(GpuEngineId),
    Dedicated,
    Shared,
}

#[derive(Clone, Copy, Eq, PartialEq, Hash)]
enum Metric {
    Cpu,
    Kernel,
    /// 封裝瓦數。
    Watts,
    Logical(usize),
    /// 一個 NUMA 節點裡邏輯處理器的平均。
    Node(u16),
    Memory,
    BatteryCharge,
    BatteryCharging,
    BatteryDischarging,
    DiskActive(u32),
    DiskRead(u32),
    DiskWrite(u32),
    NetReceive(u64),
    NetSend(u64),
    Accelerator(bool, u64, AcceleratorMetric),
}

impl Metric {
    fn read(self, p: &Trace, nodes: &[u16]) -> Option<f32> {
        let gib = |bytes: Option<f32>| bytes.map(|v| (f64::from(v) / format::GIB) as f32);
        let disk = |i| p.disks.iter().find(|d| d.number == i);
        let network = |i| p.networks.iter().find(|d| d.id == i);
        match self {
            Self::Cpu => p.cpu,
            Self::Kernel => p.kernel,
            Self::Watts => p.watts,
            Self::Logical(i) => p.logical.get(i).copied().flatten(),
            Self::Node(node) => {
                let (sum, count) = p
                    .logical
                    .iter()
                    .zip(nodes)
                    .filter(|(_, n)| **n == node)
                    .filter_map(|(value, _)| *value)
                    .fold((0., 0u32), |(sum, count), v| (sum + v, count + 1));
                (count > 0).then_some(sum / count as f32)
            }
            Self::Memory => gib(p.memory_in_use),
            Self::BatteryCharge => p.battery,
            Self::BatteryCharging => p.battery_watts.filter(|&w| w >= 0.),
            Self::BatteryDischarging => p.battery_watts.filter(|&w| w < 0.).map(|w| -w),
            Self::DiskActive(i) => disk(i)?.active,
            Self::DiskRead(i) => disk(i)?.read,
            Self::DiskWrite(i) => disk(i)?.write,
            Self::NetReceive(i) => network(i)?.receive,
            Self::NetSend(i) => network(i)?.send,
            Self::Accelerator(npu, i, metric) => {
                let unit = if npu { &p.npus } else { &p.gpus }
                    .iter()
                    .find(|d| d.id == i)?;
                match metric {
                    AcceleratorMetric::Usage => unit.usage,
                    AcceleratorMetric::Engine(e) => {
                        unit.engines.iter().find(|engine| engine.0 == e)?.1
                    }
                    AcceleratorMetric::Dedicated => gib(unit.dedicated),
                    AcceleratorMetric::Shared => gib(unit.shared),
                }
            }
        }
    }
}

struct Line {
    label: &'static str,
    color: Hsla,
    fill: bool,
    metric: Metric,
}

impl Line {
    fn new(label: &'static str, color: Hsla, fill: bool, metric: Metric) -> Self {
        Self {
            label,
            color,
            fill,
            metric,
        }
    }
}

/// 引擎的計數器名稱換成內建的叫法。
fn engine_label(name: &str) -> String {
    type Name = fn() -> &'static str;
    const NAMES: [(&str, Name); 9] = [
        ("Video Decode", || t!(perf::engine::video_decode)),
        ("Video Encode", || t!(perf::engine::video_encode)),
        ("Video Processing", || t!(perf::engine::video_processing)),
        ("Scene Assembly", || t!(perf::engine::scene_assembly)),
        ("Legacy Overlay", || t!(perf::engine::legacy_overlay)),
        ("Crypto", || t!(perf::engine::crypto)),
        ("Compute", || t!(perf::engine::compute)),
        ("Copy", || t!(perf::engine::copy)),
        ("Media", || t!(perf::engine::media)),
    ];
    let compact = |s: &str| s.replace(' ', "").to_ascii_lowercase();
    let plain = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ');
    let tail = &name[plain.len()..];
    NAMES
        .iter()
        .find(|(from, _)| compact(plain).starts_with(&compact(from)))
        .map_or_else(|| name.to_owned(), |(_, to)| format!("{}{tail}", to()))
}

/// 帶方向的瓦數。
fn watts_flow(watts: f32) -> String {
    match watts {
        w if w > 0. => t!(perf::value::charging(&watts_text(w))),
        w if w < 0. => t!(perf::value::discharging(&watts_text(-w))),
        _ => watts_text(0.),
    }
}

/// 小卡片上的寫法。
fn card_watts_flow(watts: f32) -> String {
    match watts {
        w if w > 0. => t!(perf::value::card_charging(&watts_text(w))),
        w if w < 0. => t!(perf::value::card_discharging(&watts_text(-w))),
        _ => watts_text(0.),
    }
}

fn watt_hours(milliwatt_hours: u64) -> String {
    t!(perf::value::watt_hours(milliwatt_hours as f64 / 1000.))
}

/// `card`：小卡片窄，寫短一點。
fn remaining_text(battery: &tm_core::battery::BatterySample, card: bool) -> String {
    if battery.plugged == Reading::Value(true) {
        return t!(perf::value::plugged_in).to_owned();
    }
    battery.remaining_seconds.text(|&seconds| {
        let minutes = seconds / 60;
        if card {
            t!(perf::value::card_remaining(minutes / 60, minutes % 60))
        } else {
            t!(perf::value::remaining(minutes / 60, minutes % 60))
        }
    })
}

/// 數值格：上面小字標籤、下面大字。拿不到的可停上去看原因。
fn stat<T>(
    label: &'static str,
    reading: &Reading<T>,
    format: impl FnOnce(&T) -> String,
    colors: Palette,
) -> AnyElement {
    stat_hint(label, reading, format, None, colors)
}

/// 看名字不知道意思的數字，停上去有一句說明。
fn stat_hint<T>(
    label: &'static str,
    reading: &Reading<T>,
    format: impl FnOnce(&T) -> String,
    hint: Option<&'static str>,
    colors: Palette,
) -> AnyElement {
    let cell = div()
        .id(label)
        .test_support()
        .min_w(px(84.))
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(SMALL))
                .text_color(colors.muted)
                .child(label),
        )
        .child(
            div()
                .text_size(px(20.))
                .line_height(px(26.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(reading.text(format)),
        );
    match reading.reason().or(hint) {
        Some(reason) => cell.tooltip(tip(reason)).into_any_element(),
        None => cell.into_any_element(),
    }
}

/// 規格列：「標籤　值」。
fn fact<T>(
    label: &'static str,
    reading: &Reading<T>,
    format: impl FnOnce(&T) -> String,
    colors: Palette,
) -> AnyElement {
    fact_hint(label, reading, format, None, colors)
}

fn fact_hint<T>(
    label: &'static str,
    reading: &Reading<T>,
    format: impl FnOnce(&T) -> String,
    hint: Option<&'static str>,
    colors: Palette,
) -> AnyElement {
    let row = div()
        .id(label)
        .flex()
        .gap(px(8.))
        .child(
            div()
                .w(px(t!(perf::width::fact_label)))
                .flex_shrink_0()
                .text_color(colors.muted)
                .child(label),
        )
        .child(line(reading.text(format)).flex_1());
    match reading.reason().or(hint) {
        Some(reason) => row.tooltip(tip(reason)).into_any_element(),
        None => row.into_any_element(),
    }
}

/// 圖下面的一排大數字。
fn numbers(stats: Vec<AnyElement>) -> Div {
    div()
        .flex()
        .flex_wrap()
        .gap_x(px(30.))
        .gap_y(px(6.))
        .children(stats)
}

/// 規格清單：放得下幾欄就幾欄。
fn specs(facts: Vec<AnyElement>, column: f32) -> Div {
    div()
        .flex()
        .flex_wrap()
        .gap_x(px(24.))
        .gap_y(px(2.))
        .px(px(33.))
        .pt(px(4.))
        .pb(px(14.))
        .children(facts.into_iter().map(|fact| {
            div()
                .flex_grow(1.)
                .flex_basis(px(column))
                .max_w_full()
                .min_w_0()
                .child(fact)
        }))
}

impl Main {
    #[allow(clippy::too_many_arguments)]
    fn graph(
        &self,
        slot: usize,
        lines: Vec<Line>,
        max: Option<f32>,
        format: fn(f32) -> String,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let span_ms = self.perf.span_ms();
        let span = span_ms as f32 / 1000.0;
        let series: Vec<Series> = lines
            .into_iter()
            .map(|l| Series {
                label: l.label.into(),
                color: l.color,
                fill: l.fill,
                curve: self.perf.curve(
                    self.shown_history(),
                    l.metric,
                    span_ms,
                    &self.snapshot.hardware.numa_nodes,
                ),
            })
            .collect();
        let max = max.unwrap_or_else(|| {
            let top = series.iter().map(|s| s.curve.peak).fold(0f32, f32::max);
            nice_max(top, 100_000.)
        });
        let now = self.shown_history().latest().map_or(0, |p| p.at_ms);
        let marker = self
            .perf
            .picked
            .filter(|_| self.perf.range == Range::HalfHour)
            .map(|at| now.saturating_sub(at) as f32 / 1000.0);
        let area = self.perf.area(slot, false);
        let spec = ChartSpec {
            series,
            max,
            span,
            format,
            phase: (now % 1_000_000) as f32 / 1000.0,
            grid: true,
            // 邏輯處理器的小格放不下數值卡，改用格子自己的提示。
            hover: self
                .perf
                .hover
                .filter(|h| h.0 == slot && !(self.perf.logical && self.perf.device == Device::Cpu))
                .map(|h| h.1),
            marker,
            clock: None,
            shades: Vec::new(),
            note: None,
            // 邏輯處理器的小格太小，不放記號。
            events: if self.perf.logical && self.perf.device == Device::Cpu {
                Vec::new()
            } else {
                self.alert_marks(now, span)
            },
            marks: if self.perf.logical && self.perf.device == Device::Cpu {
                Vec::new()
            } else {
                self.event_marks(now, span)
            },
        };
        let down = area.clone();
        let moved = area.clone();
        chart(("chart", slot), spec, &area, colors)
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
            .on_click(cx.listener(move |m, event: &ClickEvent, w, cx| {
                // 點兩下切換圖形摘要檢視。
                if event.click_count() == 2 && m.perf.summary == Summary::Off {
                    m.run(Command::Summary(Summary::Graph), w, cx);
                    return;
                }
                if m.perf.range == Range::HalfHour {
                    let position = event.position();
                    let age = down.age_at(position.x, span);
                    m.perf.picked = Some(pick_time(
                        m.shown_history(),
                        down.compressed_age_at(position, span),
                        now,
                        age,
                        span,
                    ));
                    cx.notify();
                }
            }))
            .into_any_element()
    }

    /// 上方的一張裝置小卡片：名稱、數值、一行補充、小曲線。
    #[allow(clippy::too_many_arguments)]
    fn device_card(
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
            clock: None,
            shades: Vec::new(),
            note: None,
            events: Vec::new(),
            marks: Vec::new(),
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
    fn device_list(&self, width: f32, colors: Palette, cx: &mut Context<Self>) -> Div {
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

    /// 大圖外面的那張卡：標題、型號、時間範圍。
    pub(super) fn panel(
        &self,
        title: &'static str,
        model: SharedString,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let now = self.perf.range;
        let ids = ["span-60", "span-30", "span-day", "span-week", "span-month"];
        let spans: Vec<_> = Range::ALL
            .into_iter()
            .zip(ids)
            .map(|(value, id)| {
                segment(id, value.label(), now == value, colors)
                    .px(px(8.))
                    .when(now != value, |this| this.bg(transparent_black()))
                    .test_support()
                    .on_click(cx.listener(move |m, _, _, cx| m.set_range(value, cx)))
            })
            .collect();
        let stored = now.is_stored();
        let logical = self.perf.logical && !stored;
        let english = tm_core::i18n::lang() == tm_core::i18n::Lang::En;
        // 「每顆 CPU」跟時間範圍分開記，兩邊可以同時亮。
        // 跨日紀錄沒有分顆；按鈕留著（位置不跳），按了回到 60 秒看每顆。
        let cores = (title == "CPU").then(|| {
            segment("span-logical", t!(perf::chart::per_cpu), logical, colors)
                .when(!logical, |this| this.bg(transparent_black()))
                .test_support()
                .on_click(cx.listener(move |m, _, w, cx| {
                    if stored {
                        m.set_range(Range::Minute, cx);
                    }
                    m.run(Command::Logical(!logical), w, cx)
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .mx(px(16.))
            .mt(px(10.))
            .px(px(16.))
            .py(px(10.))
            .rounded(px(theme::CARD_RADIUS))
            .border_1()
            .border_color(colors.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    // 英文的時間範圍按鈕寬，窄視窗時換到下一行，型號才看得到。
                    .when(english, |this| this.flex_wrap())
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(17.))
                            .line_height(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        line(model)
                            .flex_1()
                            .when(english, |this| this.min_w(px(220.)))
                            .text_color(colors.muted),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_shrink_0()
                            .gap(px(2.))
                            .p(px(3.))
                            .rounded(px(theme::ITEM_RADIUS))
                            .bg(colors.field)
                            .children(spans)
                            .children(cores),
                    ),
            )
    }

    /// 大圖的高度：視窗矮了先縮它。
    pub(super) fn graph_height(&self, share: f32) -> f32 {
        let most = if self.compact() { 125. } else { 250. };
        ((self.perf.height - 630.).clamp(110., most) * share).round()
    }

    fn compact(&self) -> bool {
        self.perf.height < COMPACT_HEIGHT
    }

    /// 圖上下的小字。
    pub(super) fn caption(&self, left: &str, right: String, colors: Palette) -> Div {
        div()
            .flex()
            .justify_between()
            .text_size(px(SMALL))
            .text_color(colors.muted)
            .child(left.to_owned())
            .child(right)
    }

    fn axis(&self, colors: Palette) -> Div {
        self.caption(
            if self.perf.range == Range::HalfHour {
                t!(perf::chart::half_hour)
            } else {
                t!(perf::chart::minute)
            },
            "0".to_owned(),
            colors,
        )
    }

    fn cpu_panel(&self, colors: Palette, cx: &mut Context<Self>) -> (Div, Div) {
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

    fn memory_panel(&self, colors: Palette, cx: &mut Context<Self>) -> (Div, Div) {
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

    fn battery_panel(&self, colors: Palette, cx: &mut Context<Self>) -> (Div, Div) {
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

    fn disk_panel(&self, i: u32, colors: Palette, cx: &mut Context<Self>) -> (Div, Div) {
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

    fn network_panel(&self, i: u64, colors: Palette, cx: &mut Context<Self>) -> (Div, Div) {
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

    /// 單一引擎圖上方的引擎名稱；按了換看哪一個。
    fn engine_picker(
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

    fn accelerator_panel(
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

    /// 往回看：點住的那一刻最忙的程式。
    fn picked_panel(&self, colors: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.perf.range != Range::HalfHour {
            return None;
        }
        let picked = self.perf.picked?;
        let now = self.shown_history().latest()?.at_ms;
        let frame = div()
            .id("picked")
            .test_support()
            .mx(px(16.))
            .mt(px(10.))
            .p(px(12.))
            .rounded(px(theme::CARD_RADIUS))
            .border_1()
            .border_color(colors.warning)
            .bg(colors.card)
            .flex()
            .flex_col()
            .gap(px(8.));
        let ago = format::ago(now.saturating_sub(picked) / 1000);
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t!(perf::picked::busiest(&ago))),
            )
            .child(self.picked_buttons(self.shown_history().at(picked).is_some(), colors, cx));
        let device = self.perf.device;
        let Some(point) = self.shown_history().at(picked) else {
            return Some(
                frame
                    .child(header)
                    .child(
                        div()
                            .id("picked-no-data")
                            .test_support()
                            // 從事件清單點過來的：沒紀錄就是那時 TM 沒開。
                            .child(
                                self.event_gap(picked)
                                    .filter(|_| self.events.jumped == Some(picked))
                                    .unwrap_or_else(|| t!(perf::picked::no_data)),
                            ),
                    )
                    .into_any_element(),
            );
        };
        type Value = fn(f64) -> String;
        let column = |title: &'static str, list: Option<&[Busy]>, value: Value, none: &str| {
            let mut column = div().flex_1().min_w(px(220.)).child(
                div()
                    .text_color(colors.muted)
                    .text_size(px(SMALL))
                    .child(title),
            );
            let Some(list) = list.filter(|l| !l.is_empty()) else {
                let text = match list {
                    Some(_) => none.to_owned(),
                    None => t!(perf::picked::unreadable(DASH)),
                };
                return column.child(div().id("picked-none").test_support().child(text));
            };
            for (name, number) in busy_rows(list, value) {
                column = column.child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(line(name).flex_1())
                        .child(number),
                );
            }
            column
        };
        let columns = match device {
            Device::Disk(_) => vec![column(
                t!(perf::picked::top_disk),
                point.busy_disk.as_deref(),
                format::disk_rate,
                t!(perf::picked::no_disk_then),
            )],
            Device::Network(_) => vec![column(
                t!(perf::picked::top_network),
                point.busy_network.as_deref(),
                format::network_rate,
                t!(perf::picked::no_network_then),
            )],
            Device::Gpu(_) => vec![column(
                t!(perf::picked::top_gpu),
                point.busy_gpu.as_deref(),
                format::percent,
                t!(perf::picked::no_gpu_then),
            )],
            _ => vec![
                column("CPU", Some(&point.busy_cpu), format::percent, DASH),
                column(
                    t!(perf::device::memory),
                    Some(&point.busy_memory),
                    format::megabytes,
                    DASH,
                ),
            ],
        };
        Some(
            frame
                .child(header)
                .child(div().flex().flex_wrap().gap(px(24.)).children(columns))
                .into_any_element(),
        )
    }

    fn graph_menu(&self) -> Vec<Item<Command>> {
        let mut items = Vec::new();
        if self.perf.device == Device::Cpu {
            items.extend([
                Item::new(t!(perf::menu::chart_overall), Command::Logical(false))
                    .checked(!self.perf.logical && !self.perf.numa),
                Item::new(t!(perf::menu::chart_logical), Command::Logical(true))
                    .checked(self.perf.logical),
                Item::new(t!(perf::menu::chart_numa), Command::Numa).checked(self.perf.numa),
                Item::new(t!(perf::menu::kernel_times), Command::KernelTime)
                    .checked(self.perf.kernel),
                Item::Separator,
            ]);
        }
        if matches!(self.perf.device, Device::Gpu(_) | Device::Npu(_)) {
            let npu = matches!(self.perf.device, Device::Npu(_));
            let single = if npu {
                self.settings.npu_single_engine
            } else {
                self.settings.gpu_single_engine
            };
            items.extend([
                Item::new(
                    t!(perf::menu::single_engine),
                    Command::SingleEngine(npu, true),
                )
                .checked(single),
                Item::new(
                    t!(perf::menu::multiple_engines),
                    Command::SingleEngine(npu, false),
                )
                .checked(!single),
                Item::Separator,
            ]);
        }
        items.extend(self.devices().into_iter().map(|(name, device)| {
            Item::new(t!(perf::menu::view_device(&name)), Command::Device(device))
                .checked(self.perf.device == device)
        }));
        items.push(Item::Separator);
        if matches!(self.perf.device, Device::Network(_)) {
            items.push(Item::new(
                t!(perf::menu::network_details),
                Command::NetworkDetails,
            ));
        }
        items.extend(self.show_hidden_item());
        items.push(Item::new(
            t!(perf::menu::graph_summary),
            Command::Summary(Summary::Graph),
        ));
        items.push(Item::new(t!(perf::menu::mini_view), Command::MiniOpen));
        items.push(Item::new(super::POWER_ITEM, Command::PowerRequests));
        items.push(Item::new(t!(perf::menu::copy), Command::CopyPerformance).keys("Ctrl+C"));
        items
    }

    fn show_hidden_item(&self) -> Option<Item<Command>> {
        (!self.settings.hidden_devices.is_empty())
            .then(|| Item::new(t!(perf::menu::show_hidden), Command::ShowHiddenDevices))
    }

    /// 可以看的裝置：(名稱, 哪一個)。
    /// 磁碟卡片：每個代號一列剩餘空間加長條，再一行溫度。
    fn disk_space(&self, number: u32, color: Hsla, colors: Palette) -> Div {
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
    fn device_key(&self, device: Device) -> String {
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
    pub(super) fn shown_hardware(&self) -> (Vec<u64>, bool) {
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

    fn visible_devices(&self) -> Vec<(String, Device)> {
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
    pub(super) fn keep_a_card_shown(&mut self) {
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

    pub(super) fn choose_device(&mut self, device: Device, cx: &mut Context<Self>) {
        self.perf.select(device);
        self.sync_view();
        self.settings.last_device = Some(self.device_key(device));
        self.save(cx);
    }

    /// 開程式後選回上次看的那張；網路、GPU 這類比較晚出現的，出現了再切過去。
    pub(super) fn restore_device(&mut self) {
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

    pub(super) fn hide_device(&mut self, device: Device, cx: &mut Context<Self>) {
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

    pub(super) fn move_device(&mut self, device: Device, step: isize, cx: &mut Context<Self>) {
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

    fn card_menu(&self, device: Device) -> Vec<Item<Command>> {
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

    fn natural_devices(&self) -> Vec<(String, Device)> {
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
    fn disk_waiting(&self, number: u32) -> bool {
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

    fn summary_command(&self, view: Summary) -> Command {
        Command::Summary(if self.perf.summary == view {
            Summary::Off
        } else {
            view
        })
    }

    fn sidebar_menu(&self) -> Vec<Item<Command>> {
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

    /// 「複製」：目前裝置的名稱與數值，一行一項。
    pub(super) fn performance_text(&self) -> String {
        let perf = &self.snapshot.perf;
        let hw = &self.snapshot.hardware;
        let size = |v: &u64| format::bytes(*v);
        let rate = |v: &u64| t!(perf::value::per_second(&format::bytes(*v)));
        let bits = |v: &u64| format::network_rate(*v as f64);
        let percent = |v: &f32| percent_text(*v);
        let text = |v: &tm_core::Text| v.to_string();
        let mut out = Vec::new();
        let mut add = |label: &str, value: String| out.push(format!("{label}\t{value}"));
        match self.perf.device {
            Device::Cpu => {
                let cpu = &perf.cpu;
                add("CPU", hw.cpu_name.to_string());
                add(t!(perf::label::usage), cpu.total.text(percent));
                add(
                    t!(perf::label::speed),
                    cpu.speed_ghz.text(|v| format!("{v:.2} GHz")),
                );
                add(
                    t!(perf::label::package_power),
                    cpu.package_watts.text(|v| watts_text(*v)),
                );
                add(
                    t!(perf::label::performance_limit),
                    cpu.performance_limit.text(percent),
                );
                add(
                    t!(perf::label::processes),
                    cpu.processes.text(u32::to_string),
                );
                add(t!(perf::label::threads), cpu.threads.text(u32::to_string));
                add(t!(perf::label::handles), cpu.handles.text(u32::to_string));
                add(
                    t!(perf::label::uptime),
                    cpu.uptime_seconds.text(|v| format::uptime(*v)),
                );
                add(
                    t!(perf::label::base_speed),
                    hw.base_ghz.text(|v| format!("{v:.2} GHz")),
                );
                add(t!(perf::label::sockets), hw.sockets.text(u32::to_string));
                add(t!(perf::label::cores), hw.cores.text(u32::to_string));
                add(t!(perf::label::logical_processors), hw.logical.to_string());
            }
            Device::Memory => {
                let memory = &perf.memory;
                add(t!(perf::device::memory), format::bytes(hw.memory_total));
                add(t!(perf::label::in_use), memory.in_use.text(size));
                add(t!(perf::label::compressed), memory.compressed.text(size));
                add(t!(perf::label::available), memory.available.text(size));
                add(t!(perf::label::committed), memory.committed.text(size));
                add(t!(perf::label::cached), memory.cached.text(size));
                add(t!(perf::label::paged_pool), memory.paged_pool.text(size));
                add(
                    t!(perf::label::nonpaged_pool),
                    memory.nonpaged_pool.text(size),
                );
                add(
                    t!(perf::label::speed),
                    hw.memory_speed_mts.text(|v| format!("{v} MT/s")),
                );
                add(
                    t!(perf::label::hardware_reserved),
                    hw.memory_reserved.text(size),
                );
            }
            Device::Disk(i) => {
                if let Some(disk) = perf.disks.iter().find(|d| d.disk_number == i) {
                    add(&disk.name, disk.model.to_string());
                    add(t!(perf::label::active_time), disk.active.text(percent));
                    add(
                        t!(perf::label::response_time),
                        disk.response_ms
                            .text(|v| t!(perf::value::milliseconds(f64::from(*v)))),
                    );
                    add(t!(perf::label::read_speed), disk.read.text(rate));
                    add(t!(perf::label::write_speed), disk.write.text(rate));
                    add(t!(perf::label::capacity), disk.capacity.text(size));
                    add(t!(perf::label::kind), disk.kind.text(text));
                    add(
                        t!(perf::label::temperature),
                        disk.temperature_c.text(|t| format!("{t:.0}°C")),
                    );
                    if disk.asleep {
                        add(t!(perf::label::status), t!(perf::value::asleep).to_owned());
                    }
                    for volume in &disk.volumes {
                        add(t!(perf::label::free_space), space_text(volume));
                    }
                }
            }
            Device::Network(i) => {
                if let Some(net) = perf.networks.iter().find(|d| d.interface_id == i) {
                    add(&net.name, net.adapter.to_string());
                    add(t!(perf::label::send), net.send_bps.text(bits));
                    add(t!(perf::label::receive), net.receive_bps.text(bits));
                    add(
                        t!(perf::label::connection_type),
                        coded(&net.connection_type).text(text),
                    );
                    add(t!(perf::label::ipv4), net.ipv4.text(text));
                    add(t!(perf::label::ipv6), net.ipv6.text(text));
                }
            }
            Device::Gpu(i) | Device::Npu(i) => {
                let list = if matches!(self.perf.device, Device::Gpu(_)) {
                    &perf.gpus
                } else {
                    &perf.npus
                };
                if let Some(unit) = list.iter().find(|d| d.adapter_id == i) {
                    add(&unit.name, unit.model.to_string());
                    add(t!(perf::label::usage), unit.utilization.text(percent));
                    add(
                        t!(perf::label::dedicated_memory),
                        unit.dedicated_used.text(size),
                    );
                    add(t!(perf::label::shared_memory), unit.shared_used.text(size));
                    if let Some(heat) = heat(unit, " °C") {
                        add(t!(perf::label::temperature), heat);
                    }
                    add(
                        t!(perf::label::driver_version),
                        unit.driver_version.text(text),
                    );
                }
            }
            Device::Battery => {
                if let Some(battery) = &perf.battery {
                    add(
                        t!(perf::label::charge_level),
                        battery.percent.text(|v| percent_text(*v)),
                    );
                    add(
                        t!(perf::label::time_remaining),
                        remaining_text(battery, false),
                    );
                    add(
                        t!(perf::label::power_flow),
                        battery.watts.text(|v| watts_flow(*v)),
                    );
                    add(
                        t!(perf::label::design_capacity),
                        battery.designed_mwh.text(|v| watt_hours(*v)),
                    );
                    add(
                        t!(perf::label::full_capacity),
                        battery.full_mwh.text(|v| watt_hours(*v)),
                    );
                    add(
                        t!(perf::label::cycle_count),
                        battery.cycles.text(ToString::to_string),
                    );
                }
            }
        }
        out.join("\r\n")
    }

    /// 網路詳細資料：一列一個屬性、一欄一張介面卡。
    fn network_table(&self, colors: Palette, cx: &mut Context<Self>) -> AnyElement {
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

    /// 圖形摘要檢視要畫的東西：（標題, 現在的值, 圖）。裝置不在了就看 CPU。
    pub(super) fn summary_spec(&self, colors: Palette) -> (String, String, ChartSpec) {
        let total = (self.snapshot.hardware.memory_total as f64 / format::GIB) as f32;
        let devices = self.devices();
        let found = devices.iter().find(|d| d.1 == self.perf.device);
        let (name, device) = found.unwrap_or(&devices[0]).clone();
        let (metric, max, unit, color): (_, _, fn(f32) -> String, _) = match device {
            Device::Cpu => (Metric::Cpu, Some(100.), percent_text, colors.cpu),
            Device::Memory => (Metric::Memory, Some(total), gib_text, colors.memory),
            Device::Disk(i) => (Metric::DiskActive(i), Some(100.), percent_text, colors.disk),
            Device::Network(i) => (Metric::NetReceive(i), None, bit_text, colors.network),
            Device::Gpu(i) => (
                Metric::Accelerator(false, i, AcceleratorMetric::Usage),
                Some(100.),
                percent_text,
                colors.gpu,
            ),
            Device::Battery => (
                Metric::BatteryCharge,
                Some(100.),
                percent_text,
                colors.memory,
            ),
            Device::Npu(i) => (
                Metric::Accelerator(true, i, AcceleratorMetric::Usage),
                Some(100.),
                percent_text,
                colors.npu,
            ),
        };
        let nodes = &self.snapshot.hardware.numa_nodes;
        let series_of = |label: &str, color: Hsla, fill: bool, metric: Metric| Series {
            label: label.to_owned().into(),
            color,
            fill,
            curve: self.perf.curve(self.shown_history(), metric, 60_000, nodes),
        };
        let series = match device {
            Device::Network(i) => vec![
                series_of(t!(perf::label::receive), color, true, metric),
                series_of(
                    t!(perf::label::send),
                    colors.disk,
                    false,
                    Metric::NetSend(i),
                ),
            ],
            _ => vec![series_of(&name, color, true, metric)],
        };
        let max = max.unwrap_or_else(|| {
            let top = series.iter().map(|s| s.curve.peak).fold(0f32, f32::max);
            nice_max(top, 100_000.)
        });
        let value = series[0].curve.last().map_or_else(|| DASH.to_owned(), unit);
        let now = self.shown_history().latest().map_or(0, |p| p.at_ms);
        let spec = ChartSpec {
            series,
            max,
            span: 60.,
            format: unit,
            phase: (now % 1_000_000) as f32 / 1000.0,
            grid: true,
            hover: None,
            marker: None,
            clock: None,
            shades: Vec::new(),
            note: None,
            events: Vec::new(),
            marks: Vec::new(),
        };
        (name, value, spec)
    }

    pub(super) fn performance_page(
        &mut self,
        colors: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.perf.height = f32::from(window.viewport_size().height);
        // 窄而且字長（英文）時命令按鈕只留圖示，停上去看名稱。
        let icons = f32::from(window.viewport_size().width) - self.nav_width(window)
            < t!(perf::width::icon_only_below);
        let view = tool_button(
            "view",
            IconName::LayoutList,
            if icons { "" } else { t!(perf::menu::view) },
            true,
            colors,
        )
        .when(icons, |this| {
            this.gap(px(0.)).tooltip(tip(t!(perf::menu::view)))
        })
        .test_support()
        .on_click(cx.listener(|m, event: &ClickEvent, w, cx| {
            let items = m.graph_menu();
            m.open_menu(event.position(), items, w, cx);
        }))
        .into_any_element();
        let button = |id: &'static str,
                      name: IconName,
                      label: &'static str,
                      command: Command,
                      cx: &mut Context<Self>| {
            tool_button(id, name, if icons { "" } else { label }, true, colors)
                .when(icons, |this| this.gap(px(0.)).tooltip(tip(label)))
                .test_support()
                .on_click(cx.listener(move |m, _, w, cx| m.run(command.clone(), w, cx)))
                .into_any_element()
        };
        let buttons = vec![
            button(
                "run-new",
                IconName::SquarePlus,
                t!(perf::menu::run_new_task),
                Command::RunNew,
                cx,
            ),
            button(
                "copy",
                IconName::Copy,
                t!(perf::menu::copy),
                Command::CopyPerformance,
                cx,
            ),
            button(
                "resmon",
                IconName::ExternalLink,
                t!(perf::menu::resource_monitor),
                Command::Do(vec![Action::Open(Tool::ResourceMonitor)]),
                cx,
            ),
            button(
                "net-details",
                IconName::Table,
                t!(perf::menu::network_details_button),
                Command::NetworkDetails,
                cx,
            ),
            view,
        ];
        let bar = self.command_bar(colors, buttons);
        // 內容卡片大約多寬：扣掉導覽列。
        let content = f32::from(window.viewport_size().width) - self.nav_width(window);
        self.perf.width = content;
        match self.perf.summary {
            // 圖形摘要畫在另外的小視窗。
            Summary::Off | Summary::Graph => {}
            Summary::List => {
                return div()
                    .id("device-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .pb(px(12.))
                    .child(self.device_list(content, colors, cx))
                    .into_any_element();
            }
        }
        if self.perf.table {
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(bar)
                .child(self.network_table(colors, cx))
                .into_any_element();
        }
        let perf = &self.snapshot.perf;
        let (panel, facts) = match self.perf.device {
            _ if self.perf.range.is_stored() => (self.long_panel(colors, cx), div()),
            Device::Cpu => self.cpu_panel(colors, cx),
            Device::Memory => self.memory_panel(colors, cx),
            Device::Disk(i) => self.disk_panel(i, colors, cx),
            Device::Network(i) => self.network_panel(i, colors, cx),
            Device::Gpu(i) => match perf.gpus.iter().find(|d| d.adapter_id == i) {
                Some(unit) => self.accelerator_panel(unit, i, false, colors, cx),
                None => (div().child(DASH), div()),
            },
            Device::Npu(i) => match perf.npus.iter().find(|d| d.adapter_id == i) {
                Some(unit) => self.accelerator_panel(unit, i, true, colors, cx),
                None => (div().child(DASH), div()),
            },
            Device::Battery => self.battery_panel(colors, cx),
        };
        let picked = self.picked_panel(colors, cx);
        let devices = self.device_list(content, colors, cx);
        let happened = self.event_list(colors, cx);
        let top = (self.perf.height >= TOP_HEIGHT).then(|| self.top_panel(colors, content, cx));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(bar)
            .child(
                div()
                    .id("perf-scroll")
                    .track_scroll(&self.events.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .child(devices)
                    .child(
                        div()
                            .id("perf-detail")
                            .test_support()
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(|m, event: &MouseDownEvent, w, cx| {
                                    let items = m.graph_menu();
                                    m.open_menu(event.position, items, w, cx);
                                }),
                            )
                            .child(panel)
                            // 點住的那一刻放在圖下方。
                            .children(picked)
                            .children(happened),
                    )
                    .children(top)
                    // 規格清單放最後：先看圖和誰在用。
                    .child(
                        div()
                            .flex_shrink_0()
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(|m, event: &MouseDownEvent, w, cx| {
                                    let items = m.graph_menu();
                                    m.open_menu(event.position, items, w, cx);
                                }),
                            )
                            .child(facts),
                    ),
            )
            .into_any_element()
    }
}

/// 「C: 剩 409.0／共 920.6 GB」。
fn space_text(volume: &tm_core::Volume) -> String {
    if volume.locked {
        return t!(perf::value::volume_locked(&volume.letter));
    }
    let free = format::bytes(volume.free);
    let total = format::bytes(volume.total);
    // 單位相同就只寫一次，窄卡片才放得下。
    let free = total
        .rsplit_once(' ')
        .and_then(|(_, unit)| free.strip_suffix(unit))
        .map_or(free.as_str(), str::trim_end);
    t!(perf::value::volume_space(&volume.letter, free, &total))
}

/// 裝置小卡片一列放幾張。
fn card_columns(width: f32) -> usize {
    let tile = match i18n::lang() {
        i18n::Lang::Zh => TILE_WIDTH,
        i18n::Lang::En => TILE_WIDTH_EN,
    };
    ((width - 22.) / (tile + 10.)).floor().max(2.) as usize
}

/// 快照裡存代號的值換成目前語言。
fn coded(reading: &Reading<tm_core::Text>) -> Reading<tm_core::Text> {
    reading.as_ref().map(|value| i18n::code_text(value).into())
}

/// 點住那一刻的清單：（名稱, 數字）。畫面與匯出用同一份。
pub(super) fn busy_rows(list: &[Busy], unit: fn(f64) -> String) -> Vec<(String, String)> {
    list.iter()
        .map(|busy| (busy.label(), unit(busy.value)))
        .collect()
}

/// 顯示卡卡片的說明。休眠中的字比較長，跟記憶體分兩行才不會截掉。
fn card_detail(unit: &tm_core::AcceleratorSample, memory: String) -> String {
    match heat(unit, "°C") {
        Some(heat) if unit.asleep => format!("{heat}\n{memory}"),
        Some(heat) => format!("{heat}{}{memory}", t!(perf::gap)),
        None => memory,
    }
}

/// 顯示卡溫度那一格寫什麼；`None`＝沒有溫度可寫、也不是休眠中。
fn heat(unit: &tm_core::AcceleratorSample, unit_text: &str) -> Option<String> {
    let celsius = unit
        .temperature_c
        .get()
        .map(|t| format!("{t:.0}{unit_text}"));
    match celsius {
        Some(celsius) if unit.asleep => Some(t!(perf::value::asleep_at(&celsius))),
        None if unit.asleep => Some(t!(perf::value::asleep).to_owned()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_sleeping_card_shows_its_last_temperature() {
        use tm_core::Source;

        let mut card = crate::demo::DemoSource::new(0).snapshot(1000).perf.gpus[0].clone();
        card.temperature_c = Reading::Value(45.);
        card.asleep = false;
        assert_eq!(super::heat(&card, "°C").as_deref(), Some("45°C"));
        card.asleep = true;
        assert_eq!(super::heat(&card, "°C").as_deref(), Some("45°C（休眠中）"));
        card.temperature_c = Reading::Unsupported;
        assert_eq!(super::heat(&card, "°C").as_deref(), Some("休眠中"));
        card.asleep = false;
        assert_eq!(super::heat(&card, "°C"), None);
        // 卡片：沒休眠照舊一行，休眠中分兩行。
        card.temperature_c = Reading::Value(45.);
        assert!(!super::card_detail(&card, "記憶體".into()).contains('\n'));
        card.asleep = true;
        assert_eq!(
            super::card_detail(&card, "記憶體".into()),
            "45°C（休眠中）\n記憶體"
        );
    }

    use super::{History, Metric, PerfState, Rc, Reading, SPAN_MS, Trace};
    use std::sync::Arc;
    use tm_core::{CpuSample, PerfSample, Snapshot};

    #[test]
    fn compressed_peak_stays_at_its_original_time() {
        let points = (0..super::MAX_POINTS * 2)
            .rev()
            .map(|age| (age as f32, Some(if age == 1 { 95. } else { 3. })))
            .collect();
        assert_eq!(super::thin(points).last(), Some(&(1., Some(95.))));
    }

    #[test]
    fn a_picked_list_is_one_line_per_name_with_the_total() {
        use tm_core::Source;

        let base = crate::demo::DemoSource::new(2).snapshot(1000);
        let one = |pid: u32, name: &str, cpu: f32| {
            let mut p = base.processes[0].clone();
            let mut info = (*p.info).clone();
            info.name = name.into();
            info.kind = tm_core::ProcessKind::Normal;
            p.info = Arc::new(info);
            p.key.pid = pid;
            p.cpu = Reading::Value(cpu);
            p
        };
        let mut processes = vec![one(1, "solo", 20.)];
        processes.extend((2..12).map(|pid| one(pid, "many", 5.)));
        let mut history = History::default();
        history.push(&Snapshot {
            at_ms: 1000,
            processes,
            ..Snapshot::default()
        });
        let rows = super::busy_rows(
            &history.at(1000).unwrap().busy_cpu,
            tm_core::format::percent,
        );
        assert_eq!(
            rows,
            [
                ("many (10)".to_owned(), tm_core::format::percent(50.)),
                ("solo".to_owned(), tm_core::format::percent(20.)),
            ]
        );
    }

    #[test]
    fn clicking_compressed_peak_uses_that_samples_process_ranking() {
        use tm_core::Source;

        let mut source = crate::demo::DemoSource::new(2);
        let mut point = source.snapshot(1000);
        let mut first = (*point.processes[0].info).clone();
        first.name = "peak process".into();
        point.processes[0].info = Arc::new(first);
        point.processes[0].cpu = Reading::Value(100.);
        let mut history = History::default();
        history.push(&point);
        history.push(&Snapshot {
            at_ms: 2000,
            ..Snapshot::default()
        });
        let picked = super::pick_time(&history, Some(1.), 2000, 0.2, 60.);
        assert_eq!(picked, 1000);
        assert_eq!(
            &*history.at(picked).unwrap().busy_cpu[0].name,
            "peak process"
        );
        // 1.2 秒的圖左邊緣是 800；點下去不可以選到畫面外的 0。
        let mut spaced = History::default();
        for at_ms in [0, 2000] {
            spaced.push(&tm_core::Snapshot {
                at_ms,
                ..Default::default()
            });
        }
        assert_eq!(super::pick_time(&spaced, None, 2000, 1.2, 1.2), 2000);
    }

    #[test]
    fn network_history_matches_interface_after_reordering() {
        use tm_core::Source;
        let mut source = crate::demo::DemoSource::new(0);
        let mut perf = (*source.snapshot(1000).perf).clone();
        let interface_id = perf.networks[0].interface_id;
        perf.networks[0].receive_bps = Reading::Value(42);
        perf.networks[1].receive_bps = Reading::Value(1);
        perf.networks.swap(0, 1);
        assert_eq!(
            Metric::NetReceive(interface_id).read(&Trace::new(&perf), &[]),
            Some(42.)
        );
    }

    #[test]
    fn disks_adapters_and_engines_keep_their_identity_in_history() {
        use super::AcceleratorMetric;
        use tm_core::Source;

        let mut source = crate::demo::DemoSource::new(0);
        let mut perf = (*source.snapshot(1000).perf).clone();
        perf.disks[0].active = Reading::Value(75.);
        let disk = perf.disks[0].disk_number;
        perf.disks.swap(0, 1);
        assert_eq!(
            Metric::DiskActive(disk).read(&Trace::new(&perf), &[]),
            Some(75.)
        );

        let gpu = &mut perf.gpus[0];
        gpu.adapter_id = 42;
        gpu.engines[0].1 = Reading::Value(35.);
        let engine = gpu.engines[0].2;
        gpu.engines.swap(0, 1);
        let mut other = gpu.clone();
        other.adapter_id = 17;
        other.engines.clear();
        perf.gpus.insert(0, other);
        let load = Metric::Accelerator(false, 42, AcceleratorMetric::Engine(engine));
        assert_eq!(load.read(&Trace::new(&perf), &[]), Some(35.));
        perf.gpus.remove(1);
        assert_eq!(load.read(&Trace::new(&perf), &[]), None);
    }

    #[test]
    fn hover_reuses_curves_until_the_next_snapshot() {
        let mut history = History::default();
        let mut perf = PerfState::default();
        let sample = |at_ms, total| Snapshot {
            at_ms,
            perf: Arc::new(PerfSample {
                cpu: CpuSample {
                    total: Reading::Value(total),
                    ..Default::default()
                },
                ..Default::default()
            }),
            ..Default::default()
        };
        history.push(&sample(1000, 3.));
        let first = perf.curve(&history, Metric::Cpu, SPAN_MS, &[]);
        perf.hover = Some((0, 0.2));
        assert!(Rc::ptr_eq(
            &first,
            &perf.curve(&history, Metric::Cpu, SPAN_MS, &[])
        ));
        history.push(&sample(2000, 29.));
        perf.invalidate_curves();
        let second = perf.curve(&history, Metric::Cpu, SPAN_MS, &[]);
        assert!(!Rc::ptr_eq(&first, &second));
        assert_eq!(second.peak, 29.);
    }
}
