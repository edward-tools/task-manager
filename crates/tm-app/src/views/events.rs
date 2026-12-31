//! 效能頁歷史圖的事件時間軸：背景讀、圖上的記號、圖下面的清單。

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::events::{AiApp, Category, Event, Events, Happened, Row, Source};
use tm_core::incident::SPAN_MS;
use tm_core::t;
use tm_core::timeline::{Blank, Range};

use super::longview::when;
use super::{Main, Page, now_ms};
use crate::theme::{self, Palette, SMALL};
use crate::ui::chart::{Mark, MarkKind, mark_color};
use crate::ui::icon;
use crate::ui::{clean, segment};

/// 開著效能頁時多久看一次有沒有新的。
const RELOAD_MS: u64 = 60_000;
/// 清單先列幾筆。
const FIRST_ROWS: usize = 10;
/// 按「顯示全部」一次最多多列幾筆。
const MORE_ROWS: usize = 200;

/// 存證先列幾份。
const FIRST_INCIDENTS: usize = 5;

/// 清單只看哪一種。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Only {
    Security,
    Windows,
    Ai(AiApp),
}

/// 清單上的一項：一列，或同一個共用編號收成的一組（組員在 `Listing::members` 的哪一段）。
enum Item {
    One(usize),
    Task(String, std::ops::Range<usize>),
}

/// 算好的清單。
#[derive(Default)]
struct Listing {
    /// 緊鄰的同一句合成一列。
    rows: Vec<Row>,
    /// 收成組的那幾件，一件一筆（各自的時間），新的在前。
    members: Vec<Row>,
    items: Vec<Item>,
}

fn task_of(what: &Happened) -> Option<&str> {
    match what {
        Happened::Ai(action) => action.task.as_deref(),
        _ => None,
    }
}

fn wanted(what: &Happened, only: Option<Only>) -> bool {
    match only {
        Some(Only::Windows) => !matches!(what, Happened::Ai(_) | Happened::Security(_)),
        Some(Only::Ai(app)) => matches!(what, Happened::Ai(a) if a.app == app),
        Some(Only::Security) => matches!(what, Happened::Security(_)),
        None => true,
    }
}

/// 同一個編號有兩件以上收成一組，位置在最新的那一件。
fn listing(data: &Events, from: u64, to: u64, only: Option<Only>) -> Listing {
    let category = match only {
        Some(Only::Security) => Some(Category::Security),
        Some(Only::Ai(_)) => Some(Category::Ai),
        Some(Only::Windows) | None => None,
    };
    let mut rows = data.rows(from, to, category);
    rows.retain(|r| wanted(&r.what, only));
    // 每個編號的每一件，新的在前。
    let mut tasks: HashMap<&str, Vec<&Event>> = HashMap::new();
    for event in data.events.iter().rev() {
        if let Some(task) = task_of(&event.what)
            && (from..=to).contains(&event.at_ms)
            && wanted(&event.what, only)
        {
            tasks.entry(task).or_default().push(event);
        }
    }
    let mut found = Listing::default();
    for (index, row) in rows.iter().enumerate() {
        let Some(task) = task_of(&row.what) else {
            found.items.push(Item::One(index));
            continue;
        };
        match tasks.get_mut(task) {
            // 只有一件的照一列。
            Some(events) if events.len() == 1 => found.items.push(Item::One(index)),
            Some(events) if !events.is_empty() => {
                let first = found.members.len();
                found.members.extend(events.drain(..).map(|e| Row {
                    what: e.what.clone(),
                    first_ms: e.at_ms,
                    last_ms: e.at_ms,
                    count: 1,
                    sources: e.sources.clone(),
                }));
                found
                    .items
                    .push(Item::Task(task.to_owned(), first..found.members.len()));
            }
            // 這個編號前面已經放好一組了。
            _ => {}
        }
    }
    found.rows = rows;
    found
}

fn mark_of(now: u64, at: u64, kind: MarkKind, text: String) -> Mark {
    Mark {
        age: (now - at) as f32 / 1000.,
        kind,
        text: clean(format!("{} {text}", when(at)), false),
    }
}

