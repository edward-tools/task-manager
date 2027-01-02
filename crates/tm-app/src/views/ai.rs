//! 「AI 連線」在畫面上的部分：開關、狀態、「AI 要求」提醒與確認框。

use std::collections::VecDeque;
use std::time::{Duration, Instant};
use tm_core::i18n::{self, Lang};
use tm_core::t;

use gpui_kit::TestSupportExt as _;
use gpui_kit::component::Disableable as _;
use gpui_kit::*;
use tm_ai::service::{ActionState, Event};
use tm_core::action::Action;
use tm_core::settings::Settings;

use super::sampler::Request;
use super::settings::{card, heading};
use super::{Command, Dialog, Main, Notified};
use crate::companion::AiState;
use crate::theme::{self, Palette};
use crate::ui::popup;

/// 使用者剛看到確認框的這段時間按什麼都不算：他可能正要按別的東西。
const ARM: Duration = Duration::from_millis(800);
/// 一個對話框或選單關掉之後，隔這麼久才跳下一個 AI 確認框。
const GAP: Duration = Duration::from_millis(1000);
const TICK: Duration = Duration::from_millis(250);
/// 提醒列最多留幾件。
const NOTES: usize = 3;
/// 說明檔在程式資料夾裡的位置。
const GUIDE: [&str; 2] = ["agent", "安裝到AI工具.md"];
/// 英文版的檔名；安裝包裡還沒有這個檔時用上面那一份。
const GUIDE_EN: &str = "install-for-ai-tools.md";

/// 這個語言該指哪一份說明。
fn guide_name(program_dir: &std::path::Path, lang: Lang) -> &'static str {
    if lang == Lang::En && program_dir.join(GUIDE[0]).join(GUIDE_EN).is_file() {
        GUIDE_EN
    } else {
        GUIDE[1]
    }
}

/// 設定檔裡比這個視窗寬的 AI 設定：true 表示那一項要放寬。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Looser {
    connection: bool,
    ask_first: bool,
    processes: bool,
    services: bool,
    startup: bool,
    commands: bool,
}

impl Looser {
    fn between(now: &Settings, found: &Settings) -> Self {
        Self {
            connection: !now.ai_connection && found.ai_connection,
            ask_first: now.ai_ask_first && !found.ai_ask_first,
            processes: now.ai_block_processes && !found.ai_block_processes,
            services: now.ai_block_services && !found.ai_block_services,
            startup: now.ai_block_startup && !found.ai_block_startup,
            commands: now.ai_hide_commands && !found.ai_hide_commands,
        }
    }

    fn and(self, other: Self) -> Self {
        Self {
            connection: self.connection && other.connection,
            ask_first: self.ask_first && other.ask_first,
            processes: self.processes && other.processes,
            services: self.services && other.services,
            startup: self.startup && other.startup,
            commands: self.commands && other.commands,
        }
    }

    fn any(self) -> bool {
        self != Self::default()
    }

    /// 這幾項的值從 `from` 抄到 `to`。
    fn copy(self, from: &Settings, to: &mut Settings) {
        macro_rules! copy {
            ($($flag:ident $field:ident),*) => {
                $(if self.$flag {
                    to.$field = from.$field;
                })*
            };
        }
        copy!(
            connection ai_connection,
            ask_first ai_ask_first,
            processes ai_block_processes,
            services ai_block_services,
            startup ai_block_startup,
            commands ai_hide_commands
        );
    }

    /// 確認框裡一項一行。
    fn lines(self) -> String {
        [
            (
                self.connection,
                t!(app::ai::turn_on(t!(app::ai::allow_title))),
            ),
            (
                self.ask_first,
                t!(app::ai::turn_off(t!(app::ai::ask_title))),
            ),
            (
                self.processes,
                t!(app::ai::turn_on(t!(win::ai::allow_processes))),
            ),
            (
                self.services,
                t!(app::ai::turn_on(t!(win::ai::allow_services))),
            ),
            (
                self.startup,
                t!(app::ai::turn_on(t!(win::ai::allow_startup))),
            ),
            (
                self.commands,
                t!(app::ai::turn_on(t!(win::ai::show_commands))),
            ),
        ]
        .into_iter()
        .filter_map(|(on, line)| on.then_some(line))
        .collect::<Vec<_>>()
        .join("\n")
    }
}

struct Confirm {
    job: u64,
    what: String,
    body: String,
    ok: &'static str,
}

