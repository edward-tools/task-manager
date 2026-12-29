//! 小視窗：幾項即時數值（可固定在最上層），或圖形摘要檢視（只剩一張圖）。
//! 資料都是主視窗那一份，不另外取。

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::format;
use tm_core::history::Trace;
use tm_core::reading::{DASH, sum_known};
use tm_core::settings::{MINI_ITEMS, WindowPlace};

use super::performance::Summary;
use super::{Command, Main};
use crate::theme::{self, Palette, SMALL, TEXT, UI_FONT};
use crate::ui::chart::{ChartArea, ChartSpec, Curve, Series, chart, nice_max};
use crate::ui::popup::{self, Item};
use crate::ui::{icon, line, tip};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MiniKind {
    /// 幾項數值各一列。
    Panel,
    /// 只剩目前裝置的圖；點兩下回主視窗。
    Graph,
}

impl MiniKind {
    fn default_size(self) -> Size<Pixels> {
        match self {
            Self::Panel => size(px(260.), px(248.)),
            Self::Graph => size(px(380.), px(240.)),
        }
    }
}

/// 主視窗手上的小視窗。
pub(super) struct Opened {
    pub window: AnyWindowHandle,
    pub view: WeakEntity<Mini>,
}

pub struct Mini {
    main: WeakEntity<Main>,
    pub kind: MiniKind,
    pub(super) native: Option<isize>,
    menu: Option<Point<Pixels>>,
    menu_scroll: ScrollHandle,
    focus: FocusHandle,
    areas: Vec<ChartArea>,
    hover: Option<f32>,
    place_generation: u64,
    /// 這個視窗現在套用的是不是最上層。
    on_top: bool,
}

/// 一列：名稱、現在的值、顏色、最近 60 秒。
struct Row {
    id: &'static str,
    label: &'static str,
    value: String,
    color: Hsla,
    points: Vec<(f32, Option<f32>)>,
    max: Option<f32>,
}

fn largest(values: impl Iterator<Item = Option<f32>>) -> Option<f32> {
    values.flatten().reduce(f32::max)
}

fn percent(value: f32) -> String {
    format!("{value:.0}%")
}

impl Main {
    fn mini_rows(&self, colors: Palette) -> Vec<Row> {
        let perf = &self.snapshot.perf;
        let total = self.snapshot.hardware.memory_total;
        let total_gb = (total as f64 / format::GIB) as f32;
        let series =
            |read: &dyn Fn(&Trace) -> Option<f32>| self.shown_history().series(60_000, read);
        let text = |v: Option<f32>| v.map_or_else(|| DASH.to_owned(), percent);
        MINI_ITEMS
            .iter()
            .filter(|(id, _)| !self.settings.mini.hidden.iter().any(|h| h == id))
            .map(|&(id, label)| {
                let (value, color, points, max) = match id {
                    "cpu" => (
                        text(perf.cpu.total.get().copied()),
                        colors.cpu,
                        series(&|p| p.cpu),
                        Some(100.),
                    ),
                    "memory" => (
                        perf.memory.in_use.text(|used| {
                            format!(
                                "{:.1}/{:.1} GB",
                                *used as f64 / format::GIB,
                                total as f64 / format::GIB
                            )
                        }),
                        colors.memory,
                        series(&|p| p.memory_in_use.map(|v| (f64::from(v) / format::GIB) as f32)),
                        Some(total_gb),
                    ),
                    "disk" => (
                        text(largest(perf.disks.iter().map(|d| d.active.get().copied()))),
                        colors.disk,
                        series(&|p| largest(p.disks.iter().map(|d| d.active))),
                        Some(100.),
                    ),
                    "network" => {
                        let short = |v: Option<f64>| {
                            v.map_or_else(|| DASH.to_owned(), |v| format!("{:.1}", v / 1e6))
                        };
                        let networks: Vec<_> =
                            tm_core::counted(&perf.networks, |n| n.is_virtual).collect();
                        let up = sum_known(networks.iter().map(|n| n.send_bps.map(|v| v as f64)));
                        let down =
                            sum_known(networks.iter().map(|n| n.receive_bps.map(|v| v as f64)));
                        (
                            format!(
                                "↑{} ↓{} Mbps",
                                short(up.get().copied()),
                                short(down.get().copied())
                            ),
                            colors.network,
                            series(&|p| {
                                tm_core::counted(&p.networks, |n| n.is_virtual)
                                    .flat_map(|n| [n.send, n.receive])
                                    .flatten()
                                    .reduce(|a, b| a + b)
                            }),
                            None,
                        )
                    }
                    _ => (
                        text(largest(
                            perf.gpus.iter().map(|g| g.utilization.get().copied()),
                        )),
                        colors.gpu,
                        series(&|p| largest(p.gpus.iter().map(|g| g.usage))),
                        Some(100.),
                    ),
                };
                Row {
                    id,
                    label,
                    value,
                    color,
                    points,
                    max,
                }
            })
            .collect()
    }

