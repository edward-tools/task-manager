//! 單一程式的曲線：清單下面的那一塊。記什麼在 `tm_core::curves`。

use std::rc::Rc;
use std::sync::{Arc, MutexGuard, PoisonError};

use gpui_kit::TestSupportExt as _;
use gpui_kit::*;
use tm_core::curves::{Curves, METRICS, Sample, Who};
use tm_core::reading::DASH;
use tm_core::{ProcessKey, Snapshot, format, same_path, t};

use super::{Main, Page};
use crate::theme::{self, Palette, SMALL};
use crate::ui::chart::{ChartSpec, Curve, Series, chart};
use crate::ui::segment;

/// 打開中的那一個。
pub(super) struct Open {
    pub who: Who,
    pub name: SharedString,
}

/// 上一次畫好的五條線；沒有新資料就不重算（滑鼠移動、捲動都會重畫）。
pub(super) struct Drawn {
    who: Who,
    /// 資料到哪一刻、有幾筆。
    stamp: (u64, usize),
    latest: Sample,
    span: f32,
    lines: [Rc<Curve>; METRICS],
}

/// 打開的與釘住的；沒有的話什麼都不記。
impl Main {
    fn curves(&self) -> MutexGuard<'_, Curves> {
        self.companion
            .curves
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn wanted_curves(&self) -> Vec<Who> {
        let mut wanted: Vec<Who> = self
            .settings
            .pinned
            .iter()
            .map(|p| Who::Path(p.to_lowercase()))
            .collect();
        // 沒釘住的那一條只在看得到面板的兩頁取樣。
        if matches!(self.page, Page::Processes | Page::Details)
            && let Some(open) = &self.curve_open
            && !wanted.contains(&open.who)
        {
            wanted.push(open.who.clone());
        }
        wanted
    }

    pub(super) fn interrupt_curves(&mut self) {
        self.curves().interrupt();
    }

    /// 手上最新的一份：按住 Ctrl 凍結時畫面上的比較舊。
    pub(super) fn latest_snapshot(&self) -> Arc<Snapshot> {
        self.held.clone().unwrap_or_else(|| self.snapshot.clone())
    }

    pub(super) fn record_curves(&mut self, snapshot: &Snapshot) {
        let idle = self.curve_open.is_none() && self.settings.pinned.is_empty();
        if idle && self.curves().is_empty() {
            return;
        }
        let wanted = self.wanted_curves();
        let held = self.curve_open.as_ref().map(|open| open.who.clone());
        self.curves().record(snapshot, &wanted, held.as_ref());
    }

    pub(super) fn show_curve(&mut self, key: ProcessKey, cx: &mut Context<Self>) {
        let Some(process) = self.process(key) else {
            self.notice = Some(t!(perf::curve::gone).into());
            cx.notify();
            return;
        };
        self.curve_open = Some(Open {
            who: Who::of(process),
            name: crate::ui::clean(process.info.display_name().to_string(), false),
        });
        // 打開就有第一點，不用等下一次取樣。
        let snapshot = self.latest_snapshot();
        self.record_curves(&snapshot);
        cx.notify();
    }

    fn close_curve(&mut self, cx: &mut Context<Self>) {
        self.curve_open = None;
        self.curve_drawn.take();
        let snapshot = self.latest_snapshot();
        self.record_curves(&snapshot);
        cx.notify();
    }

    pub(super) fn is_pinned(&self, path: &str) -> bool {
        self.settings.pinned.iter().any(|p| same_path(p, path))
    }

    fn toggle_pin(&mut self, cx: &mut Context<Self>) {
        let Some(Open {
            who: Who::Path(path),
            ..
        }) = &self.curve_open
        else {
            return;
        };
        let path = path.clone();
        if self.is_pinned(&path) {
            self.unpin(&path, cx);
        } else {
            self.settings.pinned.push(path);
            self.pins_changed(cx);
        }
    }

    pub fn unpin(&mut self, path: &str, cx: &mut Context<Self>) {
        self.settings.pinned.retain(|p| !same_path(p, path));
        self.pins_changed(cx);
    }

    fn pins_changed(&mut self, cx: &mut Context<Self>) {
        self.save(cx);
        let snapshot = self.latest_snapshot();
        self.record_curves(&snapshot);
        self.refresh_view(cx);
        self.notify_mini(cx);
    }