/// 右緣在 `then` 時算好的記號，挪到右緣是 `now` 的位置；移出圖外的不要。
fn moved(marks: &Rc<Vec<Mark>>, then: u64, now: u64, span: f32) -> Rc<Vec<Mark>> {
    if then == now {
        return marks.clone();
    }
    let by = (now as i64 - then as i64) as f32 / 1000.;
    Rc::new(
        marks
            .iter()
            .filter(|m| (0. ..=span).contains(&(m.age + by)))
            .map(|m| Mark {
                age: m.age + by,
                kind: m.kind,
                text: m.text.clone(),
            })
            .collect(),
    )
}

/// `now` 往前 `span` 秒內的事件記號。
fn marks_of(data: &Events, now: u64, span: f32) -> Vec<Mark> {
    data.events
        .iter()
        .filter(|e| e.at_ms <= now && (now - e.at_ms) as f32 / 1000. <= span)
        .map(|e| mark_of(now, e.at_ms, kind_of(&e.what), e.what.text()))
        .collect()
}

/// 清單上那一列的字：事情、次數與時間、有沒有問過（原句講過的不重複）。
fn said_of(row: &Row) -> String {
    let mut said = row.what.text();
    if row.count > 1 {
        let dot = t!(perf::gap);
        said = format!("{said}{dot}{}", t!(events::list::times(row.count)));
        if let Some(span) = between(&when(row.first_ms), &when(row.last_ms)) {
            said = format!("{said}{dot}{span}");
        }
    }
    if let Some(confirmed) = confirmation(&row.what).filter(|c| !said.contains(c)) {
        said = format!("{said}{}{confirmed}", t!(perf::gap));
    }
    said
}

/// 提醒指的那一件在清單第幾項。
fn place_of(data: &Events, list: &Listing, at: u64) -> Option<(usize, Happened, u64)> {
    // 晚到的藍屏回報已經併進前面那一筆。
    let at = data.kept_at(at);
    let what = &data
        .events
        .iter()
        .find(|e| {
            e.at_ms == at
                && matches!(
                    e.what,
                    Happened::Crash { .. }
                        | Happened::Disk { .. }
                        | Happened::Hardware
                        | Happened::ProgramCrash(_)
                        | Happened::ProgramHang(_)
                )
        })?
        .what;
    let index = list.items.iter().position(|item| {
        matches!(item, Item::One(row) if {
            let row = &list.rows[*row];
            row.what == *what && (row.first_ms..=row.last_ms).contains(&at)
        })
    })?;
    Some((index, what.clone(), at))
}

/// 組裡每一件後面講有沒有經過確認；那一句本身講過的不重複。
fn confirmation(what: &Happened) -> Option<&'static str> {
    let Happened::Ai(action) = what else {
        return None;
    };
    Some(match action.confirmation.as_str() {
        "allowed" => t!(events::ai::said_yes),
        // FM 只知道沒有同意：按否或關掉視窗。
        "declined" if action.app == AiApp::Fm => t!(events::ai::not_agreed),
        "declined" => t!(events::ai::declined),
        "not_asked" => t!(events::ai::not_asked),
        "no_reply" | "not_answered" => t!(events::ai::no_answer),
        _ => return None,
    })
}

fn kind_of(what: &Happened) -> MarkKind {
    match what.category() {
        Category::Ai => MarkKind::Ai,
        Category::Update => MarkKind::Update,
        Category::Install => MarkKind::Install,
        Category::Power => MarkKind::Power,
        _ => MarkKind::Problem,
    }
}

/// 範圍裡超過這麼多筆就放背景整理，畫面不等。
const INLINE: usize = 2_000;
/// 圖上的記號超過這麼多筆也放背景做（發佈版 5,000 筆約 8 毫秒、5 萬筆約 72 毫秒）。
const MARKS_INLINE: usize = 8_000;

/// （第幾次讀的、範圍內第一筆、最後一筆之後）。
type Key = (u64, usize, usize);

/// 清單是照什麼列的：範圍、只看哪一種、安全提醒關了沒。
type View = (Range, Option<Only>, bool);

#[derive(Default)]
struct Cached {
    shown: Option<(Key, View, Arc<Listing>)>,
    building: bool,
}

impl Cached {
    /// 範圍或篩選不一樣的上一份丟掉：切走再切回來不會拿到它。
    fn forget_other(&mut self, view: View) {
        if self.shown.as_ref().is_some_and(|shown| shown.1 != view) {
            self.shown = None;
        }
    }

    /// 背景做好了一份。`now` 是現在的（第幾次讀的、怎麼列）：有一樣不同就不要。
    fn built(&mut self, key: Key, view: View, list: Arc<Listing>, now: (u64, View)) {
        self.building = false;
        if (key.0, view) == now {
            self.shown = Some((key, view, list));
        }
    }
}

