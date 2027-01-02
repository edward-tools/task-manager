//! 動作：送出去、顯示結果、要先問的先問；右鍵選單與命令列按鈕指的是哪個指令。

use std::sync::Arc;
use tm_core::t;

use gpui_kit::*;
use tm_core::action::{Action, ActionError, Done, ServiceOp, SessionOp, Target, Tool, WindowOp};
use tm_core::action::{Warning, pick_warning};
use tm_core::curves::Who;
use tm_core::i18n;
use tm_core::rows::{self, Field};
use tm_core::{
    HistoryKind, Priority, Process, ProcessInfo, ProcessKey, Service, ServiceState, StartupItem,
    Text,
};

use super::sampler::Request;
use super::{Command, Dialog, Main, Page};
use crate::ui::popup::Item;
use crate::ui::table::{DataTable, RowKey};

const PRIORITIES: [Priority; 6] = [
    Priority::Realtime,
    Priority::High,
    Priority::AboveNormal,
    Priority::Normal,
    Priority::BelowNormal,
    Priority::Low,
];

/// 失敗時訊息的開頭。
fn failure(action: &Action) -> &'static str {
    match action {
        Action::EndProcess { .. } | Action::EndTree { .. } => t!(app::actions::failed_end),
        Action::Restart { .. } => t!(app::actions::failed_restart),
        Action::Window { .. } => t!(app::actions::failed_window),
        Action::SetPriority { .. } => t!(app::actions::failed_priority),
        Action::SetAffinity { .. } => t!(app::actions::failed_affinity),
        Action::SetEfficiency { .. } => t!(app::actions::failed_efficiency),
        Action::SetUacVirtualization { .. } => t!(app::actions::failed_uac),
        Action::Debug { .. } => t!(app::actions::failed_debug),
        Action::Run { .. } => t!(app::actions::failed_run),
        Action::OpenFileLocation(_) => t!(app::actions::failed_location),
        Action::OpenInFileManager { .. } => t!(app::actions::failed_file_manager),
        Action::Properties(_) => t!(app::actions::failed_properties),
        Action::SearchOnline { .. } => t!(app::actions::failed_search),
        Action::OpenApp { .. } => t!(app::actions::failed_open_app),
        Action::Open(_) => t!(app::actions::failed_open),
        Action::RelaunchElevated => t!(app::actions::failed_relaunch),
        Action::Service { op, .. } => match op {
            ServiceOp::Start => t!(app::actions::failed_service_start),
            ServiceOp::Stop => t!(app::actions::failed_service_stop),
            ServiceOp::Restart => t!(app::actions::failed_service_restart),
        },
        Action::Startup { .. } => t!(app::actions::failed_startup),
        Action::Session { op, .. } => match op {
            SessionOp::Disconnect => t!(app::actions::failed_disconnect),
            SessionOp::Logoff => t!(app::actions::failed_logoff),
            SessionOp::Message { .. } => t!(app::actions::failed_message),
            SessionOp::Connect { .. } => t!(app::actions::failed_connect),
        },
        Action::LoadElevatedData => t!(app::actions::failed_elevated_data),
        Action::DeleteAppHistory => t!(app::actions::failed_delete_history),
        Action::ExportCsv { .. } => t!(app::actions::failed_export),
    }
}

/// 這個動作操作的程序。
fn action_key(action: &Action) -> Option<ProcessKey> {
    match action {
        Action::EndProcess { key }
        | Action::EndTree { key }
        | Action::Restart { key }
        | Action::Window { key, .. }
        | Action::SetPriority { key, .. }
        | Action::SetAffinity { key, .. }
        | Action::SetEfficiency { key, .. }
        | Action::SetUacVirtualization { key, .. }
        | Action::Debug { key } => Some(*key),
        _ => None,
    }
}

/// 「結束前確認」開著時，一般程式也先問。
fn confirm_end(count: usize, info: Option<&ProcessInfo>) -> Warning {
    let title = match info {
        Some(info) if count == 1 => t!(app::actions::confirm_end_one(&info.display_name())),
        _ => t!(app::actions::confirm_end_many(count)),
    };
    Warning {
        title,
        body: t!(app::actions::unsaved_lost).to_owned(),
        confirm: t!(app::actions::end_task),
        default_cancel: true,
    }
}

fn item(label: &'static str, command: Option<Command>) -> Item<Command> {
    let enabled = command.is_some();
    Item::new(label, command.unwrap_or(Command::Later)).enabled(enabled)
}

fn perform_item(label: &'static str, action: Option<Action>) -> Item<Command> {
    item(label, action.map(|a| Command::Do(vec![a])))
}

impl Main {
    pub(super) fn process(&self, key: ProcessKey) -> Option<&Process> {
        self.snapshot.processes.iter().find(|p| p.key == key)
    }

