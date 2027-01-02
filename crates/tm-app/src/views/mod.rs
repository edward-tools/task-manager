//! 主視窗：狀態、取資料、指令。畫面分在各子模組。

mod about;
mod actions;
mod ai;
mod ai_left;
mod alerts;
mod chrome;
mod columns;
mod curveview;
mod dialogs;
mod events;
mod guard;
mod language;
mod lists;
mod longview;
mod low_memory;
pub mod mini;
mod peers;
mod performance;
mod report;
mod sampler;
mod security;
mod settings;
mod shelled;
mod top;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{SystemTime, UNIX_EPOCH};
use tm_core::t;

use gpui_kit::TestSupportExt as _;
use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::action::{Action, Actions};
use tm_core::cpu_record::CpuKeeper;
use tm_core::history::History;
use tm_core::rows::{self, Expansion, Field, Mode, Row, Sort, View};
use tm_core::search::Query;
use tm_core::settings::{CpuGraph, Settings, Store, TableSetting, Theme, UpdateSpeed, WindowPlace};
use tm_core::source::{Readings, Watch};
use tm_core::{Category, ProcessKey, Reading, Snapshot, SourceView, Text};
use tm_win::recorder::Recorder;

pub use columns::DETAIL_FIELDS;
pub use mini::{Mini, MiniKind};
pub use performance::{Device, PerfState, Summary};

use self::lists::ListData;
use self::sampler::{Request, Response};
use crate::keys::*;
use crate::theme::{self, TEXT, UI_FONT};
use crate::ui::icons::IconCache;
use crate::ui::popup::{self, Item};
use crate::ui::table::{Column, DataTable, RowKey, TableEvent};
use crate::{DataSource, Options};

macro_rules! pages {
    ($($variant:ident => $id:literal, $label:ident, $icon:ident;)*) => {
        /// 左側分頁。順序照內建，多出來的排後面。
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Page { $($variant),* }

        impl Page {
            pub const ALL: &'static [Page] = &[$(Self::$variant),*];

            pub fn id(self) -> &'static str {
                match self { $(Self::$variant => $id),* }
            }

            pub fn label(self) -> &'static str {
                match self { $(Self::$variant => t!(app::page::$label)),* }
            }

            pub fn icon(self) -> gpui_kit::assets::IconName {
                match self { $(Self::$variant => gpui_kit::assets::IconName::$icon),* }
            }

            pub fn from_id(id: &str) -> Option<Self> {
                match id { $($id => Some(Self::$variant),)* _ => None }
            }
        }
    };
}

pages! {
    Processes => "processes", processes, LayoutGrid;
    Performance => "performance", performance, Activity;
    AppHistory => "history", app_history, Clock;
    Startup => "startup", startup, Gauge;
    Users => "users", users, Users;
    Details => "details", details, List;
    Services => "services", services, Puzzle;
    Connections => "connections", connections, Network;
    LocalAi => "ai", local_ai, BrainCircuit;
    Settings => "settings", settings, Settings;
}

