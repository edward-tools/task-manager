//! 折線圖：右邊是現在、往左是過去；多條線、格線、滑鼠停上去看數值。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::{format, t};

use crate::theme::{self, Palette, SMALL};
use crate::ui::icon;

/// 點數多於這個就直接連直線：點已經密到看不出折角。
const SMOOTH_LIMIT: usize = 150;

/// 兩個取樣點之間的三次貝茲控制點：兩端切線水平。
/// 曲線一定經過取樣點，而且高度不會超出這兩點，不會畫出沒發生過的高低值。
fn controls(a: Point<Pixels>, b: Point<Pixels>) -> (Point<Pixels>, Point<Pixels>) {
    let middle = (a.x + b.x) / 2.;
    (point(middle, a.y), point(middle, b.y))
}

/// 記住畫在哪裡，才能把滑鼠位置換成時間。
#[derive(Clone, Default)]
pub struct ChartArea(Rc<ChartState>);

#[derive(Default)]
struct ChartState {
    bounds: Cell<Bounds<Pixels>>,
    geometry: RefCell<Option<Geometry>>,
}

impl ChartArea {
    /// 滑鼠位置是幾秒前。
    pub fn age_at(&self, x: Pixels, span: f32) -> f32 {
        let area = self.0.bounds.get();
        let width = f32::from(area.size.width).max(1.);
        let from_right = f32::from(area.right() - x);
        (from_right / width).clamp(0., 1.) * span
    }

    /// 以畫面上離游標最近的曲線決定要回到哪個原始取樣點。
    pub fn compressed_age_at(&self, cursor: Point<Pixels>, span: f32) -> Option<f32> {
        let age = self.age_at(cursor.x, span);
        let state = self.0.geometry.borrow();
        let geometry = state.as_ref()?;
        geometry
            .series
            .iter()
            .filter_map(|series| {
                if !series.curve.compressed {
                    return None;
                }
                let &(peak, value) = point_at(&series.curve.points, age)?;
                let point = chart_point(geometry.bounds, geometry.span, geometry.max, peak, value?);
                let dx = f32::from(point.x - cursor.x);
                let dy = f32::from(point.y - cursor.y);
                Some((peak, dx * dx + dy * dy))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(peak, _)| peak)
    }
}

#[derive(Clone)]
pub struct Series {
    pub label: SharedString,
    pub color: Hsla,
    /// （距今秒數, 值），舊的在前；`None` 斷線。
    pub curve: Rc<Curve>,
    pub fill: bool,
}

pub struct Curve {
    points: Vec<(f32, Option<f32>)>,
    pub peak: f32,
    compressed: bool,
    /// 那一刻沒有值時，提示裡不列這條。
    optional: bool,
    /// 滑鼠離取樣點多少秒以內還算那一點。
    tolerance: f32,
}

impl Curve {
    pub fn new(points: Vec<(f32, Option<f32>)>) -> Self {
        let peak = points.iter().filter_map(|p| p.1).fold(0., f32::max);
        Self {
            points,
            peak,
            compressed: false,
            optional: false,
            tolerance: 4.5,
        }
    }

    /// 最新一個取樣點的值。
    pub fn last(&self) -> Option<f32> {
        self.points.last().and_then(|p| p.1)
    }

    /// 取樣點隔很開（跨日紀錄一格好幾分鐘）時放寬。
    pub fn with_tolerance(mut self, seconds: f32) -> Self {
        self.tolerance = seconds.max(4.5);
        self
    }

    pub fn optional(mut self, optional: bool) -> Self {
        self.optional = optional;
        self
    }