    fn mini_menu(&self, kind: MiniKind) -> Vec<Item<Command>> {
        let mut items = Vec::new();
        match kind {
            MiniKind::Panel => {
                items.extend(MINI_ITEMS.iter().map(|&(id, label)| {
                    let shown = !self.settings.mini.hidden.iter().any(|h| h == id);
                    Item::new(label, Command::MiniItem(id)).checked(shown)
                }));
            }
            MiniKind::Graph => {
                let device = self.perf.device;
                items.extend(self.devices().into_iter().map(|(name, d)| {
                    Item::new(format!("檢視：{name}"), Command::Device(d)).checked(device == d)
                }));
            }
        }
        items.push(Item::Separator);
        items.push(Item::new("最上層顯示", Command::MiniPin).checked(!self.settings.mini.unpinned));
        items.push(match kind {
            MiniKind::Panel => Item::new("開啟主視窗", Command::OpenMain),
            MiniKind::Graph => Item::new("回到完整畫面", Command::Summary(Summary::Off)),
        });
        if kind == MiniKind::Panel {
            items.push(Item::new("關閉小視窗", Command::MiniClose));
        }
        items
    }

    fn mini_bounds(&self, kind: MiniKind, cx: &App) -> Bounds<Pixels> {
        let saved = match kind {
            MiniKind::Panel => self.settings.mini.place,
            MiniKind::Graph => self.settings.mini.graph_place,
        };
        let size = kind.default_size();
        if let Some(place) = saved {
            let bounds = Bounds::new(
                point(px(place.x as f32), px(place.y as f32)),
                gpui_kit::size(px(place.width as f32), px(place.height as f32)),
            );
            let grip = point(bounds.center().x, bounds.top() + px(10.));
            if cx.displays().iter().any(|d| d.bounds().contains(&grip)) {
                return bounds;
            }
        }
        // 第一次（或原來那個螢幕不在了）：主螢幕右下角。
        match cx.primary_display() {
            Some(display) => {
                let screen = display.bounds();
                let corner = point(
                    screen.right() - size.width - px(24.),
                    screen.bottom() - size.height - px(72.),
                );
                Bounds::new(corner, size)
            }
            None => Bounds::centered(None, size, cx),
        }
    }

