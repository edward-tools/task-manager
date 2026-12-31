//! 效能頁歷史圖的事件時間軸：背景讀、圖上的記號、圖下面的清單。

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::events::{Category, Events, Happened, Row, Source};
use tm_core::t;
use tm_core::timeline::{Blank, Range};

use super::longview::when;
use super::{Main, Page, now_ms};
use crate::theme::{self, Palette, SMALL};
use crate::ui::chart::{Mark, mark_color};
use crate::ui::icon;
use crate::ui::{clean, segment};

/// 開著效能頁時多久看一次有沒有新的。
const RELOAD_MS: u64 = 60_000;
/// 清單先列幾筆。
const FIRST_ROWS: usize = 10;
/// 按「顯示全部」一次最多多列幾筆。
const MORE_ROWS: usize = 200;

/// 算好的清單：（第幾次讀的、範圍內第一筆、最後一筆之後）。
type Cached = Option<((u64, usize, usize), Rc<Vec<Row>>)>;

#[derive(Default)]
pub struct EventState {
    pub data: Option<Rc<Events>>,
    loading: bool,
    tried: Option<u64>,
    /// `data` 是何時讀的、第幾次。
    read_at: u64,
    generation: u64,
    rows: RefCell<Cached>,
    /// 清單只看「安全」那一類。
    security_only: bool,
    /// 讀到一半又要重讀：讀完再讀一次。
    again: bool,
    /// 展開的列（用那一列第一筆的時刻與那句話認）。
    open: HashSet<(u64, String)>,
    /// 按過「顯示全部」的範圍、要列幾筆。
    more: Option<(Range, usize)>,
    /// 最後一次是點清單上哪一刻、哪一句。
    pub(super) jumped: Option<u64>,
    jumped_what: Option<Happened>,
    /// 效能頁的捲軸：點清單後捲回圖。
    pub(super) scroll: ScrollHandle,
}

fn without_security(events: &mut Events) {
    events
        .events
        .retain(|e| !matches!(e.what, Happened::Security(_)));
}