    pub fn with_compression(mut self, compressed: bool) -> Self {
        self.compressed = compressed;
        self
    }
}

fn chart_point(bounds: Bounds<Pixels>, span: f32, max: f32, age: f32, value: f32) -> Point<Pixels> {
    let height = f32::from(bounds.size.height);
    point(
        bounds.right() - px((age / span).min(1.) * f32::from(bounds.size.width)),
        bounds.bottom() - px(1. + (value / max.max(f32::EPSILON)).clamp(0., 1.) * (height - 2.)),
    )
}

struct Geometry {
    bounds: Bounds<Pixels>,
    span: f32,
    max: f32,
    series: Vec<Series>,
    paths: Vec<(Path, Background)>,
}

impl Geometry {
    fn matches(&self, spec: &ChartSpec, bounds: Bounds<Pixels>) -> bool {
        self.bounds == bounds
            && self.span == spec.span
            && self.max == spec.max
            && self.series.len() == spec.series.len()
            && self.series.iter().zip(&spec.series).all(|(old, new)| {
                Rc::ptr_eq(&old.curve, &new.curve) && old.fill == new.fill && old.color == new.color
            })
    }

    fn build(spec: &ChartSpec, bounds: Bounds<Pixels>) -> Self {
        let at = |age, value| chart_point(bounds, spec.span, spec.max, age, value);
        let mut paths = Vec::new();
        for series in &spec.series {
            for run in series.curve.points.split(|p| p.1.is_none()) {
                let mut points = run.iter().filter_map(|p| p.1.map(|v| at(p.0, v)));
                let Some(first) = points.next() else {
                    continue;
                };
                let Some(second) = points.next() else {
                    // 前後都是空白的單一點：畫一小段，才看得到。
                    let mut dot = PathBuilder::stroke(px(2.));
                    dot.move_to(point(first.x - px(1.5), first.y));
                    dot.line_to(point(first.x + px(1.5), first.y));
                    if let Ok(path) = dot.build() {
                        paths.push((path, series.color.into()));
                    }
                    continue;
                };
                let base = bounds.bottom();
                let smooth = run.len() <= SMOOTH_LIMIT;
                let width = if spec.grid { 2. } else { 1.6 };
                let mut stroke = PathBuilder::stroke(px(width));
                let mut area = series.fill.then(PathBuilder::fill);
                stroke.move_to(first);
                if let Some(area) = &mut area {
                    area.move_to(point(first.x, base));
                    area.line_to(first);
                }
                let mut last = first;
                for point in std::iter::once(second).chain(points) {
                    if smooth {
                        let (a, b) = controls(last, point);
                        stroke.cubic_bezier_to(point, a, b);
                        if let Some(area) = &mut area {
                            area.cubic_bezier_to(point, a, b);
                        }
                    } else {
                        stroke.line_to(point);
                        if let Some(area) = &mut area {
                            area.line_to(point);
                        }
                    }
                    last = point;
                }
                if let Some(mut area) = area {
                    area.line_to(point(last.x, base));
                    area.close();
                    if let Ok(path) = area.build() {
                        let fade = linear_gradient(
                            180.,
                            linear_color_stop(series.color.opacity(0.40), 0.),
                            linear_color_stop(series.color.opacity(0.02), 1.),
                        );
                        paths.push((path, fade));
                    }
                }
                if let Ok(path) = stroke.build() {
                    paths.push((path, series.color.into()));
                }
            }
        }
        Self {
            bounds,
            span: spec.span,
            max: spec.max,
            series: spec.series.clone(),
            paths,
        }
    }
}

pub struct ChartSpec {
    pub series: Vec<Series>,
    pub max: f32,
    /// 整張圖幾秒。
    pub span: f32,
    pub format: fn(f32) -> String,
    /// 格線跟著時間往左走。
    pub phase: f32,
    pub grid: bool,
    pub hover: Option<f32>,
    /// 往回看時點住的那一刻。
    pub marker: Option<f32>,
    /// 拖曳選起來的一段：（離右邊緣最遠幾秒, 最近幾秒）。
    pub selected: Option<(f32, f32)>,
    /// 現在是 Unix 毫秒幾點；有給的話提示顯示日期時間，不是「幾分幾秒前」。
    pub clock: Option<u64>,
    /// 畫淡色底的時段：（離右邊緣最遠幾秒, 最近幾秒）。
    pub shades: Vec<(f32, f32)>,
    /// 滑鼠停著的地方要多說的一句（例如「電腦睡眠」）。
    pub note: Option<&'static str>,
    /// 圖上的記號（提醒）：（離右邊緣幾秒, 滑鼠停在附近時多說的字）。
    pub events: Vec<(f32, SharedString)>,
    /// 事件時間軸的記號；擠在一起的同一種合成一個寫數量。
    pub marks: std::rc::Rc<Vec<Mark>>,
}

/// 一則事件時間軸的記號。
pub struct Mark {
    /// 離右邊緣幾秒。
    pub age: f32,
    pub kind: MarkKind,
    pub text: SharedString,
}

/// 記號的種類：問題、AI 動作、其他三列裡的「變動」各一種樣子。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    /// Windows 事件（琥珀色方形）。
    Problem,
    /// AI 動作（紫色圓形）。
    Ai,
    /// Windows 更新、安裝與移除、開關機、出事存證：白底加框的小圖示。
    Update,
    Install,
    Power,
    Incident,
}