/// 圖上記號：（第幾次讀的、右緣、寬幾毫秒、存證幾份）。
type MarkKey = (u64, u64, u64, usize);

#[derive(Default)]
pub struct EventState {
    pub data: Option<Arc<Events>>,
    /// 讀到的裡面有沒有：TM 的 AI 動作、FM 的、安全變動。
    has: (bool, bool, bool),
    marks: RefCell<Option<(MarkKey, Rc<Vec<Mark>>)>>,
    marks_building: Cell<bool>,
    loading: bool,
    tried: Option<u64>,
    /// `data` 是何時讀的、第幾次。
    read_at: u64,
    generation: u64,
    rows: RefCell<Cached>,
    /// 展開的組列幾件。
    task_more: HashMap<String, usize>,
    /// 清單只看哪一種；`None` 全部。
    only: Option<Only>,
    /// 展開的共用編號。
    open_tasks: HashSet<String>,
    /// 存證全部列出來。
    all_incidents: bool,
    /// 讀到一半又要重讀：讀完再讀一次。
    again: bool,
    /// 展開的列（用那一列第一筆的時刻與那句話認）。
    open: HashSet<(u64, String)>,
    /// 按過「顯示全部」的範圍、要列幾筆。
    more: Option<(Range, usize)>,
    /// 最後一次是點清單上哪一刻、哪一句。
    pub(super) jumped: Option<u64>,
    jumped_what: Option<Happened>,
    /// 提醒的「查看」要找的那一刻：清單裡找到那一列就選好、捲到看得見。
    reveal: Option<u64>,
    /// 下一次畫到選好的那一列時捲到它。
    to_row: Rc<Cell<bool>>,
    /// 捲到那一列時上面的長圖還在讀：讀好會把清單往下推，要再捲一次。
    row_again: bool,
    /// 效能頁的捲軸：點清單後捲回圖。
    pub(super) scroll: ScrollHandle,
}

fn kinds_in(events: &Events) -> (bool, bool, bool) {
    let mut has = (false, false, false);
    for event in &events.events {
        match &event.what {
            Happened::Ai(a) if a.app == AiApp::Tm => has.0 = true,
            Happened::Ai(_) => has.1 = true,
            Happened::Security(_) => has.2 = true,
            _ => {}
        }
    }
    has
}