    /// 這個程式現在要畫的線；資料跟上次一樣就沿用。
    fn drawn(&self, who: &Who) -> std::cell::Ref<'_, Option<Drawn>> {
        let curves = self.curves();
        let count = curves.samples(who).count();
        let at = curves.samples(who).last().map_or(0, |s| s.at_ms);
        let stale = self
            .curve_drawn
            .borrow()
            .as_ref()
            .is_none_or(|d| d.who != *who || d.stamp != (at, count));
        if stale {
            let samples: Vec<Sample> = curves.samples(who).copied().collect();
            let latest = samples.last().copied().unwrap_or_default();
            let first = samples.first().map_or(latest.at_ms, |s| s.at_ms);
            let lines = std::array::from_fn(|index| {
                let mut points: Vec<(f32, Option<f32>)> = Vec::with_capacity(samples.len());
                for s in &samples {
                    let age = (latest.at_ms - s.at_ms) as f32 / 1000.;
                    // 中斷過：插一個沒有值的點，線就斷開。
                    if s.gap_before && !points.is_empty() {
                        points.push((age + 0.001, None));
                    }
                    points.push((age, s.values[index].map(|v| v as f32)));
                }
                Rc::new(Curve::new(points))
            });
            self.curve_drawn.replace(Some(Drawn {
                who: who.clone(),
                stamp: (at, count),
                latest,
                // 剛打開時至少畫一分鐘寬，之後跟著記到的長度，最多 30 分鐘。
                span: ((latest.at_ms - first) as f32 / 1000.).max(60.),
                lines,
            }));
        }
        self.curve_drawn.borrow()
    }

    pub(super) fn curve_panel(&self, colors: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let open = self.curve_open.as_ref()?;
        let drawn = self.drawn(&open.who);
        let drawn = drawn.as_ref()?;
        let (latest, span) = (drawn.latest, drawn.span);

        let pinned = matches!(&open.who, Who::Path(p) if self.is_pinned(p));
        let note = match (&open.who, latest.processes) {
            (Who::Process(_), 0) => t!(perf::curve::ended).to_owned(),
            (Who::Process(_), _) => t!(perf::curve::no_path).to_owned(),
            (Who::Path(_), 0) => t!(perf::curve::not_running).to_owned(),
            (Who::Path(_), 1) => String::new(),
            (Who::Path(_), n) => t!(perf::curve::total(n)),
        };
        let header = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t!(perf::curve::title(&open.name))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(colors.muted)
                    .text_size(px(SMALL))
                    .child(note),
            )
            .children(matches!(open.who, Who::Path(_)).then(|| {
                segment(
                    "curve-pin",
                    if pinned {
                        t!(perf::curve::unpin)
                    } else {
                        t!(perf::curve::pin)
                    },
                    pinned,
                    colors,
                )
                .tab_index(0)
                .test_support()
                .on_click(cx.listener(|m, _, _, cx| m.toggle_pin(cx)))
            }))
            .child(
                segment("curve-close", t!(perf::curve::close), false, colors)
                    .tab_index(0)
                    .test_support()
                    .on_click(cx.listener(|m, _, _, cx| m.close_curve(cx))),
            );

        type Show = (&'static str, Hsla, fn(f32) -> String, Option<f32>);
        let shows: [Show; METRICS] = [
            ("CPU", colors.cpu, |v| format::percent(v.into()), Some(100.)),
            (
                t!(perf::device::memory),
                colors.memory,
                |v| format::megabytes(v.into()),
                None,
            ),
            (
                t!(perf::device::disk),
                colors.disk,
                |v| format::disk_rate(v.into()),
                None,
            ),
            (
                t!(perf::device::network),
                colors.network,
                |v| format::network_rate(v.into()),
                None,
            ),
            ("GPU", colors.gpu, |v| format::percent(v.into()), Some(100.)),
        ];
        let mut charts = div().flex().gap(px(24.));
        for (index, (title, color, unit, fixed)) in shows.into_iter().enumerate() {
            let curve = drawn.lines[index].clone();
            // 全是 0 的時候也要有刻度。
            let max = fixed.unwrap_or_else(|| (curve.peak * 1.2).max(1.));
            let value = latest.values[index].map_or_else(|| DASH.to_owned(), |v| unit(v as f32));
            let spec = ChartSpec {
                series: vec![Series {
                    label: title.into(),
                    color,
                    fill: true,
                    curve,
                }],
                max,
                span,
                format: unit,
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
            charts = charts.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .text_size(px(SMALL))
                            .child(div().text_color(colors.muted).child(title))
                            .child(value),
                    )
                    .child(
                        div()
                            .h(px(56.))
                            .border_b_1()
                            .border_color(colors.grid)
                            .child(chart(
                                ("curve", index),
                                spec,
                                &self.curve_areas[index],
                                colors,
                            )),
                    ),
            );
        }
        let since = t!(perf::curve::recent(span.round() as u64));
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(6.))
                .mx(px(theme::ROW_INSET))
                .mb(px(theme::ROW_INSET))
                .px(px(12.))
                .py(px(8.))
                .rounded(px(theme::ITEM_RADIUS))
                .border_1()
                .border_color(colors.border)
                .bg(colors.card)
                .child(header)
                .child(charts)
                .child(
                    div()
                        .text_color(colors.muted)
                        .text_size(px(SMALL))
                        .child(since),
                ),
        )
    }
}