impl MarkKind {
    /// 畫在第幾列。
    fn row(self) -> usize {
        match self {
            Self::Problem => 0,
            Self::Ai => 1,
            Self::Update | Self::Install | Self::Power | Self::Incident => 2,
        }
    }

    /// 「變動」那一列的圖示。
    pub fn icon(self) -> Option<IconName> {
        match self {
            Self::Problem | Self::Ai => None,
            Self::Update => Some(IconName::RefreshCw),
            Self::Install => Some(IconName::Package),
            Self::Power => Some(IconName::Power),
            Self::Incident => Some(IconName::Camera),
        }
    }
}

/// 記號中心至少隔這麼遠（三位數的記號約 22 寬）。
const CLUSTER: f32 = 24.;

/// 擠在一起的事件：（中心離左緣幾像素, 各則的字, 新的在前）。
pub(crate) fn clusters(marks: &[Mark], row: usize, span: f32, width: f32) -> Vec<Cluster> {
    let edge = CLUSTER / 2.;
    let mut placed: Vec<(f32, &Mark)> = marks
        .iter()
        .filter(|m| m.kind.row() == row && m.age <= span)
        // 先收進左右邊界再分群，邊上的兩個記號才不會疊在一起。
        .map(|m| {
            let x = width - m.age / span * width;
            (x.clamp(edge, (width - edge).max(edge)), m)
        })
        .collect();
    // 左到右。
    placed.sort_by(|a, b| a.0.total_cmp(&b.0));
    // 記號畫在那一群最左邊那一則的位置，兩個記號一定隔得開。
    let mut found: Vec<Cluster> = Vec::new();
    for (x, mark) in placed {
        match found.last_mut() {
            Some(held) if x - held.x <= CLUSTER => {
                held.texts.push(mark.text.clone());
                if held.kind != mark.kind {
                    held.mixed = true;
                }
            }
            _ => found.push(Cluster {
                x,
                kind: mark.kind,
                mixed: false,
                texts: vec![mark.text.clone()],
            }),
        }
    }
    // 收的時候往後放，最後倒過來（每筆往前插的話，一群很多筆會很慢）。
    for held in &mut found {
        held.texts.reverse();
    }
    found
}

pub(crate) struct Cluster {
    x: f32,
    kind: MarkKind,
    /// 一群裡不只一種。
    mixed: bool,
    /// 新的在前。
    texts: Vec<SharedString>,
}

/// 離指定秒數最近的值。
pub fn value_at(curve: &Curve, age: f32) -> Option<f32> {
    point_at(&curve.points, age)
        .filter(|p| (p.0 - age).abs() <= curve.tolerance)
        .and_then(|p| p.1)
}

fn point_at(points: &[(f32, Option<f32>)], age: f32) -> Option<&(f32, Option<f32>)> {
    let after = points.partition_point(|p| p.0 > age);
    [after.checked_sub(1), Some(after)]
        .into_iter()
        .flatten()
        .filter_map(|i| points.get(i))
        .min_by(|a, b| (a.0 - age).abs().total_cmp(&(b.0 - age).abs()))
}