pub(super) fn without_security(events: &mut Events) {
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
        // 別的視窗存的證據也跟著讀進來。
        self.refresh_incidents(cx);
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
                main.events.has = kinds_in(&events);
                main.events.data = Some(Arc::new(events));
                main.events.read_at = now;
                main.events.generation += 1;
                // 要看的那一件讀進來才知道併進了前面的：範圍跟著改。
                if let (Some(at), Some(data)) = (main.events.reveal, &main.events.data) {
                    let kept = data.kept_at(at);
                    if kept != at {
                        main.aim(kept, cx);
                    }
                }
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
        if self.settings.security_off && self.events.only == Some(Only::Security) {
            self.events.only = None;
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
            without_security(Arc::make_mut(data));
            self.events.has.2 = false;
            self.events.marks.borrow_mut().take();
            self.events.generation += 1;
        }
        self.load_events(cx);
    }

    /// 圖上的記號：`now` 往前 `span` 秒內的事件。
    pub(super) fn event_marks(&self, now: u64, span: f32, cx: &mut Context<Self>) -> Rc<Vec<Mark>> {
        let Some(data) = &self.events.data else {
            return Rc::default();
        };
        // 捲動重畫不重算。沿用上一份記號時照現在的右緣對位。
        let key = (
            self.events.generation,
            now,
            u64::from(span.to_bits()),
            self.guard.list.len(),
        );
        if let Some((held, marks)) = &*self.events.marks.borrow()
            && *held == key
        {
            return marks.clone();
        }
        // 60 秒的圖不放。
        if self.perf.range == Range::Minute {
            return Rc::default();
        }
        let within = |at: u64| at <= now && (now - at) as f32 / 1000. <= span;
        let incidents = self.guard.list.iter().filter(|i| within(i.id)).map(|i| {
            let text = format!("{}{}{}", t!(timeline::incidents), t!(perf::gap), i.text());
            mark_of(now, i.id, MarkKind::Incident, text)
        });
        let from = now.saturating_sub((f64::from(span) * 1000.) as u64);
        let count = data
            .events
            .partition_point(|e| e.at_ms <= now)
            .saturating_sub(data.events.partition_point(|e| e.at_ms < from));
        if count <= MARKS_INLINE {
            let mut found = marks_of(data, now, span);
            found.extend(incidents);
            let marks = Rc::new(found);
            *self.events.marks.borrow_mut() = Some((key, marks.clone()));
            return marks;
        }
        // 很多筆：背景做，做好之前先畫同一個寬度的上一份。
        if !self.events.marks_building.replace(true) {
            let incidents: Vec<Mark> = incidents.collect();
            let data = data.clone();
            let build = cx.background_executor().spawn(async move {
                let mut found = marks_of(&data, now, span);
                found.extend(incidents);
                found
            });
            cx.spawn(async move |this, cx| {
                let marks = build.await;
                let _ = this.update(cx, |main, cx| {
                    main.events.marks_building.set(false);
                    *main.events.marks.borrow_mut() = Some((key, Rc::new(marks)));
                    cx.notify();
                });
            })
            .detach();
        }
        let held = self.events.marks.borrow();
        held.as_ref()
            .filter(|(held, _)| held.2 == key.2)
            .map(|(held, marks)| moved(marks, held.1, now, span))
            .unwrap_or_default()
    }

    /// 把時間軸移到這一刻（嚴重事件提醒的「查看」）。
    #[doc(hidden)]
    pub fn show_moment(&mut self, at_ms: u64, cx: &mut Context<Self>) {
        // 晚到的藍屏回報已經併進前面那一筆：範圍照那一筆的時刻挑。
        let held = self.events.data.as_ref();
        let at_ms = held.map_or(at_ms, |data| data.kept_at(at_ms));
        let missing = held.is_none_or(|data| !data.events.iter().any(|e| e.at_ms == at_ms));
        // 篩掉的話看不到那一列。
        if self.events.only.take().is_some() {
            self.events.generation += 1;
        }
        // 剛發生的可能還沒讀進來。
        if missing {
            self.reload_events(cx);
        }
        self.aim(at_ms, cx);
        // 第 1 個是圖（第 0 個是裝置卡片）。
        self.events.scroll.scroll_to_top_of_item(1);
        cx.notify();
    }

    /// 範圍裝得下這一刻、選好它，清單讀到它那一列時捲過去。
    fn aim(&mut self, at_ms: u64, cx: &mut Context<Self>) {
        // 目前的範圍裝得下就不換，不然依序放大。
        let ago = now_ms().saturating_sub(at_ms);
        let fits = |range: Range| range != Range::Minute && ago < range.span_ms();
        if !fits(self.perf.range) {
            let range = [Range::Day, Range::Week]
                .into_iter()
                .find(|&range| fits(range))
                .unwrap_or(Range::Month);
            self.set_range(range, cx);
        }
        self.perf.picked = Some(at_ms);
        self.events.jumped = Some(at_ms);
        self.events.jumped_what = None;
        self.events.reveal = Some(at_ms);
        self.load_long(true, cx);
    }

    /// 長圖讀好了：剛捲到的那一列被推走的話，再捲一次。
    pub(super) fn long_ready(&mut self) {
        if std::mem::take(&mut self.events.row_again) {
            self.events.to_row.set(true);
        }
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
                    .child(legend(colors))
                    .child(
                        segment("report-recent", t!(timeline::report_recent), false, colors)
                            .test_support()
                            .tab_index(0)
                            .on_click(cx.listener(|m, _, w, cx| {
                                let now = now_ms();
                                m.open_report(now.saturating_sub(30 * 60_000), now, w, cx);
                            })),
                    ),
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
        let only = self.events.only;
        let (mine, theirs, has_security) = self.events.has;
        let mut frame = frame
            .child(small("events-remark", t!(events::list::remark).into()))
            .child(small(
                "events-install-note",
                t!(timeline::install_note).into(),
            ));
        // 有那一種才出現那一顆；按著的那顆一直在，才收得回來。
        let filters = [
            (
                "events-windows",
                t!(timeline::only_windows),
                Only::Windows,
                mine || theirs,
            ),
            (
                "events-ai-tm",
                t!(timeline::only_ai_tm),
                Only::Ai(AiApp::Tm),
                mine,
            ),
            (
                "events-ai-fm",
                t!(timeline::only_ai_fm),
                Only::Ai(AiApp::Fm),
                theirs,
            ),
            (
                "events-security",
                t!(security::filter),
                Only::Security,
                has_security,
            ),
        ];
        if filters.iter().any(|f| f.3 || only == Some(f.2)) {
            let mut row = div().flex().flex_wrap().gap(px(6.));
            for (id, label, kind, there) in filters {
                if !there && only != Some(kind) {
                    continue;
                }
                row = row.child(
                    segment(id, label, only == Some(kind), colors)
                        .test_support()
                        .tab_index(0)
                        .on_click(cx.listener(move |m, _, _, cx| {
                            m.events.only = (m.events.only != Some(kind)).then_some(kind);
                            // 自己換了篩選，就不再跳去「查看」的那一件。
                            m.events.reveal = None;
                            m.events.generation += 1;
                            cx.notify();
                        })),
                );
            }
            frame = frame.child(row);
        }
        let category = match only {
            Some(Only::Security) => Some(Category::Security),
            Some(Only::Ai(_)) => Some(Category::Ai),
            Some(Only::Windows) | None => None,
        };
        let notes = data.notes(from, category, date);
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
        let Some(list) = self.listing_of(data, from, end, cx) else {
            return Some(frame.child(small("events-loading", t!(events::list::loading).into())));
        };
        let rows = &list.rows;
        if let Some((index, what, at)) = self.events.reveal.and_then(|at| place_of(data, &list, at))
        {
            let main = cx.entity();
            cx.defer(move |cx| {
                main.update(cx, |main, cx| main.revealed(range, index, what, at, cx));
            });
        }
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
        let items = &list.items;
        for (index, item) in items.iter().take(shown).enumerate() {
            frame = match item {
                Item::One(at) => frame.child(self.event_row(index, &rows[*at], colors, cx)),
                Item::Task(task, found) => {
                    frame.child(self.task_group(index, task, &list, found.clone(), colors, cx))
                }
            };
        }
        if items.len() > shown {
            let label = if items.len() - shown > MORE_ROWS {
                t!(events::list::show_more(items.len()))
            } else {
                t!(events::list::show_all(items.len()))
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
        Some(frame.children(self.incident_list(from, end, colors, cx)))
    }

    /// 清單裡找到要看的那一列了：列得出來、選好、捲過去。
    fn revealed(
        &mut self,
        range: Range,
        index: usize,
        what: Happened,
        at: u64,
        cx: &mut Context<Self>,
    ) {
        if self.events.reveal.take().is_none() {
            return;
        }
        // 併掉前的時刻換成清單上那一筆的，才選得到。
        self.perf.picked = Some(at);
        self.events.jumped = Some(at);
        let shown = match self.events.more {
            Some((held, shown)) if held == range => shown,
            _ => FIRST_ROWS,
        };
        if index >= shown {
            self.events.more = Some((range, index + 1));
        }
        self.events.jumped_what = Some(what);
        self.events.to_row.set(true);
        self.events.row_again = self.long.loading.is_some();
        cx.notify();
    }

    fn list_view(&self) -> View {
        (
            self.perf.range,
            self.events.only,
            self.settings.security_off,
        )
    }

    /// 這段時間的清單。同一批事件不重算；很多筆的放背景，算好之前先顯示上一份
    /// （範圍與篩選一樣的才算上一份）。
    fn listing_of(
        &self,
        data: &Arc<Events>,
        from: u64,
        end: u64,
        cx: &mut Context<Self>,
    ) -> Option<Arc<Listing>> {
        let first = data.events.partition_point(|e| e.at_ms < from);
        let after = data.events.partition_point(|e| e.at_ms <= end);
        let key = (self.events.generation, first, after);
        let view = self.list_view();
        let only = self.events.only;
        let mut cached = self.events.rows.borrow_mut();
        cached.forget_other(view);
        if let Some((held, as_of, list)) = &cached.shown
            && (*held, *as_of) == (key, view)
        {
            return Some(list.clone());
        }
        if after.saturating_sub(first) <= INLINE {
            let list = Arc::new(listing(data, from, end, only));
            cached.shown = Some((key, view, list.clone()));
            return Some(list);
        }
        // 一次只整理一份；做完重畫時若又變了再做下一份。
        if !cached.building {
            cached.building = true;
            let data = data.clone();
            let build = cx
                .background_executor()
                .spawn(async move { listing(&data, from, end, only) });
            cx.spawn(async move |this, cx| {
                let list = Arc::new(build.await);
                let _ = this.update(cx, |main, cx| {
                    // 整理的這段時間換了範圍、篩選或資料：這一份不要，重畫時照現在的再做。
                    let now = (main.events.generation, main.list_view());
                    main.events.rows.borrow_mut().built(key, view, list, now);
                    cx.notify();
                });
            })
            .detach();
        }
        cached.shown.as_ref().map(|shown| shown.2.clone())
    }

    /// 清單下面這段時間的出事存證。
    fn incident_list(
        &self,
        from: u64,
        end: u64,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let until = end.saturating_add(SPAN_MS);
        let found: Vec<_> = self
            .guard
            .list
            .iter()
            .filter(|i| (from..=until).contains(&i.id))
            .collect();
        if found.is_empty() {
            return None;
        }
        let mut frame = div().flex().flex_col().gap(px(4.)).mt(px(8.)).child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(t!(timeline::incidents)),
        );
        let shown = if self.events.all_incidents {
            found.len()
        } else {
            FIRST_INCIDENTS.min(found.len())
        };
        for (index, one) in found.iter().take(shown).enumerate() {
            let id = one.id;
            frame = frame.child(
                div()
                    .id(("incident-row", index))
                    .test_support()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(6.))
                    .child(
                        div()
                            .flex_shrink_0()
                            .w(px(118.))
                            .text_color(colors.muted)
                            .child(when(id)),
                    )
                    .child(div().flex_1().min_w_0().child(clean(one.text(), false)))
                    .child(
                        segment(("incident-open", index), t!(timeline::open), false, colors)
                            .test_support()
                            .tab_index(0)
                            .on_click(cx.listener(move |m, _, w, cx| m.open_incident(id, w, cx))),
                    ),
            );
        }
        if found.len() > shown {
            frame = frame.child(
                div().flex().child(
                    segment(
                        "incidents-all",
                        t!(timeline::incidents_all(found.len())),
                        false,
                        colors,
                    )
                    .test_support()
                    .tab_index(0)
                    .on_click(cx.listener(|m, _, _, cx| {
                        m.events.all_incidents = true;
                        cx.notify();
                    })),
                ),
            );
        }
        Some(frame)
    }

    /// 同一個共用編號的 AI 動作：一行標題，按了展開。
    fn task_group(
        &self,
        index: usize,
        task: &str,
        list: &Listing,
        found: std::ops::Range<usize>,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = self.events.open_tasks.contains(task);
        let count = found.len();
        let newest = &list.members[found.start];
        let said = t!(timeline::task(task, count, &newest.what.text()));
        let icon_name = if open {
            IconName::ChevronDown
        } else {
            IconName::ChevronRight
        };
        let toggle = task.to_owned();
        let head = div()
            .id(("event-task", index))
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
            .on_click(cx.listener(move |m, _, _, cx| {
                if !m.events.open_tasks.remove(&toggle) {
                    m.events.open_tasks.insert(toggle.clone());
                }
                cx.notify();
            }))
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(18.))
                    .h(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(icon_name, 13., colors.muted)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(118.))
                    .text_color(colors.muted)
                    .child(when(newest.last_ms)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(t!(timeline::category_width)))
                    .text_color(mark_color(MarkKind::Ai, colors))
                    .child(Category::Ai.label()),
            )
            .child(div().flex_1().min_w_0().child(clean(said, false)));
        let mut group = div().flex().flex_col().child(head);
        if open {
            let shown = self
                .events
                .task_more
                .get(task)
                .copied()
                .unwrap_or(MORE_ROWS);
            for at in found.clone().take(shown) {
                let row = &list.members[at];
                // 組裡的列另外編號，不跟外面的撞。
                let inner = self.event_row(100_000 + at, row, colors, cx);
                group = group.child(inner.ml(px(20.)));
            }
            if count > shown {
                let task = task.to_owned();
                group = group.child(
                    div().flex().ml(px(20.)).child(
                        segment(
                            ("events-task-all", index),
                            t!(events::list::show_more(count)),
                            false,
                            colors,
                        )
                        .test_support()
                        .tab_index(0)
                        .on_click(cx.listener(move |m, _, _, cx| {
                            m.events.task_more.insert(task.clone(), shown + MORE_ROWS);
                            cx.notify();
                        })),
                    ),
                );
            }
        }
        group
    }

    fn event_row(&self, index: usize, row: &Row, colors: Palette, cx: &mut Context<Self>) -> Div {
        let key = (row.first_ms, row.what.text());
        let open = self.events.open.contains(&key);
        let said = said_of(row);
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
                m.events.reveal = None;
                m.events.row_again = false;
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
                    .w(px(t!(timeline::category_width)))
                    .text_color(mark_color(kind_of(&row.what), colors))
                    .child(row.what.category().label()),
            )
            .child(div().flex_1().min_w_0().child(clean(said, false)));
        let mut entry = div().flex().flex_col().child(head);
        if selected && self.events.to_row.get() {
            let flag = self.events.to_row.clone();
            let scroll = self.events.scroll.clone();
            entry = entry.relative().child(
                canvas(
                    move |bounds, window, _| {
                        if !flag.replace(false) {
                            return;
                        }
                        let over = bounds.bottom() - scroll.bounds().bottom();
                        if over > px(0.) {
                            let at = scroll.offset();
                            scroll.set_offset(point(at.x, at.y - over - px(8.)));
                            window.on_next_frame(|window, _| window.refresh());
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        }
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
        // 資安變動沒有原始紀錄：講看到什麼、為什麼、建議怎麼做。
        if let Happened::Security(change) = &row.what {
            lines.push(t!(security::seen_label(&change.text())));
            lines.push(t!(security::why_label(change.kind.why())));
            lines.push(t!(security::advice_label(change.kind.advice())));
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

/// 圖例：各種記號長什麼樣子。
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
        .bg(mark_color(MarkKind::Problem, colors))
        .border_1()
        .border_color(colors.text);
    let circle = div()
        .size(px(10.))
        .rounded_full()
        .bg(mark_color(MarkKind::Ai, colors));
    let change = |kind: MarkKind| {
        let color = mark_color(kind, colors);
        div()
            .size(px(14.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(3.))
            .border_1()
            .border_color(color)
            .bg(colors.card)
            .children(kind.icon().map(|name| icon(name, 10., color)))
    };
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
        .child(item(change(MarkKind::Update), t!(timeline::legend_update)))
        .child(item(
            change(MarkKind::Install),
            t!(timeline::legend_install),
        ))
        .child(item(change(MarkKind::Power), t!(timeline::legend_power)))
        .child(item(
            change(MarkKind::Incident),
            t!(timeline::legend_incident),
        ))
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
pub(super) fn date(at_ms: u64) -> String {
    let full = when(at_ms);
    let day = full.split(' ').next().unwrap_or_default();
    day.split_once('/').map_or(day, |(_, rest)| rest).to_owned()
}

#[cfg(test)]
mod tests {
    use tm_core::events::{AiAction, Log};

    use super::{
        AiApp, Arc, Cached, Event, Events, Happened, Item, Mark, MarkKind, Range, Rc, View,
        confirmation, listing, marks_of, moved, said_of,
    };

    fn action(at_ms: u64, task: Option<&str>, target: String, confirmation: &str) -> Event {
        Event {
            at_ms,
            what: Happened::Ai(AiAction {
                app: AiApp::Fm,
                task: task.map(str::to_owned),
                tool: "compress".into(),
                target,
                result: "done".into(),
                confirmation: confirmation.into(),
            }),
            sources: Vec::new(),
            path: None,
        }
    }

    /// 同一組裡一模一樣的兩件也各留自己的時間與有沒有問過。
    #[test]
    fn a_group_keeps_every_action_with_its_own_time_and_answer() {
        let _zh = tm_core::i18n::pin(tm_core::i18n::Lang::Zh);
        let events = vec![
            action(1_000, Some("t"), "a".into(), "allowed"),
            action(61_000, Some("t"), "a".into(), "allowed"),
            action(62_000, Some("t"), "b".into(), "not_asked"),
            action(63_000, Some("single"), "c".into(), "declined"),
        ];
        let data = Events::new(events, Log::default(), Log::default());
        let found = listing(&data, 0, u64::MAX, None);
        assert_eq!(found.items.len(), 2);
        let Item::Task(_, held) = &found.items[1] else {
            panic!("沒有收成組");
        };
        let held = &found.members[held.clone()];
        let times: Vec<u64> = held.iter().map(|r| r.last_ms).collect();
        assert_eq!(times, [62_000, 61_000, 1_000]);
        assert_eq!(confirmation(&held[0].what), Some("沒問"));
        assert_eq!(confirmation(&held[1].what), Some("你按了是"));
    }

    /// 單獨一筆（沒有收成組）也寫有沒有問過；分不出來的不寫。
    #[test]
    fn a_single_action_says_whether_you_were_asked() {
        let _zh = tm_core::i18n::pin(tm_core::i18n::Lang::Zh);
        for (answer, wanted) in [("allowed", Some("你按了是")), ("unknown", None)] {
            let data = Events::new(
                vec![action(1_000, None, "a".into(), answer)],
                Log::default(),
                Log::default(),
            );
            let found = listing(&data, 0, u64::MAX, None);
            assert!(matches!(found.items[..], [Item::One(0)]));
            let said = said_of(&found.rows[0]);
            assert_eq!(said.contains("你按了是"), wanted.is_some(), "{said}");
            assert!(!said.contains("沒問"), "{said}");
        }
    }

    /// 背景整理的結果：資料版本、範圍、篩選有一樣換了就不採用；切走時舊清單丟掉。
    #[test]
    fn a_listing_is_only_taken_for_what_it_was_built_for() {
        let day: View = (Range::Day, None, false);
        let week: View = (Range::Week, None, false);
        let list = || Arc::new(listing(&Events::default(), 0, 0, None));
        let mut cached = Cached::default();
        for now in [(2, day), (1, week)] {
            cached.built((1, 0, 0), day, list(), now);
            assert!(cached.shown.is_none(), "{}", now.0);
        }
        cached.built((1, 0, 0), day, list(), (1, day));
        assert!(cached.shown.is_some());
        cached.forget_other(week);
        cached.forget_other(day);
        assert!(cached.shown.is_none());
    }

    /// FM 沒同意的分不出是按否還是關視窗；TM 的照舊。
    #[test]
    fn a_refusal_is_worded_by_what_each_program_knows() {
        let _zh = tm_core::i18n::pin(tm_core::i18n::Lang::Zh);
        let said = |app| {
            confirmation(&Happened::Ai(AiAction {
                app,
                confirmation: "declined".into(),
                ..AiAction::default()
            }))
        };
        assert_eq!(said(AiApp::Fm), Some("你沒有同意"));
        assert_eq!(said(AiApp::Tm), Some("你按了否"));
    }

    /// 沿用上一份記號時照新的右緣挪。
    #[test]
    fn held_marks_move_with_the_right_edge() {
        let mark = |age| Mark {
            age,
            kind: MarkKind::Ai,
            text: "a".into(),
        };
        let marks = Rc::new(vec![mark(1.), mark(59.)]);
        let ages: Vec<f32> = moved(&marks, 10_000, 12_000, 60.)
            .iter()
            .map(|m| m.age)
            .collect();
        assert_eq!(ages, [3.]);
    }

    /// 量圖上記號要多久（發佈版跑才有意義）。
    #[test]
    #[ignore = "量測用"]
    fn how_long_the_marks_take() {
        for count in [5_000_u64, 50_000] {
            let now = 100 * 24 * 60 * 60_000;
            let events = (0..count)
                .map(|n| action(now - n * 1000, None, format!(r"D:\示範\{n}"), "unknown"))
                .collect();
            let data = Events::new(events, Log::default(), Log::default());
            for _ in 0..3 {
                let started = std::time::Instant::now();
                let marks = marks_of(&data, now, 86_400.);
                let built = started.elapsed();
                let grouped = crate::ui::chart::clusters(&marks, 1, 86_400., 900.).len();
                println!(
                    "{count} 筆：做記號 {built:?}、分群 {:?}（{grouped} 群）",
                    started.elapsed() - built
                );
            }
        }
    }

    /// 5 萬筆（一半同一個編號、每筆對象不同）整理得完，不是越多越慢得離譜。
    #[test]
    fn fifty_thousand_records_are_listed() {
        let events = (0..50_000_u64)
            .map(|n| {
                let task = (n % 2 == 0).then_some("big");
                action(n * 10, task, format!(r"D:\示範\{n}"), "not_asked")
            })
            .collect();
        let data = Events::new(events, Log::default(), Log::default());
        let started = std::time::Instant::now();
        let found = listing(&data, 0, u64::MAX, None);
        let took = started.elapsed();
        println!("5 萬筆整理 {took:?}");
        assert_eq!(found.members.len(), 25_000);
        assert_eq!(found.items.len(), 25_001);
        assert!(took < std::time::Duration::from_secs(5), "{took:?}");
    }
}
