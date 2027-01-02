//! 大表格：固定第一欄、欄寬可拖、欄可增減與換順序、分組與樹狀、熱度底色、
//! 多選、鍵盤操作、虛擬捲動。資料由外面整批給，格子畫到才算。

use std::cell::Cell as StdCell;
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use tm_core::t;

use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::select::Selection;
use tm_core::settings::{ColumnSetting, MAX_WIDTH, MIN_WIDTH, TableSetting};
use tm_core::{Category, Connection, ProcessKey, Text};

use super::{icon, line, tip};
use crate::keys::*;
use crate::theme::{self, Palette, ROW_HEIGHT, SMALL, TEXT};

const HEADER_HEIGHT: f32 = 46.;
const INDENT: f32 = 18.;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RowKey {
    Group(Category),
    Process(ProcessKey),
    /// 同一個檔名合成的那一列。
    Image(Text),
    /// 程序底下的視窗或服務。
    Sub(ProcessKey, bool, Text, usize),
    Service(Text),
    Startup(Text, Text),
    User(u32, Text),
    Connection(Box<ConnectionKey>),
    History(Text),
    /// 同名歷程併成的那一列。
    HistoryGroup(Text),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ConnectionKey {
    protocol: Text,
    local: (Text, u16),
    remote: Option<(Text, u16)>,
    pid: u32,
    /// 知道擁有者時帶建立時間。
    process: Option<ProcessKey>,
}

impl ConnectionKey {
    /// 擁有這條連線的程序（認得建立時間的才有）。
    pub fn process(&self) -> Option<ProcessKey> {
        self.process
    }

    pub fn new(connection: &Connection) -> Self {
        Self {
            protocol: connection.protocol.clone(),
            local: (connection.local_address.clone(), connection.local_port),
            remote: connection.remote.clone(),
            pid: connection.pid,
            process: connection.process_key,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RowMeta {
    pub key: RowKey,
    pub depth: u16,
    /// 有子項時：目前是否展開。
    pub expander: Option<bool>,
    /// 分組標題列。
    pub group: bool,
    pub icon: Option<IconName>,
    /// 程式自己的圖示；有的話蓋過 `icon`。
    pub image: Option<crate::ui::icons::Icon>,
}

#[derive(Clone, Debug, Default)]
pub struct CellData {
    /// 靠右畫一片綠葉（效率模式）。
    pub leaf: bool,
    /// 靠左畫一個勾（簽章驗證過的發行者）。
    pub check: bool,
    pub text: SharedString,
    /// 熱度 0..=5。
    pub heat: Option<u8>,
    /// 拿不到的原因。
    pub missing: Option<&'static str>,
    /// 停在格子上看的補充說明。
    pub note: Option<SharedString>,
    /// 名稱後面的小盾牌（資安提醒），停上去看原因。
    pub warn: Option<SharedString>,
}

impl CellData {
    pub fn text(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug)]
pub struct Column {
    pub id: &'static str,
    pub title: SharedString,
    pub width: f32,
    /// 欄寬是使用者拉的；不是的話跟著目前語言的預設。
    pub custom: bool,
    pub numeric: bool,
    pub visible: bool,
    /// 標題上面的整欄合計（例如 CPU 12%）。
    pub summary: Option<SharedString>,
    /// 停在欄頭上的說明。
    pub tip: Option<&'static str>,
}

impl Column {
    pub fn new(id: &'static str, title: &str, width: f32, numeric: bool, visible: bool) -> Self {
        Self {
            id,
            title: title.to_owned().into(),
            width,
            custom: false,
            numeric,
            visible,
            summary: None,
            tip: None,
        }
    }
}

pub type CellFn = Rc<dyn Fn(usize, &'static str) -> CellData>;

/// 列首的程式圖示；跟底色太像的墊一塊淡灰。
pub(crate) fn backed_icon(picture: &crate::ui::icons::Icon, colors: Palette) -> AnyElement {
    use crate::ui::icons::Tone;
    let dark_theme = colors.content.l < 0.5;
    let faint = picture.tone == Some(if dark_theme { Tone::Dark } else { Tone::Light });
    div()
        .size(px(16.))
        .flex_shrink_0()
        .rounded(px(3.))
        .when(faint, |this| this.bg(colors.muted.opacity(0.55)))
        .child(img(ImageSource::Render(picture.image.clone())).size(px(16.)))
        .into_any_element()
}

/// 這段字在這麼寬的地方是不是會被截掉（寧可多算）。
fn cut_off(text: &str, width: f32) -> bool {
    let ems: f32 = text
        .chars()
        .map(|c| if c.is_ascii() { 0.6 } else { 1. })
        .sum();
    ems * theme::TEXT > width
}

/// 停在名稱上看到的字：有說明又被截掉，兩行一起給。
fn hover_text(full: &SharedString, note: Option<SharedString>, cut: bool) -> Option<SharedString> {
    match note {
        Some(note) if cut => Some(format!("{full}\n{note}").into()),
        Some(note) => Some(note),
        None => cut.then(|| full.clone()),
    }
}

/// 欄頭提示：欄位說明，加上目前的排序方向。
fn column_tip(tip: Option<&str>, sorted: Option<bool>) -> Option<String> {
    let order = sorted.map(|descending| t!(app::table::sorted(descending)));
    match (tip, order) {
        (Some(tip), Some(order)) => Some(format!("{tip}\n{order}")),
        (Some(tip), None) => Some(tip.to_owned()),
        (None, order) => order,
    }
}

#[derive(Clone, Debug)]
pub enum TableEvent {
    Sort(&'static str),
    /// 欄寬或欄位順序改了。
    Layout,
    Toggle(RowKey),
    Menu(Point<Pixels>),
    HeaderMenu(Point<Pixels>, &'static str),
    EndTask,
}

#[derive(Clone, Copy)]
enum Drag {
    Resize {
        column: usize,
        start_x: Pixels,
        width: f32,
    },
    /// 拖標題換順序；沒移動就是排序。
    Move {
        column: usize,
        start_x: Pixels,
        over: Option<usize>,
    },
    Horizontal {
        start_x: Pixels,
        start: f32,
    },
}

pub struct DataTable {
    pub columns: Vec<Column>,
    pub sort: Option<(&'static str, bool)>,
    pub rows: Vec<RowMeta>,
    keys: Vec<RowKey>,
    cell: CellFn,
    pub selection: Selection<RowKey>,
    pub scroll: UniformListScrollHandle,
    hscroll: f32,
    pub focus: FocusHandle,
    drag: Option<Drag>,
    /// 滑鼠停在清單上：外面要暫停重新排序。
    pub hovered: bool,
    /// 單純點一下就切換選取（等同按住 Ctrl）。
    pub toggle_click: bool,
    width: Rc<StdCell<Pixels>>,
}

impl EventEmitter<TableEvent> for DataTable {}

impl DataTable {
    pub fn new(
        columns: Vec<Column>,
        sort: Option<(&'static str, bool)>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            columns,
            sort,
            rows: Vec::new(),
            keys: Vec::new(),
            cell: Rc::new(|_, _| CellData::default()),
            selection: Selection::default(),
            scroll: UniformListScrollHandle::new(),
            hscroll: 0.,
            focus: cx.focus_handle(),
            drag: None,
            hovered: false,
            toggle_click: false,
            width: Rc::default(),
        }
    }

    pub fn set_data(
        &mut self,
        rows: Vec<RowMeta>,
        cell: CellFn,
        alive_when_hidden: impl Fn(&RowKey) -> bool,
        cx: &mut Context<Self>,
    ) {
        self.keys = rows.iter().map(|r| r.key.clone()).collect();
        self.rows = rows;
        self.cell = cell;
        if !self.selection.is_empty() || self.selection.cursor().is_some() {
            let alive: HashSet<RowKey> = self.keys.iter().cloned().collect();
            self.selection
                .retain_where(|key| alive.contains(key) || alive_when_hidden(key));
        }
        cx.notify();
    }

    pub fn cell(&self, row: usize, column: &'static str) -> CellData {
        (self.cell)(row, column)
    }

    /// 只選這一列並捲到看得到；沒有這一列就不動。
    pub fn select(&mut self, key: RowKey, cx: &mut Context<Self>) {
        if let Some(at) = self.keys.iter().position(|k| *k == key) {
            self.selection.click(key, false, false, &self.keys);
            self.scroll.scroll_to_item(at, ScrollStrategy::Center);
            cx.notify();
        }
    }

    /// 看得到的欄與列（匯出用）：標題列、每一列的字。
    pub fn export(&self) -> (Vec<String>, Vec<Vec<String>>) {
        let columns: Vec<&Column> = self
            .columns
            .iter()
            .enumerate()
            .filter(|(i, c)| *i == 0 || c.visible)
            .map(|(_, c)| c)
            .collect();
        let header = columns.iter().map(|c| c.title.to_string()).collect();
        let rows = (0..self.rows.len())
            .map(|row| {
                columns
                    .iter()
                    .map(|c| self.cell(row, c.id).text.to_string())
                    .collect()
            })
            .collect();
        (header, rows)
    }

    /// 套用存起來的順序、寬度、顯示。第一欄固定。
    pub fn restore(&mut self, saved: &TableSetting) {
        let mut ordered = vec![self.columns.remove(0)];
        let apply = |column: &mut Column, setting: &ColumnSetting| {
            if setting.custom != Some(false) {
                column.width = setting.width.clamp(MIN_WIDTH, MAX_WIDTH);
                column.custom = true;
            }
        };
        if let Some(name) = saved.columns.iter().find(|c| c.id == ordered[0].id) {
            apply(&mut ordered[0], name);
        }
        for setting in &saved.columns {
            if let Some(at) = self.columns.iter().position(|c| c.id == setting.id) {
                let mut column = self.columns.remove(at);
                apply(&mut column, setting);
                column.visible = setting.visible;
                ordered.push(column);
            }
        }
        ordered.append(&mut self.columns);
        self.columns = ordered;
        if let Some((id, descending)) = &saved.sort
            && let Some(column) = self.columns.iter().find(|c| c.id == id)
        {
            self.sort = Some((column.id, *descending));
        }
    }

    pub fn setting(&self) -> TableSetting {
        TableSetting {
            columns: self
                .columns
                .iter()
                .map(|c| ColumnSetting {
                    id: c.id.to_owned(),
                    width: c.width,
                    visible: c.visible,
                    custom: Some(c.custom),
                })
                .collect(),
            sort: self.sort.map(|(id, d)| (id.to_owned(), d)),
        }
    }

    pub fn toggle_column(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(column) = self.columns.iter_mut().skip(1).find(|c| c.id == id) {
            column.visible = !column.visible;
            cx.emit(TableEvent::Layout);
            cx.notify();
        }
    }

    /// 在看得到的欄之間左右移一格。
    pub fn shift_column(&mut self, id: &str, step: isize, cx: &mut Context<Self>) {
        let shown: Vec<usize> = (1..self.columns.len())
            .filter(|&i| self.columns[i].visible)
            .collect();
        let Some(at) = shown.iter().position(|&i| self.columns[i].id == id) else {
            return;
        };
        let Some(&target) = at.checked_add_signed(step).and_then(|t| shown.get(t)) else {
            return;
        };
        self.move_column(shown[at], target, cx);
    }

    pub fn move_column(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let count = self.columns.len();
        if from == 0 || to == 0 || from >= count || to >= count || from == to {
            return;
        }
        let column = self.columns.remove(from);
        self.columns.insert(to, column);
        cx.emit(TableEvent::Layout);
        cx.notify();
    }

    fn scrolled_width(&self) -> f32 {
        self.columns
            .iter()
            .skip(1)
            .filter(|c| c.visible)
            .map(|c| c.width)
            .sum()
    }

    fn name_width(&self) -> f32 {
        let view = f32::from(self.width.get());
        let preferred = self.columns[0].width;
        if view > 0. {
            preferred.min(view - (view / 2.).min(160.))
        } else {
            preferred
        }
    }

    fn scrollable_view_width(&self) -> f32 {
        (f32::from(self.width.get()) - self.name_width()).max(0.)
    }

    fn max_hscroll(&self) -> f32 {
        (self.scrolled_width() - self.scrollable_view_width()).max(0.)
    }

    fn page(&self) -> isize {
        let height = f32::from(self.scroll.0.borrow().base_handle.bounds().size.height);
        ((height / ROW_HEIGHT) as isize - 1).max(1)
    }

    fn step(&mut self, step: isize, extend: bool, cx: &mut Context<Self>) {
        if let Some(at) = self.selection.step(step, extend, &self.keys) {
            self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    fn cursor_row(&self) -> Option<usize> {
        let cursor = self.selection.cursor()?;
        self.keys.iter().position(|k| k == cursor)
    }

    /// 右鍵：展開；已展開就往下一列。左鍵：收合；已收合就跳到上一層。
    fn expand(&mut self, open: bool, cx: &mut Context<Self>) {
        let Some(at) = self.cursor_row() else {
            return;
        };
        let row = &self.rows[at];
        match row.expander {
            Some(expanded) if expanded != open => cx.emit(TableEvent::Toggle(row.key.clone())),
            Some(true) if open => self.step(1, false, cx),
            _ if !open => {
                let depth = row.depth;
                let group = row.group;
                let parent = (0..at)
                    .rev()
                    .find(|&i| self.rows[i].depth < depth || (!group && self.rows[i].group));
                if let Some(parent) = parent {
                    self.step(parent as isize - at as isize, false, cx);
                }
            }
            _ => {}
        }
    }

    fn open_menu(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.cursor_row() else {
            return;
        };
        let handle = self.scroll.0.borrow().base_handle.clone();
        let top = handle.bounds().origin.y + handle.offset().y + px(ROW_HEIGHT * (at + 1) as f32);
        cx.emit(TableEvent::Menu(point(
            handle.bounds().origin.x + px(40.),
            top,
        )));
    }

    fn row_down(
        &mut self,
        key: RowKey,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        // 認按到的那一列本身：畫完之後清單可能已經換過順序。
        let Some(row) = self.rows.iter().find(|r| r.key == key) else {
            return;
        };
        if event.button == MouseButton::Right {
            if !self.selection.contains(&key) {
                self.selection.click(key, false, false, &self.keys);
            }
            cx.emit(TableEvent::Menu(event.position));
        } else {
            let ctrl = self.toggle_click || event.modifiers.control || event.modifiers.platform;
            self.selection
                .click(key.clone(), ctrl, event.modifiers.shift, &self.keys);
            if event.click_count == 2 && row.expander.is_some() {
                cx.emit(TableEvent::Toggle(key));
            }
        }
        cx.notify();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            cx.notify();
            return;
        }
        match drag {
            Drag::Resize {
                column,
                start_x,
                width,
            } => {
                let width = width + f32::from(event.position.x - start_x);
                let width = width.clamp(MIN_WIDTH, MAX_WIDTH);
                let column = &mut self.columns[column];
                if column.width != width {
                    column.width = width;
                    column.custom = true;
                }
            }
            Drag::Horizontal { start_x, start } => {
                let view = self.scrollable_view_width().max(1.);
                let ratio = self.scrolled_width() / view;
                self.hscroll = (start + f32::from(event.position.x - start_x) * ratio)
                    .clamp(0., self.max_hscroll());
            }
            Drag::Move { .. } => return,
        }
        cx.notify();
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        match self.drag.take() {
            Some(Drag::Resize { .. }) => cx.emit(TableEvent::Layout),
            Some(Drag::Move {
                column,
                over: Some(target),
                ..
            }) if target != column => self.move_column(column, target, cx),
            _ => {}
        }
        cx.notify();
    }

    fn header_cell(
        &self,
        index: usize,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let column = &self.columns[index];
        let width = if index == 0 {
            self.name_width()
        } else {
            column.width
        };
        let id = column.id;
        let sorted = self.sort.filter(|s| s.0 == id).map(|s| s.1);
        let drop_target = matches!(
            self.drag,
            Some(Drag::Move { column: from, over: Some(over), .. }) if over == index && from != index
        );
        let tooltip = column_tip(column.tip, sorted);
        div()
            .id(SharedString::from(format!("header-{id}")))
            .when_some(tooltip, |this, text| this.tooltip(crate::ui::tip(text)))
            .relative()
            .flex_shrink_0()
            .w(px(width))
            .h_full()
            .flex()
            .flex_col()
            .justify_end()
            .px(px(10.))
            .pb(px(5.))
            .border_r_1()
            .border_color(colors.grid)
            .when(column.numeric, |this| this.items_end())
            .when(drop_target, |this| this.bg(colors.selected))
            .hover(|s| s.bg(colors.hover))
            .child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .h(px(10.))
                    .children(sorted.map(|descending| {
                        let name = if descending {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronUp
                        };
                        icon(name, 11., colors.muted)
                    })),
            )
            .children(
                column
                    .summary
                    .clone()
                    .map(|summary| div().text_size(px(16.)).line_height(px(20.)).child(summary)),
            )
            .child(
                line(column.title.clone())
                    .text_size(px(SMALL))
                    .text_color(colors.muted)
                    .max_w_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |t, event: &MouseDownEvent, _, _| {
                    t.drag = Some(Drag::Move {
                        column: index,
                        start_x: event.position.x,
                        over: None,
                    });
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                    cx.emit(TableEvent::HeaderMenu(event.position, id));
                }),
            )
            .on_mouse_move(cx.listener(move |t, event: &MouseMoveEvent, _, cx| {
                if let Some(Drag::Move { start_x, over, .. }) = &mut t.drag
                    && f32::from(event.position.x - *start_x).abs() > 6.
                    && *over != Some(index)
                {
                    *over = Some(index);
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |_, event: &ClickEvent, _, cx| {
                // 拖過欄寬或換過順序的那一下不算排序。
                let moved = matches!(event, ClickEvent::Mouse(m)
                    if f32::from(m.up.position.x - m.down.position.x).abs() > 6.);
                if !moved {
                    cx.emit(TableEvent::Sort(id));
                }
            }))
            .child(
                div()
                    .id(SharedString::from(format!("resize-{id}")))
                    .test_support()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right(px(0.))
                    .w(px(6.))
                    .occlude()
                    .cursor_col_resize()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |t, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            t.drag = Some(Drag::Resize {
                                column: index,
                                start_x: event.position.x,
                                width,
                            });
                            cx.notify();
                        }),
                    ),
            )
            .test_support()
    }

    fn render_rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let colors = theme::palette(cx);
        range
            .filter(|&i| i < self.rows.len())
            .map(|i| self.render_row(i, colors, cx))
            .collect()
    }

    fn render_row(&self, index: usize, colors: Palette, cx: &mut Context<Self>) -> AnyElement {
        let row = &self.rows[index];
        let (left, right) = (row.key.clone(), row.key.clone());
        let selected = self.selection.contains(&row.key);
        let group = row.group;
        let first = &self.columns[0];
        let name = (self.cell)(index, first.id);
        let key = row.key.clone();
        let chevron = div()
            .id(("chevron", index))
            .test_support()
            .size(px(18.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(3.))
            .when_some(row.expander, |this, expanded| {
                let name = if expanded {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                };
                this.hover(|s| s.bg(colors.hover))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.emit(TableEvent::Toggle(key.clone()));
                        }),
                    )
                    .child(icon(name, 13., colors.muted))
            });
        let name_cell = div()
            .flex_shrink_0()
            .w(px(self.name_width()))
            .h_full()
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(6. + INDENT * f32::from(row.depth)))
            .pr(px(8.))
            .overflow_hidden()
            .child(chevron)
            .children(match &row.image {
                Some(picture) => Some(backed_icon(picture, colors)),
                None => row
                    .icon
                    .map(|name| icon(name, 15., colors.accent).into_any_element()),
            })
            .child({
                let full = name.text.clone();
                let text = line(name.text).flex_1().when(group, |this| {
                    this.font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.accent)
                });
                // 名稱被截掉而且沒有別的說明：停上去看全文。
                let room = self.name_width()
                    - (6. + INDENT * f32::from(row.depth))
                    - 8.
                    - 24.
                    - if row.icon.is_some() || row.image.is_some() {
                        21.
                    } else {
                        0.
                    };
                let note = hover_text(&full, name.note, cut_off(&full, room));
                match note {
                    Some(note) => div()
                        .id(("note", index))
                        .test_support()
                        .flex_1()
                        .min_w_0()
                        .tooltip(tip(note))
                        .child(text)
                        .into_any_element(),
                    None => text.into_any_element(),
                }
            });
        let name_cell = name_cell.children(name.warn.clone().map(|why| {
            div()
                .id(("warn", index))
                .test_support()
                .flex_shrink_0()
                .tooltip(tip(why))
                .child(icon(IconName::Shield, 12., colors.warning))
        }));
        let mut cells = div().flex_shrink_0().h_full().flex().ml(px(-self.hscroll));
        for column in self.columns.iter().skip(1).filter(|c| c.visible) {
            let data = (self.cell)(index, column.id);
            let numeric = column.numeric;
            let heat = data.heat;
            let base = div()
                .flex_shrink_0()
                .w(px(column.width))
                .h_full()
                .flex()
                .items_center()
                .px(px(if heat.is_some() { 2. } else { 10. }))
                .overflow_hidden()
                .when(numeric, |this| this.justify_end());
            // 有用量的格子裝進圓角色塊，深淺代表用量。
            let block = |content: Div| match heat {
                Some(level) => div()
                    .flex_1()
                    .min_w_0()
                    .h(px(ROW_HEIGHT - 6.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .when(numeric, |this| this.justify_end())
                    .rounded(px(theme::CHIP_RADIUS))
                    // 分組標題列的色塊淡一半：看得出是合計，不搶一般列。
                    .bg(colors.heat[usize::from(level.min(5))].opacity(if group {
                        0.4
                    } else {
                        1.
                    }))
                    .child(content)
                    .into_any_element(),
                None => content.into_any_element(),
            };
            let cell = match data.missing {
                None if data.note.is_some() => base
                    .id(SharedString::from(format!("cell-{index}-{}", column.id)))
                    .test_support()
                    .tooltip(tip(data.note.unwrap_or_default()))
                    .child(block(line(data.text)))
                    .into_any_element(),
                Some(reason) => base
                    .id(SharedString::from(format!("cell-{index}-{}", column.id)))
                    .test_support()
                    .text_color(colors.muted)
                    .tooltip(tip(reason))
                    .child(block(div().child(data.text)))
                    .into_any_element(),
                None if data.check => base
                    .id(SharedString::from(format!("cell-{index}-{}", column.id)))
                    .test_support()
                    .gap(px(4.))
                    .tooltip(tip(t!(app::table::verified(&data.text))))
                    .child(
                        div()
                            .id(("check", index))
                            .flex_shrink_0()
                            .test_support()
                            .child(icon(IconName::Check, 14., colors.leaf)),
                    )
                    .child(block(line(data.text)))
                    .into_any_element(),
                None if !data.leaf && cut_off(&data.text, column.width - 20.) => base
                    .id(SharedString::from(format!("cell-{index}-{}", column.id)))
                    .test_support()
                    .tooltip(tip(data.text.clone()))
                    .child(block(line(data.text)))
                    .into_any_element(),
                None if data.leaf => base
                    .justify_between()
                    .gap(px(4.))
                    .child(line(data.text))
                    .child(div().id(("leaf", index)).test_support().child(icon(
                        IconName::Leaf,
                        14.,
                        colors.leaf,
                    )))
                    .into_any_element(),
                None => base.child(block(line(data.text))).into_any_element(),
            };
            cells = cells.child(cell);
        }
        div()
            .id(("row", index))
            .test_support()
            .w_full()
            .h(px(ROW_HEIGHT))
            .flex()
            .rounded(px(theme::ROW_RADIUS))
            .border_1()
            .border_color(transparent_black())
            .when(selected, |this| {
                this.bg(colors.selected)
                    .border_color(colors.accent.opacity(0.6))
            })
            .when(!selected, |this| this.hover(|s| s.bg(colors.hover)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |t, e, w, cx| t.row_down(left.clone(), e, w, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |t, e, w, cx| t.row_down(right.clone(), e, w, cx)),
            )
            .child(name_cell)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .overflow_hidden()
                    .child(cells),
            )
            .into_any_element()
    }

    fn horizontal_bar(&self, colors: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let max = self.max_hscroll();
        if max <= 0. {
            return None;
        }
        let view = self.scrollable_view_width().max(1.);
        let total = self.scrolled_width();
        let thumb = (view * view / total).max(30.);
        let left = self.hscroll / max * (view - thumb).max(0.);
        Some(
            div()
                .h(px(10.))
                .flex_shrink_0()
                .flex()
                .child(div().flex_shrink_0().w(px(self.name_width())))
                .child(
                    div().flex_1().relative().child(
                        div()
                            .id("hscroll-thumb")
                            .test_support()
                            .absolute()
                            .top(px(2.))
                            .left(px(left))
                            .w(px(thumb))
                            .h(px(6.))
                            .rounded(px(3.))
                            .bg(colors.muted.opacity(0.45))
                            .hover(|s| s.bg(colors.muted.opacity(0.75)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|t, event: &MouseDownEvent, _, _| {
                                    t.drag = Some(Drag::Horizontal {
                                        start_x: event.position.x,
                                        start: t.hscroll,
                                    });
                                }),
                            ),
                    ),
                ),
        )
    }
}

impl Render for DataTable {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme::palette(cx);
        self.hscroll = self.hscroll.clamp(0., self.max_hscroll());
        let header_name = self.header_cell(0, colors, cx);
        let shown: Vec<usize> = (1..self.columns.len())
            .filter(|&i| self.columns[i].visible)
            .collect();
        let mut headers = div().flex_shrink_0().h_full().flex().ml(px(-self.hscroll));
        for index in shown {
            headers = headers.child(self.header_cell(index, colors, cx));
        }
        let width = self.width.clone();
        let table = cx.weak_entity();
        let list = uniform_list("rows", self.rows.len(), cx.processor(Self::render_rows))
            .size_full()
            .track_scroll(&self.scroll);
        div()
            .id("table")
            .key_context(TABLE)
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .px(px(theme::ROW_INSET))
            .text_size(px(TEXT))
            .on_action(cx.listener(|t, _: &CursorUp, _, cx| t.step(-1, false, cx)))
            .on_action(cx.listener(|t, _: &CursorDown, _, cx| t.step(1, false, cx)))
            .on_action(cx.listener(|t, _: &CursorHome, _, cx| t.step(isize::MIN, false, cx)))
            .on_action(cx.listener(|t, _: &CursorEnd, _, cx| t.step(isize::MAX, false, cx)))
            .on_action(cx.listener(|t, _: &PageUp, _, cx| t.step(-t.page(), false, cx)))
            .on_action(cx.listener(|t, _: &PageDown, _, cx| t.step(t.page(), false, cx)))
            .on_action(cx.listener(|t, _: &ExtendUp, _, cx| t.step(-1, true, cx)))
            .on_action(cx.listener(|t, _: &ExtendDown, _, cx| t.step(1, true, cx)))
            .on_action(cx.listener(|t, _: &ExtendHome, _, cx| t.step(isize::MIN, true, cx)))
            .on_action(cx.listener(|t, _: &ExtendEnd, _, cx| t.step(isize::MAX, true, cx)))
            .on_action(cx.listener(|t, _: &SelectAll, _, cx| {
                t.selection.all(&t.keys);
                cx.notify();
            }))
            .on_action(cx.listener(|t, _: &ClearSelection, _, cx| {
                t.selection.clear();
                cx.notify();
            }))
            .on_action(cx.listener(|t, _: &ExpandRow, _, cx| t.expand(true, cx)))
            .on_action(cx.listener(|t, _: &CollapseRow, _, cx| t.expand(false, cx)))
            .on_action(cx.listener(|t, _: &ToggleRow, _, cx| {
                if let Some(at) = t.cursor_row()
                    && t.rows[at].expander.is_some()
                {
                    cx.emit(TableEvent::Toggle(t.rows[at].key.clone()));
                }
            }))
            .on_action(cx.listener(|t, _: &OpenMenu, _, cx| t.open_menu(cx)))
            .on_action(cx.listener(|_, _: &EndTask, _, cx| cx.emit(TableEvent::EndTask)))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_scroll(cx.listener(|t, event: &ScrollEvent, _, cx| {
                let delta = event.delta.pixel_delta(px(ROW_HEIGHT));
                let x = if event.modifiers.shift && delta.x == px(0.) {
                    delta.y
                } else {
                    delta.x
                };
                if x != px(0.) {
                    t.hscroll = (t.hscroll - f32::from(x)).clamp(0., t.max_hscroll());
                    cx.notify();
                }
            }))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        if width.replace(bounds.size.width) != bounds.size.width {
                            window.defer(cx, move |_, cx| {
                                let _ = table.update(cx, |_, cx| cx.notify());
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .w_full()
                .h(px(0.)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .h(px(HEADER_HEIGHT))
                    .flex()
                    .border_b_1()
                    .border_color(colors.border)
                    .child(header_name)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .overflow_hidden()
                            .child(headers),
                    ),
            )
            .child(
                div()
                    .id("table-body")
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .on_hover(cx.listener(|t, hovered: &bool, _, _| t.hovered = *hovered))
                    .child(list)
                    .child(Scrollbar::vertical(&self.scroll)),
            )
            .children(self.horizontal_bar(colors, cx))
    }
}

#[cfg(test)]
mod hover_tests {
    use super::hover_text;

    #[test]
    fn a_cut_name_with_a_note_shows_both() {
        let (full, note) = ("很長的名稱".into(), Some("說明".into()));
        assert_eq!(
            hover_text(&full, note.clone(), true).unwrap(),
            "很長的名稱\n說明"
        );
        assert_eq!(hover_text(&full, note, false).unwrap(), "說明");
        assert_eq!(hover_text(&full, None, true).unwrap(), "很長的名稱");
        assert_eq!(hover_text(&full, None, false), None);
    }
}