#[derive(Clone, Debug)]
pub enum Command {
    EndTask,
    /// 對目前選到的。
    EndTree,
    /// 對選單打開時選到的那些。
    EndTrees(Vec<ProcessKey>),
    Efficiency,
    /// 直接做（或對話框按了確定之後）。
    Do(Vec<Action>),
    /// 要警告的先問。
    Request(Vec<Action>),
    RunNew,
    PriorityMenu(ProcessKey),
    /// 右鍵「複製 ▸」打開第二層。
    CopyMenu,
    CopyText(SharedString),
    /// 內容含命令列：複製後提醒一句。
    CopyCommandLine(SharedString),
    /// 完整命令列用對話框看。
    ShowCommandLine(SharedString),
    Affinity(ProcessKey),
    WaitChain(ProcessKey),
    /// 這是怎麼啟動的。
    Origin(ProcessKey),
    /// 在背景時一律使用效率模式：勾或取消這個執行檔。
    BackgroundEfficiency(String),
    /// 這個服務最近停止或當掉的紀錄（服務名稱、顯示名稱）。
    ServiceEvents(Text, Text),
    /// 誰讓電腦不能睡眠。
    PowerRequests,
    Dump(ProcessKey),
    GoToServices(ProcessKey),
    /// 服務所在的程序。
    ServiceDetails(ProcessKey),
    SendMessage(u32, Text),
    Connect(u32, Text),
    /// 有欄位的對話框按了確定。
    Submit,
    /// 目前這張清單匯出成 CSV。
    Export,
    Toggle(RowKey),
    ExpandAll(bool),
    GroupByType,
    TreeView,
    /// 進出「AI 留下的」。
    AiLeft(bool),
    /// 「留著」選到的。
    KeepAiLeft,
    /// 結束「AI 留下的」確認過的那些。
    EndLeft(Vec<Action>),
    /// 詳細資料的「依檔名分組」開關。
    GroupByImage,
    ResourcePercent(Field, bool),
    /// 第一個值是 NPU（否則 GPU）。
    SingleEngine(bool, bool),
    Engine(bool, Text),
    GoToDetails(ProcessKey),
    /// 效能頁的前 5 名：到處理程序頁選那一列。
    ShowProcess(ProcessKey),
    /// 清單下面打開這個程式的曲線。
    ShowCurve(ProcessKey),
    /// 重設確認框按了確定。
    ResetSettings,
    Column(&'static str),
    ShiftColumn(&'static str, isize),
    Device(Device),
    Logical(bool),
    /// CPU 圖改看 NUMA 節點。
    Numa,
    KernelTime,
    /// 選一個檔案，查誰開著它。
    PickFile,
    FileUsers(String),
    /// 只關掉對話框。
    Close,
    /// 清掉全部的出事存證（按過確認）。
    ClearIncidents,
    /// 效能頁左側的小圖開關。
    Graphs,
    HideDevice(Device),
    /// 卡片往前（-1）或往後（1）挪一格。
    MoveDevice(Device, isize),
    ShowHiddenDevices,
    Summary(Summary),
    NetworkDetails,
    CopyPerformance,
    /// 開小視窗。
    MiniOpen,
    MiniClose,
    /// 小視窗固定在最上層與否。
    MiniPin,
    /// 小視窗要不要看這一項。
    MiniItem(&'static str),
    /// 小視窗的「最忙的 3 個程式」「釘住的程式」。
    MiniExtra(&'static str),
    /// 叫出主視窗。
    OpenMain,
    /// AI 要求的確認框按了確定（值是工作編號）。
    AiAnswer(u64),
    /// 別人改了設定檔要放寬 AI 權限：套用。
    AiLoosen,
    /// 第一次開啟的語言詢問選了一項。
    Language(tm_core::i18n::Language),
    /// 灰掉的項目。
    Later,
}

pub struct Menu {
    pub at: Point<Pixels>,
    pub items: Vec<Item<Command>>,
    /// 捲到哪裡：上下緣要不要標「還有項目」。
    scroll: ScrollHandle,
}

/// 「檢視」選單裡查睡眠要求的那一項。用的時候才照目前語言取字。
pub(super) const POWER_ITEM: PowerItem = PowerItem;

#[derive(Clone, Copy)]
pub(super) struct PowerItem;

impl From<PowerItem> for SharedString {
    fn from(_: PowerItem) -> Self {
        t!(app::main::power_item).into()
    }
}

pub struct Dialog {
    pub title: SharedString,
    pub body: SharedString,
    /// 空字串＝只有取消。
    pub ok: &'static str,
    pub command: Command,
    pub cancel: &'static str,
    /// Enter 是取消（危險的動作）。
    pub default_cancel: bool,
    pub form: Option<dialogs::Form>,
}

impl Dialog {
    fn new(
        title: impl Into<SharedString>,
        body: impl Into<SharedString>,
        ok: &'static str,
        command: Command,
    ) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            ok,
            command,
            cancel: t!(app::main::cancel),
            default_cancel: true,
            form: None,
        }
    }
}

pub struct Main {
    requests: Sender<Request>,
    _receive: Task<()>,
    demo: bool,
    backend: Arc<dyn Actions>,
    /// 這個程式本身是系統管理員身分。
    elevated: bool,
    /// 沒提權時歷程的 CPU 時間：自己記的。
    cpu: CpuKeeper,
    /// 「記錄者」角色；`None`（沒有設定資料夾）＝只記在記憶體裡。
    recorder: Option<Recorder>,
    /// 背景效率模式同一份設定只有一個視窗在做。
    eco_role: Option<Recorder>,
    eco_owner: bool,
    /// 正在開系統管理員的那一個：先不當記錄者。
    relaunching: bool,
    /// 真的資料（不是假資料）：歷史圖才去讀這台電腦的事件記錄。
    real_data: bool,
    /// 長圖用哪一份開關機紀錄；測試換成固定的，才不會跟著跑測試那台的開機時間變。
    power_log: fn() -> &'static tm_core::timeline::PowerLog,
    /// 結束程式時已經存過了，`Drop` 不再等一次。
    saved_for_quit: bool,
    /// 上次讀到或存下的設定；存檔只寫跟它不同的項目。
    saved: Settings,
    menu_at: Point<Pixels>,
    /// 「移至服務」：清單讀到後選這個程序的。
    pending_service: Option<ProcessKey>,
    pub snapshot: Arc<Snapshot>,
    pub history: History,
    /// 按著 Ctrl 時圖看的那一份（停住那一刻的）。
    still: Option<History>,
    pub page: Page,
    pub settings: Settings,
    native: Option<isize>,
    low_memory: bool,
    memory_picked: HashSet<Text>,
    /// 按著 Alt：畫面上顯示存取鍵。
    alt: bool,
    place_generation: u64,
    store: Option<Store>,
    pub expansion: Expansion,
    search_expansion: Option<Expansion>,
    search: Entity<InputState>,
    pub query: Query,
    tables: HashMap<Page, Entity<DataTable>>,
    /// 「處理程序」頁的「AI 留下的」：開著時用自己的清單。
    ai_only: bool,
    ai_table: Entity<DataTable>,
    pub menu: Option<Menu>,
    pub dialog: Option<Dialog>,
    file_query_id: u64,
    pending_file_query: Option<u64>,
    list_revision: u64,
    /// 哪一版清單已經拿到完整的一份；按住 Ctrl 時留著的新清單。
    list_settled: Option<u64>,
    held_list: Option<(u64, ListData)>,
    pub perf: PerfState,
    lists: lists::Lists,
    pub icons: IconCache,
    pub notice: Option<SharedString>,
    overlay_focus: FocusHandle,
    /// 沒有清單的頁面（效能、設定）焦點放這裡，快速鍵才收得到。
    page_focus: FocusHandle,
    /// 看不到（最小化）時照樣記歷史，但不重算清單、不重畫。
    pub visible: bool,
    theme_override: Option<Theme>,
    stats: Option<PathBuf>,
    /// 量用量時記每次重畫花的毫秒（組元件到畫完）。
    draws: Rc<RefCell<Vec<f32>>>,
    pub renders: u64,
    samples: u64,
    sent_view: SourceView,
    sent_watch: Watch,
    /// 按著 Ctrl：畫面停住（紀錄照記）。
    pub frozen: bool,
    /// 停住期間最新的一份，放開時補上。
    held: Option<Arc<Snapshot>>,
    _subscriptions: Vec<Subscription>,
    /// 跨日歷史與「AI 連線」。
    pub companion: crate::companion::Companion,
    /// 跨日紀錄放哪（沒有設定資料夾就是 `None`）。
    events: events::EventState,
    history_dir: Option<PathBuf>,
    /// 程式資料夾（手冊、AI 工具放在這裡）。
    pub program_dir: PathBuf,
    pub long: longview::LongState,
    /// 系統匣與快捷鍵；測試與沒有真視窗時是 `None`。
    shell: Option<Box<dyn crate::shell::Shell>>,
    /// 跟 FM 互通。
    peers: peers::Peers,
    /// 嚴重事件提醒與出事存證。
    guard: guard::Guard,
    /// 蓋在畫面上的整理頁、存證頁。
    sheet: report::SheetState,
    /// 同一個設定資料夾的視窗裡，圖示與快捷鍵歸我管。
    owns_tray: bool,
    /// 上次告訴系統匣的：（顯示, 打勾, 提示文字）。
    sent: (Option<bool>, Option<bool>, Option<String>),
    /// 主視窗藏起來了（工作列上看不到）。
    pub hidden: bool,
    pub hotkey_problem: Option<SharedString>,
    /// 正在等使用者按快捷鍵。
    capture: Option<Subscription>,
    mini: Option<mini::Opened>,
    mini_kind: Option<MiniKind>,
    /// 設定資料夾（找另一個藏起來的視窗用）。
    config: Option<String>,
    ai: ai::AiUi,
    alerts: alerts::AlertUi,
    /// 嚴重事件提醒與出事自動存證。
    evidence: crate::evidence::Evidence,
    security: security::SecurityState,
    curve_drawn: std::cell::RefCell<Option<curveview::Drawn>>,
    curve_open: Option<curveview::Open>,
    curve_areas: [crate::ui::chart::ChartArea; tm_core::curves::METRICS],
    /// 最後一則 Windows 通知講的是什麼（點它要去哪）。
    notified: Option<Notified>,
}

impl Drop for Main {
    fn drop(&mut self) {
        if !self.saved_for_quit {
            self.save_mini_place();
            self.companion.resume(now_ms());
            self.hand_over();
        }
    }
}

#[derive(Clone, Copy)]
enum Notified {
    /// 那一則通知說的對象。
    Alert(alerts::Target),
    Ai,
    Security,
}

/// 多久看一次別的視窗有沒有改 AI 或提醒的開關。
const SHARED_EVERY: std::time::Duration = std::time::Duration::from_secs(2);

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

impl Main {
    pub fn new(options: Options, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Options {
            source,
            config_dir,
            theme: theme_override,
            page,
            prefill,
            sample,
            stats,
            no_activate: _,
            low_memory,
            actions: backend,
            elevated,
            security: security_probe,
        } = options;
        // 假資料不記、也不存。
        let record_file = config_dir
            .as_ref()
            .filter(|_| !matches!(&source, DataSource::Demo(_)))
            .map(|dir| dir.join("cpu-history.json"));
        let recorder = record_file
            .as_deref()
            .and_then(std::path::Path::parent)
            .map(Recorder::new);
        let (cpu, record_warning) = CpuKeeper::new(record_file);
        let history_dir = config_dir.as_deref().map(tm_core::daylog::folder_in);
        let is_demo = matches!(&source, DataSource::Demo(_));
        let eco_role = config_dir
            .as_deref()
            .filter(|_| !is_demo)
            .map(|dir| Recorder::role(dir, "efficiency"));
        let mut companion =
            crate::companion::Companion::new(config_dir.as_deref(), is_demo, backend.clone());
        let security_dir = config_dir.clone();
        // 假資料不看這台電腦的事件，也不存證；截嚴重事件那一行時用環境變數打開，
        // 讀的是示範的事件。
        let evidence = crate::evidence::Evidence::new(
            config_dir
                .clone()
                .filter(|_| !is_demo || std::env::var_os("TM_DEMO_SERIOUS").is_some()),
            backend.clone(),
        );
        let store = config_dir.map(Store::new);
        let mut notice = None;
        let mut settings = Settings::fresh();
        let mut store = store;
        if let Some(found) = &store {
            match found.load() {
                Ok((loaded, warning)) => {
                    settings = loaded;
                    notice = warning.map(SharedString::from);
                }
                Err(error) => {
                    notice = Some(t!(app::main::settings_unreadable(&error.to_string())).into());
                    store = None;
                }
            }
        }
        let security_off = settings.security_off;
        // 上次停在「暫停」：開起來就在暫停。
        if settings.speed == UpdateSpeed::Paused {
            companion.pause(now_ms());
        }
        if let Some(warning) = record_warning {
            let text = match &notice {
                Some(first) => t!(app::main::two_notices(first, &warning)),
                None => warning,
            };
            notice = Some(text.into());
        }
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!(app::main::search_placeholder)));
        let page = page
            .or_else(|| settings.start_page.as_deref().and_then(Page::from_id))
            .unwrap_or(Page::Processes);

        let demo = matches!(&source, DataSource::Demo(_));
        let (requests, responses) = sampler::start(source, prefill, page, settings.speed, sample);
        companion.use_feed(sampler::feed(requests.clone()));
        let receive = cx.spawn(async move |this, cx| {
            while let Ok(response) = responses.recv().await {
                if this
                    .update(cx, |main, cx| main.apply_response(response, cx))
                    .is_err()
                {
                    break;
                }
            }
        });

        let mut subscriptions = vec![
            // 整個程式結束時不一定等得到 `Drop`。
            cx.on_app_quit(|this, _| {
                this.save_mini_place();
                this.companion.resume(now_ms());
                this.hand_over();
                this.evidence.finish(now_ms(), &this.history);
                this.backend.release_efficient();
                this.saved_for_quit = true;
                // 圖示要在行程結束前拿掉。
                this.shell = None;
                async {}
            }),
            cx.subscribe_in(
                &search,
                window,
                |this, search, event, window, cx| match event {
                    InputEvent::Change => {
                        this.update_query(Query::new(&search.read(cx).value()));
                        this.refresh_view(cx);
                    }
                    InputEvent::PressEnter { .. } => this.focus_page(window, cx),
                    _ => {}
                },
            ),
            cx.observe_window_appearance(window, |this, window, cx| {
                theme::apply(this.theme(), window, cx);
            }),
            cx.observe_window_visibility(window, |this, visibility, window, cx| {
                this.set_visible(visibility.is_visible(), cx);
                if visibility.is_visible() {
                    this.window_back(cx);
                }
                this.restart_arming(window, cx);
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.end_capture(cx);
                    // 按著 Ctrl 切到別的視窗：放開的那一下收不到。
                    this.set_frozen(false, cx);
                } else {
                    this.mark_used();
                    this.look_for_file_manager(cx);
                }
                this.restart_arming(window, cx);
            }),
        ];
        // AI 確認框還沒解鎖時按鍵一律吃掉（Tab 也不能把焦點移到按鈕上）。
        let (main, here) = (cx.weak_entity(), window.window_handle());
        subscriptions.push(cx.intercept_keystrokes(move |_, window, cx| {
            if window.window_handle() == here
                && main
                    .upgrade()
                    .is_some_and(|main| main.read(cx).ai_unarmed())
            {
                cx.stop_propagation();
            }
        }));

