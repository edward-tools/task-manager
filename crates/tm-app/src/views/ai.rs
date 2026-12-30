//! 「AI 連線」在畫面上的部分：開關、狀態、「AI 要求」提醒與確認框。

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gpui_kit::TestSupportExt as _;
use gpui_kit::*;
use tm_ai::service::{ActionState, Event};
use tm_core::action::Action;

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
    /// (要求, 整行字)。
    notes: Vec<(String, String)>,
    unfinished: bool,
    ticking: bool,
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
        !self.ai.pending.is_empty() || confirm_job(self.dialog.as_ref()).is_some()
    }

    /// AI 確認框開著、但使用者還沒看夠久：按鍵與點擊都不收（按鍵在 `Main::new`、滑鼠在覆蓋層攔）。
    pub(super) fn ai_unarmed(&self) -> bool {
        confirm_job(self.dialog.as_ref()).is_some()
            && self.ai.seen_at.is_none_or(|at| at.elapsed() < ARM)
    }

    /// 確認框跳出來、或視窗剛回到使用者眼前：重新起算，焦點放回對話框本身。
    pub(super) fn restart_arming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if confirm_job(self.dialog.as_ref()).is_none() {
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

    /// 別的對話框要蓋上來：AI 的確認放回隊伍最前面，之後再問。
    pub(super) fn set_aside_ai(&mut self) {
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
                } => {
                    let asked = what.clone();
                    // 問句本來就是標題的（「先問我」那種），內文不重複一次。
                    let body = if title == format!("AI 要求：{what}？") {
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
                    self.attention(true, "AI 要求需要你確認", &asked, cx);
                }
                Event::Action { job, what, state } => self.ai_action(job, what, state, window, cx),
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

    fn ai_action(
        &mut self,
        job: Option<u64>,
        what: String,
        state: ActionState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = match &state {
            ActionState::Waiting => "等使用者按 Windows 的確認視窗".to_owned(),
            ActionState::Done => "已完成".to_owned(),
            ActionState::Failed(why) => format!("沒有做：{why}"),
        };
        // 有結果了（例如等太久）：還沒回答的確認框收掉。
        if let Some(job) = job
            && state != ActionState::Waiting
        {
            self.ai.pending.retain(|c| c.job != job);
            if confirm_job(self.dialog.as_ref()) == Some(job) {
                self.ai.shown = None;
                self.close_overlay_now(window, cx);
            }
        }
        if !self.visible && state != ActionState::Waiting {
            self.attention(false, "AI 要求", &format!("{what}：{text}"), cx);
        }
        self.ai.notes.retain(|(known, _)| *known != what);
        self.ai
            .notes
            .push((what.clone(), format!("AI 要求：{what}　{text}")));
        if self.ai.notes.len() > NOTES {
            self.ai.notes.remove(0);
        }
        cx.notify();
    }

    /// 「AI 連線」停了：等著確認的全部作廢。
    fn drop_ai(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        let Some(confirm) = self.ai.pending.pop_front() else {
            return;
        };
        let dialog = Dialog::new(
            format!("AI 要求：{}？", confirm.what),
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
        let before = self.companion.ai_state();
        self.companion.set_ask_first(self.settings.ai_ask_first);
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
        if found.ai_ask_first != self.saved.ai_ask_first {
            self.settings.ai_ask_first = found.ai_ask_first;
            self.saved.ai_ask_first = found.ai_ask_first;
            self.companion.set_ask_first(found.ai_ask_first);
            cx.notify();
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
        if found.ai_connection != self.saved.ai_connection || found.alerts != self.saved.alerts {
            self.settings.ai_connection = found.ai_connection;
            self.saved.ai_connection = found.ai_connection;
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
                AiState::Serving => "AI 連線中",
                AiState::Restarting => "AI 開啟中",
                AiState::OtherWindow => "AI：另一個視窗",
                AiState::Failed(_) => "AI 連線失敗",
                AiState::Unavailable => "AI 連線（示範）",
            })
    }

    fn ai_status_text(&self) -> String {
        if !self.settings.ai_connection {
            return "現在關著：任何 AI 工具都連不到。".to_owned();
        }
        match self.companion.ai_state() {
            AiState::Serving => "現在開著，由這個視窗服務 AI 工具。".to_owned(),
            AiState::Restarting => "正在重新開啟。".to_owned(),
            AiState::OtherWindow => "開著，但由另一個工作管理員視窗服務：AI 的要求和確認框會出現在那一個。那個視窗關掉後由這個視窗接手。".to_owned(),
            AiState::Failed(why) => format!("開著，但開不起來：{why}"),
            AiState::Unavailable => "示範資料或不存設定時不開 AI 連線。".to_owned(),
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
        vec![
            heading("AI 連線"),
            card(
                "讓 AI 工具使用工作管理員",
                "開著時 AI 工具可以看這台電腦的程式與效能，也可以要求結束程式、啟停服務；危險的要在這裡按確認。程式名稱、路徑與命令列會送給 AI 工具（命令列裡看得出是密碼的值會換成 ***，不保證全部認得出來）。",
                switch,
                colors,
            ),
            card(
                "AI 要改東西時先問我",
                "打開後，AI 要結束程式、改優先順序、啟停服務、改啟動項目時，每次都要在這裡按確認。",
                ask,
                colors,
            ),
            div()
                .flex_shrink_0()
                .px(px(16.))
                .text_color(colors.muted)
                .child(
                    div()
                        .id("ai-state")
                        .test_support()
                        .child(self.ai_status_text()),
                ),
            card(
                "怎麼接到 AI 工具",
                "Claude Code：把下面這行貼到命令列。其他工具看程式資料夾裡的 agent\\安裝到AI工具.md。",
                popup::button("ai-guide", "開啟說明", false, colors)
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
                        popup::button("ai-copy", "複製指令", false, colors)
                            .flex_shrink_0()
                            .tab_index(0)
                            .test_support()
                            .on_click(cx.listener(|m, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(m.ai_command()));
                                m.notice = Some("已複製指令".into());
                                cx.notify();
                            })),
                    ),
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
        let file = folder.join(GUIDE[0]).join(GUIDE[1]);
        if file.is_file() {
            let command = format!("\"{}\"", file.display());
            let action = Action::Run {
                command,
                elevated: false,
            };
            self.perform(vec![action], window, cx);
        } else {
            self.notice = Some(
                format!(
                    "找不到說明檔：{}。用安裝包裝好的版本，程式資料夾裡才有。",
                    file.display()
                )
                .into(),
            );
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
            popup::button(id, "知道了", false, colors)
                .h(px(24.))
                .tab_index(0)
                .test_support()
        };
        let mut bars = Vec::new();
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
                .map(|(_, l)| crate::ui::clean(l.clone(), false))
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
                        popup::button("alert-past", "過去的提醒", false, colors)
                            .h(px(24.))
                            .tab_index(0)
                            .test_support()
                            .on_click(cx.listener(|m, _, w, cx| m.past_alerts(w, cx))),
                    )
                    .child(
                        popup::button("alert-open", "查看", false, colors)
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