    /// 依序做；使用者在 Windows 的確認視窗按了「否」就停，不再一直問。
    pub(super) fn perform(
        &mut self,
        actions: Vec<Action>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 「使用時最小化」：切到別的應用程式時把自己收起來。
        if self.settings.minimize_on_use
            && self.native.is_some()
            && actions.iter().any(|a| {
                matches!(
                    a,
                    Action::OpenApp { .. }
                        | Action::Window {
                            op: WindowOp::SwitchTo,
                            ..
                        }
                )
            })
        {
            window.minimize_window();
        }
        // 新開的那一個要接著記：開它之前先存好、放掉記錄者角色。
        if actions.contains(&Action::RelaunchElevated) {
            self.relaunching = true;
            self.companion.resume(super::now_ms());
            self.hand_over();
            self.companion.set_ai(false, &self.history);
        }
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            for action in actions {
                let result = backend.perform(action.clone()).await;
                // 沒開成：這個視窗下一次取樣再接回來。
                if action == Action::RelaunchElevated && result.is_err() {
                    let _ = this.update(cx, |main, _| {
                        main.relaunching = false;
                        main.companion
                            .set_ai(main.settings.ai_connection, &main.history);
                    });
                }
                if result == Err(ActionError::Cancelled)
                    || this
                        .update(cx, |main, cx| main.finished(action, result, cx))
                        .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    /// 逐一結束確認過的那些；在這之前自己結束的（或 PID 已換人）安靜略過。
    pub(super) fn end_left(
        &mut self,
        actions: Vec<Action>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            for action in actions {
                let mut result = backend.perform(action.clone()).await;
                if matches!(result, Err(ActionError::Gone | ActionError::Replaced)) {
                    result = Ok(Done::Ok);
                }
                if result == Err(ActionError::Cancelled)
                    || this
                        .update(cx, |main, cx| main.finished(action, result, cx))
                        .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn finished(
        &mut self,
        action: Action,
        result: Result<Done, ActionError>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Err(error) => {
                let mut text = t!(app::actions::failed_with(
                    failure(&action),
                    &error.message()
                ));
                // 要權限而沒拿到：指一條路。
                if error == ActionError::NeedsAdmin && !self.elevated {
                    text.push_str(t!(app::actions::reopen_as_admin));
                }
                self.notice = Some(text.into());
                if matches!(action, Action::OpenInFileManager { .. }) {
                    self.forget_file_manager(cx);
                }
                // 做了一半的也要反映（例如樹狀結束只結束了幾個）。
                if action.may_be_half_done(&error) {
                    self.list_settled = None;
                    let _ = self.requests.send(Request::Applied(action));
                } else {
                    let revision = self.bump_revision();
                    let _ = self.requests.send(Request::Refresh(revision));
                }
            }
            Ok(done) => {
                match done {
                    Done::OpenedSettings => {
                        self.notice = Some(t!(app::actions::settings_opened).into());
                    }
                    Done::HistoryCleared { .. } => self.clear_record(cx),
                    _ => {}
                }
                if action == Action::RelaunchElevated {
                    cx.quit();
                    return;
                }
                // 動作之後重讀的清單，按住 Ctrl 也要換上。
                self.list_settled = None;
                let _ = self.requests.send(Request::Applied(action));
            }
        }
        cx.notify();
    }

    pub(super) fn bump_revision(&mut self) -> u64 {
        self.list_revision = self.list_revision.wrapping_add(1);
        self.list_revision
    }

    /// 要警告的先問（預設取消照 [`warning`]），其他直接做。
    pub(super) fn request(
        &mut self,
        actions: Vec<Action>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let info_of = |action: &Action| {
            action_key(action)
                .and_then(|k| self.process(k))
                .map(|p| p.info.clone())
        };
        // 先看全部對象有沒有危險警告，都沒有才輪到一般的「結束前確認」。
        let infos: Vec<_> = actions.iter().map(info_of).collect();
        let danger = pick_warning(
            actions.iter().zip(infos.iter().map(Option::as_deref)),
            self.settings.efficiency_without_asking,
        );
        let asked = danger.or_else(|| {
            let end = actions
                .iter()
                .find(|a| matches!(a, Action::EndProcess { .. }))?;
            self.settings
                .confirm_end
                .then(|| confirm_end(actions.len(), info_of(end).as_deref()))
        });
        match asked {
            Some(warning) => {
                let mut dialog = Dialog::new(
                    warning.title,
                    warning.body,
                    warning.confirm,
                    Command::Do(actions),
                );
                dialog.default_cancel = warning.default_cancel;
                self.ask(dialog, window, cx);
            }
            None => self.perform(actions, window, cx),
        }
    }

    /// 選到的程序：單一列、依檔名合併的整組、連線的擁有者、視窗子列。
    pub fn targets(&self, cx: &App) -> Vec<ProcessKey> {
        let Some(table) = self.table() else {
            return Vec::new();
        };
        let table = table.read(cx);
        let mut found: Vec<ProcessKey> = Vec::new();
        for row in &table.rows {
            if !table.selection.contains(&row.key) {
                continue;
            }
            let keys: Vec<ProcessKey> = match &row.key {
                RowKey::Process(key) | RowKey::Sub(key, false, ..) => vec![*key],
                RowKey::Image(name) => self
                    .snapshot
                    .processes
                    .iter()
                    .filter(|p| rows::image_key(&p.info.image) == *name)
                    .map(|p| p.key)
                    .collect(),
                RowKey::Connection(connection) => connection.process().into_iter().collect(),
                _ => Vec::new(),
            };
            for key in keys {
                // 系統插斷那類合成列沒有可操作的 PID。
                let real = self.process(key).is_none_or(|p| p.display_pid().is_some());
                if real && !found.contains(&key) {
                    found.push(key);
                }
            }
        }
        found
    }

    pub fn can_act(&self, cx: &App) -> bool {
        !self.targets(cx).is_empty()
    }

    /// 游標那一列：要真的選著、而且清單上看得到，動作才能用它。
    pub(super) fn picked_key(&self, cx: &App) -> Option<RowKey> {
        let table = self.table()?;
        let table = table.read(cx);
        let cursor = table.selection.cursor()?;
        (table.selection.contains(cursor) && table.rows.iter().any(|r| r.key == *cursor))
            .then(|| cursor.clone())
    }

    /// 只選了一個程序。
    fn single(&self, cx: &App) -> Option<ProcessKey> {
        match self.targets(cx)[..] {
            [key] => Some(key),
            _ => None,
        }
    }

    /// 看曲線的對象：選一個，或選到的全是同一個執行檔（收合的同名列）。
    fn curve_target(&self, cx: &App) -> Option<ProcessKey> {
        let keys = self.targets(cx);
        let first = *keys.first()?;
        if keys.len() > 1 {
            let who = Who::of(self.process(first)?);
            let same = |k: &ProcessKey| self.process(*k).is_some_and(|p| who.matches(p));
            if !matches!(who, Who::Path(_)) || !keys.iter().all(same) {
                return None;
            }
        }
        Some(first)
    }

    /// 有視窗可以切換的那一個：自己沒有就找子程序。
    fn window_owner(&self, key: ProcessKey) -> Option<ProcessKey> {
        let has = |k: &ProcessKey| self.process(*k).is_some_and(|p| !p.windows.is_empty());
        if has(&key) {
            return Some(key);
        }
        self.descendants(key, true).into_iter().find(has)
    }

    fn switch_to(&self, cx: &App) -> Option<Action> {
        let key = self.window_owner(self.single(cx)?)?;
        Some(Action::Window {
            key,
            op: WindowOp::SwitchTo,
        })
    }

    fn efficiency_on(&self, keys: &[ProcessKey]) -> bool {
        !keys.is_empty()
            && keys
                .iter()
                .all(|k| self.process(*k).is_some_and(|p| p.efficiency))
    }

    /// 按下「效率模式」現在會做的事。
    fn efficiency_actions(&self, cx: &App) -> Vec<Action> {
        let keys = self.targets(cx);
        let on = !self.efficiency_on(&keys);
        keys.into_iter()
            .map(|key| Action::SetEfficiency { key, on })
            .collect()
    }

    pub(super) fn toggle_efficiency(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let actions = self.efficiency_actions(cx);
        if !actions.is_empty() {
            self.request(actions, window, cx);
        }
    }

    pub(super) fn end_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let actions = self.end_actions(cx);
        if !actions.is_empty() {
            self.request(actions, window, cx);
        }
    }

    /// 按下「結束工作」現在會結束的對象。
    fn end_actions(&self, cx: &App) -> Vec<Action> {
        let mut keys = self.targets(cx);
        // 分組畫面收起來的子程序一起結束（內建結束整個應用程式）。
        if self.page == Page::Processes && !self.settings.tree_view && !self.ai_only {
            let table = self.table_of(Page::Processes);
            let collapsed: Vec<ProcessKey> =
                keys.iter()
                    .copied()
                    .filter(|key| {
                        table.as_ref().is_some_and(|t| {
                            t.read(cx).rows.iter().any(|r| {
                                r.key == RowKey::Process(*key) && r.expander == Some(false)
                            })
                        })
                    })
                    .collect();
            for key in collapsed {
                for child in self.descendants(key, true) {
                    if !keys.contains(&child) {
                        keys.push(child);
                    }
                }
            }
        }
        keys.into_iter()
            .map(|key| Action::EndProcess { key })
            .collect()
    }

    /// 右鍵選單的「結束工作」：對象在選單打開時就定下來。
    fn end_item(&self, cx: &App) -> Item<Command> {
        let actions = self.end_actions(cx);
        item(
            t!(app::actions::end_task),
            (!actions.is_empty()).then_some(Command::Request(actions)),
        )
    }

    /// 右鍵選單的「效率模式」，對象同樣先定下來。
    fn efficiency_item(&self, cx: &App) -> Item<Command> {
        let actions = self.efficiency_actions(cx);
        item(
            t!(app::actions::efficiency_mode),
            (!actions.is_empty()).then_some(Command::Request(actions)),
        )
        .checked(self.efficiency_on(&self.targets(cx)))
    }

    /// 「在背景時一律使用效率模式」：勾的是執行檔，同一個檔的處理程序一起算。
    /// 系統關鍵程式與工作管理員自己沒有這一項。
    fn background_item(&self, single: Option<ProcessKey>) -> Option<Item<Command>> {
        let process = single.and_then(|key| self.process(key));
        if process.is_some_and(|p| tm_core::action::is_system_critical(&p.info)) {
            return None;
        }
        let path = process.and_then(|p| p.info.path.get().map(ToString::to_string));
        let own = std::env::current_exe().ok();
        if let (Some(path), Some(own)) = (&path, &own)
            && own.to_string_lossy().eq_ignore_ascii_case(path)
        {
            return None;
        }
        let on = path.as_deref().is_some_and(|p| self.keeps_efficient(p));
        Some(
            item(
                t!(app::actions::keep_efficient),
                path.map(Command::BackgroundEfficiency),
            )
            .checked(on),
        )
    }

    pub(super) fn keeps_efficient(&self, path: &str) -> bool {
        let path = path.to_lowercase();
        self.settings
            .background_efficiency
            .iter()
            .any(|p| p.to_lowercase() == path)
    }

    pub(super) fn toggle_background_efficiency(&mut self, path: String, cx: &mut Context<Self>) {
        if self.keeps_efficient(&path) {
            let lower = path.to_lowercase();
            self.settings
                .background_efficiency
                .retain(|p| p.to_lowercase() != lower);
        } else {
            self.settings.background_efficiency.push(path);
        }
        // 先存：放掉角色後接手的視窗讀到的要是新清單。
        self.save(cx);
        self.apply_background_efficiency();
        cx.notify();
    }

    /// 開著兩個以上的視窗時只有一個在做；做的那個關掉，下一次檢查由別的接手。
    pub(super) fn apply_background_efficiency(&mut self) {
        let battery_only = self.settings.background_efficiency_battery_only;
        // `eco_role` 是 `None`＝示範資料或不存設定。
        self.eco_owner = tm_win::eco_keeper::keep_as_owner(
            self.eco_role.as_mut(),
            &self.settings.background_efficiency,
            |programs| self.backend.keep_efficient(programs, battery_only),
        );
    }

    /// 做的那個視窗關掉了沒有：輪到自己就是 `true`。清單空著不占角色。
    pub(super) fn efficiency_role_changed(&mut self) -> bool {
        let owner = !self.settings.background_efficiency.is_empty()
            && self.eco_role.as_mut().is_none_or(|role| role.claim());
        owner != self.eco_owner
    }

    /// 結束樹狀目錄：先列出會結束哪些，再問。
    pub(super) fn end_tree(
        &mut self,
        roots: Vec<ProcessKey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if roots.is_empty() {
            return;
        }
        let backend = Arc::clone(&self.backend);
        cx.spawn_in(window, async move |this, cx| {
            let mut members = Vec::new();
            let mut failed = None;
            for &root in &roots {
                match backend.tree(root).await {
                    Ok(found) => members.extend(found),
                    Err(error) => failed = Some(error),
                }
            }
            let _ = this.update_in(cx, |main, window, cx| {
                if let Some(error) = failed {
                    main.notice = Some(t!(app::actions::end_failed(&error.message())).into());
                    cx.notify();
                    return;
                }
                let actions: Vec<Action> =
                    roots.iter().map(|&key| Action::EndTree { key }).collect();
                let infos: Vec<_> = roots
                    .iter()
                    .map(|&key| main.process(key).map(|p| p.info.clone()))
                    .collect();
                let targets = actions.iter().zip(infos.iter().map(Option::as_deref));
                let Some(warning) = pick_warning(targets, false) else {
                    return main.perform(actions, window, cx);
                };
                let mut body = t!(app::actions::tree_members(&warning.body, members.len()));
                for member in &members {
                    let indent = t!(app::actions::indent).repeat(member.depth.min(8) as usize);
                    // 名稱是別人取的：含換行的話會在內文多出一行假的字。
                    let name = crate::ui::clean(member.name.clone(), false);
                    body.push_str(&t!(app::actions::member(&indent, &name, member.key.pid)));
                }
                let mut dialog =
                    Dialog::new(warning.title, body, warning.confirm, Command::Do(actions));
                dialog.default_cancel = warning.default_cancel;
                main.ask(dialog, window, cx);
            });
        })
        .detach();
    }

    fn restart_action(&self, cx: &App) -> Option<Action> {
        self.single(cx).map(|key| Action::Restart { key })
    }

    fn location(&self, key: ProcessKey) -> Target {
        match self.process(key).and_then(|p| p.info.path.get()) {
            Some(path) => Target::Path(path.to_string()),
            None => Target::Process(key),
        }
    }

    /// 開啟檔案位置、線上搜尋、內容：對象是選到的那一個程序或啟動項目。
    fn shell_actions(&self, cx: &App) -> [Option<Action>; 3] {
        if self.page == Page::Startup
            && let Some((name, path)) = self.picked_startup(cx)
        {
            let target = path.map(|p| Target::Path(p.to_string()));
            return [
                target.clone().map(Action::OpenFileLocation),
                Some(Action::SearchOnline {
                    query: name.to_string(),
                }),
                target.map(Action::Properties),
            ];
        }
        let Some(key) = self.single(cx) else {
            return [None, None, None];
        };
        let name = self
            .process(key)
            .map(|p| p.info.display_name().into_owned());
        [
            Some(Action::OpenFileLocation(self.location(key))),
            name.map(|query| Action::SearchOnline { query }),
            Some(Action::Properties(self.location(key))),
        ]
    }

    /// 找到 FM 才有；路徑跟「開啟檔案位置」同一個。
    fn file_manager_item(&self, reveal: Option<&Action>) -> Option<Item<Command>> {
        let manager = self.peers.file_manager.as_ref()?;
        let action = reveal.and_then(|action| match action {
            Action::OpenFileLocation(target) => Some(Action::OpenInFileManager {
                manager: manager.to_string_lossy().into_owned(),
                target: target.clone(),
            }),
            _ => None,
        });
        Some(perform_item(t!(app::actions::open_in_file_manager), action))
    }

    fn shell_items(&self, cx: &App) -> Vec<Item<Command>> {
        let [reveal, search, properties] = self.shell_actions(cx);
        let manager = self.file_manager_item(reveal.as_ref());
        let mut items = vec![perform_item(t!(app::actions::open_location), reveal)];
        items.extend(manager);
        items.extend([
            perform_item(t!(app::actions::search_online), search),
            perform_item(t!(app::actions::properties), properties),
        ]);
        items
    }

    fn picked_service(&self, cx: &App) -> Option<Service> {
        let RowKey::Service(name) = self.picked_key(cx)? else {
            return None;
        };
        self.service(&name)
    }

    fn service_action(&self, op: ServiceOp, cx: &App) -> Option<Action> {
        let service = self.picked_service(cx)?;
        let usable = match op {
            ServiceOp::Start => service.state == ServiceState::Stopped,
            ServiceOp::Stop => service.state != ServiceState::Stopped,
            ServiceOp::Restart => service.state == ServiceState::Running,
        };
        usable.then(|| Action::Service {
            name: service.name.to_string(),
            op,
        })
    }

    fn startup_action(&self, enable: bool, cx: &App) -> Option<Action> {
        let item: &StartupItem = self.picked_startup_item(cx)?;
        (item.enabled != enable).then(|| Action::Startup {
            source: item.source.clone(),
            enable,
        })
    }

    /// 使用者頁游標那一列的使用者。
    fn picked_user(&self, cx: &App) -> Option<(u32, Text)> {
        match self.picked_key(cx)? {
            RowKey::User(session, name) => Some((session, name)),
            _ => None,
        }
    }

    fn session_action(&self, op: SessionOp, cx: &App) -> Option<Action> {
        let (session, user) = self.picked_user(cx)?;
        Some(Action::Session {
            session,
            user: user.to_string(),
            op,
        })
    }

    /// 命令列按鈕與存取鍵現在代表的指令；`None` 是灰的。
    pub(super) fn button_command(&self, id: &str, cx: &App) -> Option<Command> {
        let perform = |action: Option<Action>| action.map(|a| Command::Do(vec![a]));
        let ask = |action: Option<Action>| action.map(|a| Command::Request(vec![a]));
        match id {
            "run-new" => Some(Command::RunNew),
            "file-users" => Some(Command::PickFile),
            "end-task" => self.can_act(cx).then_some(Command::EndTask),
            "efficiency" => self.can_act(cx).then_some(Command::Efficiency),
            "restart" if self.page == Page::Services => {
                perform(self.service_action(ServiceOp::Restart, cx))
            }
            "restart" => ask(self.restart_action(cx)),
            "start" => perform(self.service_action(ServiceOp::Start, cx)),
            "stop" => perform(self.service_action(ServiceOp::Stop, cx)),
            "open-services" => Some(Command::Do(vec![Action::Open(Tool::ServicesConsole)])),
            "enable" => perform(self.startup_action(true, cx)),
            "disable" => perform(self.startup_action(false, cx)),
            "reveal" if self.page == Page::AppHistory => None,
            "reveal" => perform(self.shell_actions(cx)[0].clone()),
            "search-online" if self.page == Page::AppHistory => perform(self.history_search(cx)),
            "search-online" => perform(self.shell_actions(cx)[1].clone()),
            "properties" if self.page == Page::AppHistory => perform(self.history_properties(cx)),
            "properties" => perform(self.shell_actions(cx)[2].clone()),
            "disconnect" => ask(self.session_action(SessionOp::Disconnect, cx)),
            "accounts" => Some(Command::Do(vec![Action::Open(Tool::UserAccounts)])),
            "open-app" => perform(self.history_open(cx)),
            "clear-history" => Some(Command::Request(vec![Action::DeleteAppHistory])),
            "export" => self
                .table()
                .is_some_and(|t| !t.read(cx).rows.is_empty())
                .then_some(Command::Export),
            "keep-ai-left" => self.can_act(cx).then_some(Command::KeepAiLeft),
            "load-elevated" => Some(Command::Do(vec![Action::LoadElevatedData])),
            _ => None,
        }
    }

    pub(super) fn row_menu(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(table) = self.table() else {
            return;
        };
        let items = match self.page {
            Page::Processes if self.ai_only => {
                let picked = self.can_act(cx);
                vec![
                    item(
                        t!(app::actions::end_task),
                        picked.then_some(Command::EndTask),
                    ),
                    item(
                        t!(app::ai_left::keep),
                        picked.then_some(Command::KeepAiLeft),
                    ),
                ]
            }
            Page::Processes => self.process_menu(&table, cx),
            Page::Details => self.details_menu(&table, cx),
            Page::Startup => self.startup_menu(&table, cx),
            Page::Users => self.users_menu(&table, cx),
            Page::Services => self.services_menu(cx),
            Page::AppHistory => self.history_menu(&table, cx),
            Page::Connections | Page::LocalAi => self.short_menu(&table, cx),
            Page::Performance | Page::Settings => return,
        };
        let mut items = items;
        if !items.is_empty() {
            // 常用的排在第一組後面：選單很長時不用捲就看得到。
            let at_group = items
                .iter()
                .position(|item| matches!(item, Item::Separator))
                .unwrap_or(items.len());
            let mut copy = vec![
                Item::Separator,
                Item::new(t!(app::actions::copy_menu), Command::CopyMenu),
            ];
            if let [(_, Some(line))] = &self.copy_values(cx)[3..4] {
                let line = line.clone();
                copy.push(Item::new(
                    t!(app::actions::show_command_line),
                    Command::ShowCommandLine(line),
                ));
            }
            items.splice(at_group..at_group, copy);
            self.menu_at = at;
            self.open_menu(at, items, window, cx);
        }
    }

    /// 選到的幾列可以複製的東西；多列一行一個，拿不到的是 `None`。
    fn copy_values(&self, cx: &App) -> [(&'static str, Option<SharedString>); 5] {
        let mut names = Vec::new();
        let mut rows = Vec::new();
        if let Some(table) = self.table() {
            let table = table.read(cx);
            let (_, cells) = table.export();
            for (row, cells) in table.rows.iter().zip(cells) {
                if table.selection.contains(&row.key) {
                    let cells: Vec<String> = cells.into_iter().map(one_line).collect();
                    names.push(cells.first().cloned().unwrap_or_default());
                    rows.push(cells.join("\t"));
                }
            }
        }
        let processes: Vec<&Process> = self
            .targets(cx)
            .into_iter()
            .filter_map(|key| self.process(key))
            .collect();
        let mut pids: Vec<String> = processes.iter().map(|p| p.key.pid.to_string()).collect();
        let mut paths: Vec<String> = processes
            .iter()
            .filter_map(|p| p.info.path.get().map(ToString::to_string))
            .collect();
        let mut lines: Vec<String> = processes
            .iter()
            .filter_map(|p| p.info.command_line.get().map(ToString::to_string))
            .collect();
        match self.page {
            Page::Services => {
                if let Some(pid) = self.picked_service(cx).and_then(|s| s.pid) {
                    pids = vec![pid.to_string()];
                }
            }
            Page::Startup => {
                if let Some(item) = self.picked_startup_item(cx) {
                    lines = item
                        .command_line
                        .get()
                        .map(ToString::to_string)
                        .into_iter()
                        .collect();
                    paths = self
                        .picked_startup(cx)
                        .and_then(|(_, path)| path)
                        .map(|p| p.to_string())
                        .into_iter()
                        .collect();
                }
            }
            Page::AppHistory => {
                paths = self
                    .picked_history(cx)
                    .map(|h| h.path.to_string())
                    .filter(|p| p.contains(':'))
                    .into_iter()
                    .collect();
            }
            _ => {}
        }
        let joined = |values: Vec<String>| {
            let values: Vec<String> = values.into_iter().map(one_line).collect();
            (!values.is_empty()).then(|| SharedString::from(values.join("\n")))
        };
        [
            (t!(app::actions::name), joined(names)),
            ("PID", joined(pids)),
            (t!(app::actions::path), joined(paths)),
            (t!(app::actions::command_line), joined(lines)),
            // 每一格前面已經洗過；定位是分欄用的，不能再洗掉。
            (
                t!(app::actions::whole_row),
                (!rows.is_empty()).then(|| SharedString::from(rows.join("\n"))),
            ),
        ]
    }

    pub(super) fn copy_items(&self, cx: &App) -> Vec<Item<Command>> {
        let rows_have_commands = self.rows_show_commands(cx);
        self.copy_values(cx)
            .into_iter()
            .enumerate()
            // 照 `copy_values` 的順序：第 3 個是命令列、第 4 個是整列。
            .map(|(at, (label, value))| {
                let secret = at == 3 || (at == 4 && rows_have_commands);
                let command = if secret {
                    Command::CopyCommandLine
                } else {
                    Command::CopyText
                };
                item(label, value.map(command))
            })
            .collect()
    }

    /// 清單現在有顯示命令列那一欄：整列複製會帶出去。
    fn rows_show_commands(&self, cx: &App) -> bool {
        self.table().is_some_and(|table| {
            let columns = &table.read(cx).columns;
            columns
                .iter()
                .any(|c| c.visible && c.id == Field::CommandLine.id())
        })
    }

    /// 放到剪貼簿；看不見的控制字元跟畫面一樣換成標記。含命令列的提醒一句。
    pub(super) fn put_on_clipboard(&mut self, text: &str, commands: bool, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(crate::ui::for_copy(text)));
        if commands {
            self.notice = Some(t!(app::actions::secrets_note).into());
            cx.notify();
        }
    }

    /// 清單上的 Ctrl+C：複製選到的整列。
    pub(super) fn copy_rows(&mut self, cx: &mut Context<Self>) {
        let [.., (_, Some(rows))] = self.copy_values(cx) else {
            return;
        };
        let commands = self.rows_show_commands(cx);
        self.put_on_clipboard(&rows, commands, cx);
    }

    /// Ctrl+C：焦點在搜尋框就複製搜尋的字（有反白的部分由輸入框自己處理）。
    pub(super) fn copy_search(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if !self.search.read(cx).focus_handle(cx).is_focused(window) {
            return false;
        }
        let text = self.search.read(cx).value();
        if !text.is_empty() {
            self.put_on_clipboard(&text, false, cx);
        }
        true
    }

    /// 游標那一列的「展開／摺疊」。
    fn expander_item(&self, table: &Entity<DataTable>, cx: &App) -> Option<(Item<Command>, bool)> {
        let table = table.read(cx);
        let cursor = table.selection.cursor()?;
        let row = table.rows.iter().find(|r| &r.key == cursor)?;
        let label = if row.expander? {
            t!(app::actions::collapse)
        } else {
            t!(app::actions::expand)
        };
        let item = Item::new(label, Command::Toggle(row.key.clone())).keys("Enter");
        Some((item, row.group))
    }

    fn sub_row_items(&self, key: ProcessKey, service: bool, name: &Text) -> Vec<Item<Command>> {
        if service {
            let display = self
                .process(key)
                .and_then(|p| p.services.iter().find(|s| s.0 == *name))
                .map_or_else(|| name.clone(), |s| s.1.clone());
            let stop = Action::Service {
                name: name.to_string(),
                op: ServiceOp::Stop,
            };
            vec![
                perform_item(t!(app::actions::stop), Some(stop)),
                perform_item(
                    t!(app::actions::open_services),
                    Some(Action::Open(Tool::ServicesConsole)),
                ),
                perform_item(
                    t!(app::actions::search_online),
                    Some(Action::SearchOnline {
                        query: display.to_string(),
                    }),
                ),
            ]
        } else {
            let op = |label, op| perform_item(label, Some(Action::Window { key, op }));
            vec![
                op(t!(app::actions::switch_to), WindowOp::SwitchTo),
                op(t!(app::actions::bring_to_front), WindowOp::BringToFront),
                op(t!(app::actions::minimize), WindowOp::Minimize),
                op(t!(app::actions::maximize), WindowOp::Maximize),
                item(
                    t!(app::actions::end_task),
                    Some(Command::Request(vec![Action::EndProcess { key }])),
                ),
            ]
        }
    }

    fn debug_item(&self, key: Option<ProcessKey>) -> Item<Command> {
        let action = key
            .filter(|_| self.backend.debugger_available())
            .map(|key| Action::Debug { key });
        perform_item(t!(app::actions::debug), action)
    }

    /// 傾印與（System 才有的）即時核心傾印。
    fn dump_items(&self, key: Option<ProcessKey>) -> Vec<Item<Command>> {
        let system = key
            .and_then(|k| self.process(k))
            .is_some_and(|p| p.info.image.eq_ignore_ascii_case("System"));
        let mut items = vec![item(
            t!(app::actions::create_dump),
            key.filter(|_| !system).map(Command::Dump),
        )];
        if system {
            // Windows 沒有公開的做法，開內建的工作管理員做。
            items.push(perform_item(
                t!(app::actions::create_kernel_dump),
                Some(Action::Open(Tool::BuiltInTaskManager)),
            ));
        }
        items
    }

    fn process_menu(&self, table: &Entity<DataTable>, cx: &App) -> Vec<Item<Command>> {
        if let Some(RowKey::Sub(key, service, name, _)) = self.picked_key(cx) {
            return self.sub_row_items(key, service, &name);
        }
        let mut items = Vec::new();
        if let Some((expander, group)) = self.expander_item(table, cx) {
            items.push(expander);
            if group {
                return items;
            }
        }
        let single = self.single(cx);
        items.extend([
            perform_item(t!(app::actions::switch_to), self.switch_to(cx)),
            item(
                t!(app::actions::restart),
                self.restart_action(cx).map(|a| Command::Request(vec![a])),
            ),
            self.end_item(cx).keys("Delete"),
            Item::Separator,
        ]);
        let settings = &self.settings;
        for (field, percent, as_percent, as_value) in [
            (
                Field::Memory,
                settings.memory_percent,
                t!(app::actions::memory_as_percent),
                t!(app::actions::memory_as_value),
            ),
            (
                Field::Disk,
                settings.disk_percent,
                t!(app::actions::disk_as_percent),
                t!(app::actions::disk_as_value),
            ),
            (
                Field::Network,
                settings.network_percent,
                t!(app::actions::network_as_percent),
                t!(app::actions::network_as_value),
            ),
        ] {
            items.extend([
                Item::new(as_percent, Command::ResourcePercent(field, true)).checked(percent),
                Item::new(as_value, Command::ResourcePercent(field, false)).checked(!percent),
            ]);
        }
        items.extend([
            perform_item(
                t!(app::actions::feedback),
                Some(Action::Open(Tool::FeedbackHub)),
            ),
            Item::Separator,
            self.efficiency_item(cx),
        ]);
        items.extend(self.background_item(single));
        items.push(self.debug_item(single));
        items.extend(self.dump_items(single));
        items.extend([
            Item::Separator,
            item(
                t!(app::actions::go_to_details),
                single.map(Command::GoToDetails),
            ),
            item(
                t!(app::actions::show_curve),
                self.curve_target(cx).map(Command::ShowCurve),
            ),
            item(t!(app::actions::origin), single.map(Command::Origin)),
        ]);
        items.extend(self.shell_items(cx));
        items
    }

    fn details_menu(&self, table: &Entity<DataTable>, cx: &App) -> Vec<Item<Command>> {
        let mut items = Vec::new();
        if let Some((expander, _)) = self.expander_item(table, cx) {
            items.push(expander);
            items.push(Item::Separator);
        }
        let keys = self.targets(cx);
        let single = self.single(cx);
        let process = single.and_then(|k| self.process(k));
        let uac = process.and_then(|p| match p.info.traits.uac_virtualization.get()?.as_ref() {
            i18n::code::ENABLED => Some(true),
            i18n::code::DISABLED => Some(false),
            _ => None,
        });
        let uac_action = single
            .zip(uac)
            .map(|(key, on)| Command::Request(vec![Action::SetUacVirtualization { key, on: !on }]));
        items.extend([
            self.end_item(cx).keys("Delete"),
            item(
                t!(app::actions::end_tree),
                (!keys.is_empty()).then(|| Command::EndTrees(keys.clone())),
            ),
            item(
                t!(app::actions::restart),
                self.restart_action(cx).map(|a| Command::Request(vec![a])),
            ),
            self.efficiency_item(cx),
        ]);
        items.extend(self.background_item(single));
        items.extend([
            item(
                t!(app::actions::set_priority),
                single.map(Command::PriorityMenu),
            ),
            item(
                t!(app::actions::set_affinity),
                single.map(Command::Affinity),
            ),
            Item::Separator,
            item(
                t!(app::actions::show_curve),
                self.curve_target(cx).map(Command::ShowCurve),
            ),
            item(t!(app::actions::wait_chain), single.map(Command::WaitChain)),
            item(t!(app::actions::origin), single.map(Command::Origin)),
            self.debug_item(single),
            item(t!(app::actions::uac), uac_action).checked(uac == Some(true)),
        ]);
        items.extend(self.dump_items(single));
        items.push(Item::Separator);
        items.extend(self.shell_items(cx));
        let services = process.is_some_and(|p| !p.services.is_empty());
        items.extend([
            item(
                t!(app::actions::go_to_services),
                single.filter(|_| services).map(Command::GoToServices),
            ),
            perform_item(
                t!(app::actions::feedback),
                Some(Action::Open(Tool::FeedbackHub)),
            ),
        ]);
        items
    }

    pub(super) fn priority_items(&self, key: ProcessKey) -> Vec<Item<Command>> {
        let current = self
            .process(key)
            .and_then(|p| p.counters.base_priority.get().copied());
        PRIORITIES
            .iter()
            .map(|&priority| {
                Item::new(
                    priority.label(),
                    Command::Request(vec![Action::SetPriority { key, priority }]),
                )
                .checked(current == Some(priority))
            })
            .collect()
    }

    fn startup_menu(&self, table: &Entity<DataTable>, cx: &App) -> Vec<Item<Command>> {
        let mut items = Vec::new();
        // 子程序列只有開啟類的。
        if self.picked_startup(cx).is_some() {
            if let Some((expander, _)) = self.expander_item(table, cx) {
                items.push(expander);
            }
            items.push(item(
                t!(app::actions::enable),
                self.button_command("enable", cx),
            ));
            items.push(item(
                t!(app::actions::disable),
                self.button_command("disable", cx),
            ));
        }
        items.extend(self.shell_items(cx));
        items
    }

    fn users_menu(&self, table: &Entity<DataTable>, cx: &App) -> Vec<Item<Command>> {
        if let Some((session, name)) = self.picked_user(cx) {
            let mut items = Vec::new();
            if let Some((expander, _)) = self.expander_item(table, cx) {
                items.push(expander);
            }
            // 切換使用者帳戶＝中斷自己的畫面、回到登入畫面，程式照樣在跑。
            let switch = self.session_action(SessionOp::Disconnect, cx);
            items.extend([
                item(
                    t!(app::actions::connect),
                    Some(Command::Connect(session, name.clone())),
                ),
                item(
                    t!(app::actions::disconnect),
                    self.session_action(SessionOp::Disconnect, cx)
                        .map(|a| Command::Request(vec![a])),
                ),
                item(
                    t!(app::actions::sign_off),
                    self.session_action(SessionOp::Logoff, cx)
                        .map(|a| Command::Request(vec![a])),
                ),
                item(
                    t!(app::actions::send_message),
                    Some(Command::SendMessage(session, name)),
                ),
                perform_item(t!(app::actions::switch_user), switch),
                perform_item(
                    t!(app::actions::manage_users),
                    Some(Action::Open(Tool::UserAccounts)),
                ),
            ]);
            return items;
        }
        let single = self.single(cx);
        let mut items = vec![
            perform_item(t!(app::actions::switch_to), self.switch_to(cx)),
            item(
                t!(app::actions::end_task),
                single.map(|_| Command::Request(self.end_actions(cx))),
            )
            .keys("Delete"),
            item(
                t!(app::actions::go_to_details),
                single.map(Command::GoToDetails),
            ),
        ];
        items.extend(self.shell_items(cx));
        items
    }

    fn services_menu(&self, cx: &App) -> Vec<Item<Command>> {
        let Some(service) = self.picked_service(cx) else {
            return Vec::new();
        };
        vec![
            item(t!(app::actions::start), self.button_command("start", cx)),
            item(t!(app::actions::stop), self.button_command("stop", cx)),
            item(
                t!(app::actions::restart),
                self.button_command("restart", cx),
            ),
            item(
                t!(app::actions::open_services),
                self.button_command("open-services", cx),
            ),
            item(
                t!(app::actions::recent_stops),
                Some(Command::ServiceEvents(
                    service.name.clone(),
                    service.description.clone(),
                )),
            ),
            perform_item(
                t!(app::actions::search_online),
                Some(Action::SearchOnline {
                    query: service.name.to_string(),
                }),
            ),
            item(
                t!(app::actions::go_to_details),
                service.process_key.map(Command::ServiceDetails),
            ),
        ]
    }

    /// 連線與本地 AI。
    fn short_menu(&self, table: &Entity<DataTable>, cx: &App) -> Vec<Item<Command>> {
        let mut items: Vec<Item<Command>> = self
            .expander_item(table, cx)
            .map(|(expander, _)| expander)
            .into_iter()
            .collect();
        let first = self.targets(cx).first().copied();
        items.extend([
            item(
                t!(app::actions::go_to_details),
                first.map(Command::GoToDetails),
            ),
            self.end_item(cx).keys("Delete"),
        ]);
        items
    }

    fn history_open(&self, cx: &App) -> Option<Action> {
        let item = self.picked_history(cx)?;
        match item.kind {
            HistoryKind::Package => Some(Action::OpenApp {
                attribution_id: item.attribution_id.to_string(),
            }),
            HistoryKind::Program if item.path.contains(':') => Some(Action::OpenApp {
                attribution_id: item.attribution_id.to_string(),
            }),
            _ => None,
        }
    }

    fn history_search(&self, cx: &App) -> Option<Action> {
        self.picked_history(cx).map(|h| Action::SearchOnline {
            query: h.name.to_string(),
        })
    }

    fn history_properties(&self, cx: &App) -> Option<Action> {
        self.picked_history(cx)
            .filter(|h| h.kind == HistoryKind::Program && h.path.contains(':'))
            .map(|h| Action::Properties(Target::Path(h.path.to_string())))
    }

    /// 歷程項目正在跑、有視窗的那個程序。
    fn history_window(&self, cx: &App) -> Option<Action> {
        let item = self.picked_history(cx)?;
        let package = (item.kind == HistoryKind::Package)
            .then(|| tm_core::elevated::app_key(&item.attribution_id));
        let key = self
            .snapshot
            .processes
            .iter()
            .filter(|p| !p.windows.is_empty())
            .find(|p| match &package {
                Some(package) => p
                    .info
                    .traits
                    .package_name
                    .get()
                    .is_some_and(|n| tm_core::elevated::app_key(n) == *package),
                None => p
                    .info
                    .path
                    .get()
                    .is_some_and(|path| path.eq_ignore_ascii_case(&item.path)),
            })?
            .key;
        Some(Action::Window {
            key,
            op: WindowOp::SwitchTo,
        })
    }

    fn history_menu(&self, table: &Entity<DataTable>, cx: &App) -> Vec<Item<Command>> {
        if let Some((expander, _)) = self.expander_item(table, cx) {
            return vec![expander];
        }
        vec![
            perform_item(t!(app::actions::switch_to), self.history_window(cx)),
            perform_item(t!(app::actions::open_app), self.history_open(cx)),
            perform_item(t!(app::actions::search_online), self.history_search(cx)),
            perform_item(t!(app::actions::properties), self.history_properties(cx)),
        ]
    }

    /// 移至詳細資料（指定的程序）。
    pub(super) fn show_details(
        &mut self,
        key: ProcessKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_search(window, cx);
        // 收在合成列裡的要先展開才選得到。
        if let Some(process) = self.process(key) {
            let image = rows::image_key(&process.info.image);
            self.expansion.open_images.insert(image);
        }
        self.show_page(Page::Details, window, cx);
        if let Some(table) = self.table() {
            table.update(cx, |table, cx| {
                table.select(RowKey::Process(key), cx);
            });
        }
    }

    pub(super) fn show_service_details(
        &mut self,
        key: ProcessKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.process(key) {
            Some(_) => self.show_details(key, window, cx),
            None => {
                self.notice = Some(t!(app::actions::service_process_gone).into());
                cx.notify();
            }
        }
    }

    /// 移至服務：清單讀到之後選到第一個屬於這個程序的。
    pub(super) fn show_services(
        &mut self,
        key: ProcessKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_search(window, cx);
        self.pending_service = Some(key);
        self.show_page(Page::Services, window, cx);
    }
}

/// 別人取的名稱、命令列：一個值一行，看不見的控制字元換成標記。
fn one_line(value: String) -> String {
    crate::ui::clean(value, false).to_string()
}