        let mut tables = HashMap::new();
        for page in Page::ALL.iter().copied() {
            let Some((columns, sort)) = table_columns(page) else {
                continue;
            };
            let mut saved = settings.tables.get(page.id()).cloned();
            if let Some(saved) = &mut saved {
                language::mark_custom_widths(page, saved);
            }
            let table = cx.new(|cx| {
                let mut table = DataTable::new(columns, sort, cx);
                if let Some(saved) = saved {
                    table.restore(&saved);
                }
                table
            });
            subscriptions.push(cx.subscribe_in(&table, window, Self::table_event));
            tables.insert(page, table);
        }

        let ai_table = cx.new(ai_left::new_table);
        subscriptions.push(cx.subscribe_in(&ai_table, window, Self::table_event));

        let mut perf = PerfState::new(settings.cpu_graph == CpuGraph::Logical);
        perf.numa = settings.cpu_graph == CpuGraph::Numa;
        let woken = companion.woken();
        cx.spawn_in(window, async move |this, cx| {
            while woken.recv().await.is_ok() {
                if this
                    .update_in(cx, |main, window, cx| main.pump_ai(window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        // 提權小程式閒置自己結束時沒有別的事讓畫面重畫。
        cx.spawn_in(window, async move |this, cx| {
            let mut held = false;
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
                if this
                    .update(cx, |main, cx| {
                        let now = main.backend.helper_active();
                        if now != held {
                            held = now;
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        // 另一個視窗改了開關、或它讓出服務時跟上（暫停更新時也要）。
        if store.is_some() {
            cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor().timer(SHARED_EVERY).await;
                    if this
                        .update_in(cx, |main, window, cx| {
                            main.follow_shared_settings(window, cx)
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        }

        let mut main = Self {
            companion,
            events: Default::default(),
            history_dir,
            program_dir: std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
                .unwrap_or_default(),
            long: Default::default(),
            shell: None,
            peers: Default::default(),
            guard: guard::Guard::new(security_dir.as_deref(), is_demo, now_ms()),
            sheet: Default::default(),
            owns_tray: false,
            sent: Default::default(),
            hidden: false,
            hotkey_problem: None,
            capture: None,
            mini: None,
            mini_kind: None,
            config: None,
            ai: Default::default(),
            alerts: Default::default(),
            evidence,
            security: security::SecurityState::new(
                security_probe,
                security_dir.as_deref(),
                security_off,
            ),
            curve_drawn: Default::default(),
            curve_open: None,
            curve_areas: Default::default(),
            notified: None,
            requests,
            _receive: receive,
            demo,
            backend,
            elevated,
            cpu,
            recorder,
            eco_role,
            eco_owner: false,
            relaunching: false,
            real_data: !is_demo,
            power_log: tm_win::power_log::read,
            saved_for_quit: false,
            saved: settings.clone(),
            menu_at: Point::default(),
            pending_service: None,
            native: None,
            low_memory,
            memory_picked: Default::default(),
            alt: false,
            place_generation: 0,
            snapshot: Arc::default(),
            history: History::default(),
            still: None,
            page,
            settings,
            store,
            expansion: Expansion::default(),
            search_expansion: None,
            search,
            query: Query::default(),
            tables,
            ai_only: false,
            ai_table,
            menu: None,
            dialog: None,
            file_query_id: 0,
            pending_file_query: None,
            list_revision: 0,
            list_settled: None,
            held_list: None,
            perf,
            lists: lists::Lists::default(),
            icons: IconCache::default(),
            notice,
            overlay_focus: cx.focus_handle(),
            page_focus: cx.focus_handle(),
            visible: true,
            theme_override,
            stats,
            draws: Default::default(),
            renders: 0,
            samples: 0,
            sent_view: SourceView::default(),
            sent_watch: Watch::default(),
            frozen: false,
            held: None,
            _subscriptions: subscriptions,
        };
        theme::apply(main.theme(), window, cx);
        main.load_past_alerts();
        main.refresh_incidents(cx);
        main.sync_ai(cx);
        main.apply_background_efficiency();
        main.send_ai_kept();
        main.refresh_view(cx);
        main.focus_page(window, cx);
        window.set_window_title(t!(app::main::window_title));
        main.look_for_file_manager(cx);
        if language::context(cx).ask && !main.low_memory {
            main.ask_language(window, cx);
        }
        main
    }

    pub(crate) fn theme(&self) -> Theme {
        self.theme_override.unwrap_or(self.settings.theme)
    }

    fn apply_response(&mut self, response: Response, cx: &mut Context<Self>) {
        match response {
            Response::History(history) => self.history = history,
            Response::Snapshot(snapshot) => self.apply_sample(snapshot, cx),
            // 晚到的不蓋掉新的：恢復更新了、或畫面已經換一份，就丟掉。
            Response::Readings(at, readings) => {
                if self.settings.speed == UpdateSpeed::Paused && self.snapshot.at_ms == at {
                    self.apply_readings(readings, cx);
                }
            }
            Response::List(revision, data) => {
                if revision != self.list_revision || data.page() != self.page {
                    return;
                }
                // 按住 Ctrl：自己重讀的清單先留著。剛換頁、按 F5、做完動作的那一份照常換。
                if self.frozen && self.list_settled == Some(revision) {
                    self.held_list = Some((revision, data));
                    return;
                }
                self.show_list(revision, data, cx);
            }
            Response::FileUsers(id, path, found) => {
                if self.pending_file_query != Some(id) {
                    return;
                }
                self.pending_file_query = None;
                let body = match found {
                    Ok(users) if users.is_empty() => t!(app::main::nobody_using).to_owned(),
                    Ok(users) => {
                        let lines: Vec<String> = users
                            .iter()
                            .map(|u| {
                                let name = match u.status {
                                    tm_core::FileUserStatus::Active => u.name.as_ref(),
                                    tm_core::FileUserStatus::Ended => {
                                        t!(app::main::file_user_ended)
                                    }
                                    tm_core::FileUserStatus::Unverified => {
                                        t!(app::main::file_user_unverified)
                                    }
                                };
                                let name = crate::ui::clean(name.to_owned(), false);
                                t!(app::main::name_pid(&name, u.key.pid))
                            })
                            .collect();
                        t!(app::main::file_users(&lines.join("\n")))
                    }
                    Err(why) => t!(app::main::lookup_failed(&why)),
                };
                self.set_aside_ai();
                self.dialog = Some(Dialog::new(
                    t!(app::main::file_users_title),
                    format!("{path}\n\n{body}"),
                    t!(app::main::ok),
                    Command::Close,
                ));
                cx.notify();
            }
        }
    }

    pub fn apply_snapshot(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        self.apply_sample(Arc::new(snapshot), cx);
    }

    /// 暫停更新時查到的溫度與剩餘空間：只改畫面上這一份，不進歷史，圖不會動。
    fn apply_readings(&mut self, readings: Readings, cx: &mut Context<Self>) {
        let mut snapshot = (*self.snapshot).clone();
        let perf = Arc::make_mut(&mut snapshot.perf);
        for disk in &mut perf.disks {
            let Some(now) = readings.disks.get(&disk.disk_number) else {
                continue;
            };
            disk.temperature_c = now.temperature_c;
            disk.asleep = now.asleep;
            disk.volumes = now.volumes.clone();
            let open = disk.volumes.iter().filter(|v| !v.locked).map(|v| v.total);
            if open.clone().next().is_some() {
                disk.formatted = Reading::Value(open.sum());
            }
        }
        for card in perf.gpus.iter_mut().chain(&mut perf.npus) {
            if let Some(now) = readings.gpus.get(&card.adapter_id) {
                card.temperature_c = now.temperature_c;
                card.asleep = now.asleep;
            }
        }
        self.snapshot = Arc::new(snapshot);
        cx.notify();
    }

    fn apply_sample(&mut self, mut snapshot: Arc<Snapshot>, cx: &mut Context<Self>) {
        language::relabel_names(&mut snapshot);
        self.history.push(&snapshot);
        let recording = self.is_recorder();
        // 先記曲線，AI 查到的曲線跟清單是同一刻。
        self.record_curves(&snapshot);
        let ai_state = self.companion.ai_state();
        self.companion.publish(
            &snapshot,
            &self.history,
            recording,
            // 重新開啟中：管道要讓給新的那一個。
            self.settings.ai_connection && !self.relaunching,
        );
        if self.companion.ai_state() != ai_state {
            cx.notify();
        }
        if let Some(warning) = self.companion.take_warning() {
            self.notice = Some(warning.into());
            cx.notify();
        }
        self.record_cpu(&snapshot, cx);
        self.check_alerts(&snapshot, recording, cx);
        self.security_sample(&snapshot, cx);
        self.judge_slow(&snapshot, cx);
        self.share_screen_state();
        let at_ms = snapshot.at_ms;
        if self.frozen {
            self.held = Some(snapshot);
        } else {
            self.show_sample(snapshot, cx);
            self.finish_select(at_ms, cx);
        }
    }

    #[doc(hidden)]
    pub fn use_power_log(&mut self, read: fn() -> &'static tm_core::timeline::PowerLog) {
        self.power_log = read;
    }

    /// 紀錄從 `at_ms` 起暫停（已經在暫停就沿用原本的起點）。
    #[doc(hidden)]
    pub fn pause_record(&mut self, at_ms: u64) {
        self.companion.pause(at_ms);
    }

    fn show_list(&mut self, revision: u64, data: ListData, cx: &mut Context<Self>) {
        if !data.loading() {
            self.list_settled = Some(revision);
        }
        self.held_list = None;
        self.lists.apply(data);
        if self.visible {
            self.refresh_view(cx);
        }
        self.select_pending_service(cx);
    }

    /// 放開 Ctrl（或切到別的視窗）就補上最新的一份。
    fn set_frozen(&mut self, frozen: bool, cx: &mut Context<Self>) {
        if self.frozen == frozen {
            return;
        }
        self.frozen = frozen;
        self.still = frozen.then(|| self.history.clone());
        if !frozen {
            // 停住期間讀的跨日紀錄只到那一刻，放開後重讀。
            self.perf.invalidate_curves();
            self.long.tried = None;
        }
        if let Some(snapshot) = self.held.take().filter(|_| !frozen) {
            let at_ms = snapshot.at_ms;
            self.show_sample(snapshot, cx);
            self.finish_select(at_ms, cx);
        }
        if let Some((revision, data)) = self.held_list.take().filter(|_| !frozen)
            && revision == self.list_revision
            && data.page() == self.page
        {
            self.show_list(revision, data, cx);
        }
        cx.notify();
    }

    /// 畫圖用的紀錄：按著 Ctrl 時是停住那一刻的。紀錄本身照記。
    pub fn shown_history(&self) -> &History {
        self.still.as_ref().unwrap_or(&self.history)
    }

    /// 把一份資料放到畫面上。
    fn show_sample(&mut self, snapshot: Arc<Snapshot>, cx: &mut Context<Self>) {
        self.perf.invalidate_curves();
        let expansions = std::iter::once(&mut self.expansion).chain(self.search_expansion.as_mut());
        for expansion in expansions {
            if !expansion.toggled.is_empty() {
                let alive: HashSet<_> = snapshot.processes.iter().map(|p| p.key).collect();
                expansion.toggled.retain(|key| alive.contains(key));
            }
            if !expansion.open_images.is_empty() {
                let images: HashSet<_> = snapshot
                    .processes
                    .iter()
                    .map(|p| rows::image_key(&p.info.image))
                    .collect();
                expansion.open_images.retain(|image| images.contains(image));
            }
        }
        self.snapshot = snapshot;
        self.samples += 1;
        self.perf.note_disks(&self.snapshot);
        self.restore_device();
        self.keep_a_card_shown();
        self.sync_view();
        // 服務、連線、歷程、設定、沒展開的啟動頁不看程序清單，不用每次重排。
        let uses_processes = match self.page {
            Page::Services | Page::Connections | Page::AppHistory | Page::Settings => false,
            Page::Startup => self.startup_open(),
            _ => true,
        };
        if self.visible && uses_processes {
            self.refresh_view(cx);
        }
        if self.visible && self.page == Page::Performance {
            self.load_long(false, cx);
            self.load_events(cx);
        }
        self.sync_shell(cx);
        self.notify_mini(cx);
        if let Some(path) = &self.stats
            && (self.samples == 1 || self.samples.is_multiple_of(5))
        {
            let draws: Vec<String> = self
                .draws
                .borrow()
                .iter()
                .map(|ms| format!("{ms:.2}"))
                .collect();
            let text = format!(
                "samples={} renders={} visible={}\ndraws={}\n",
                self.samples,
                self.renders,
                self.visible,
                draws.join(",")
            );
            if std::fs::write(path, text).is_err() {
                self.stats = None;
            }
        }
    }

    /// 這個視窗現在負責寫紀錄檔（CPU 時間與跨日歷史共用同一個角色）。
    fn is_recorder(&mut self) -> bool {
        // 暫停更新的視窗不記，角色讓給別人；最小化不算。
        !self.relaunching
            && self.settings.speed != UpdateSpeed::Paused
            && self.recorder.as_mut().is_none_or(Recorder::claim)
    }

    fn record_cpu(&mut self, snapshot: &Snapshot, cx: &mut Context<Self>) {
        if self.demo {
            return;
        }
        let recorder = self.is_recorder();
        let (due, warning) = self.cpu.sample(snapshot, recorder);
        if let Some(warning) = warning {
            self.notice = Some(warning.into());
            cx.notify();
        }
        if !due {
            return;
        }
        // 寫檔放背景，畫面不等硬碟。
        let (send, done) = async_channel::bounded(1);
        self.cpu.start_write(move || {
            let _ = send.try_send(());
        });
        cx.spawn(async move |this, cx| {
            if done.recv().await.is_ok() {
                let _ = this.update(cx, |main, cx| {
                    let written = main.cpu.finish_write();
                    main.record_written(written, cx);
                });
            }
        })
        .detach();
    }

    fn record_written(&mut self, written: std::io::Result<()>, cx: &mut Context<Self>) {
        if let Err(error) = written {
            self.notice = Some(t!(app::main::cpu_record_failed(&error.to_string())).into());
            cx.notify();
        }
    }

    pub(super) fn clear_record(&mut self, cx: &mut Context<Self>) {
        let written = self.cpu.clear(now_ms());
        self.record_written(written, cx);
    }

    /// 關視窗、重新開啟之前：等進行中的寫檔、補存，再放掉記錄者角色。
    pub(super) fn hand_over(&mut self) {
        // 存不進去也沒有畫面可以說了；重新開啟被取消的話，秒數還在、之後再存。
        let _ = self.cpu.hand_over();
        self.companion.hand_over();
        if let Some(recorder) = &mut self.recorder {
            recorder.release();
        }
    }

    fn select_pending_service(&mut self, cx: &mut Context<Self>) {
        if self.page != Page::Services {
            return;
        }
        let Some(key) = self.pending_service else {
            return;
        };
        let Some(name) = self.service_of(key) else {
            return;
        };
        self.pending_service = None;
        if let Some(table) = self.table() {
            table.update(cx, |table, cx| table.select(RowKey::Service(name), cx));
        }
    }

    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        let back = visible && !self.visible;
        if self.visible != visible {
            let _ = self.requests.send(Request::Visible(visible));
        }
        self.visible = visible;
        self.sync_view();
        if back {
            self.refresh_view(cx);
        }
    }

    /// 現在看得到（或提醒要用）的溫度與剩餘空間。
    pub fn watch(&self) -> Watch {
        let shown = self.visible && self.page == Page::Performance;
        let (gpus, disks) = if shown {
            self.shown_hardware()
        } else {
            (Vec::new(), false)
        };
        let alerts = &self.settings.alerts;
        Watch {
            gpus,
            disk_space: disks || (alerts.enabled && alerts.disk_free_bytes.is_some()),
            disk_temperature: disks,
            // 蓋住整頁的網路詳細資料底下看不到卡片。
            power: shown && !(self.perf.table && self.perf.summary == Summary::Off),
        }
    }

    fn sync_watch(&mut self) {
        let watch = self.watch();
        if watch != self.sent_watch {
            self.sent_watch = watch.clone();
            let _ = self.requests.send(Request::Watch(watch));
        }
    }

    /// 告訴資料來源現在看的是哪張網卡、哪些讀數。
    fn sync_view(&mut self) {
        self.sync_watch();
        let view = match (self.page, self.perf.device) {
            (Page::Performance, Device::Network(interface_id)) if self.visible => {
                SourceView::Network { interface_id }
            }
            (Page::Performance, _) if self.visible => SourceView::Performance,
            _ => SourceView::Other,
        };
        if view != self.sent_view {
            self.sent_view = view;
            let _ = self.requests.send(Request::View(view));
        }
    }

    /// F5：立刻取一次（暫停中也可以）。
    pub fn refresh_now(&mut self, _: &mut Context<Self>) {
        self.list_revision = self.list_revision.wrapping_add(1);
        let _ = self.requests.send(Request::Refresh(self.list_revision));
    }

    pub fn set_speed(&mut self, speed: UpdateSpeed, cx: &mut Context<Self>) {
        // 一般的速度之間切換，曲線照接。
        let paused = [self.settings.speed, speed].contains(&UpdateSpeed::Paused);
        self.settings.speed = speed;
        let _ = self.requests.send(Request::Speed(speed));
        if paused {
            self.interrupt_curves();
        }
        if speed == UpdateSpeed::Paused {
            // 圖上這段空白要寫「暫停紀錄」。
            self.companion.pause(now_ms());
            self.hand_over();
            // 暫停的時間不算進提醒的持續時間。
            self.interrupt_alerts();
        } else {
            self.companion.resume(now_ms());
        }
        self.reload_long(cx);
        self.save(cx);
    }

    pub fn save(&mut self, cx: &mut Context<Self>) {
        // 提醒、收起的卡片改了，要查的東西可能跟著變。
        self.sync_watch();
        self.security_switch(cx);
        if let Some(store) = &self.store {
            match store.save_changes(&self.saved, &self.settings) {
                Ok(warning) => {
                    self.saved = self.settings.clone();
                    if let Some(warning) = warning {
                        self.notice = Some(warning.into());
                    }
                }
                Err(error) => {
                    self.notice =
                        Some(t!(app::main::settings_save_failed(&error.to_string())).into())
                }
            }
        }
        cx.notify();
    }

    /// 重設：整份蓋成預設值。
    pub(super) fn overwrite_settings(&mut self) {
        if let Some(store) = &self.store {
            match store.save(&self.settings) {
                Ok(()) => self.saved = self.settings.clone(),
                Err(error) => {
                    self.notice =
                        Some(t!(app::main::settings_save_failed(&error.to_string())).into())
                }
            }
        }
    }

    pub fn table(&self) -> Option<Entity<DataTable>> {
        if self.showing_ai_left() {
            return Some(self.ai_table.clone());
        }
        self.tables.get(&self.page).cloned()
    }

    pub fn table_of(&self, page: Page) -> Option<Entity<DataTable>> {
        self.tables.get(&page).cloned()
    }

    pub fn show_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != page && self.cancel_file_query() {
            self.dialog = None;
        }
        self.page = page;
        self.menu = None;
        self.list_revision = self.list_revision.wrapping_add(1);
        let _ = self.requests.send(Request::Show(page, self.list_revision));
        self.sync_view();
        self.refresh_view(cx);
        self.end_capture(cx);
        if page == Page::Performance {
            self.load_long(false, cx);
            self.load_events(cx);
        }
        // 背景可能又存了幾份。
        if matches!(page, Page::Performance | Page::Settings) {
            self.refresh_incidents(cx);
        }
        self.focus_page(window, cx);
    }

    fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.table() {
            Some(table) => {
                let focus = table.read(cx).focus.clone();
                window.focus(&focus, cx);
            }
            None => window.focus(&self.page_focus, cx),
        }
    }

    fn cycle_page(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_some() || self.menu.is_some() {
            return;
        }
        let count = Page::ALL.len() as isize;
        let at = Page::ALL.iter().position(|p| *p == self.page).unwrap_or(0) as isize;
        let page = Page::ALL[(at + step).rem_euclid(count) as usize];
        self.show_page(page, window, cx);
    }

    /// 目前這一頁要的資料。
    pub fn refresh_view(&mut self, cx: &mut Context<Self>) {
        match self.page {
            Page::Processes if self.ai_only => self.refresh_ai_left(cx),
            Page::Processes => {
                let mode = if self.settings.tree_view {
                    Mode::Tree
                } else {
                    Mode::Grouped
                };
                self.refresh_processes(Page::Processes, mode, cx);
            }
            Page::Details => {
                let mode = if self.settings.details_ungrouped {
                    Mode::Flat
                } else {
                    Mode::ByImage
                };
                self.refresh_processes(Page::Details, mode, cx);
            }
            Page::Performance | Page::Settings => {}
            _ => self.refresh_list(cx),
        }
        self.icons.sweep(cx);
        cx.notify();
    }

    fn refresh_processes(&mut self, page: Page, mode: Mode, cx: &mut Context<Self>) {
        let Some(table) = self.table_of(page) else {
            return;
        };
        let details = page == Page::Details;
        let (sort, frozen, frozen_images) = {
            let table = table.read(cx);
            let (id, descending) = table.sort.unwrap_or(("name", false));
            let mut field = Field::from_id(id).unwrap_or(Field::Name);
            if details && field == Field::Name {
                field = Field::Image;
            }
            // 滑鼠停在清單上時照現在的順序。
            let frozen = table.hovered.then(|| {
                table
                    .rows
                    .iter()
                    .enumerate()
                    .filter_map(|(i, row)| match row.key {
                        RowKey::Process(key) => Some((key, i)),
                        _ => None,
                    })
                    .collect::<HashMap<_, _>>()
            });
            // 依檔名合併時，最外層的順序認檔名。
            let frozen_images = (table.hovered && mode == Mode::ByImage).then(|| {
                let image_of: HashMap<ProcessKey, _> = self
                    .snapshot
                    .processes
                    .iter()
                    .map(|p| (p.key, rows::image_key(&p.info.image)))
                    .collect();
                table
                    .rows
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| row.depth == 0)
                    .filter_map(|(i, row)| match &row.key {
                        RowKey::Image(name) => Some((name.clone(), i)),
                        RowKey::Process(key) => image_of.get(key).map(|n| (n.clone(), i)),
                        _ => None,
                    })
                    .collect::<HashMap<_, _>>()
            });
            (Sort { field, descending }, frozen, frozen_images)
        };
        let snapshot = self.snapshot.clone();
        let rows: Rc<Vec<Row>> = Rc::new(rows::build(
            &snapshot.processes,
            &View {
                mode,
                sort,
                query: &self.query,
                expansion: self.search_expansion.as_ref().unwrap_or(&self.expansion),
                frozen: frozen.as_ref().filter(|f| !f.is_empty()),
                frozen_images: frozen_images.as_ref().filter(|f| !f.is_empty()),
                network_percent: !details && self.settings.network_percent,
                pinned: &self.settings.pinned,
            },
        ));
        let metas = columns::metas(&snapshot, &rows, &mut self.icons);
        let summaries = columns::summaries(&snapshot);
        let cells = columns::ProcessCells {
            snapshot,
            rows,
            details,
            flagged: self.flagged(),
            scales: if details {
                columns::ResourceScales::default()
            } else {
                columns::ResourceScales::new(&self.snapshot, &self.settings)
            },
        }
        .into_fn();
        table.update(cx, |table, cx| {
            if !details {
                for column in &mut table.columns {
                    column.summary = summaries
                        .iter()
                        .find(|s| s.0 == column.id)
                        .map(|s| s.1.clone());
                }
            }
            table.set_data(
                metas,
                cells,
                |key| columns::process_row_alive(&self.snapshot, key),
                cx,
            );
        });
    }

    fn table_event(
        &mut self,
        table: &Entity<DataTable>,
        event: &TableEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TableEvent::Sort(id) => {
                let id = *id;
                table.update(cx, |table, cx| {
                    let numeric = table.columns.iter().any(|c| c.id == id && c.numeric);
                    table.sort = Some(match table.sort {
                        Some((current, descending)) if current == id => (id, !descending),
                        _ => (id, numeric),
                    });
                    // 按標題就是要重排。
                    table.hovered = false;
                    cx.notify();
                });
                self.save_table(table, cx);
                self.refresh_view(cx);
            }
            TableEvent::Layout => self.save_table(table, cx),
            TableEvent::Toggle(key) => self.run(Command::Toggle(key.clone()), window, cx),
            TableEvent::Menu(at) => self.row_menu(*at, window, cx),
            TableEvent::HeaderMenu(at, id) => self.header_menu(*at, id, window, cx),
            // 對話框或選單開著時，背後的清單不接指令。
            TableEvent::EndTask if self.dialog.is_some() || self.menu.is_some() => {}
            TableEvent::EndTask => self.run(Command::EndTask, window, cx),
        }
    }

    fn save_table(&mut self, table: &Entity<DataTable>, cx: &mut Context<Self>) {
        let Some(page) = self
            .tables
            .iter()
            .find(|(_, t)| *t == table)
            .map(|(p, _)| *p)
        else {
            return;
        };
        let setting: TableSetting = table.read(cx).setting();
        self.settings.tables.insert(page.id().to_owned(), setting);
        self.save(cx);
    }

    /// 有真的視窗時才呼叫（測試視窗沒有控制代碼）。
    pub fn attach_window(
        &mut self,
        native: isize,
        config: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.native = Some(native);
        if let Some(config) = config {
            tm_win::window::mark(native, config);
            self.config = Some(config.to_owned());
        }
        if self.settings.always_on_top {
            tm_win::window::set_topmost(native, true);
        }
        cx.observe_window_bounds(window, |this, window, cx| this.bounds_changed(window, cx))
            .detach();
    }

    fn bounds_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(native) = self.native else {
            return;
        };
        // AI 在等確認時不藏，不然使用者看不到。
        if self.settings.hide_when_minimized
            && !self.ai_waiting()
            && tm_win::window::hide_if_minimized(native)
        {
            self.hidden = true;
            self.sync_shell(cx);
            return;
        }
        let (bounds, maximized) = match window.window_bounds() {
            WindowBounds::Windowed(b) => (b, false),
            WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => (b, true),
        };
        let place = WindowPlace {
            x: f32::from(bounds.origin.x).round() as i32,
            y: f32::from(bounds.origin.y).round() as i32,
            width: f32::from(bounds.size.width).round() as i32,
            height: f32::from(bounds.size.height).round() as i32,
            maximized,
        };
        // 最小化時的座標在螢幕外，不記。
        if place.x <= -10_000 || place.width < 100 || self.settings.window == Some(place) {
            return;
        }
        self.settings.window = Some(place);
        // 拖曳中會一直進來，停下來才寫檔。
        self.place_generation += 1;
        let generation = self.place_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(600))
                .await;
            let _ = this.update(cx, |main, cx| {
                if main.place_generation == generation {
                    main.save(cx);
                }
            });
        })
        .detach();
    }

    /// 設定頁改了視窗相關的開關。
    pub(super) fn apply_window_settings(&self) {
        if let Some(native) = self.native {
            tm_win::window::set_topmost(native, self.settings.always_on_top);
        }
    }

    /// 選到的程式（依清單順序）。
    pub fn selected(&self, cx: &App) -> Vec<ProcessKey> {
        let Some(table) = self.table() else {
            return Vec::new();
        };
        table
            .read(cx)
            .rows
            .iter()
            .filter(|row| table.read(cx).selection.contains(&row.key))
            .filter_map(|row| match row.key {
                RowKey::Process(key) => Some(key),
                _ => None,
            })
            .collect()
    }

    /// Alt 加字母或數字。數字是左側頁面的順序，0 是設定。
    fn access_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let pressed = &event.keystroke;
        if !pressed.modifiers.alt
            || pressed.modifiers.control
            || self.menu.is_some()
            || self.dialog.is_some()
            || self.sheet.open.is_some()
        {
            return;
        }
        if let Ok(number) = pressed.key.parse::<usize>() {
            let page = match number {
                0 => Some(Page::Settings),
                n => Page::ALL
                    .iter()
                    .copied()
                    .filter(|p| *p != Page::Settings)
                    .nth(n - 1),
            };
            if let Some(page) = page {
                self.show_page(page, window, cx);
                cx.stop_propagation();
            }
            return;
        }
        let processes = matches!(self.page, Page::Processes | Page::Details);
        let button = |id: &str| self.button_command(id, cx);
        let command = match pressed.key.as_str() {
            "e" if processes => button("end-task"),
            "r" if processes => button("restart"),
            "m" if self.page == Page::Processes => button("efficiency"),
            "n" => button("run-new"),
            "o" if self.page == Page::AppHistory => button("open-app"),
            "o" => button("reveal").or_else(|| button("open-services")),
            "l" => button("search-online"),
            "i" => button("properties"),
            "f" => {
                let focus = self.search.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
                None
            }
            "w" if processes || self.page == Page::Connections => Some(Command::PickFile),
            "v" if processes => {
                let at = point(window.viewport_size().width - px(200.), px(96.));
                let items = self.view_items();
                self.open_menu(at, items, window, cx);
                None
            }
            _ => return,
        };
        cx.stop_propagation();
        if let Some(command) = command {
            self.run(command, window, cx);
        }
    }

    /// 「檢視」按鈕的選單。
    pub(super) fn view_items(&self) -> Vec<Item<Command>> {
        let (all_open, all_closed) = (
            Item::new(t!(app::main::expand_all), Command::ExpandAll(true)),
            Item::new(t!(app::main::collapse_all), Command::ExpandAll(false)),
        );
        if self.page == Page::Details {
            let grouped = !self.settings.details_ungrouped;
            vec![
                Item::new(t!(app::main::group_by_image), Command::GroupByImage).checked(grouped),
                Item::Separator,
                all_open.enabled(grouped),
                all_closed.enabled(grouped),
                Item::Separator,
                Item::new(POWER_ITEM, Command::PowerRequests),
            ]
        } else if self.ai_only {
            vec![Item::new(t!(app::ai_left::view), Command::AiLeft(false)).checked(true)]
        } else {
            let tree = self.settings.tree_view;
            vec![
                Item::new(t!(app::main::group_by_type), Command::GroupByType).checked(!tree),
                Item::new(t!(app::main::tree_view), Command::TreeView).checked(tree),
                Item::new(t!(app::ai_left::view), Command::AiLeft(true)),
                Item::Separator,
                all_open,
                all_closed,
                Item::Separator,
                Item::new(POWER_ITEM, Command::PowerRequests),
            ]
        }
    }

    pub fn open_menu(
        &mut self,
        at: Point<Pixels>,
        items: Vec<Item<Command>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = Some(Menu {
            at,
            items,
            scroll: ScrollHandle::new(),
        });
        window.focus(&self.overlay_focus, cx);
        cx.notify();
    }

    fn header_menu(
        &mut self,
        at: Point<Pixels>,
        id: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(table) = self.table() else {
            return;
        };
        let columns: Vec<Column> = table.read(cx).columns.clone();
        let first = columns[0].id == id;
        let mut items = vec![
            Item::new(t!(app::main::move_left), Command::ShiftColumn(id, -1)).enabled(!first),
            Item::new(t!(app::main::move_right), Command::ShiftColumn(id, 1)).enabled(!first),
            Item::Separator,
        ];
        if self.page == Page::Details {
            items.insert(
                2,
                Item::new(t!(app::main::hide_column), Command::Column(id)).enabled(!first),
            );
        }
        if matches!(self.page, Page::Processes | Page::Users)
            && let Some((field, percent)) = match id {
                "memory" => Some((Field::Memory, self.settings.memory_percent)),
                "disk" => Some((Field::Disk, self.settings.disk_percent)),
                "network" => Some((Field::Network, self.settings.network_percent)),
                _ => None,
            }
        {
            items.extend([
                Item::new(
                    t!(app::main::percent),
                    Command::ResourcePercent(field, true),
                )
                .checked(percent),
                Item::new(
                    t!(app::main::values),
                    Command::ResourcePercent(field, false),
                )
                .checked(!percent),
                Item::Separator,
            ]);
        }
        items.extend(
            columns
                .iter()
                .skip(1)
                .map(|c| Item::new(c.title.clone(), Command::Column(c.id)).checked(c.visible)),
        );
        self.open_menu(at, items, window, cx);
    }

    fn cancel_file_query(&mut self) -> bool {
        let pending = self.pending_file_query.take().is_some();
        if pending {
            let _ = self.requests.send(Request::CancelFileUsers);
        }
        pending
    }

    pub fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // AI 的確認框：關掉就是不同意。
        if self.ai_unarmed() {
            return;
        }
        if matches!(&self.dialog, Some(d) if matches!(d.command, Command::AiAnswer(_))) {
            self.answer_ai(false);
        }
        // 整理頁、存證頁在最底下：上面沒有對話框與選單時才是關它。
        if self.dialog.is_none() && self.menu.is_none() {
            self.sheet.open = None;
        }
        let loosen = matches!(&self.dialog, Some(d) if matches!(d.command, Command::AiLoosen));
        self.close_overlay_now(window, cx);
        if loosen {
            self.answer_loosen(false, window, cx);
        }
    }