    /// 開小視窗；已經開著另一種就換掉。
    pub(super) fn open_mini(&mut self, kind: MiniKind, cx: &mut Context<Self>) {
        if self.mini_kind == Some(kind) {
            return;
        }
        self.close_mini(cx);
        self.mini_kind = Some(kind);
        self.send_mini(true);
        let bounds = self.mini_bounds(kind, cx);
        let main = cx.entity().downgrade();
        let pinned = !self.settings.mini.unpinned;
        let choice = self.theme();
        // 不搶焦點：截圖、量測時也不會打斷正在打字的人。
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(200.), px(130.))),
            focus: false,
            is_minimizable: false,
            titlebar: Some(TitlebarOptions {
                title: Some("工作管理員 TM 小視窗".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        cx.defer(move |cx| {
            // 視窗內容晚一點才建，用共用的格子把它帶回來。
            let built = Rc::new(RefCell::new(None));
            let (owner, slot) = (main.clone(), built.clone());
            let opening = cx.open_window(options, move |window, cx| {
                let mini = cx.new(|cx| Mini::new(owner, kind, window, cx));
                theme::apply(choice, window, cx);
                if let Some(native) = crate::native_handle(window) {
                    tm_win::window::keep_on_screen(native);
                    if pinned {
                        tm_win::window::set_topmost(native, true);
                    }
                    mini.update(cx, |mini, _| mini.native = Some(native));
                }
                mini.update(cx, |mini, _| mini.on_top = pinned);
                *slot.borrow_mut() = Some(mini.downgrade());
                cx.new(|cx| gpui_kit::base::Root::new(mini, window, cx))
            });
            cx.spawn(async move |cx| {
                let opened = opening.await;
                let view = built.borrow_mut().take();
                let _ = main.update(cx, |main, cx| match (opened, view) {
                    (Ok(window), Some(view)) => {
                        let window: AnyWindowHandle = window.into();
                        // 開的期間又改了主意。
                        if main.mini_kind == Some(kind) && main.mini.is_none() {
                            main.mini = Some(Opened { window, view });
                        } else {
                            let _ = window.update(cx, |_, w, _| w.remove_window());
                        }
                    }
                    _ => {
                        main.mini_gone(cx);
                        main.notice = Some("小視窗開不起來".into());
                    }
                });
            })
            .detach();
        });
    }

    /// 關掉小視窗（不決定主視窗要不要回來）。
    pub(super) fn close_mini(&mut self, cx: &mut Context<Self>) {
        self.mini_kind = None;
        self.send_mini(false);
        self.save_mini_place();
        if let Some(opened) = self.mini.take() {
            cx.defer(move |cx| {
                let _ = opened.window.update(cx, |_, w, _| w.remove_window());
            });
        }
    }

    /// 小視窗自己沒了（按 Alt+F4、或開不起來）。
    fn mini_gone(&mut self, cx: &mut Context<Self>) {
        let was = self.mini_kind.take();
        self.mini = None;
        self.send_mini(false);
        self.save_mini_place();
        if was == Some(MiniKind::Graph) {
            // 圖形摘要把主視窗藏起來了，要叫回來。
            self.perf.summary = Summary::Off;
            self.show_main(true, cx);
        }
    }

    /// 小視窗按的指令。不走 [`Main::run`]：那會把主視窗上開著的對話框收掉。
    fn mini_command(&mut self, command: Command, cx: &mut Context<Self>) {
        match command {
            Command::MiniPin => self.toggle_mini_pin(cx),
            Command::MiniItem(id) => self.toggle_mini_item(id, cx),
            Command::MiniClose if self.mini_kind == Some(MiniKind::Graph) => {
                self.set_summary(Summary::Off, cx);
            }
            Command::MiniClose => self.close_mini(cx),
            Command::Summary(view) => self.set_summary(view, cx),
            Command::OpenMain => self.show_main(true, cx),
            Command::Device(device) => self.choose_device(device, cx),
            _ => {}
        }
    }

    pub(super) fn notify_mini(&self, cx: &mut Context<Self>) {
        if let Some(opened) = &self.mini {
            let _ = opened.view.update(cx, |_, cx| cx.notify());
        }
    }

    /// 小視窗的視窗控制代碼（測試用）。
    pub fn mini_window(&self) -> Option<AnyWindowHandle> {
        self.mini.as_ref().map(|m| m.window)
    }

    pub fn mini_kind(&self) -> Option<MiniKind> {
        self.mini_kind
    }

    /// 開著的小視窗是不是在最上層（測試用）。
    pub fn mini_on_top(&self, cx: &App) -> Option<bool> {
        let view = self.mini.as_ref()?.view.upgrade()?;
        Some(view.read(cx).on_top)
    }

    /// 螢幕改變：小視窗搬回看得到的地方。
    pub(super) fn mini_keep_on_screen(&self, cx: &App) {
        if let Some(native) = self
            .mini
            .as_ref()
            .and_then(|m| m.view.upgrade())
            .and_then(|v| v.read(cx).native)
        {
            tm_win::window::keep_on_screen(native);
        }
    }

    pub(super) fn toggle_mini_pin(&mut self, cx: &mut Context<Self>) {
        self.settings.mini.unpinned = !self.settings.mini.unpinned;
        self.apply_mini_pin(cx);
        self.save(cx);
    }

    pub(super) fn apply_mini_pin(&self, cx: &mut App) {
        let on = !self.settings.mini.unpinned;
        if let Some(view) = self.mini.as_ref().and_then(|m| m.view.upgrade()) {
            view.update(cx, |mini, cx| {
                mini.on_top = on;
                if let Some(native) = mini.native {
                    tm_win::window::set_topmost(native, on);
                }
                cx.notify();
            });
        }
    }

    /// 小視窗移過、改過大小但還沒寫進檔案的，現在寫（不等停下來那一下）。
    pub(super) fn save_mini_place(&mut self) {
        let (now, saved) = (&self.settings.mini, &self.saved.mini);
        if now.place == saved.place && now.graph_place == saved.graph_place {
            return;
        }
        if let Some(store) = &self.store
            && store.save_changes(&self.saved, &self.settings).is_ok()
        {
            self.saved = self.settings.clone();
        }
    }

    pub(super) fn toggle_mini_item(&mut self, id: &str, cx: &mut Context<Self>) {
        let hidden = &mut self.settings.mini.hidden;
        match hidden.iter().position(|h| h == id) {
            Some(at) => {
                hidden.remove(at);
            }
            None => hidden.push(id.to_owned()),
        }
        self.save(cx);
        self.notify_mini(cx);
    }

    fn set_mini_place(&mut self, kind: MiniKind, place: WindowPlace) -> bool {
        let slot = match kind {
            MiniKind::Panel => &mut self.settings.mini.place,
            MiniKind::Graph => &mut self.settings.mini.graph_place,
        };
        let changed = *slot != Some(place);
        *slot = Some(place);
        changed
    }
}

impl Mini {
    fn new(
        main: WeakEntity<Main>,
        kind: MiniKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.on_release(|mini, cx| {
            let Some(main) = mini.main.upgrade() else {
                return;
            };
            let released = mini.kind;
            main.update(cx, |main, cx| {
                // 主視窗自己關掉、換掉的那一個不算。
                let current = main
                    .mini
                    .as_ref()
                    .is_some_and(|m| m.view.upgrade().is_none());
                if current && main.mini_kind == Some(released) {
                    main.mini_gone(cx);
                }
            });
        })
        .detach();
        cx.observe_window_bounds(window, |this, window, cx| this.bounds_changed(window, cx))
            .detach();
        window.set_window_title("工作管理員 TM 小視窗");
        Self {
            main,
            kind,
            native: None,
            menu: None,
            menu_scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            areas: Vec::new(),
            hover: None,
            place_generation: 0,
            on_top: false,
        }
    }

    fn bounds_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let WindowBounds::Windowed(bounds) = window.window_bounds() else {
            return;
        };
        let place = WindowPlace {
            x: f32::from(bounds.origin.x).round() as i32,
            y: f32::from(bounds.origin.y).round() as i32,
            width: f32::from(bounds.size.width).round() as i32,
            height: f32::from(bounds.size.height).round() as i32,
            maximized: false,
        };
        if place.x <= -10_000 || place.width < 100 {
            return;
        }
        let kind = self.kind;
        let changed = self
            .main
            .update(cx, |main, _| main.set_mini_place(kind, place));
        if !matches!(changed, Ok(true)) {
            return;
        }
        // 拖曳中會一直進來，停下來才寫檔。
        self.place_generation += 1;
        let generation = self.place_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(600))
                .await;
            let _ = this.update(cx, |mini, cx| {
                if mini.place_generation == generation {
                    let _ = mini.main.update(cx, |main, cx| main.save(cx));
                }
            });
        })
        .detach();
    }

    /// 指令交給主視窗做。
    fn send(&mut self, command: Command, cx: &mut Context<Self>) {
        self.menu = None;
        cx.notify();
        let main = self.main.clone();
        cx.defer(move |cx| {
            let _ = main.update(cx, |main, cx| {
                main.mini_command(command, cx);
                main.notify_mini(cx);
            });
        });
    }

    fn area(&mut self, slot: usize) -> ChartArea {
        if self.areas.len() <= slot {
            self.areas.resize_with(slot + 1, ChartArea::default);
        }
        self.areas[slot].clone()
    }

    fn button(
        &self,
        id: &'static str,
        name: IconName,
        label: &'static str,
        on: bool,
        colors: Palette,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .occlude()
            .size(px(22.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(theme::CHIP_RADIUS))
            .when(on, |this| this.bg(colors.pill))
            .hover(|s| s.bg(colors.hover))
            .tooltip(tip(label))
            .child(icon(
                name,
                13.,
                if on { colors.accent } else { colors.muted },
            ))
    }
}

