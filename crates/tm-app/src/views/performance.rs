//! 效能頁：上面每個裝置一張小卡片，下面大圖、數值、前 5 名；可看 30 分鐘並點某一刻。

mod accelerator;
mod battery;
mod cards;
mod cpu;
mod disk;
mod memory;
mod network;
mod report;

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
    /// 在圖上拖曳選起來的一段（起, 迄）；有點住的那一刻時不算。
    selection: Option<(u64, u64)>,
    /// 左鍵按著：（按下的 x, 那裡是什麼時候, 已經拖出去了）。
    drag: Option<(Pixels, u64, bool)>,
    /// 目前這次按下是拖曳，放開不當成點一下。
    pub(super) dragged: bool,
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
            selection: None,
            drag: None,
            dragged: false,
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

    /// 拖曳選起來的那一段。
    pub fn selection(&self) -> Option<(u64, u64)> {
        self.selection.filter(|_| self.picked.is_none())
    }

    /// 清掉點住的那一刻與選起來的那一段。
    pub(super) fn unpick(&mut self) {
        self.picked = None;
        self.selection = None;
        self.drag = None;
    }

    fn drag_start(&mut self, x: Pixels, at_ms: u64) {
        self.drag = Some((x, at_ms, false));
        self.dragged = false;
    }

    /// 拖超過幾像素才算選一段；回傳要不要重畫。
    fn drag_to(&mut self, x: Pixels, at_ms: u64) -> bool {
        let Some((from_x, from, moved)) = self.drag else {
            return false;
        };
        if !moved && (x - from_x).abs() < px(DRAG_FROM) {
            return false;
        }
        self.drag = Some((from_x, from, true));
        self.dragged = true;
        self.picked = None;
        self.selection = Some((from.min(at_ms), from.max(at_ms)));
        true
    }
}

/// 按住拖超過這麼多像素才算拖曳，手抖的點一下照舊是點一下。
const DRAG_FROM: f32 = 4.;

impl Main {
    /// 讓圖可以按住拖曳選一段；`time` 把「幾秒前」換成時刻。
    pub(super) fn selectable<E: InteractiveElement>(
        graph: E,
        area: &ChartArea,
        span: f32,
        time: impl Fn(f32) -> u64 + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> E {
        let at = {
            let area = area.clone();
            move |x: Pixels| time(area.age_at(x, span))
        };
        let (down, moved, up, out) = (at.clone(), at.clone(), at.clone(), at);
        graph
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |m, event: &MouseDownEvent, _, _| {
                    let x = event.position.x;
                    m.perf.drag_start(x, down(x));
                }),
            )
            .on_mouse_move(cx.listener(move |m, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    m.perf.drag = None;
                } else if m.perf.drag_to(event.position.x, moved(event.position.x)) {
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |m, event: &MouseUpEvent, _, cx| {
                    if m.perf.drag_to(event.position.x, up(event.position.x)) {
                        cx.notify();
                    }
                    m.perf.drag = None;
                }),
            )
            // 拖到圖外面才放開：算到圖的邊上。
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |m, event: &MouseUpEvent, _, cx| {
                    if m.perf.drag_to(event.position.x, out(event.position.x)) {
                        cx.notify();
                    }
                    m.perf.drag = None;
                }),
            )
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
            selected: self
                .perf
                .selection()
                .filter(|_| self.perf.range == Range::HalfHour)
                .map(|(from, to)| {
                    let age = |at: u64| now.saturating_sub(at) as f32 / 1000.0;
                    (age(from), age(to))
                }),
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
                Default::default()
            } else {
                self.event_marks(now, span, cx)
            },
        };
        let down = area.clone();
        let moved = area.clone();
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
            .on_click(cx.listener(move |m, event: &ClickEvent, w, cx| {
                // 點兩下切換圖形摘要檢視。
                if event.click_count() == 2 && m.perf.summary == Summary::Off {
                    m.run(Command::Summary(Summary::Graph), w, cx);
                    return;
                }
                if m.perf.range == Range::HalfHour && !m.perf.dragged {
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
            }));
        if self.perf.range != Range::HalfHour {
            return graph.into_any_element();
        }
        let time = move |age: f32| now.saturating_sub((age * 1000.).round() as u64);
        Self::selectable(graph, &area, span, time, cx).into_any_element()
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

    /// 往回看：點住的那一刻最忙的程式。
    fn picked_panel(&self, colors: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.perf.range != Range::HalfHour {
            return None;
        }
        if self.perf.selection().is_some() {
            let card = self.selection_card(colors, cx)?;
            return Some(div().mx(px(16.)).mt(px(10.)).child(card).into_any_element());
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
            selected: None,
            clock: None,
            shades: Vec::new(),
            note: None,
            events: Vec::new(),
            marks: Default::default(),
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
