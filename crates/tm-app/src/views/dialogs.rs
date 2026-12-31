//! 有欄位的對話框：執行新工作、傳送訊息、連線密碼、親和性、傾印進度、等候鏈結。

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tm_core::t;

use gpui_kit::TestSupportExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::action::{
    Action, ActionError, Affinity, AffinityInfo, Done, SessionOp, Target, WaitThread,
};
use tm_core::{ProcessKey, Text, format};

use super::{Command, Dialog, Main, POWER_ITEM};
use crate::theme::{self, Palette, SMALL};
use crate::ui::{popup, segment};

const DUMP_POLL: Duration = Duration::from_millis(200);

pub enum Form {
    Run {
        input: Entity<InputState>,
        elevated: bool,
    },
    Message {
        session: u32,
        user: String,
        title: Entity<InputState>,
        body: Entity<InputState>,
    },
    Connect {
        session: u32,
        user: String,
        password: Entity<InputState>,
    },
    Affinity {
        key: ProcessKey,
        info: AffinityInfo,
        group: u16,
        mask: u64,
    },
    Dump {
        written: Arc<AtomicU64>,
        estimate: Arc<AtomicU64>,
        cancel: Arc<AtomicBool>,
    },
    /// 第一次開啟的語言詢問。
    Language,
    /// 幾行唯讀的字。
    Lines(Vec<String>),
    WaitChain {
        /// 鏈結裡出現、現在還在的其他程序。
        others: Vec<(ProcessKey, String)>,
        threads: Vec<WaitThread>,
    },
}

/// 這個群組全部處理器的遮罩。
fn group_mask(info: &AffinityInfo, group: u16) -> u64 {
    info.groups
        .iter()
        .find(|g| g.group == group)
        .map_or(0, |g| {
            g.cpus.iter().fold(0, |mask, cpu| mask | 1u64 << cpu.number)
        })
}

fn wait_lines(threads: &[WaitThread]) -> Vec<String> {
    let mut lines = Vec::new();
    for thread in threads {
        let deadlock = if thread.deadlock {
            t!(app::dialogs::deadlock)
        } else {
            ""
        };
        lines.push(t!(app::dialogs::thread(thread.tid, deadlock)));
        for (depth, node) in thread.nodes.iter().enumerate() {
            let mut line = format!(
                "{}{}",
                t!(app::actions::indent).repeat(depth + 1),
                node.kind
            );
            if let Some(name) = &node.name {
                line.push_str(&format!(" {name}"));
            }
            if let (Some(pid), Some(tid)) = (node.pid, node.tid) {
                line.push_str(&t!(app::dialogs::pid_thread(pid, tid)));
            }
            line.push_str(&t!(app::dialogs::node_status(&node.status)));
            if let Some(ms) = node.wait_ms.filter(|ms| *ms > 0) {
                line.push_str(&t!(app::dialogs::wait_ms(ms)));
            }
            lines.push(line);
        }
    }
    lines
}

impl Main {
    fn input(
        &self,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
    }

    fn ask_form(
        &mut self,
        mut dialog: Dialog,
        form: Form,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = match &form {
            Form::Run { input, .. } => Some(input.clone()),
            Form::Message { title, .. } => Some(title.clone()),
            Form::Connect { password, .. } => Some(password.clone()),
            _ => None,
        };
        // Enter 等於按確定。
        dialog.default_cancel = false;
        dialog.form = Some(form);
        self.ask(dialog, window, cx);
        if let Some(input) = focus {
            let handle = input.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
    }

    pub(super) fn run_new_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.input("", window, cx);
        self.ask_form(
            Dialog::new(
                t!(app::dialogs::new_task),
                t!(app::dialogs::new_task_body),
                t!(app::dialogs::ok),
                Command::Submit,
            ),
            Form::Run {
                input,
                elevated: false,
            },
            window,
            cx,
        );
    }

    pub(super) fn message_dialog(
        &mut self,
        session: u32,
        user: Text,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = self.input(t!(app::dialogs::message_title), window, cx);
        let body = self.input(t!(app::dialogs::message_body), window, cx);
        self.ask_form(
            Dialog::new(
                t!(app::dialogs::send_message),
                t!(app::dialogs::send_to(&user)),
                t!(app::dialogs::send_message),
                Command::Submit,
            ),
            Form::Message {
                session,
                user: user.to_string(),
                title,
                body,
            },
            window,
            cx,
        );
    }