#[derive(Default)]
pub(super) struct AiUi {
    /// 還沒跳出來的確認。
    pending: VecDeque<Confirm>,
    /// 畫面上那個（或剛被別的對話框擠掉前）的確認。
    shown: Option<Confirm>,
    /// 使用者從什麼時候起看得到它（視窗可見而且在前景）；看不到是 `None`。
    seen_at: Option<Instant>,
    quiet_until: Option<Instant>,
    /// (工作編號, 要求, 結果)；結果的字在畫的時候照目前語言組。
    notes: Vec<Note>,
    unfinished: bool,
    ticking: bool,
    /// 上次看到「AI 連線」是開著的。
    wanted: bool,
    /// 別人改設定檔要放寬、使用者還沒回答的。
    loosen: Option<Looser>,
    /// 使用者按了不套用、但寫不回設定檔的：同一組不再問。
    declined: Looser,
}

fn state_text(state: &ActionState) -> String {
    match state {
        ActionState::Waiting => t!(app::ai::waiting_uac).to_owned(),
        ActionState::Done => t!(app::ai::done).to_owned(),
        ActionState::Failed(why) => t!(app::ai::not_done(why)),
    }
}

/// 提醒列的一列。
struct Note {
    job: Option<u64>,
    /// 沒有工作編號時用的識別（見 `Event::Action`）。
    request: String,
    what: String,
    state: ActionState,
}

/// 這個對話框是 AI 的確認框（要求或放寬權限）：有防誤按，關掉就是不同意。
fn is_ai_dialog(dialog: Option<&Dialog>) -> bool {
    dialog.is_some_and(|d| matches!(d.command, Command::AiAnswer(_) | Command::AiLoosen))
}

/// 提醒列加一件。同一件事照工作編號（沒有編號照要求的內容）換掉舊的那一列：
/// 照字比會把同名的不同東西當成一件，中途換語言字也對不起來。
fn add_note(notes: &mut Vec<Note>, new: Note) {
    notes.retain(|old| old.job != new.job || (new.job.is_none() && old.request != new.request));
    notes.push(new);
}

/// 這個對話框是不是 AI 要求的確認框。
fn confirm_job(dialog: Option<&Dialog>) -> Option<u64> {
    match dialog?.command {
        Command::AiAnswer(job) => Some(job),
        _ => None,
    }
}

impl Main {
    /// 還有 AI 的要求在等使用者。
    pub(super) fn ai_waiting(&self) -> bool {
        !self.ai.pending.is_empty()
            || self.ai.loosen.is_some()
            || is_ai_dialog(self.dialog.as_ref())
    }

    /// AI 確認框開著、但使用者還沒看夠久：按鍵與點擊都不收（按鍵在 `Main::new`、滑鼠在覆蓋層攔）。
    pub(super) fn ai_unarmed(&self) -> bool {
        is_ai_dialog(self.dialog.as_ref()) && self.ai.seen_at.is_none_or(|at| at.elapsed() < ARM)
    }