impl Render for Mini {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme::palette(cx);
        let root = div()
            .id("mini-root")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.content)
            .border_1()
            .border_color(colors.border)
            .font_family(UI_FONT)
            .text_size(px(TEXT))
            .line_height(px(18.))
            .text_color(colors.text);
        let Some(main) = self.main.upgrade() else {
            return root;
        };
        let kind = self.kind;
        let (title, pinned, rows, graph, items) = {
            let main = main.read(cx);
            let pinned = !main.settings.mini.unpinned;
            let rows = match kind {
                MiniKind::Panel => main.mini_rows(colors),
                MiniKind::Graph => Vec::new(),
            };
            let graph = (kind == MiniKind::Graph).then(|| main.summary_spec(colors));
            let title = graph.as_ref().map_or_else(
                || "工作管理員 TM".to_owned(),
                |g| format!("{}　{}", g.0, g.1),
            );
            let items = self.menu.map(|_| main.mini_menu(kind));
            (title, pinned, rows, graph.map(|g| g.2), items)
        };
        let header = div()
            .flex_shrink_0()
            .h(px(28.))
            .flex()
            .items_center()
            .gap(px(2.))
            .pl(px(10.))
            .pr(px(4.))
            .child(
                line(title)
                    .flex_1()
                    .text_size(px(SMALL))
                    .text_color(colors.muted),
            )
            .child(
                self.button("mini-pin", IconName::Pin, "最上層顯示", pinned, colors)
                    .test_support()
                    .on_click(cx.listener(|m, _, _, cx| m.send(Command::MiniPin, cx))),
            )
            .child(
                self.button(
                    "mini-open",
                    IconName::Maximize2,
                    "回到主視窗",
                    false,
                    colors,
                )
                .test_support()
                .on_click(cx.listener(|m, _, _, cx| {
                    let command = match m.kind {
                        MiniKind::Panel => Command::OpenMain,
                        MiniKind::Graph => Command::Summary(Summary::Off),
                    };
                    m.send(command, cx);
                })),
            )
            .child(
                self.button("mini-close", IconName::X, "關閉", false, colors)
                    .test_support()
                    .on_click(cx.listener(|m, _, _, cx| m.send(Command::MiniClose, cx))),
            );
        let body = match graph {
            Some(mut spec) => {
                spec.hover = self.hover;
                let area = self.area(0);
                let moved = area.clone();
                let span = spec.span;
                div()
                    .id("summary")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .px(px(8.))
                    .pb(px(8.))
                    .child(
                        chart("mini-graph", spec, &area, colors)
                            .on_mouse_move(cx.listener(move |m, event: &MouseMoveEvent, _, cx| {
                                m.hover = Some(moved.age_at(event.position.x, span));
                                cx.notify();
                            }))
                            .on_hover(cx.listener(|m, inside: &bool, _, cx| {
                                if !inside {
                                    m.hover = None;
                                    cx.notify();
                                }
                            })),
                    )
            }
            None => {
                let empty = rows.is_empty();
                let narrow = f32::from(window.viewport_size().width) < 230.;
                let mut list = div()
                    .id("mini-rows")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .px(px(10.))
                    .pb(px(6.))
                    .gap(px(4.));
                for (slot, row) in rows.into_iter().enumerate() {
                    let curve = Curve::new(row.points);
                    let max = row.max.unwrap_or_else(|| nice_max(curve.peak, 100_000.));
                    let spec = ChartSpec {
                        series: vec![Series {
                            label: row.label.into(),
                            color: row.color,
                            fill: true,
                            curve: Rc::new(curve),
                        }],
                        max,
                        span: 60.,
                        format: percent,
                        phase: 0.,
                        grid: false,
                        hover: None,
                        marker: None,
                        clock: None,
                        shades: Vec::new(),
                        note: None,
                    };
                    let area = self.area(slot);
                    list = list.child(
                        div()
                            .id(SharedString::from(format!("mini-{}", row.id)))
                            .test_support()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        line(row.label)
                                            .text_size(px(SMALL))
                                            .text_color(colors.muted),
                                    )
                                    .child(line(row.value).font_weight(FontWeight::SEMIBOLD)),
                            )
                            .when(!narrow, |this| {
                                this.child(
                                    div()
                                        .w(px(96.))
                                        .flex_shrink_0()
                                        .h_full()
                                        .max_h(px(30.))
                                        .child(chart(("mini-line", slot), spec, &area, colors)),
                                )
                            }),
                    );
                }
                list.when(empty, |this| {
                    this.child(div().text_color(colors.muted).child("按右鍵選要看哪些項目"))
                })
            }
        };
        let overlay = self.menu.zip(items).map(|(at, items)| {
            let list = popup::menu(
                at,
                &items,
                &self.menu_scroll,
                colors,
                window,
                cx,
                |mini, command, _, cx| mini.send(command, cx),
            );
            div()
                .id("mini-menu")
                .test_support()
                .absolute()
                .inset_0()
                .occlude()
                .on_any_mouse_down(cx.listener(|m, _, _, cx| {
                    m.menu = None;
                    cx.notify();
                }))
                .child(list)
        });
        root.window_control_area(WindowControlArea::Drag)
            // 單擊留給系統拖視窗；點兩下回主視窗（不讓系統拿去放到最大）。
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|m, event: &MouseDownEvent, _, cx| {
                    if event.click_count >= 2 && m.menu.is_none() {
                        cx.stop_propagation();
                        let command = match m.kind {
                            MiniKind::Panel => Command::OpenMain,
                            MiniKind::Graph => Command::Summary(Summary::Off),
                        };
                        m.send(command, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|m, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    m.menu = Some(event.position);
                    m.menu_scroll = ScrollHandle::new();
                    cx.notify();
                }),
            )
            .on_mouse_up(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(header)
            .child(body)
            .children(overlay)
    }
}