    /// 不回答任何事，只把對話框與選單收掉。
    fn close_overlay_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_some() || self.menu.is_some() {
            self.overlay_closed();
        }
        self.cancel_file_query();
        // 關掉傾印進度框就是取消。
        if let Some(dialogs::Form::Dump { cancel, .. }) =
            self.dialog.as_ref().and_then(|d| d.form.as_ref())
        {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.menu = None;
        self.dialog = None;
        self.focus_page(window, cx);
        cx.notify();
    }

    fn ask(&mut self, dialog: Dialog, window: &mut Window, cx: &mut Context<Self>) {
        self.set_aside_ai();
        // 正在等快捷鍵時跳出對話框：按鍵要交回給對話框。
        self.capture = None;
        self.dialog = Some(dialog);
        window.focus(&self.overlay_focus, cx);
        cx.notify();
    }

    fn confirm_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.dialog {
            Some(dialog) if !dialog.default_cancel && !dialog.ok.is_empty() => {
                let command = dialog.command.clone();
                self.run(command, window, cx);
            }
            _ => self.close_overlay(window, cx),
        }
    }

    pub fn run(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        match command {
            Command::AiAnswer(_) | Command::AiLoosen if self.ai_unarmed() => return,
            Command::AiAnswer(_) | Command::AiLoosen => {}
            _ => self.set_aside_ai(),
        }
        if self.dialog.is_some() || self.menu.is_some() {
            self.overlay_closed();
        }
        self.cancel_file_query();
        self.menu = None;
        let form = self.dialog.take().and_then(|d| d.form);
        self.focus_page(window, cx);
        cx.notify();
        match command {
            Command::EndTask if self.showing_ai_left() => self.end_ai_left(window, cx),
            Command::EndTask => self.end_task(window, cx),
            Command::AiLeft(on) => self.set_ai_left(on, window, cx),
            Command::KeepAiLeft => self.keep_ai_left(cx),
            Command::EndLeft(actions) => self.end_left(actions, window, cx),
            Command::EndTree => {
                let roots = self.targets(cx);
                self.end_tree(roots, window, cx);
            }
            Command::EndTrees(roots) => self.end_tree(roots, window, cx),
            Command::Efficiency => self.toggle_efficiency(window, cx),
            Command::Do(actions) => self.perform(actions, window, cx),
            Command::Request(actions) => self.request(actions, window, cx),
            Command::RunNew => self.run_new_dialog(window, cx),
            Command::PriorityMenu(key) => {
                let items = self.priority_items(key);
                self.open_menu(self.menu_at, items, window, cx);
            }
            Command::Affinity(key) => self.affinity_dialog(key, window, cx),
            Command::CopyMenu => {
                let items = self.copy_items(cx);
                self.open_menu(self.menu_at, items, window, cx);
            }
            Command::CopyText(text) => self.put_on_clipboard(&text, false, cx),
            Command::CopyCommandLine(text) => self.put_on_clipboard(&text, true, cx),
            Command::ShowCommandLine(text) => {
                let mut dialog = Dialog::new(
                    t!(app::main::full_command_line),
                    text.clone(),
                    t!(app::main::copy),
                    Command::CopyCommandLine(text),
                );
                dialog.cancel = t!(app::main::close);
                self.ask(dialog, window, cx);
            }
            Command::WaitChain(key) => self.wait_chain_dialog(key, window, cx),
            Command::Origin(key) => self.origin_dialog(key, window, cx),
            Command::BackgroundEfficiency(path) => self.toggle_background_efficiency(path, cx),
            Command::ServiceEvents(name, display) => {
                self.service_events_dialog(name, display, window, cx);
            }
            Command::PowerRequests => self.power_dialog(window, cx),
            Command::Dump(key) => self.dump_process(key, window, cx),
            Command::GoToServices(key) => self.show_services(key, window, cx),
            Command::ServiceDetails(key) => self.show_service_details(key, window, cx),
            Command::SendMessage(session, user) => self.message_dialog(session, user, window, cx),
            Command::Connect(session, user) => self.connect_dialog(session, user, window, cx),
            Command::Submit => {
                if let Some(form) = form {
                    self.submit(form, window, cx);
                }
            }
            Command::Export => self.export(window, cx),
            Command::Toggle(RowKey::Group(category)) => {
                let collapsed = &mut self.current_expansion().collapsed_groups;
                if !collapsed.remove(&category) {
                    collapsed.insert(category);
                }
                self.refresh_view(cx);
            }
            Command::Toggle(RowKey::Process(key)) => {
                let toggled = &mut self.current_expansion().toggled;
                if !toggled.remove(&key) {
                    toggled.insert(key);
                }
                self.refresh_view(cx);
            }
            Command::Toggle(RowKey::Image(name)) if self.page == Page::LocalAi => {
                if self.query.is_empty() {
                    self.toggle_ai(name);
                    self.refresh_view(cx);
                }
            }
            Command::Toggle(RowKey::Image(name)) => {
                let open = &mut self.current_expansion().open_images;
                if !open.remove(&name) {
                    open.insert(name);
                }
                self.refresh_view(cx);
            }
            Command::Toggle(RowKey::User(session, name)) => {
                if self.query.is_empty() {
                    self.toggle_user(session, name);
                    self.refresh_view(cx);
                }
            }
            Command::Toggle(RowKey::HistoryGroup(name)) => {
                if self.query.is_empty() {
                    self.toggle_history(name);
                    self.refresh_view(cx);
                }
            }
            Command::Toggle(RowKey::Startup(source, name)) => {
                self.toggle_startup(source, name);
                self.refresh_view(cx);
            }
            Command::Toggle(_) => {}
            Command::ExpandAll(open) if self.page == Page::Details => {
                self.current_expansion().open_images = if open {
                    self.snapshot
                        .processes
                        .iter()
                        .map(|p| rows::image_key(&p.info.image))
                        .collect()
                } else {
                    Default::default()
                };
                self.refresh_view(cx);
            }
            Command::ExpandAll(open) => {
                Self::reset_expansion(self.current_expansion());
                // 分組模式的 toggled 代表展開，樹狀模式代表摺疊。
                if open != self.settings.tree_view {
                    self.current_expansion().toggled =
                        self.snapshot.processes.iter().map(|p| p.key).collect();
                }
                if !open && !self.settings.tree_view {
                    self.current_expansion().collapsed_groups = Category::ALL.into();
                }
                self.refresh_view(cx);
            }
            Command::GroupByType | Command::TreeView => {
                self.settings.tree_view = matches!(command, Command::TreeView);
                Self::reset_expansion(&mut self.expansion);
                if let Some(expansion) = &mut self.search_expansion {
                    Self::reset_expansion(expansion);
                }
                self.save(cx);
                self.refresh_view(cx);
            }
            Command::GroupByImage => {
                self.settings.details_ungrouped = !self.settings.details_ungrouped;
                self.save(cx);
                self.refresh_view(cx);
            }
            Command::ResourcePercent(field, percent) => {
                match field {
                    Field::Memory => self.settings.memory_percent = percent,
                    Field::Disk => self.settings.disk_percent = percent,
                    Field::Network => self.settings.network_percent = percent,
                    _ => return,
                }
                self.save(cx);
                self.refresh_view(cx);
            }
            Command::GoToDetails(key) => self.show_details(key, window, cx),
            Command::ShowProcess(key) => self.show_process(key, window, cx),
            Command::ShowCurve(key) => self.show_curve(key, cx),
            Command::ResetSettings => self.reset_settings(window, cx),
            Command::Language(choice) => self.choose_language(choice, window, cx),
            Command::Column(id) => {
                if let Some(table) = self.table() {
                    table.update(cx, |table, cx| table.toggle_column(id, cx));
                }
            }
            Command::ShiftColumn(id, step) => {
                if let Some(table) = self.table() {
                    table.update(cx, |table, cx| table.shift_column(id, step, cx));
                }
            }
            Command::Graphs => {
                self.settings.hide_graphs = !self.settings.hide_graphs;
                self.save(cx);
            }
            Command::Summary(view) => self.set_summary(view, cx),
            Command::MiniOpen => self.open_mini(MiniKind::Panel, cx),
            Command::MiniClose => {
                if self.mini_kind == Some(MiniKind::Graph) {
                    self.set_summary(Summary::Off, cx);
                } else {
                    self.close_mini(cx);
                }
            }
            Command::MiniPin => self.toggle_mini_pin(cx),
            Command::MiniItem(id) => self.toggle_mini_item(id, cx),
            Command::MiniExtra(id) => self.toggle_mini_extra(id, cx),
            Command::OpenMain => self.show_main(true, cx),
            Command::NetworkDetails => {
                self.perf.table = !self.perf.table;
                // 卡片蓋掉了（或回來了）：要查的東西跟著變。
                self.sync_view();
            }
            Command::CopyPerformance => {
                self.put_on_clipboard(&self.performance_text(), false, cx);
            }
            Command::Device(device) => self.choose_device(device, cx),
            Command::HideDevice(device) => self.hide_device(device, cx),
            Command::MoveDevice(device, step) => self.move_device(device, step, cx),
            Command::ShowHiddenDevices => {
                self.settings.hidden_devices.clear();
                self.save(cx);
            }
            Command::Logical(on) => {
                self.perf.logical = on;
                self.perf.numa = false;
                self.perf.hover = None;
                self.settings.cpu_graph = if on {
                    CpuGraph::Logical
                } else {
                    CpuGraph::Overall
                };
                self.save(cx);
            }
            Command::Numa => {
                self.perf.logical = false;
                self.perf.numa = true;
                self.perf.hover = None;
                self.settings.cpu_graph = CpuGraph::Numa;
                self.save(cx);
            }
            Command::Engine(npu, name) => {
                let chosen = if npu {
                    &mut self.settings.npu_engine
                } else {
                    &mut self.settings.gpu_engine
                };
                *chosen = Some(name.to_string());
                self.perf.hover = None;
                self.save(cx);
            }
            Command::SingleEngine(npu, single) => {
                if npu {
                    self.settings.npu_single_engine = single;
                } else {
                    self.settings.gpu_single_engine = single;
                }
                self.perf.hover = None;
                self.save(cx);
            }
            Command::KernelTime => {
                self.perf.kernel = !self.perf.kernel;
                cx.notify();
            }
            Command::PickFile => self.pick_file(window, cx),
            Command::FileUsers(path) => {
                self.file_query_id += 1;
                let id = self.file_query_id;
                if self
                    .requests
                    .send(Request::FileUsers(id, path.clone()))
                    .is_ok()
                {
                    self.pending_file_query = Some(id);
                    self.ask(
                        Dialog::new(
                            t!(app::main::file_users_title),
                            t!(app::main::file_reading(&path)),
                            t!(app::main::close),
                            Command::Close,
                        ),
                        window,
                        cx,
                    );
                }
            }
            Command::AiAnswer(_) => {
                self.answer_ai(true);
                self.pump_ai(window, cx);
            }
            Command::AiLoosen => self.answer_loosen(true, window, cx),
            Command::Close => {}
            Command::ClearIncidents => self.clear_incidents(cx),
            Command::Later => {}
        }
    }

    fn pick_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t!(app::main::query).into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(path) = paths.first()
            {
                let path = path.display().to_string();
                let _ = this.update_in(cx, |main, window, cx| {
                    main.run(Command::FileUsers(path), window, cx);
                });
            }
        })
        .detach();
    }

    /// 目前清單上看得到的欄與列存成 CSV。
    fn export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(table) = self.table() else {
            return;
        };
        let (header, rows) = table.read(cx).export();
        self.save_csv(self.page.label(), header, rows, window, cx);
    }

    /// 問要存哪裡，寫成 CSV。
    fn save_csv(
        &mut self,
        name: &str,
        header: Vec<String>,
        rows: Vec<Vec<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let folder = std::env::var_os("USERPROFILE")
            .map(|p| PathBuf::from(p).join("Documents"))
            .unwrap_or_default();
        let picked = cx.prompt_for_new_path(&folder, Some(&format!("{name}.csv")));
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(path))) = picked.await {
                let path = path.display().to_string();
                let _ = this.update_in(cx, |main, window, cx| {
                    let action = Action::ExportCsv { path, header, rows };
                    main.perform(vec![action], window, cx);
                });
            }
        })
        .detach();
    }

    fn current_expansion(&mut self) -> &mut Expansion {
        self.search_expansion
            .as_mut()
            .unwrap_or(&mut self.expansion)
    }

    fn update_query(&mut self, query: Query) {
        if query.is_empty() {
            self.search_expansion = None;
        } else if self.query.is_empty() {
            self.search_expansion = Some(self.expansion.clone());
        }
        self.query = query;
    }

    /// 處理程序頁的展開狀態歸零；詳細資料的合成列不受影響。
    fn reset_expansion(expansion: &mut Expansion) {
        expansion.collapsed_groups.clear();
        expansion.toggled.clear();
    }

    /// 子孫（`same_image`：只算同一個應用的子程序）。子的排前面。
    fn descendants(&self, root: ProcessKey, same_image: bool) -> Vec<ProcessKey> {
        let processes = &self.snapshot.processes;
        let parents = rows::parents(processes);
        let Some(root) = processes.iter().position(|p| p.key == root) else {
            return Vec::new();
        };
        let mut found = vec![root];
        let mut next = 0;
        while next < found.len() {
            let at = found[next];
            found.extend((0..processes.len()).filter(|&i| {
                parents[i] == Some(at)
                    && (!same_image || processes[i].info.image == processes[root].info.image)
            }));
            next += 1;
        }
        found
            .iter()
            .skip(1)
            .rev()
            .map(|&i| processes[i].key)
            .collect()
    }

    pub fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.update_query(Query::default());
        self.refresh_view(cx);
    }

    pub fn set_search(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
        self.update_query(Query::new(text));
        self.refresh_view(cx);
    }
}