    /// 確認框跳出來、或視窗剛回到使用者眼前：重新起算，焦點放回對話框本身。
    pub(super) fn restart_arming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !is_ai_dialog(self.dialog.as_ref()) {
            return;
        }
        let seen = window.is_window_active() && self.visible && !self.hidden;
        self.ai.seen_at = seen.then(Instant::now);
        window.focus(&self.overlay_focus, cx);
    }

    /// 使用者對目前的確認框表示了意見。
    pub(super) fn answer_ai(&mut self, allow: bool) {
        if let Some(confirm) = self.ai.shown.take() {
            self.companion.answer(confirm.job, allow);
        }
    }

    /// 使用者回答了放寬權限的確認框。
    pub(super) fn answer_loosen(
        &mut self,
        apply: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(asked) = self.ai.loosen.take() else {
            return;
        };
        let Some(store) = &self.store else {
            return;
        };
        let found = store.peek();
        if apply {
            // 只套用問過的、而且檔案裡現在還是那樣的。
            let Some(found) = found else {
                return;
            };
            let take = asked.and(Looser::between(&self.settings, &found));
            take.copy(&found, &mut self.settings);
            take.copy(&found, &mut self.saved);
            self.companion.set_ask_first(self.settings.ai_ask_first);
            self.companion.set_allow(self.settings.ai_allow());
            self.pump_ai(window, cx);
        } else {
            // 把目前較嚴的值寫回去。
            let mut base = self.saved.clone();
            asked.copy(&found.unwrap_or_default(), &mut base);
            if let Err(error) = store.save_changes(&base, &self.saved) {
                self.ai.declined = asked;
                self.notice = Some(t!(app::main::settings_save_failed(&error.to_string())).into());
            }
        }
        cx.notify();
    }

    /// 設定檔要放寬的項目變了：收掉舊的問題，有新的就問。
    fn follow_looser(&mut self, looser: Looser, window: &mut Window, cx: &mut Context<Self>) {
        if looser != self.ai.declined {
            self.ai.declined = Looser::default();
        }
        let ask = (looser.any() && looser != self.ai.declined).then_some(looser);
        if ask == self.ai.loosen {
            return;
        }
        if matches!(&self.dialog, Some(d) if matches!(d.command, Command::AiLoosen)) {
            self.close_overlay_now(window, cx);
        }
        self.ai.loosen = ask;
        if ask.is_some() {
            self.attention(
                true,
                t!(app::ai::loosen_title),
                t!(app::ai::loosen_toast),
                cx,
            );
        }
    }

    /// 別的對話框要蓋上來：AI 的確認放回隊伍最前面，之後再問。
    pub(super) fn set_aside_ai(&mut self) {
        // 放寬的問題還記著，對話框空下來會再跳。
        if matches!(&self.dialog, Some(d) if matches!(d.command, Command::AiLoosen)) {
            self.dialog = None;
        }
        if confirm_job(self.dialog.as_ref()).is_some() {
            self.dialog = None;
            if let Some(confirm) = self.ai.shown.take() {
                self.ai.pending.push_front(confirm);
            }
        }
    }

    pub(super) fn overlay_closed(&mut self) {
        self.ai.quiet_until = Some(Instant::now() + GAP);
    }

    /// 收 AI 服務的事、更新提醒列、輪到了就跳下一個確認框。
    pub(super) fn pump_ai(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 舊管道收完、另一個視窗讓位時在這裡接上。
        self.sync_ai(cx);
        self.ai.unfinished = self.companion.poll();
        for event in self.companion.take_events() {
            match event {
                Event::Confirm {
                    job,
                    what,
                    title,
                    body,
                    confirm,
                    asks,
                } => {
                    let asked = what.clone();
                    // 問句本來就是標題的（「先問我」那種），內文不重複一次。
                    let body = if asks {
                        body
                    } else {
                        format!("{title}\n\n{body}")
                    };
                    // 先排進隊伍：圖示與「不藏視窗」都看有沒有在等確認。
                    self.ai.pending.push_back(Confirm {
                        job,
                        what,
                        body,
                        ok: confirm,
                    });
                    self.attention(true, t!(app::ai::needs_confirm), &asked, cx);
                }
                Event::Action {
                    job,
                    request,
                    what,
                    state,
                } => {
                    let note = Note {
                        job,
                        request,
                        what,
                        state,
                    };
                    self.ai_action(note, window, cx)
                }
                Event::Done(_) => {
                    let revision = self.bump_revision();
                    let _ = self.requests.send(Request::Refresh(revision));
                }
                Event::Log { .. } => {}
            }
        }
        if !self.companion.serving_ai() {
            self.drop_ai(window, cx);
        }
        self.show_next_confirm(window, cx);
        self.sync_shell(cx);
        self.keep_ticking(window, cx);
    }

    fn ai_action(&mut self, note: Note, window: &mut Window, cx: &mut Context<Self>) {
        let (job, state) = (note.job, &note.state);
        // 有結果了（例如等太久）：還沒回答的確認框收掉。
        if let Some(job) = job
            && *state != ActionState::Waiting
        {
            self.ai.pending.retain(|c| c.job != job);
            if confirm_job(self.dialog.as_ref()) == Some(job) {
                self.ai.shown = None;
                self.close_overlay_now(window, cx);
            }
        }
        if !self.visible && *state != ActionState::Waiting {
            let text = t!(app::ai::toast(&note.what, &state_text(state)));
            self.attention(false, t!(app::ai::request), &text, cx);
        }
        add_note(&mut self.ai.notes, note);
        if self.ai.notes.len() > NOTES {
            self.ai.notes.remove(0);
        }
        cx.notify();
    }

    /// 「AI 連線」停了：等著確認的全部作廢。
    fn drop_ai(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 下一次的工作編號從頭算，留著的提醒不能跟新工作對上。
        for note in &mut self.ai.notes {
            note.job = None;
        }
        self.ai.pending.clear();
        self.ai.unfinished = false;
        if confirm_job(self.dialog.as_ref()).is_some() {
            self.ai.shown = None;
            self.close_overlay_now(window, cx);
        }
    }

    fn show_next_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_some()
            || self.menu.is_some()
            || self
                .ai
                .quiet_until
                .is_some_and(|until| Instant::now() < until)
        {
            return;
        }
        if let Some(looser) = self.ai.loosen {
            let mut dialog = Dialog::new(
                t!(app::ai::loosen_title),
                t!(app::ai::loosen_body(&looser.lines())),
                t!(app::ai::loosen_apply),
                Command::AiLoosen,
            );
            dialog.cancel = t!(app::ai::loosen_keep);
            self.ask(dialog, window, cx);
            self.restart_arming(window, cx);
            return;
        }
        let Some(confirm) = self.ai.pending.pop_front() else {
            return;
        };
        let dialog = Dialog::new(
            t!(win::ai::request_title(&confirm.what)),
            confirm.body.clone(),
            confirm.ok,
            Command::AiAnswer(confirm.job),
        );
        self.ai.shown = Some(confirm);
        self.ask(dialog, window, cx);
        self.restart_arming(window, cx);
    }

    /// 有東西要盯（排隊中的確認、沒做完的動作）時，定時看一下。
    fn keep_ticking(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ai.ticking || !(self.ai.unfinished || self.ai_waiting()) {
            return;
        }
        self.ai.ticking = true;
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let more = this.update_in(cx, |main, window, cx| {
                    main.pump_ai(window, cx);
                    let more = main.ai.unfinished || main.ai_waiting();
                    main.ai.ticking = more;
                    more
                });
                if !matches!(more, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// 要使用者注意：發通知、工作列閃爍。縮到系統匣的只有要他回答時才放回工作列。
    fn attention(&mut self, asking: bool, title: &str, body: &str, cx: &mut Context<Self>) {
        if let Some(native) = self.native
            && (asking || !self.hidden)
        {
            tm_win::window::attract(native);
            self.hidden = false;
        }
        self.sync_shell(cx);
        self.notify(Notified::Ai, title, body);
    }

    /// 開關、重試、讓位：照現在的設定讓管道開著或關著。
    pub(super) fn sync_ai(&mut self, cx: &mut Context<Self>) {
        // 使用者關掉 AI 連線：給 AI 用的提權小程式收回、排著的作廢（畫面那一份不動）。
        if self.ai.wanted && !self.settings.ai_connection {
            self.backend.revoke_ai_helper();
        }
        self.ai.wanted = self.settings.ai_connection;
        let before = self.companion.ai_state();
        self.companion.set_ask_first(self.settings.ai_ask_first);
        self.companion.set_allow(self.settings.ai_allow());
        self.companion.set_ai(
            self.settings.ai_connection && !self.relaunching,
            &self.history,
        );
        // 側欄與設定頁不一定有別的事讓它重畫。
        if self.companion.ai_state() != before {
            cx.notify();
        }
    }

    pub fn set_ai_connection(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.ai_connection = on;
        self.save(cx);
        self.sync_ai(cx);
        self.pump_ai(window, cx);
    }

    /// 另一個視窗改了 AI 或提醒的開關：這個視窗跟著改（關掉就是全部關掉）。
    pub fn follow_shared_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = self.store.as_ref().and_then(|store| store.peek()) else {
            if self.efficiency_role_changed() {
                self.apply_background_efficiency();
            }
            return;
        };
        // AI 的設定：變嚴的直接跟；放寬的要使用者同意，在那之前 `settings` 與 `saved`
        // 都留著原值，存別的設定時不會帶進來、也不會蓋掉檔案裡的。
        let looser =
            Looser::between(&self.settings, &found).and(Looser::between(&self.saved, &found));
        macro_rules! follow {
            ($field:ident, $loose:expr) => {
                if !$loose && found.$field != self.saved.$field {
                    self.settings.$field = found.$field;
                    self.saved.$field = found.$field;
                    self.companion.set_ask_first(self.settings.ai_ask_first);
                    self.companion.set_allow(self.settings.ai_allow());
                    cx.notify();
                }
            };
        }
        follow!(ai_connection, looser.connection);
        follow!(ai_ask_first, looser.ask_first);
        follow!(ai_block_processes, looser.processes);
        follow!(ai_block_services, looser.services);
        follow!(ai_block_startup, looser.startup);
        follow!(ai_hide_commands, looser.commands);
        self.follow_looser(looser, window, cx);
        if found.ai_kept != self.saved.ai_kept {
            self.settings.ai_kept = found.ai_kept.clone();
            self.saved.ai_kept = found.ai_kept.clone();
            self.send_ai_kept();
        }
        if found.background_efficiency != self.saved.background_efficiency
            || found.background_efficiency_battery_only
                != self.saved.background_efficiency_battery_only
        {
            self.settings.background_efficiency = found.background_efficiency.clone();
            self.saved.background_efficiency = found.background_efficiency.clone();
            self.settings.background_efficiency_battery_only =
                found.background_efficiency_battery_only;
            self.saved.background_efficiency_battery_only =
                found.background_efficiency_battery_only;
            self.apply_background_efficiency();
            cx.notify();
        }
        // 原本在做背景效率模式的視窗關掉了：上面讀過最新清單才接手。
        if self.efficiency_role_changed() {
            self.apply_background_efficiency();
        }
        if found.security_off != self.saved.security_off {
            self.settings.security_off = found.security_off;
            self.saved.security_off = found.security_off;
            self.security_switch(cx);
        }
        if found.alerts != self.saved.alerts {
            self.settings.alerts = found.alerts.clone();
            self.saved.alerts = found.alerts;
            if !self.settings.alerts.enabled {
                self.clear_alerts(cx);
            }
            cx.notify();
        }
        // 快捷鍵與圖示的設定也照最後存的：舊的快捷鍵解除、新的登記。
        let hotkey = self.saved.hotkey.clone();
        if self.follow_tray_settings() {
            if self.saved.hotkey != hotkey {
                self.apply_hotkey(cx);
            }
            self.sync_shell(cx);
            self.refresh_view(cx);
            self.notify_mini(cx);
        }
        self.pump_ai(window, cx);
    }

    /// 側欄的小狀態；沒開就沒有。
    pub(super) fn ai_status_label(&self) -> Option<&'static str> {
        self.settings
            .ai_connection
            .then(|| match self.companion.ai_state() {
                AiState::Serving => t!(app::ai::serving),
                AiState::Restarting => t!(app::ai::restarting),
                AiState::OtherWindow => t!(app::ai::other_window),
                AiState::Failed(_) => t!(app::ai::failed),
                AiState::Unavailable => t!(app::ai::demo),
            })
    }

    /// 系統管理員身分、AI 連線開著、又不會先問：AI 狀態旁提醒（只顯示）。
    pub(super) fn ai_admin_unasked(&self) -> bool {
        self.elevated && self.settings.ai_connection && !self.settings.ai_ask_first
    }

    /// 側欄收合時 AI 狀態的提示文字：原本的狀態，要提醒時兩句都寫。
    pub fn ai_status_tip(&self) -> Option<SharedString> {
        let label = self.ai_status_label()?;
        Some(if self.ai_admin_unasked() {
            t!(app::ai::status_with_warning(
                label,
                t!(app::ai::admin_warning_short)
            ))
            .into()
        } else {
            label.into()
        })
    }

    fn ai_status_text(&self) -> String {
        if !self.settings.ai_connection {
            return t!(app::ai::off_text).to_owned();
        }
        match self.companion.ai_state() {
            AiState::Serving => t!(app::ai::serving_text).to_owned(),
            AiState::Restarting => t!(app::ai::restarting_text).to_owned(),
            AiState::OtherWindow => t!(app::ai::other_window_text).to_owned(),
            AiState::Failed(why) => t!(app::ai::failed_text(&why)),
            AiState::Unavailable => t!(app::ai::unavailable_text).to_owned(),
        }
    }

    pub(super) fn ai_settings(&self, colors: Palette, cx: &mut Context<Self>) -> Vec<Div> {
        let this = cx.weak_entity();
        let switch = gpui_kit::component::switch::Switch::new("ai-connection")
            .checked(self.settings.ai_connection)
            .on_click(move |value: &bool, window, cx| {
                let value = *value;
                let _ = this.update(cx, |main, cx| main.set_ai_connection(value, window, cx));
            });
        let this = cx.weak_entity();
        let ask = gpui_kit::component::switch::Switch::new("ai-ask-first")
            .checked(self.settings.ai_ask_first)
            .on_click(move |value: &bool, _, cx| {
                let value = *value;
                let _ = this.update(cx, |main, cx| {
                    main.settings.ai_ask_first = value;
                    main.companion.set_ask_first(value);
                    main.save(cx);
                    cx.notify();
                });
            });
        let mut cards = vec![
            heading(t!(app::ai::heading)),
            card(
                t!(app::ai::allow_title),
                t!(app::ai::allow_note),
                switch,
                colors,
            ),
        ];
        // 連線打開才有得分。
        if self.settings.ai_connection {
            cards.extend(self.ai_allow_cards(colors, cx));
        }
        cards.push(card(
            t!(app::ai::ask_title),
            t!(app::ai::ask_note),
            ask,
            colors,
        ));
        let log_buttons = div()
            .flex()
            .gap(px(8.))
            .child(
                popup::button("ai-log-open", t!(app::ai::log_open), false, colors)
                    .tab_index(0)
                    .test_support()
                    .on_click(cx.listener(|m, _, w, cx| m.open_ai_log(w, cx))),
            )
            .child(
                popup::button("ai-log-clear", t!(app::ai::log_clear), false, colors)
                    .tab_index(0)
                    .test_support()
                    .on_click(cx.listener(|m, _, _, cx| m.clear_ai_log(cx))),
            );
        cards.extend([
            div()
                .flex_shrink_0()
                .px(px(16.))
                .text_color(colors.muted)
                .child(
                    div()
                        .id("ai-state")
                        .test_support()
                        .child(self.ai_status_text()),
                )
                .children(self.ai_admin_unasked().then(|| {
                    div()
                        .id("ai-admin-warning")
                        .test_support()
                        .text_color(colors.warning)
                        .child(t!(app::ai::admin_warning))
                })),
            card(
                t!(app::ai::connect_title),
                t!(app::ai::connect_note(guide_name(
                    &self.program_dir,
                    i18n::lang()
                ))),
                popup::button("ai-guide", t!(app::ai::open_guide), false, colors)
                    .tab_index(0)
                    .test_support()
                    .on_click(cx.listener(|m, _, w, cx| m.open_ai_guide(w, cx))),
                colors,
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px(px(8.))
                            .py(px(6.))
                            .rounded(px(theme::ITEM_RADIUS))
                            .border_1()
                            .border_color(colors.border)
                            .text_size(px(theme::SMALL))
                            .child(self.ai_command()),
                    )
                    .child(
                        popup::button("ai-copy", t!(app::ai::copy_command), false, colors)
                            .flex_shrink_0()
                            .tab_index(0)
                            .test_support()
                            .on_click(cx.listener(|m, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(m.ai_command()));
                                m.notice = Some(t!(app::ai::command_copied).into());
                                cx.notify();
                            })),
                    ),
            ),
            card(
                t!(app::ai::log_title),
                t!(app::ai::log_note),
                log_buttons,
                colors,
            ),
        ]);
        cards
    }

    pub(super) fn ai_log_file(&self) -> Option<std::path::PathBuf> {
        let settings = self.store.as_ref()?.file();
        Some(settings.with_file_name(tm_core::ailog::FILE_NAME))
    }

    /// 用記事本開：`.jsonl` 不一定有對應的程式。
    fn open_ai_log(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.ai_log_file().filter(|file| file.is_file()) {
            Some(file) => {
                let action = Action::Run {
                    command: format!("notepad.exe \"{}\"", file.display()),
                    elevated: false,
                };
                self.perform(vec![action], window, cx);
            }
            None => {
                self.notice = Some(t!(app::ai::log_empty).into());
                cx.notify();
            }
        }
    }

    fn clear_ai_log(&mut self, cx: &mut Context<Self>) {
        let failed = self
            .ai_log_file()
            .and_then(|file| std::fs::remove_file(file).err())
            .filter(|error| error.kind() != std::io::ErrorKind::NotFound);
        self.reload_events(cx);
        self.notice = Some(match failed {
            Some(error) => t!(app::ai::log_clear_failed(&error.to_string())).into(),
            None => t!(app::ai::log_cleared).into(),
        });
        cx.notify();
    }

    /// 「AI 可以做哪些事」。
    fn ai_allow_cards(&self, colors: Palette, cx: &mut Context<Self>) -> Vec<Div> {
        let allow = self.settings.ai_allow();
        let toggle =
            |id: &'static str, on: bool, set: fn(&mut Settings, bool), cx: &mut Context<Self>| {
                let this = cx.weak_entity();
                gpui_kit::component::switch::Switch::new(id)
                    .checked(on)
                    .on_click(move |value: &bool, _, cx| {
                        let value = *value;
                        let _ = this.update(cx, |main, cx| {
                            set(&mut main.settings, value);
                            main.companion.set_allow(main.settings.ai_allow());
                            main.save(cx);
                            cx.notify();
                        });
                    })
            };
        vec![
            card(
                t!(win::ai::allow_look),
                t!(app::ai::allow_look_note),
                gpui_kit::component::switch::Switch::new("ai-allow-look")
                    .checked(true)
                    .disabled(true),
                colors,
            ),
            card(
                t!(win::ai::allow_processes),
                t!(app::ai::allow_processes_note),
                toggle(
                    "ai-allow-processes",
                    allow.processes,
                    |s, on| s.ai_block_processes = !on,
                    cx,
                ),
                colors,
            ),
            card(
                t!(win::ai::allow_services),
                t!(app::ai::allow_services_note),
                toggle(
                    "ai-allow-services",
                    allow.services,
                    |s, on| s.ai_block_services = !on,
                    cx,
                ),
                colors,
            ),
            card(
                t!(win::ai::allow_startup),
                t!(app::ai::allow_startup_note),
                toggle(
                    "ai-allow-startup",
                    allow.startup,
                    |s, on| s.ai_block_startup = !on,
                    cx,
                ),
                colors,
            ),
            card(
                t!(win::ai::show_commands),
                t!(app::ai::show_commands_note),
                toggle(
                    "ai-show-commands",
                    allow.commands,
                    |s, on| s.ai_hide_commands = !on,
                    cx,
                ),
                colors,
            ),
        ]
    }

    /// `--scope user`：在任何資料夾開 Claude Code 都用得到。
    fn ai_command(&self) -> String {
        format!(
            "claude mcp add --scope user tm -- \"{}\" mcp",
            self.program_dir.join("tm-ai.exe").display()
        )
    }

    fn open_ai_guide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
            .unwrap_or_default();
        let file = folder
            .join(GUIDE[0])
            .join(guide_name(&folder, i18n::lang()));
        if file.is_file() {
            let command = format!("\"{}\"", file.display());
            let action = Action::Run {
                command,
                elevated: false,
            };
            self.perform(vec![action], window, cx);
        } else {
            self.notice = Some(t!(app::ai::guide_missing(&file.display().to_string())).into());
            cx.notify();
        }
    }

    /// 內容卡片頂端的「AI 要求」與提醒。
    pub(super) fn message_bars(&self, colors: Palette, cx: &mut Context<Self>) -> Vec<Div> {
        let bar = |id: &'static str, content: AnyElement, height: f32, color: Hsla| {
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(8.))
                .mx(px(theme::ROW_INSET))
                .mt(px(theme::ROW_INSET))
                .px(px(12.))
                .py(px(5.))
                .rounded(px(theme::ITEM_RADIUS))
                .border_1()
                .border_color(color)
                .bg(colors.card)
                // 字很多時在裡面捲，最小的視窗底下的清單還看得到。
                .child(
                    div()
                        .id(id)
                        .flex_1()
                        .min_w_0()
                        .max_h(px(height))
                        .overflow_y_scroll()
                        .test_support()
                        .child(content),
                )
        };
        let dismiss = |id: &'static str| {
            popup::button(id, t!(app::ai::got_it), false, colors)
                .h(px(24.))
                .tab_index(0)
                .test_support()
        };
        let mut bars = Vec::new();
        if !self.elevated && self.backend.helper_active() {
            let text = div().child(t!(app::main::admin_held)).into_any_element();
            bars.push(
                bar("admin-held", text, 72., colors.accent).child(
                    popup::button("admin-release", t!(app::main::admin_release), false, colors)
                        .h(px(24.))
                        .tab_index(0)
                        .test_support()
                        .on_click(cx.listener(|m, _, _, cx| {
                            m.backend.release_helper();
                            cx.notify();
                        })),
                ),
            );
        }
        if matches!(self.page, super::Page::Processes | super::Page::Performance)
            && let Some(line) = self.slow_line(cx)
        {
            bars.push(bar("slow-line", line, 72., colors.warning));
        }
        if !self.ai.notes.is_empty() {
            // 裡面有別人取的名稱：看不見的控制字元先換掉。
            let lines: Vec<SharedString> = self
                .ai
                .notes
                .iter()
                .map(|Note { what, state, .. }| {
                    let line = t!(app::ai::note(what, &state_text(state)));
                    crate::ui::clean(line, false)
                })
                .collect();
            let text = lines.join("\n").into_any_element();
            bars.push(bar("ai-note", text, 72., colors.accent).child(
                dismiss("ai-note-ok").on_click(cx.listener(|m, _, _, cx| {
                    m.ai.notes.clear();
                    cx.notify();
                })),
            ));
        }
        if self.alert_text().is_some() {
            let lines = self.alert_lines(colors, cx).into_any_element();
            bars.push(
                bar("alert-note", lines, 112., colors.warning)
                    .child(
                        popup::button("alert-past", t!(app::ai::past_alerts), false, colors)
                            .h(px(24.))
                            .tab_index(0)
                            .test_support()
                            .on_click(cx.listener(|m, _, w, cx| m.past_alerts(w, cx))),
                    )
                    .child(
                        popup::button("alert-open", t!(app::ai::view), false, colors)
                            .h(px(24.))
                            .min_w(px(64.))
                            .tab_index(0)
                            .test_support()
                            .on_click(cx.listener(|m, _, w, cx| m.open_alert(w, cx))),
                    )
                    .child(
                        dismiss("alert-ok")
                            .on_click(cx.listener(|m, _, _, cx| m.dismiss_alerts(cx))),
                    ),
            );
        }
        bars
    }
}