impl Main {
    /// 效能頁的歷史圖開著時在背景讀；畫面不等。
    pub(super) fn load_events(&mut self, cx: &mut Context<Self>) {
        if self.page != Page::Performance || self.perf.range == Range::Minute || self.events.loading
        {
            return;
        }
        let now = now_ms();
        let fresh = self
            .events
            .tried
            .is_some_and(|at| now.checked_sub(at).is_some_and(|ago| ago < RELOAD_MS));
        if fresh {
            return;
        }
        self.events.loading = true;
        self.events.tried = Some(now);
        let backend = self.backend.clone();
        let file = self.ai_log_file();
        let read = cx.background_executor().spawn(async move {
            let mut events = backend.event_log(file.as_deref(), now);
            tm_core::security::add_to(&mut events, file.as_deref());
            events
        });
        cx.spawn(async move |this, cx| {
            let events = read.await;
            let _ = this.update(cx, |main, cx| {
                let mut events = events;
                if main.settings.security_off {
                    without_security(&mut events);
                }
                main.events.loading = false;
                main.events.data = Some(Rc::new(events));
                main.events.read_at = now;
                main.events.generation += 1;
                if std::mem::take(&mut main.events.again) {
                    main.reload_events(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 資安提醒開關改了。關掉：手上的安全事件立刻拿掉（還在讀的那份回來時也照開關濾）；
    /// 開回來：重讀。
    pub(super) fn security_events_changed(&mut self, cx: &mut Context<Self>) {
        if self.settings.security_off {
            self.events.security_only = false;
        }
        self.events.generation += 1;
        self.reload_events(cx);
        cx.notify();
    }

    #[doc(hidden)]
    pub fn security_events(&self) -> usize {
        self.events.data.as_ref().map_or(0, |data| {
            data.events
                .iter()
                .filter(|e| matches!(e.what, Happened::Security(_)))
                .count()
        })
    }

    /// 語言換了、AI 紀錄清掉了：下次重讀。
    pub(super) fn reload_events(&mut self, cx: &mut Context<Self>) {
        self.events.tried = None;
        self.events.again = self.events.loading;
        if self.settings.security_off
            && let Some(data) = &mut self.events.data
        {
            without_security(Rc::make_mut(data));
        }
        self.load_events(cx);
    }

    /// 圖上的記號：`now` 往前 `span` 秒內的事件。
    pub(super) fn event_marks(&self, now: u64, span: f32) -> Vec<Mark> {
        let Some(data) = &self.events.data else {
            return Vec::new();
        };
        // 60 秒的圖不放。
        if self.perf.range == Range::Minute {
            return Vec::new();
        }
        data.events
            .iter()
            .filter(|e| e.at_ms <= now && (now - e.at_ms) as f32 / 1000. <= span)
            .map(|e| {
                let text = format!("{} {}", when(e.at_ms), e.what.text());
                Mark {
                    age: (now - e.at_ms) as f32 / 1000.,
                    ai: matches!(e.what, Happened::Ai(_)),
                    text: clean(text, false),
                }
            })
            .collect()
    }

    /// 跳到某個事件時，長圖需要讀哪個範圍。
    pub(super) fn long_range(&self) -> Range {
        let jumped = self.events.jumped.is_some() && self.perf.picked == self.events.jumped;
        match self.perf.range {
            Range::HalfHour if jumped => Range::Day,
            range => range,
        }
    }

    /// 那一刻為什麼沒有用量紀錄；跟長圖的空白同一個判斷。最近一分鐘（還沒寫進去）、
    /// 長圖範圍外、紀錄還沒讀好都是 `None`。
    pub(super) fn event_gap(&self, at: u64) -> Option<&'static str> {
        if now_ms().saturating_sub(at) < 60_000 {
            return None;
        }
        let range = self.perf.range;
        if range == Range::HalfHour && self.shown_history().at(at).is_some() {
            return None;
        }
        let wanted = if range.is_stored() { range } else { Range::Day };
        let data = self.long.data.as_ref().filter(|d| d.0 == wanted)?;
        let timeline = &data.2;
        if at < timeline.from_ms || at > timeline.to_ms {
            return None;
        }
        let why = if range.is_stored() {
            timeline.no_usage_at(at)
        } else {
            timeline.blank_at(at)
        };
        Some(match why? {
            Blank::Asleep => t!(events::list::gap_asleep),
            Blank::Off => t!(events::list::gap_off),
            Blank::Paused => t!(events::list::gap_paused),
            Blank::Closed => t!(events::list::not_open),
            Blank::Unknown => t!(events::list::gap_unknown),
        })
    }

    /// 圖下面「這段時間發生的事」。
    pub(super) fn event_list(&self, colors: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let range = self.perf.range;
        if range == Range::Minute {
            return None;
        }
        let small = |id: &'static str, text: String| {
            div()
                .id(id)
                .test_support()
                .text_size(px(SMALL))
                .text_color(colors.muted)
                .child(text)
        };
        let frame = div()
            .mx(px(16.))
            .mt(px(10.))
            .mb(px(6.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(14.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t!(events::list::title)),
                    )
                    .child(legend(colors)),
            );
        let Some(data) = &self.events.data else {
            return Some(frame.child(small("events-loading", t!(events::list::loading).into())));
        };
        // 清單的截止跟圖的右緣同一刻：長圖是時間軸的終點，30 分鐘是畫圖用紀錄的最後一點。
        let right = if range.is_stored() {
            let data = self.long.data.as_ref().filter(|d| d.0 == range);
            data.map(|d| d.2.to_ms)
        } else {
            self.shown_history().latest().map(|p| p.at_ms)
        };
        let end = right.unwrap_or(self.events.read_at);
        let from = end.saturating_sub(range.span_ms());
        let only = self.events.security_only;
        let has_security = data
            .events
            .iter()
            .any(|e| matches!(e.what, Happened::Security(_)));
        let mut frame = frame.child(small("events-remark", t!(events::list::remark).into()));
        // 有資安的變動才出現這顆。
        if only || has_security {
            frame = frame.child(
                div().flex().child(
                    segment("events-security", t!(security::filter), only, colors)
                        .test_support()
                        .tab_index(0)
                        .on_click(cx.listener(|m, _, _, cx| {
                            m.events.security_only = !m.events.security_only;
                            m.events.generation += 1;
                            cx.notify();
                        })),
                ),
            );
        }
        let notes = data.notes(from, None, date);
        let complete = notes.is_empty();
        for (index, note) in notes.into_iter().enumerate() {
            frame = frame.child(
                div()
                    .id(("events-note", index))
                    .test_support()
                    .text_size(px(SMALL))
                    .text_color(colors.warning)
                    .child(note),
            );
        }
        // 範圍裡是同一批事件就不重算。
        let first = data.events.partition_point(|e| e.at_ms < from);
        let after = data.events.partition_point(|e| e.at_ms <= end);
        let key = (self.events.generation, first, after);
        let rows = {
            let mut cached = self.events.rows.borrow_mut();
            match &*cached {
                Some((held, rows)) if *held == key => rows.clone(),
                _ => {
                    let category = only.then_some(Category::Security);
                    let rows = Rc::new(data.rows(from, end, category));
                    *cached = Some((key, rows.clone()));
                    rows
                }
            }
        };
        // 紀錄只剩一部分時只能講有紀錄的那段；兩邊都讀不到就什麼都不能說。
        if rows.is_empty() && !(data.system.unreadable && data.application.unreadable) {
            let (id, said) = if complete {
                ("events-none", t!(events::list::none))
            } else {
                ("events-none-seen", t!(events::list::none_seen))
            };
            frame = frame.child(div().id(id).test_support().child(said));
        }
        let shown = match self.events.more {
            Some((held, shown)) if held == range => shown,
            _ => FIRST_ROWS,
        };
        for (index, row) in rows.iter().take(shown).enumerate() {
            frame = frame.child(self.event_row(index, row, colors, cx));
        }
        if rows.len() > shown {
            let label = if rows.len() - shown > MORE_ROWS {
                t!(events::list::show_more(rows.len()))
            } else {
                t!(events::list::show_all(rows.len()))
            };
            frame = frame.child(
                div().flex().child(
                    segment("events-all", label, false, colors)
                        .test_support()
                        .tab_index(0)
                        .on_click(cx.listener(move |m, _, _, cx| {
                            m.events.more = Some((range, shown + MORE_ROWS));
                            cx.notify();
                        })),
                ),
            );
        }
        Some(frame)
    }

    fn event_row(&self, index: usize, row: &Row, colors: Palette, cx: &mut Context<Self>) -> Div {
        let sentence = row.what.text();
        let key = (row.first_ms, sentence.clone());
        let open = self.events.open.contains(&key);
        let mut said = sentence;
        if row.count > 1 {
            let dot = t!(perf::gap);
            said = format!("{said}{dot}{}", t!(events::list::times(row.count)));
            if let Some(span) = between(&when(row.first_ms), &when(row.last_ms)) {
                said = format!("{said}{dot}{span}");
            }
        }
        // 跳到列上顯示的那一刻（最後一次）。
        let at = row.last_ms;
        let what = row.what.clone();
        let selected = self.perf.picked == self.events.jumped
            && self.events.jumped_what.as_ref() == Some(&row.what)
            && self
                .events
                .jumped
                .is_some_and(|j| (row.first_ms..=row.last_ms).contains(&j));
        let toggle = key.clone();
        // 跟表格的展開箭頭同一個樣子。提示畫在箭頭上方，不蓋住展開的內容。
        let group: SharedString = format!("event-open-{index}").into();
        let (icon_name, hint) = if open {
            (IconName::ChevronDown, t!(events::list::collapse))
        } else {
            (IconName::ChevronRight, t!(events::list::expand))
        };
        let chevron = div()
            .id(("event-open", index))
            .test_support()
            .tab_index(0)
            .group(group.clone())
            .relative()
            .flex_shrink_0()
            .w(px(18.))
            .h(px(20.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(3.))
            .hover(|this| this.bg(colors.hover))
            .child(icon(icon_name, 13., colors.muted))
            .child(
                div()
                    .absolute()
                    .bottom(px(22.))
                    .left_0()
                    .invisible()
                    .group_hover(group, |this| this.visible())
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(theme::ITEM_RADIUS))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.menu)
                    .shadow_md()
                    .whitespace_nowrap()
                    .text_size(px(SMALL))
                    .child(hint),
            )
            .on_click(cx.listener(move |m, _, _, cx| {
                cx.stop_propagation();
                if !m.events.open.remove(&toggle) {
                    m.events.open.insert(toggle.clone());
                }
                cx.notify();
            }));
        let head = div()
            .id(("event-row", index))
            .test_support()
            .tab_index(0)
            .flex()
            .items_start()
            .gap(px(8.))
            .px(px(6.))
            .py(px(3.))
            .rounded(px(theme::ITEM_RADIUS))
            .cursor_pointer()
            .hover(|this| this.bg(colors.card))
            .when(selected, |this| this.bg(colors.card))
            .on_click(cx.listener(move |m, _, _, cx| {
                m.perf.picked = Some(at);
                m.events.jumped = Some(at);
                m.events.jumped_what = Some(what.clone());
                // 30 分鐘的圖沒有空白原因，要另外讀。
                m.load_long(false, cx);
                // 第 1 個是圖（第 0 個是裝置卡片）。
                m.events.scroll.scroll_to_top_of_item(1);
                cx.notify();
            }))
            .child(chevron)
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(118.))
                    .text_color(colors.muted)
                    .child(when(row.last_ms)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(80.))
                    .text_color(mark_color(matches!(row.what, Happened::Ai(_)), colors))
                    .child(row.what.category().label()),
            )
            .child(div().flex_1().min_w_0().child(clean(said, false)));
        let mut entry = div().flex().flex_col().child(head);
        // 那一刻沒有用量紀錄的原因，在這裡講。
        let why = self.events.jumped.filter(|_| selected);
        if let Some(why) = why.and_then(|at| self.event_gap(at)) {
            entry = entry.child(
                div()
                    .id("event-gap")
                    .test_support()
                    .px(px(40.))
                    .text_color(colors.warning)
                    .child(why),
            );
        }
        if open {
            entry = entry.child(self.event_detail(index, row, colors, cx));
        }
        entry
    }

    fn event_detail(
        &self,
        index: usize,
        row: &Row,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut lines = Vec::new();
        for Source {
            provider,
            id,
            message,
        } in &row.sources
        {
            lines.push(match id {
                Some(id) => t!(events::list::id(provider, *id)),
                None => t!(events::list::source(provider)),
            });
            if let Happened::Ai(action) = &row.what {
                lines.push(t!(events::list::ai_detail(&action.tool, &action.result)));
            }
            if !message.is_empty() {
                lines.push(message.clone());
            }
        }
        if matches!(row.what, Happened::Crash { .. }) {
            lines.push(t!(events::list::logged_at_boot).to_owned());
        }
        let text = lines.join("\n");
        let copied = format!(
            "{} {}\n{}\n{text}",
            when(row.last_ms),
            row.what.category().label(),
            row.what.text()
        );
        div()
            .id(("event-detail", index))
            .test_support()
            .ml(px(40.))
            .mb(px(4.))
            .p(px(8.))
            .rounded(px(theme::ITEM_RADIUS))
            .border_1()
            .border_color(colors.border)
            .flex()
            .flex_col()
            .items_start()
            .gap(px(6.))
            .text_size(px(SMALL))
            .child(div().w_full().child(clean(text, true)))
            .child(
                segment(("event-copy", index), t!(events::list::copy), false, colors)
                    .test_support()
                    .tab_index(0)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(crate::ui::for_copy(
                            &copied,
                        )));
                    })),
            )
    }
}