/// 一張表的欄位與預設排序。
type TableSpec = (Vec<Column>, Option<(&'static str, bool)>);

fn table_columns(page: Page) -> Option<TableSpec> {
    Some(match page {
        Page::Processes => (columns::process_columns(), Some(("name", false))),
        Page::Details => (columns::detail_columns(), Some(("image", false))),
        Page::Performance | Page::Settings => return None,
        _ => (lists::columns(page), None),
    })
}

impl Render for Main {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders += 1;
        let timer = self.stats.is_some().then(|| {
            let (start, draws) = (std::time::Instant::now(), self.draws.clone());
            // 放在最後的子元件，輪到它畫時整個畫面已經畫完。
            canvas(
                |_, _, _| {},
                move |_, _, _, _| {
                    draws
                        .borrow_mut()
                        .push(start.elapsed().as_secs_f32() * 1000.);
                },
            )
            .absolute()
            .size_0()
        });
        let colors = theme::palette(cx);
        let content = match self.page {
            Page::Performance if self.samples == 0 => self
                .data_status_view(lists::DataStatus::Loading, colors)
                .into_any_element(),
            Page::Performance => self.performance_page(colors, window, cx),
            Page::Settings => self.settings_page(colors, cx),
            _ => self.table_page(colors, window, cx),
        };
        let overlay = if let Some(dialog) = &self.dialog {
            Some(
                div()
                    .id("dialog-backdrop")
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(black().opacity(0.4))
                    .child(self.dialog_card(dialog, colors, cx)),
            )
        } else {
            self.menu.as_ref().map(|menu| {
                let list = popup::menu(
                    menu.at,
                    &menu.items,
                    &menu.scroll,
                    colors,
                    window,
                    cx,
                    |main, command, window, cx| main.run(command, window, cx),
                );
                div()
                    .id("menu-backdrop")
                    .on_any_mouse_down(cx.listener(|m, _, w, cx| m.close_overlay(w, cx)))
                    .child(list)
            })
        };
        // 對話框與選單蓋在整理頁、存證頁上面。
        let sheet = match overlay {
            Some(_) => None,
            None => self
                .sheet_view(colors, cx)
                .map(|view| view.id("dialog-backdrop")),
        };
        let modal = self.dialog.is_some() || sheet.is_some();
        let overlay = overlay.or(sheet);
        let overlay = overlay.map(|this| {
            let this = this
                .key_context(OVERLAY)
                .absolute()
                .inset_0()
                .occlude()
                // 還沒解鎖的 AI 確認框：按下去不算，按鈕也拿不到焦點。
                .capture_any_mouse_down(cx.listener(|m, _, window, cx| {
                    if m.ai_unarmed() {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                }))
                .on_action(cx.listener(|m, _: &DismissOverlay, w, cx| m.close_overlay(w, cx)))
                .on_action(cx.listener(|m, _: &ConfirmOverlay, w, cx| {
                    if m.button_focused(w, cx) {
                        // 交給那顆按鈕自己處理。
                        cx.propagate();
                    } else {
                        m.confirm_overlay(w, cx);
                    }
                }))
                .test_support();
            if modal {
                // Tab 只在對話框裡繞。
                this.focus_trap("dialog-backdrop", &self.overlay_focus)
                    .into_any_element()
            } else {
                this.track_focus(&self.overlay_focus).into_any_element()
            }
        });
        div()
            .id("root")
            .key_context(APP)
            .track_focus(&self.page_focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .font_family(UI_FONT)
            .text_size(px(TEXT))
            .line_height(px(18.))
            .bg(colors.window)
            .text_color(colors.text)
            .on_action(cx.listener(|m, _: &FocusSearch, w, cx| {
                if m.dialog.is_some() || m.menu.is_some() {
                    return;
                }
                let focus = m.search.read(cx).focus_handle(cx);
                w.focus(&focus, cx);
            }))
            .on_action(cx.listener(|m, _: &NextPage, w, cx| m.cycle_page(1, w, cx)))
            .on_action(cx.listener(|m, _: &PreviousPage, w, cx| m.cycle_page(-1, w, cx)))
            .on_action(cx.listener(|m, _: &RefreshNow, _, cx| m.refresh_now(cx)))
            .on_action(cx.listener(|m, _: &OpenManual, w, cx| m.open_manual(false, w, cx)))
            .on_action(cx.listener(|m, _: &CopyPage, w, cx| {
                if m.dialog.is_some() || m.menu.is_some() {
                    return;
                }
                if m.copy_search(w, cx) {
                } else if m.page == Page::Performance {
                    m.run(Command::CopyPerformance, w, cx);
                } else {
                    m.copy_rows(cx);
                }
            }))
            .on_modifiers_changed(cx.listener(|m, event: &ModifiersChangedEvent, _, cx| {
                m.set_frozen(event.modifiers.control, cx);
                if m.alt != event.modifiers.alt {
                    m.alt = event.modifiers.alt;
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(|m, event: &KeyDownEvent, w, cx| m.access_key(event, w, cx)))
            .child(self.title_bar(colors, window, cx))
            .children(self.low_memory.then(|| self.low_memory_view(colors, cx)))
            .when(!self.low_memory, |this| {
                this.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .child(self.navigation(colors, window, cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .min_h_0()
                                .mr(px(theme::CARD_GAP))
                                .mb(px(theme::CARD_GAP))
                                .flex()
                                .flex_col()
                                .bg(colors.surface)
                                .border_1()
                                .border_color(colors.border)
                                .rounded(px(theme::CARD_RADIUS))
                                .overflow_hidden()
                                .relative()
                                .children(self.notice_bar(colors, cx))
                                .children(self.security_bar(colors, cx))
                                .children(self.message_bars(colors, cx))
                                .child(content)
                                .children(self.frozen.then(|| {
                                    div()
                                        .id("frozen")
                                        .test_support()
                                        .absolute()
                                        .right(px(14.))
                                        .bottom(px(12.))
                                        .px(px(10.))
                                        .py(px(4.))
                                        .rounded(px(theme::ITEM_RADIUS))
                                        .border_1()
                                        .border_color(colors.warning)
                                        .bg(colors.menu)
                                        .shadow_md()
                                        .text_size(px(theme::SMALL))
                                        .child(t!(app::main::frozen))
                                })),
                        ),
                )
            })
            .children(overlay)
            .children(timer)
    }
}