#[cfg(test)]
mod tests {
    use super::{ActionState, GUIDE, GUIDE_EN, Lang, Note, add_note, guide_name};

    #[test]
    fn english_guide_is_used_only_when_it_exists() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/testdata")
            .join(format!("guide-{}", std::process::id()));
        std::fs::create_dir_all(folder.join(GUIDE[0])).unwrap();
        assert_eq!(guide_name(&folder, Lang::En), GUIDE[1]);
        std::fs::write(folder.join(GUIDE[0]).join(GUIDE_EN), "x").unwrap();
        assert_eq!(guide_name(&folder, Lang::En), GUIDE_EN);
        assert_eq!(guide_name(&folder, Lang::Zh), GUIDE[1]);
        std::fs::remove_dir_all(&folder).unwrap();
    }
    #[test]
    fn a_finished_job_replaces_its_waiting_note_even_after_a_language_change() {
        let note = |job, request: &str, what: &str, state| Note {
            job,
            request: request.into(),
            what: what.into(),
            state,
        };
        let left =
            |notes: &[Note]| -> Vec<String> { notes.iter().map(|n| n.what.clone()).collect() };
        let mut notes = Vec::new();
        add_note(
            &mut notes,
            note(Some(1), "", "結束 a", ActionState::Waiting),
        );
        add_note(
            &mut notes,
            note(Some(2), "", "結束 b", ActionState::Waiting),
        );
        add_note(&mut notes, note(Some(1), "", "End a", ActionState::Done));
        assert_eq!(left(&notes), ["結束 b", "End a"]);

        // 名稱一樣的兩個啟動項目是兩件事，不能互相蓋掉。
        let mut notes = Vec::new();
        add_note(
            &mut notes,
            note(Some(1), "", "啟動項目 x", ActionState::Waiting),
        );
        add_note(
            &mut notes,
            note(Some(2), "", "啟動項目 x", ActionState::Done),
        );
        assert_eq!(notes.len(), 2);

        // 沒有編號的照要求內容：同一個要求只留最新一列，不同要求各留各的。
        let mut notes = Vec::new();
        let why = |text: &str| ActionState::Failed(text.into());
        add_note(
            &mut notes,
            note(None, "startup_set 1", "啟動項目 x", why("甲")),
        );
        add_note(
            &mut notes,
            note(None, "startup_set 2", "啟動項目 x", why("乙")),
        );
        add_note(
            &mut notes,
            note(None, "startup_set 1", "Startup x", why("丙")),
        );
        assert_eq!(left(&notes), ["啟動項目 x", "Startup x"]);
    }
}