    pub(super) fn connect_dialog(
        &mut self,
        session: u32,
        user: Text,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!(app::dialogs::password))
                .masked(true)
        });
        self.ask_form(
            Dialog::new(
                t!(app::dialogs::connect),
                t!(app::dialogs::password_for(&user)),
                t!(app::dialogs::ok),
                Command::Submit,
            ),
            Form::Connect {
                session,
                user: user.to_string(),
                password,
            },
            window,
            cx,
        );
    }

    pub(super) fn affinity_dialog(
        &mut self,
        key: ProcessKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pending = self.backend.affinity(key);
        let name = self
            .process(key)
            .map(|p| crate::ui::clean(p.info.display_name().into_owned(), false))
            .unwrap_or_default();
        cx.spawn_in(window, async move |this, cx| {
            let result = pending.await;
            let _ = this.update_in(cx, |main, window, cx| match result {
                Ok(info) => {
                    let group = info.current.group;
                    let mask = match info.current.mask {
                        0 => group_mask(&info, group),
                        mask => mask,
                    };
                    main.ask_form(
                        Dialog::new(
                            t!(app::dialogs::affinity),
                            t!(app::dialogs::affinity_body(&name)),
                            t!(app::dialogs::ok),
                            Command::Submit,
                        ),
                        Form::Affinity {
                            key,
                            info,
                            group,
                            mask,
                        },
                        window,
                        cx,
                    );
                }
                Err(ActionError::Cancelled) => {}
                Err(error) => {
                    main.notice = Some(t!(app::dialogs::affinity_failed(&error.message())).into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn power_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pending = self.backend.power_requests();
        cx.spawn_in(window, async move |this, cx| {
            let result = pending.await;
            let _ = this.update_in(cx, |main, window, cx| match result {
                Ok(raw) => {
                    let text: SharedString = tm_core::power_requests::describe(&raw).into();
                    let mut dialog = Dialog::new(
                        POWER_ITEM,
                        text.clone(),
                        t!(app::dialogs::copy),
                        Command::CopyText(text),
                    );
                    dialog.cancel = t!(app::dialogs::close);
                    main.ask(dialog, window, cx);
                }
                Err(ActionError::Cancelled) => {
                    main.notice = Some(t!(app::dialogs::power_cancelled).into());
                    cx.notify();
                }
                Err(error) => {
                    main.notice = Some(t!(app::dialogs::lookup_failed(&error.message())).into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// 標題、說明，下面幾行字，可以整份複製。
    fn lines_dialog(
        &mut self,
        title: &'static str,
        about: String,
        lines: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let copy = format!("{about}\n{}", lines.join("\n"));
        let mut dialog = Dialog::new(
            title,
            about,
            t!(app::dialogs::copy),
            Command::CopyText(copy.into()),
        );
        dialog.cancel = t!(app::dialogs::close);
        dialog.form = Some(Form::Lines(lines));
        self.ask(dialog, window, cx);
    }

    pub(super) fn origin_dialog(
        &mut self,
        key: ProcessKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(process) = self.process(key) else {
            return;
        };
        let name = crate::ui::clean(process.info.display_name().into_owned(), false);
        let about = t!(app::dialogs::about_pid(&name, key.pid));
        let services: Vec<String> = process
            .services
            .iter()
            .map(|(name, display)| t!(app::dialogs::service_pair(name, display)))
            .collect();
        let parents = tm_core::origin::parents(&self.snapshot.processes, key);
        let pending = self.backend.origin(tm_core::origin::OriginQuery {
            image: process.info.image.to_string(),
            path: process.info.path.get().map(ToString::to_string),
            limit: Some(std::time::Duration::from_secs(15)),
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = pending.await;
            let _ = this.update_in(cx, |main, window, cx| {
                // 查不到的那幾段照實寫讀不到。
                let facts = result.unwrap_or_default();
                let lines = tm_core::origin::report(&parents, &services, &facts);
                main.lines_dialog(t!(app::dialogs::origin_title), about, lines, window, cx);
            });
        })
        .detach();
    }

    pub(super) fn service_events_dialog(
        &mut self,
        name: Text,
        display: Text,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pending = self.backend.service_events(&name, &display);
        cx.spawn_in(window, async move |this, cx| {
            let result = pending.await;
            let _ = this.update_in(cx, |main, window, cx| {
                let lines = match result {
                    Ok(Some(events)) if events.is_empty() => {
                        vec![t!(app::dialogs::no_events).to_owned()]
                    }
                    Ok(Some(events)) => events
                        .iter()
                        .map(|e| t!(app::dialogs::event_line(&e.at, &e.what)))
                        .collect(),
                    _ => vec![t!(app::dialogs::events_unreadable).to_owned()],
                };
                let about = t!(app::dialogs::events_about(
                    &crate::ui::clean(name.to_string(), false),
                    &crate::ui::clean(display.to_string(), false)
                ));
                main.lines_dialog(t!(app::dialogs::events_title), about, lines, window, cx);
            });
        })
        .detach();
    }

    pub(super) fn wait_chain_dialog(
        &mut self,
        key: ProcessKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pending = self.backend.wait_chain(key);
        let name = self
            .process(key)
            .map(|p| crate::ui::clean(p.info.display_name().into_owned(), false))
            .unwrap_or_default();
        cx.spawn_in(window, async move |this, cx| {
            let result = pending.await;
            let _ = this.update_in(cx, |main, window, cx| match result {
                Ok(threads) => {
                    let mut others: Vec<(ProcessKey, String)> = Vec::new();
                    for node in threads.iter().flat_map(|t| &t.nodes) {
                        // 認建立時間：同一個 PID 換了程式就不列。
                        let Some(other) = node.process else {
                            continue;
                        };
                        if other == key || others.iter().any(|o| o.0 == other) {
                            continue;
                        }
                        if let Some(p) = main.process(other) {
                            others.push((other, p.info.display_name().into_owned()));
                        }
                    }
                    let mut dialog = Dialog::new(
                        t!(app::dialogs::wait_chain),
                        t!(app::dialogs::about_pid(&name, key.pid)),
                        t!(app::dialogs::end_process),
                        Command::Request(vec![Action::EndProcess { key }]),
                    );
                    dialog.cancel = t!(app::dialogs::close);
                    dialog.form = Some(Form::WaitChain { others, threads });
                    main.ask(dialog, window, cx);
                }
                Err(ActionError::Cancelled) => {}
                Err(error) => {
                    main.notice = Some(t!(app::dialogs::wait_failed(&error.message())).into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// 傾印：選位置、顯示進度、可以取消。
    pub(super) fn dump_process(
        &mut self,
        key: ProcessKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(image) = self.process(key).map(|p| p.info.image.clone()) else {
            return;
        };
        let suggested = PathBuf::from(self.backend.suggest_dump_path(&image));
        let folder = suggested.parent().map(PathBuf::from).unwrap_or_default();
        let name = suggested
            .file_name()
            .map(|n| n.to_string_lossy().into_owned());
        let picked = cx.prompt_for_new_path(&folder, name.as_deref());
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else {
                return;
            };
            let path = path.display().to_string();
            let _ = this.update_in(cx, |main, window, cx| {
                main.start_dump(key, path, window, cx);
            });
        })
        .detach();
    }

    fn start_dump(
        &mut self,
        key: ProcessKey,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let job = self.backend.dump(key, path.clone());
        let mut dialog = Dialog::new(t!(app::dialogs::dumping), path, "", Command::Close);
        dialog.cancel = t!(app::dialogs::cancel);
        dialog.form = Some(Form::Dump {
            written: job.written.clone(),
            estimate: job.estimate.clone(),
            cancel: job.cancel.clone(),
        });
        self.ask(dialog, window, cx);
        let cancel = job.cancel.clone();
        let mut result = job.result;
        cx.spawn_in(window, async move |this, cx| {
            let result = loop {
                if let Some(result) = result.try_take() {
                    break result;
                }
                cx.background_executor().timer(DUMP_POLL).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    cancel.store(true, Ordering::Relaxed);
                    return;
                }
            };
            let _ = this.update_in(cx, |main, window, cx| {
                // 進度框還開著的話收掉。
                if matches!(
                    main.dialog.as_ref().and_then(|d| d.form.as_ref()),
                    Some(Form::Dump { cancel: open, .. }) if Arc::ptr_eq(open, &cancel)
                ) {
                    main.close_overlay(window, cx);
                }
                match result {
                    Ok(Done::Dumped { path, bytes }) => {
                        let mut dialog = Dialog::new(
                            t!(app::dialogs::dumped),
                            format!("{path}\n{}", format::bytes(bytes)),
                            t!(app::dialogs::open_location),
                            Command::Do(vec![Action::OpenFileLocation(Target::Path(path))]),
                        );
                        dialog.cancel = t!(app::dialogs::ok);
                        main.ask(dialog, window, cx);
                    }
                    Ok(_) | Err(ActionError::Cancelled) => {}
                    Err(error) => {
                        main.notice = Some(t!(app::dialogs::dump_failed(&error.message())).into());
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// 表單按了確定。
    pub(super) fn submit(&mut self, form: Form, window: &mut Window, cx: &mut Context<Self>) {
        let value = |input: &Entity<InputState>, cx: &App| input.read(cx).value().to_string();
        match form {
            Form::Run { input, elevated } => {
                let command = value(&input, cx).trim().to_owned();
                if !command.is_empty() {
                    self.perform(vec![Action::Run { command, elevated }], window, cx);
                }
            }
            Form::Message {
                session,
                user,
                title,
                body,
            } => {
                let op = SessionOp::Message {
                    title: value(&title, cx),
                    body: value(&body, cx),
                };
                self.perform(vec![Action::Session { session, user, op }], window, cx);
            }
            Form::Connect {
                session,
                user,
                password,
            } => {
                let op = SessionOp::Connect {
                    password: value(&password, cx),
                };
                self.perform(vec![Action::Session { session, user, op }], window, cx);
            }
            Form::Affinity {
                key, group, mask, ..
            } => {
                if mask != 0 {
                    let affinity = Affinity { group, mask };
                    self.request(vec![Action::SetAffinity { key, affinity }], window, cx);
                }
            }
            Form::Dump { .. } | Form::WaitChain { .. } | Form::Lines(_) | Form::Language => {}
        }
    }

    /// 焦點在按鈕（或開關）上：Enter 是按它，不是對話框的預設。
    pub(super) fn button_focused(&self, window: &Window, cx: &App) -> bool {
        let Some(focused) = window.focused(cx) else {
            return false;
        };
        let inputs = match self.dialog.as_ref().and_then(|d| d.form.as_ref()) {
            Some(Form::Run { input, .. }) => vec![input],
            Some(Form::Message { title, body, .. }) => vec![title, body],
            Some(Form::Connect { password, .. }) => vec![password],
            _ => Vec::new(),
        };
        focused != self.overlay_focus
            && !inputs
                .into_iter()
                .any(|input| input.read(cx).focus_handle(cx) == focused)
    }

    fn browse(&mut self, input: Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t!(app::dialogs::open).into()),
        });
        cx.spawn_in(window, async move |_, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(path) = paths.first()
            {
                // 路徑有空白也認得。
                let text = format!("\"{}\"", path.display());
                let _ = cx.update(|window, cx| {
                    input.update(cx, |input, cx| input.set_value(text, window, cx));
                });
            }
        })
        .detach();
    }

    /// 對話框裡的欄位。
    pub(super) fn form_body(
        &self,
        form: &Form,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let column = || div().flex().flex_col().gap(px(8.));
        match form {
            Form::Run { input, elevated } => {
                let field = input.clone();
                let this = cx.weak_entity();
                column()
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(div().flex_1().min_w_0().child(Input::new(input).small()))
                            .child(
                                popup::button("browse", t!(app::dialogs::browse), false, colors)
                                    .tab_index(0)
                                    .test_support()
                                    .on_click(cx.listener(move |m, _, w, cx| {
                                        m.browse(field.clone(), w, cx)
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                Switch::new("run-elevated")
                                    .small()
                                    .checked(*elevated)
                                    .on_click(move |value: &bool, _, cx| {
                                        let value = *value;
                                        let _ = this.update(cx, |main, cx| {
                                            if let Some(Form::Run { elevated, .. }) =
                                                main.dialog.as_mut().and_then(|d| d.form.as_mut())
                                            {
                                                *elevated = value;
                                            }
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(t!(app::dialogs::create_elevated)),
                    )
                    .into_any_element()
            }
            Form::Message { title, body, .. } => column()
                .child(Input::new(title).small())
                .child(Input::new(body).small())
                .into_any_element(),
            Form::Connect { password, .. } => column()
                .child(Input::new(password).small())
                .into_any_element(),
            Form::Affinity {
                info, group, mask, ..
            } => self.affinity_body(info, *group, *mask, colors, cx),
            Form::Dump {
                written, estimate, ..
            } => {
                let done = written.load(Ordering::Relaxed);
                let share =
                    (done as f32 / estimate.load(Ordering::Relaxed).max(1) as f32).min(0.99);
                column()
                    .child(
                        div()
                            .h(px(6.))
                            .w_full()
                            .rounded(px(3.))
                            .bg(colors.hover)
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(share))
                                    .rounded(px(3.))
                                    .bg(colors.accent),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(SMALL))
                            .text_color(colors.muted)
                            .child(t!(app::dialogs::written(&format::bytes(done)))),
                    )
                    .into_any_element()
            }
            Form::Language => self.language_choices(colors, cx),
            Form::Lines(lines) => {
                let mut list = div().id("lines").flex().flex_col().text_size(px(SMALL));
                for line in lines {
                    list = list.child(
                        div()
                            .flex_shrink_0()
                            .child(crate::ui::clean(line.clone(), false)),
                    );
                }
                list.test_support().into_any_element()
            }
            Form::WaitChain { others, threads } => {
                let mut list = div()
                    .id("wait-chain")
                    .flex()
                    .flex_col()
                    .text_size(px(SMALL));
                if threads.is_empty() {
                    list = list.child(t!(app::dialogs::waiting_nothing));
                }
                for line in wait_lines(threads) {
                    list = list.child(div().flex_shrink_0().child(crate::ui::clean(line, false)));
                }
                let mut body = column().child(list.test_support());
                for (index, (key, name)) in others.iter().enumerate() {
                    let key = *key;
                    body = body.child(
                        div().flex().child(
                            popup::button(
                                "end-other",
                                t!(app::dialogs::end_named(name, key.pid)),
                                false,
                                colors,
                            )
                            .id(("end-other", index))
                            .tab_index(0)
                            .max_w_full()
                            .min_w_0()
                            .test_support()
                            .on_click(cx.listener(
                                move |m, _, w, cx| {
                                    m.run(Command::Request(vec![Action::EndProcess { key }]), w, cx)
                                },
                            )),
                        ),
                    );
                }
                body.into_any_element()
            }
        }
    }

    fn affinity_body(
        &self,
        info: &AffinityInfo,
        group: u16,
        mask: u64,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let set = |m: &mut Main, change: &dyn Fn(&AffinityInfo, &mut u16, &mut u64)| {
            if let Some(Form::Affinity {
                info, group, mask, ..
            }) = m.dialog.as_mut().and_then(|d| d.form.as_mut())
            {
                change(info, group, mask);
            }
        };
        let check = |id: ElementId, label: String, on: bool| {
            div()
                .id(id)
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(8.))
                .py(px(4.))
                .px(px(8.))
                .rounded(px(theme::ROW_RADIUS))
                .hover(|s| s.bg(colors.hover))
                .child(
                    div()
                        .size(px(14.))
                        .flex_shrink_0()
                        .rounded(px(4.))
                        .border_1()
                        .border_color(if on { colors.accent } else { colors.muted })
                        .when(on, |d| d.bg(colors.accent)),
                )
                .child(label)
        };
        let mut body = div().flex().flex_col().gap(px(8.));
        if info.groups.len() > 1 {
            let mut groups = div().flex().flex_wrap().gap(px(6.));
            for g in &info.groups {
                let id = g.group;
                groups = groups.child(
                    segment(
                        ("group", usize::from(id)),
                        t!(app::dialogs::processor_group(id)),
                        id == group,
                        colors,
                    )
                    .on_click(cx.listener(move |m, _, _, cx| {
                        set(m, &|info, group, mask| {
                            *group = id;
                            *mask = group_mask(info, id);
                        });
                        cx.notify();
                    })),
                );
            }
            body = body.child(groups);
        }
        let all = group_mask(info, group);
        let mut list = div().id("affinity-cpus").flex().flex_col().child(
            check(
                "cpu-all".into(),
                t!(app::dialogs::all_processors).to_owned(),
                mask == all,
            )
            .test_support()
            .on_click(cx.listener(move |m, _, _, cx| {
                set(m, &|_, _, mask| {
                    *mask = if *mask == all { 0 } else { all };
                });
                cx.notify();
            })),
        );
        for cpu in info
            .groups
            .iter()
            .filter(|g| g.group == group)
            .flat_map(|g| &g.cpus)
        {
            let bit = 1u64 << cpu.number;
            list = list.child(
                check(
                    ElementId::from(("cpu", usize::from(cpu.number))),
                    t!(app::dialogs::cpu_node(cpu.number, cpu.node)),
                    mask & bit != 0,
                )
                .test_support()
                .on_click(cx.listener(move |m, _, _, cx| {
                    set(m, &|_, _, mask| *mask ^= bit);
                    cx.notify();
                })),
            );
        }
        body.child(list.test_support()).into_any_element()
    }
}