/// 自動刻度：1、2、5 的倍數。
pub fn nice_max(value: f32, floor: f32) -> f32 {
    let value = value.max(floor);
    let magnitude = 10f32.powf(value.log10().floor());
    [1., 2., 5., 10.]
        .into_iter()
        .map(|step| step * magnitude)
        .find(|candidate| *candidate >= value)
        .unwrap_or(value)
}

fn paint(
    spec: &ChartSpec,
    bounds: Bounds<Pixels>,
    state: &ChartState,
    colors: Palette,
    window: &mut Window,
) {
    let left = f32::from(bounds.left());
    let top = f32::from(bounds.top());
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    if width < 2. || height < 2. {
        return;
    }
    let line_quad = |x: f32, y: f32, w: f32, h: f32, color: Hsla, window: &mut Window| {
        window.paint_quad(fill(
            Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
            color,
        ));
    };
    if spec.grid {
        // 虛線格線：橫的四等分，直的跟著時間往左走。
        let dashed = |x: f32, y: f32, w: f32, h: f32, window: &mut Window| {
            window.paint_quad(quad(
                Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
                px(0.),
                transparent_black(),
                Edges {
                    top: px(if h <= 1. { 1. } else { 0. }),
                    left: px(if w <= 1. { 1. } else { 0. }),
                    ..Default::default()
                },
                colors.grid,
                BorderStyle::Dashed,
            ));
        };
        for i in 1..4 {
            let y = (top + height * i as f32 / 4.).round();
            dashed(left, y, width, 1., window);
        }
        let step = spec.span / 6.;
        let mut age = step - spec.phase.rem_euclid(step);
        while age < spec.span {
            let x = (left + width - age / spec.span * width).round();
            dashed(x, top, 1., height, window);
            age += step;
        }
    }
    for &(from, to) in &spec.shades {
        let x = |age: f32| left + width - (age / spec.span).clamp(0., 1.) * width;
        let (a, b) = (x(from), x(to));
        line_quad(a, top, b - a, height, colors.muted.opacity(0.14), window);
    }
    if let Some((from, to)) = spec.selected {
        let x = |age: f32| left + width - (age / spec.span).clamp(0., 1.) * width;
        let (a, b) = (x(from), x(to));
        line_quad(a, top, b - a, height, colors.cpu.opacity(0.20), window);
        for edge in [a, b - 1.] {
            line_quad(edge.max(left), top, 1., height, colors.cpu, window);
        }
    }
    let mut geometry = state.geometry.borrow_mut();
    if !geometry
        .as_ref()
        .is_some_and(|old| old.matches(spec, bounds))
    {
        *geometry = Some(Geometry::build(spec, bounds));
    }
    if let Some(geometry) = &*geometry {
        for (path, color) in &geometry.paths {
            window.paint_path(path.clone(), *color);
        }
    }
    for &(age, _) in spec.events.iter().filter(|e| e.0 <= spec.span) {
        let x = (left + width - age / spec.span * width - 3.)
            .round()
            .clamp(left, left + width - 6.);
        line_quad(x, top, 6., 9., colors.warning, window);
    }
    for (age, color) in [(spec.marker, colors.warning), (spec.hover, colors.muted)] {
        if let Some(age) = age.filter(|a| *a <= spec.span) {
            let x = (left + width - age / spec.span * width)
                .round()
                .min(left + width - 2.);
            line_quad(x, top, 2., height, color, window);
        }
    }
    if spec.grid {
        line_quad(left, top + height - 1., width, 1., colors.grid, window);
    }
}

/// 事件時間軸兩種來源的顏色（記號、清單的類別字、圖例共用）。
pub fn mark_color(kind: MarkKind, colors: Palette) -> Hsla {
    match kind {
        MarkKind::Problem => colors.warning,
        MarkKind::Ai => colors.memory,
        MarkKind::Update => colors.cpu,
        MarkKind::Install => colors.disk,
        MarkKind::Power => colors.muted,
        MarkKind::Incident => colors.text,
    }
}