/// 圖例：三種記號長什麼樣子。
fn legend(colors: Palette) -> impl IntoElement {
    let item = |mark: Div, name: &'static str| {
        div()
            .flex()
            .items_center()
            .gap(px(5.))
            .child(mark)
            .child(name)
    };
    let square = div()
        .size(px(10.))
        .bg(mark_color(false, colors))
        .border_1()
        .border_color(colors.text);
    let circle = div()
        .size(px(10.))
        .rounded_full()
        .bg(mark_color(true, colors));
    // 提醒記號照舊的直條。
    let bar = div().w(px(6.)).h(px(10.)).bg(colors.warning);
    div()
        .id("events-legend")
        .test_support()
        .flex()
        .flex_wrap()
        .gap(px(12.))
        .text_size(px(SMALL))
        .text_color(colors.muted)
        .child(item(square, t!(events::list::legend_windows)))
        .child(item(circle, t!(events::list::legend_ai)))
        .child(item(bar, t!(events::list::legend_alert)))
}

/// 合併列的時間（`when` 的寫法：日期、空格、時分）：同一分鐘不寫，同一天只寫時分。
fn between(first: &str, last: &str) -> Option<String> {
    if first == last {
        return None;
    }
    Some(match (first.split_once(' '), last.split_once(' ')) {
        (Some((day, from)), Some((other, to))) if day == other => {
            t!(events::list::between(from, to))
        }
        _ => t!(events::list::between(first, last)),
    })
}

/// 「12/22」這種短日期。
fn date(at_ms: u64) -> String {
    let full = when(at_ms);
    let day = full.split(' ').next().unwrap_or_default();
    day.split_once('/').map_or(day, |(_, rest)| rest).to_owned()
}