/// 游標離記號中心多近算停在上面，以及一次最多寫幾則。
const MARK_REACH: f32 = 4.;
const MARKS_SHOWN: usize = 5;

/// 回傳的元素填滿外層；滑鼠事件由呼叫端掛上。
pub fn chart(
    id: impl Into<ElementId>,
    spec: ChartSpec,
    area: &ChartArea,
    colors: Palette,
) -> Stateful<Div> {
    let area = area.clone();
    let width = f32::from(area.0.bounds.get().size.width);
    let label = spec.hover.map(|age| {
        let from_right = age / spec.span * width;
        let mut card = div()
            .absolute()
            .top(px(6.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(theme::ITEM_RADIUS))
            .border_1()
            .border_color(colors.border)
            .bg(colors.menu)
            .shadow_md()
            .text_size(px(SMALL))
            .whitespace_nowrap()
            .child(
                div().text_color(colors.muted).child(
                    spec.clock
                        .and_then(|now| {
                            tm_win::window::local_time(now.saturating_sub((age * 1000.) as u64))
                        })
                        .unwrap_or_else(|| format::ago(age.round() as u64)),
                ),
            );
        for series in &spec.series {
            let found = value_at(&series.curve, age);
            if found.is_none() && series.curve.optional {
                continue;
            }
            let value = found.map_or_else(|| "—".to_owned(), spec.format);
            card = card.child(
                div()
                    .flex()
                    .gap(px(6.))
                    .items_center()
                    .child(div().size(px(8.)).rounded(px(2.)).bg(series.color))
                    .child(format!("{}{}{value}", series.label, t!(perf::gap))),
            );
        }
        if let Some(note) = spec.note {
            card = card.child(
                div()
                    .id("chart-note")
                    .test_support()
                    .text_color(colors.muted)
                    .child(note),
            );
        }
        // 停在畫出來的記號上才寫是哪一則，近的在前。位置算法跟畫記號的一樣。
        let cursor = width - from_right;
        let mut near: Vec<(f32, &SharedString)> = spec
            .events
            .iter()
            .filter(|e| e.0 <= spec.span)
            .filter_map(|(at, text)| {
                let left = (width - at / spec.span * width - 3.)
                    .round()
                    .clamp(0., (width - 6.).max(0.));
                let away = (left + 3. - cursor).abs();
                (away <= MARK_REACH).then_some((away, text))
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (index, (_, text)) in near.iter().take(MARKS_SHOWN).enumerate() {
            card = card.child(
                div()
                    .id(("chart-alert", index))
                    .test_support()
                    .text_color(colors.warning)
                    .child((*text).clone()),
            );
        }
        if near.len() > MARKS_SHOWN {
            card = card.child(
                div()
                    .text_color(colors.muted)
                    .child(t!(perf::chart::more_alerts(near.len() - MARKS_SHOWN))),
            );
        }
        let all = (0..3).flat_map(|row| clusters(&spec.marks, row, spec.span, width));
        for (index, Cluster { x, texts, .. }) in all.enumerate() {
            if (x - cursor).abs() > CLUSTER / 2. {
                continue;
            }
            for (line, text) in texts.iter().take(MARKS_SHOWN).enumerate() {
                card = card.child(
                    div()
                        .id(("chart-event-text", index * MARKS_SHOWN + line))
                        .test_support()
                        .child(text.clone()),
                );
            }
            if texts.len() > MARKS_SHOWN {
                card = card.child(
                    div()
                        .text_color(colors.muted)
                        .child(t!(events::list::marks(texts.len() - MARKS_SHOWN))),
                );
            }
        }
        // 線在左半邊就把說明放右邊。
        if from_right > width / 2. {
            card.right((px(from_right - t!(perf::width::chart_card))).max(px(6.)))
        } else {
            card.right(px(from_right + 10.))
        }
    });
    // 上一次畫出來的寬度；第一次還沒有，下一次重畫就有。
    // 三種各排一列，不會互相蓋住。
    let mut dots = Vec::new();
    if width > CLUSTER {
        for (row, name) in ["chart-event", "chart-ai", "chart-change"]
            .into_iter()
            .enumerate()
        {
            for (index, found) in clusters(&spec.marks, row, spec.span, width)
                .into_iter()
                .enumerate()
            {
                let count = found.texts.len();
                let many = count > 1;
                let kind = found.kind;
                let change = row == 2;
                let size = if many || change { 14. } else { 10. };
                let color = if found.mixed {
                    colors.text
                } else {
                    mark_color(kind, colors)
                };
                let mark = div()
                    .id((name, index))
                    .test_support()
                    .absolute()
                    .top(px(row as f32 * 16.))
                    .left(px((found.x - size / 2.).round()))
                    .h(px(size))
                    .min_w(px(size))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(!change, |this| this.bg(color))
                    // 方形加框，跟提醒的琥珀色直條分開。
                    .when(kind == MarkKind::Ai, |this| this.rounded_full())
                    .when(kind == MarkKind::Problem, |this| {
                        this.border_1().border_color(colors.text)
                    })
                    .when(change, |this| {
                        this.bg(colors.card)
                            .border_1()
                            .border_color(color)
                            .rounded(px(3.))
                    })
                    .when(many, |this| {
                        this.px(px(2.))
                            .text_size(px(9.5))
                            .line_height(px(10.))
                            .text_color(if change { color } else { colors.accent_text })
                            .child(count.to_string())
                    })
                    .when_some(kind.icon().filter(|_| !many), |this, name| {
                        this.child(icon(name, 10., color))
                    });
                dots.push(mark);
            }
        }
    }
    let bounds_out = area.clone();
    div()
        .id(id)
        .relative()
        .size_full()
        .child(
            canvas(
                move |bounds, _, _| bounds_out.0.bounds.set(bounds),
                move |bounds, _, window, _| paint(&spec, bounds, &area.0, colors, window),
            )
            .size_full(),
        )
        .children(dots)
        .when_some(label, |this, label| this.child(label))
}

#[cfg(test)]
mod tests {
    // 不用 `*`：gpui 的 `test` 巨集會蓋掉 Rust 的。
    use super::{Curve, controls, nice_max, value_at};
    use gpui_kit::{point, px};

    /// 平滑曲線只能在兩個取樣點的高度之間走，端點就是取樣點。
    #[test]
    fn the_curve_never_leaves_the_range_of_its_two_samples() {
        for (a, b) in [(10., 90.), (90., 10.), (50., 50.)] {
            let (from, to) = (point(px(0.), px(a)), point(px(8.), px(b)));
            let (c1, c2) = controls(from, to);
            for step in 0..=100 {
                let t = step as f32 / 100.;
                let u = 1. - t;
                let y = [from.y, c1.y, c2.y, to.y]
                    .into_iter()
                    .zip([u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t])
                    .map(|(y, weight)| f32::from(y) * weight)
                    .sum::<f32>();
                assert!(
                    y >= f32::min(a, b) - 0.001 && y <= f32::max(a, b) + 0.001,
                    "{a}->{b} at {t}: {y}"
                );
            }
        }
    }

    #[test]
    fn scale_and_lookup() {
        assert_eq!(nice_max(3.2, 1.), 5.);
        assert_eq!(nice_max(0., 100.), 100.);
        let points = Curve::new(vec![(10., Some(1.)), (5., None), (0., Some(3.))]);
        assert_eq!(value_at(&points, 1.), Some(3.));
        assert_eq!(value_at(&points, 5.), None);
        assert_eq!(value_at(&points, 100.), None);
        // 跨日紀錄一格好幾分鐘：放寬後點在兩格之間也有值。
        let wide = Curve::new(vec![(360., Some(1.)), (180., None)]).with_tolerance(90.);
        assert_eq!(value_at(&wide, 300.), Some(1.));
        assert_eq!(value_at(&wide, 200.), None);
    }
}
