//! 超過門檻提醒：判斷在 `tm_core::alert`，這裡只管顯示、通知與設定。

use gpui_kit::TestSupportExt as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::action::Action;
use tm_core::alert::{self, Alert, AlertSettings, Kind, Past, Watcher};
use tm_core::incident::Trigger;
use tm_core::model::Text;
use tm_core::settings::UpdateSpeed;
use tm_core::slow::{Cause, Judge, Slow};
use tm_core::t;
use tm_core::{ProcessKey, Snapshot};

use super::settings::{card, heading};
use super::{Command, Device, Dialog, Main, Notified, Page, longview};
use crate::theme::Palette;
use crate::ui::{popup, segment};

/// 兩則 Windows 通知至少隔這麼久；中間的只列在視窗上方。
const TOAST_EVERY_MS: u64 = 60_000;
/// 提醒列最多留幾件。
const LINES: usize = 3;
const GB: u64 = 1024 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Target {
    Cpu,
    Memory,
    Process(ProcessKey),
    Disk(u32),
    /// 效能頁時間軸上的那一刻（嚴重事件）。
    Moment(u64),
}

struct Line {
    kind: Kind,
    /// 說了什麼；句子在畫的時候照目前語言組。
    record: alert::Record,
    /// 單一程式的提醒：執行檔路徑。
    path: Option<Text>,
    /// 嚴重事件的提醒：（哪一種 `serious::Group::key`, 發生的時刻）。
    serious: Option<(String, u64)>,
}

impl Line {
    fn target(&self) -> Target {
        match self.serious {
            Some((_, at_ms)) => Target::Moment(at_ms),
            None => target(self.kind),
        }
    }
}

#[derive(Default)]
pub(super) struct AlertUi {
    watcher: Watcher,
    lines: Vec<Line>,
    /// 過去的提醒，由舊到新。
    pub past: Vec<Past>,
    judge: Judge,
    /// 「為什麼慢」那一行；正常時是 `None`。
    pub slow: Option<Slow>,
    toasted_at: Option<u64>,
    /// 提醒列「查看」要去的地方。
    target: Option<Target>,
}

fn target(kind: Kind) -> Target {
    match kind {
        Kind::Cpu => Target::Cpu,
        Kind::Memory => Target::Memory,
        Kind::ProcessCpu(key) | Kind::ProcessMemory(key) => Target::Process(key),
        Kind::Disk(_, number) => Target::Disk(number),
        // 效能頁的時間軸看得到那一刻。
        Kind::Serious(_) => Target::Cpu,
    }
}

type Read = fn(&AlertSettings) -> Option<u64>;
type Write = fn(&mut AlertSettings, Option<u64>);

/// 一個門檻：開關加減號。
struct Limit {
    ids: [&'static str; 3],
    title: fn() -> &'static str,
    note: fn() -> &'static str,
    read: Read,
    write: Write,
    /// 打開時的值、每按一次加減多少、上下限。
    start: u64,
    step: u64,
    range: (u64, u64),
    show: fn(u64) -> String,
}

fn percent(value: u64) -> String {
    format!("{value}%")
}

fn gigabytes(value: u64) -> String {
    format!("{} GB", value / GB)
}

fn read_percent(value: Option<f32>) -> Option<u64> {
    value.map(|v| v.round() as u64)
}

const LIMITS: [Limit; 5] = [
    Limit {
        ids: ["alert-cpu", "alert-cpu-less", "alert-cpu-more"],
        title: || t!(app::alerts::cpu_title),
        note: || t!(app::alerts::cpu_note),
        read: |a| read_percent(a.cpu_percent),
        write: |a, v| a.cpu_percent = v.map(|v| v as f32),
        start: 90,
        step: 5,
        range: (5, 100),
        show: percent,
    },
    Limit {
        ids: ["alert-memory", "alert-memory-less", "alert-memory-more"],
        title: || t!(app::alerts::memory_title),
        note: || t!(app::alerts::memory_note),
        read: |a| read_percent(a.memory_percent),
        write: |a, v| a.memory_percent = v.map(|v| v as f32),
        start: 90,
        step: 5,
        range: (5, 100),
        show: percent,
    },
    Limit {
        ids: [
            "alert-process-cpu",
            "alert-process-cpu-less",
            "alert-process-cpu-more",
        ],
        title: || t!(app::alerts::process_cpu_title),
        note: || t!(app::alerts::process_cpu_note),
        read: |a| read_percent(a.process_cpu_percent),
        write: |a, v| a.process_cpu_percent = v.map(|v| v as f32),
        start: 80,
        step: 5,
        range: (5, 100),
        show: percent,
    },
    Limit {
        ids: [
            "alert-process-memory",
            "alert-process-memory-less",
            "alert-process-memory-more",
        ],
        title: || t!(app::alerts::process_memory_title),
        note: || t!(app::alerts::process_memory_note),
        read: |a| a.process_memory_bytes,
        write: |a, v| a.process_memory_bytes = v,
        start: 4 * GB,
        step: GB,
        range: (GB, 512 * GB),
        show: gigabytes,
    },
    Limit {
        ids: [
            "alert-disk-free",
            "alert-disk-free-less",
            "alert-disk-free-more",
        ],
        title: || t!(app::alerts::disk_title),
        note: || t!(app::alerts::disk_note),
        read: |a| a.disk_free_bytes,
        write: |a, v| a.disk_free_bytes = v,
        start: 10 * GB,
        step: 5 * GB,
        range: (GB, 1000 * GB),
        show: gigabytes,
    },
];

impl Main {
    pub(super) fn check_alerts(
        &mut self,
        snapshot: &Snapshot,
        notify: bool,
        cx: &mut Context<Self>,
    ) {
        // 暫停中按 F5、AI 做完動作還是會有快照進來。
        if self.settings.speed == UpdateSpeed::Paused {
            return;
        }
        let alerts = self.alerts.watcher.check(&self.settings.alerts, snapshot);
        if !self.settings.alerts.enabled {
            self.clear_alerts(cx);
            self.check_serious(snapshot, notify, Vec::new(), cx);
            return;
        }
        let triggers = alerts
            .iter()
            .map(|a| Trigger::Alert(a.record.clone()))
            .collect();
        self.check_serious(snapshot, notify, triggers, cx);
        let Some(first) = alerts.first() else {
            return;
        };
        for alert in &alerts {
            self.alerts.lines.retain(|l| l.kind != alert.kind);
            self.alerts.lines.push(Line {
                kind: alert.kind,
                record: alert.record.clone(),
                path: alert.path.clone(),
                serious: None,
            });
        }
        self.remember_alerts(&alerts, snapshot.at_ms, notify, cx);
        let extra = self.alerts.lines.len().saturating_sub(LINES);
        self.alerts.lines.drain(..extra);
        let first = target(first.kind);
        self.alerts.target = Some(first);
        // 停在不會每秒重畫的頁面也要看得到。
        cx.notify();
        // 兩個視窗只有記錄者發通知；剛發過就不再發。
        self.toast_alerts(&alerts, first, snapshot.at_ms, notify);
    }

    fn toast_alerts(&mut self, alerts: &[Alert], first: Target, now: u64, notify: bool) {
        let recent = self
            .alerts
            .toasted_at
            .is_some_and(|at| now.saturating_sub(at) < TOAST_EVERY_MS);
        if notify && !recent {
            self.alerts.toasted_at = Some(now);
            let body: Vec<String> = alerts.iter().map(Alert::line).collect();
            self.notify(
                Notified::Alert(first),
                t!(app::alerts::toast_title),
                &body.join("\n"),
            );
        }
    }

    /// 嚴重事件提醒與自動存證；`triggers` 是這次跳出來的門檻提醒。只有記錄歷史的那個
    /// 視窗做。
    fn check_serious(
        &mut self,
        snapshot: &Snapshot,
        recording: bool,
        triggers: Vec<Trigger>,
        cx: &mut Context<Self>,
    ) {
        if !recording {
            return;
        }
        let found = self.evidence.tick(
            snapshot.at_ms,
            snapshot,
            &self.history,
            &self.settings.alerts,
            triggers,
        );
        if found.is_empty() {
            return;
        }
        let mut body = Vec::new();
        for one in found {
            let alert = one.alert();
            body.push(alert.line());
            self.alerts.lines.retain(|l| l.kind != alert.kind);
            self.alerts.lines.push(Line {
                kind: alert.kind,
                record: alert.record.clone(),
                path: alert.path.clone(),
                serious: Some((one.group.key(), one.at_ms)),
            });
            // 時間寫事情發生的時候（沒開著時發生的也是）。
            self.remember_alerts(&[alert], one.at_ms, recording, cx);
        }
        let extra = self.alerts.lines.len().saturating_sub(LINES);
        self.alerts.lines.drain(..extra);
        let Some(first) = self.alerts.lines.last().map(Line::target) else {
            return;
        };
        self.alerts.target = Some(first);
        self.refresh_incidents(cx);
        self.notify(
            Notified::Alert(first),
            t!(app::alerts::toast_title),
            &body.join("\n"),
        );
        cx.notify();
    }

    /// 嚴重事件那幾行的「別再提醒」：只關這一種嚴重提醒，程式的用量提醒照舊。
    fn ignore_serious(&mut self, key: &str, cx: &mut Context<Self>) {
        let ignored = &mut self.settings.alerts.serious_ignored;
        if !ignored.iter().any(|k| k == key) {
            ignored.push(key.to_owned());
        }
        self.alerts
            .lines
            .retain(|l| l.serious.as_ref().is_none_or(|s| s.0 != key));
        self.alerts.target = self.alerts.lines.last().map(Line::target);
        self.save(cx);
        cx.notify();
    }

    /// AI 的 `overview` 要跟畫面講同一句：把現在這兩樣交給它。
    pub(super) fn share_screen_state(&mut self) {
        if !self.companion.serving_ai() {
            return;
        }
        let slow = self.alerts.slow.as_ref().map(|s| s.said.clone());
        let lines = self.alerts.lines.iter().map(|l| l.record.clone()).collect();
        self.companion.set_screen(slow, lines);
    }

    pub(super) fn alert_text(&self) -> Option<String> {
        let lines: Vec<String> = self
            .alerts
            .lines
            .iter()
            .map(|l| {
                t!(app::alerts::alert_line(&crate::ui::clean(
                    l.record.line(),
                    false
                )))
            })
            .collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// 只有記錄歷史的那個視窗寫檔；示範模式只留在記憶體。
    fn remember_alerts(
        &mut self,
        alerts: &[Alert],
        at_ms: u64,
        recording: bool,
        cx: &mut Context<Self>,
    ) {
        let new: Vec<Past> = alerts.iter().map(|a| Past::new(at_ms, a)).collect();
        self.keep_past(new, at_ms, recording, cx);
    }

    fn keep_past(&mut self, new: Vec<Past>, now: u64, recording: bool, cx: &mut Context<Self>) {
        if recording
            && self.real_data
            && let Some(folder) = &self.history_dir
            && let Err(error) = alert::add_past(folder, &new, now)
        {
            self.notice = Some(t!(app::alerts::write_failed(&error.to_string())).into());
            cx.notify();
        }
        self.alerts.past.extend(new);
        self.alerts.past.sort_by_key(|p| p.at_ms);
        alert::trim_past(&mut self.alerts.past, now);
    }

    /// 開啟時、看清單前讀一次：別的視窗寫的也看得到。
    pub(super) fn load_past_alerts(&mut self) {
        let Some(folder) = &self.history_dir else {
            return;
        };
        let now = super::now_ms();
        // 手上還沒寫進檔案的（別的視窗占著紀錄）不能被蓋掉。
        if let Ok(mut past) = alert::read_past(folder, now) {
            past.append(&mut self.alerts.past);
            past.sort_by(|a, b| a.at_ms.cmp(&b.at_ms).then_with(|| a.text.cmp(&b.text)));
            past.dedup();
            alert::trim_past(&mut past, now);
            self.alerts.past = past;
        }
    }

    pub(super) fn past_alerts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load_past_alerts();
        let body = if self.alerts.past.is_empty() {
            t!(app::alerts::none_yet).to_owned()
        } else {
            self.alerts
                .past
                .iter()
                .rev()
                .map(|p| {
                    t!(app::alerts::past_line(
                        &longview::when(p.at_ms),
                        &crate::ui::clean(p.line(), false)
                    ))
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        let mut dialog = Dialog::new(t!(app::alerts::past_title), body, "", Command::Close);
        dialog.cancel = t!(app::alerts::close);
        self.ask(dialog, window, cx);
    }

    /// 圖上的記號：`now` 往前 `span` 秒內的提醒。
    pub(super) fn alert_marks(&self, now: u64, span: f32) -> Vec<(f32, SharedString)> {
        self.alerts
            .past
            .iter()
            .filter(|p| p.at_ms <= now && (now - p.at_ms) as f32 / 1000. <= span)
            .map(|p| {
                let text = t!(app::alerts::mark(&longview::when(p.at_ms), &p.line()));
                (
                    (now - p.at_ms) as f32 / 1000.,
                    crate::ui::clean(text, false),
                )
            })
            .collect()
    }

    /// 提醒列的每一行；單一程式的那幾行可以直接處理。
    pub(super) fn alert_lines(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let mut list = div().flex().flex_col().gap(px(4.));
        for (index, line) in self.alerts.lines.iter().enumerate() {
            let text = t!(app::alerts::alert_line(&crate::ui::clean(
                line.record.line(),
                false
            )));
            let mut row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .child(div().flex_1().min_w(px(240.)).child(text));
            if let Kind::ProcessCpu(key) | Kind::ProcessMemory(key) = line.kind {
                let button = |id: &'static str, label: &'static str, enabled: bool| {
                    popup::button((id, index), label, false, colors)
                        .h(px(22.))
                        .min_w(px(64.))
                        .px(px(8.))
                        // 停用的不讓鍵盤停在上面。
                        .when(enabled, |b| b.tab_index(0))
                        .test_support()
                };
                let path = line.path.clone();
                // 做不到的按鈕淡掉、按了沒有動作。
                let process = self.process(key);
                let efficient = process.is_some_and(|p| p.efficiency);
                let gone = process.is_none();
                let label = if efficient {
                    t!(app::alerts::efficiency_on)
                } else {
                    t!(app::alerts::efficiency)
                };
                fn off<E: Styled>(b: E) -> E {
                    b.opacity(0.4)
                }
                row = row
                    .child(
                        button("alert-efficiency", label, !gone && !efficient).map(|b| {
                            if gone || efficient {
                                return off(b);
                            }
                            b.on_click(cx.listener(move |m, _, w, cx| {
                                m.alert_act(Action::SetEfficiency { key, on: true }, w, cx);
                            }))
                        }),
                    )
                    .child(
                        button("alert-end", t!(app::alerts::end_task), !gone).map(|b| {
                            if gone {
                                return off(b);
                            }
                            b.on_click(cx.listener(move |m, _, w, cx| {
                                m.alert_act(Action::EndProcess { key }, w, cx);
                            }))
                        }),
                    )
                    .child(
                        button("alert-ignore", t!(app::alerts::ignore), path.is_some()).map(|b| {
                            if path.is_none() {
                                return off(b);
                            }
                            b.on_click(cx.listener(move |m, _, _, cx| {
                                m.ignore_program(path.clone(), cx);
                            }))
                        }),
                    );
            }
            if let Some((key, _)) = line.serious.clone() {
                // 只有「一直當掉」是針對某個程式。
                let label = if key.starts_with("program:") {
                    t!(app::alerts::ignore)
                } else {
                    t!(timeline::dont_again)
                };
                row = row.child(
                    popup::button(("alert-ignore", index), label, false, colors)
                        .h(px(22.))
                        .min_w(px(64.))
                        .px(px(8.))
                        .tab_index(0)
                        .test_support()
                        .on_click(cx.listener(move |m, _, _, cx| {
                            m.ignore_serious(&key, cx);
                        })),
                );
            }
            list = list.child(row);
        }
        list
    }

    /// 按下去之前核對還是同一個程序（PID 加啟動時間）；之後照平常的確認與保護。
    fn alert_act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let (Action::SetEfficiency { key, .. } | Action::EndProcess { key }) = action else {
            return;
        };
        if self.process(key).is_none() {
            self.notice = Some(t!(app::alerts::gone).into());
            cx.notify();
            return;
        }
        self.request(vec![action], window, cx);
    }

    fn ignore_program(&mut self, path: Option<Text>, cx: &mut Context<Self>) {
        let Some(path) = path else {
            self.notice = Some(t!(app::alerts::no_path).into());
            cx.notify();
            return;
        };
        if !self.settings.alerts.is_ignored(&path) {
            self.settings.alerts.ignored.push(path.to_string());
        }
        self.alerts.lines.retain(|l| {
            l.path
                .as_ref()
                .is_none_or(|p| !p.eq_ignore_ascii_case(&path))
        });
        // 「查看」跳到剩下最後一行指的地方。
        self.alerts.target = self.alerts.lines.last().map(Line::target);
        self.save(cx);
        cx.notify();
    }

    pub(super) fn dismiss_alerts(&mut self, cx: &mut Context<Self>) {
        self.alerts.lines.clear();
        cx.notify();
    }

    /// 關掉提醒：列出來的門檻提醒收掉（嚴重事件另外有自己的開關）。
    pub(super) fn clear_alerts(&mut self, cx: &mut Context<Self>) {
        let before = self.alerts.lines.len();
        self.alerts.lines.retain(|l| l.serious.is_some());
        if self.alerts.lines.len() != before {
            cx.notify();
            self.alerts.target = self.alerts.lines.last().map(Line::target);
        }
        if self.alerts.lines.is_empty() {
            self.alerts.target = None;
        }
    }

    /// 暫停：持續時間重新起算。
    pub(super) fn interrupt_alerts(&mut self) {
        self.alerts.watcher.interrupt();
        self.alerts.judge.reset();
        self.alerts.slow = None;
    }

    /// 「為什麼慢」：跟提醒開不開無關；暫停中不判斷。
    pub(super) fn judge_slow(&mut self, snapshot: &Snapshot, cx: &mut Context<Self>) {
        if self.settings.speed == UpdateSpeed::Paused {
            return;
        }
        let slow = self.alerts.judge.check(snapshot);
        if slow != self.alerts.slow {
            self.alerts.slow = slow;
            cx.notify();
        }
    }

    /// 點那一行：有占最多的程式就跳到它，不然看那張效能卡片。
    fn open_slow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(slow) = &self.alerts.slow else {
            return;
        };
        let target = match (slow.process, slow.cause) {
            (Some(key), _) => Target::Process(key),
            (None, Cause::Memory) => Target::Memory,
            (None, Cause::Cpu | Cause::CpuLimit) => Target::Cpu,
            (None, Cause::Disk(number)) => Target::Disk(number),
        };
        self.go_to_alert(target, window, cx);
    }

    /// 那一行的內容：整句可以點。
    pub(super) fn slow_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let slow = self.alerts.slow.as_ref()?;
        Some(
            div()
                .id("slow-go")
                .cursor_pointer()
                .tab_index(0)
                .test_support()
                .child(crate::ui::clean(slow.text.clone(), false))
                .on_click(cx.listener(|m, _, w, cx| m.open_slow(w, cx)))
                .into_any_element(),
        )
    }

    /// 「查看」：回到最新那件事的頁面。
    pub fn open_alert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(target) = self.alerts.target {
            self.go_to_alert(target, window, cx);
        }
    }

    pub(super) fn go_to_alert(
        &mut self,
        target: Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match target {
            Target::Process(key) => self.show_process(key, window, cx),
            Target::Moment(at_ms) => {
                self.show_page(Page::Performance, window, cx);
                self.run(Command::Device(Device::Cpu), window, cx);
                self.show_moment(at_ms, cx);
            }
            Target::Cpu | Target::Memory | Target::Disk(_) => {
                self.show_page(Page::Performance, window, cx);
                let device = match target {
                    Target::Cpu => Device::Cpu,
                    Target::Disk(number) => Device::Disk(number),
                    _ => Device::Memory,
                };
                self.run(Command::Device(device), window, cx);
            }
        }
    }

    fn change_alerts(&mut self, change: impl FnOnce(&mut AlertSettings), cx: &mut Context<Self>) {
        change(&mut self.settings.alerts);
        if !self.settings.alerts.serious_events {
            self.alerts.lines.retain(|l| l.serious.is_none());
            self.alerts.target = self.alerts.lines.last().map(Line::target);
        }
        if !self.settings.alerts.enabled {
            self.clear_alerts(cx);
        }
        self.save(cx);
    }

    fn alert_switch(
        &self,
        id: &'static str,
        on: bool,
        set: impl Fn(&mut AlertSettings, bool) + 'static,
        cx: &mut Context<Self>,
    ) -> Switch {
        let this = cx.weak_entity();
        Switch::new(id)
            .checked(on)
            .on_click(move |value: &bool, _, cx| {
                let value = *value;
                let _ = this.update(cx, |main, cx| {
                    main.change_alerts(|a| set(a, value), cx);
                });
            })
    }

    fn limit_control(&self, limit: &'static Limit, colors: Palette, cx: &mut Context<Self>) -> Div {
        let value = (limit.read)(&self.settings.alerts);
        let [switch_id, less_id, more_id] = limit.ids;
        let mut control = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(self.alert_switch(
                switch_id,
                value.is_some(),
                move |a, on| (limit.write)(a, on.then_some(limit.start)),
                cx,
            ));
        let Some(value) = value else {
            return control.child(div().text_color(colors.muted).child(t!(app::alerts::off)));
        };
        let step = |id: &'static str, label: &'static str, next: u64, cx: &mut Context<Self>| {
            popup::button(id, label, false, colors)
                .min_w(px(32.))
                .h(px(28.))
                .tab_index(0)
                .test_support()
                .on_click(cx.listener(move |m, _, _, cx| {
                    m.change_alerts(|a| (limit.write)(a, Some(next)), cx);
                }))
        };
        let (low, high) = limit.range;
        let less = value.saturating_sub(limit.step).max(low);
        let more = value.saturating_add(limit.step).min(high);
        control = control
            .child(step(less_id, "−", less, cx))
            .child(
                div()
                    .min_w(px(52.))
                    .flex()
                    .justify_center()
                    .child((limit.show)(value)),
            )
            .child(step(more_id, t!(app::alerts::plus), more, cx));
        control
    }

    pub(super) fn alert_settings(&self, colors: Palette, cx: &mut Context<Self>) -> Vec<Div> {
        let settings = &self.settings.alerts;
        let mut list = vec![
            heading(t!(app::alerts::heading)),
            card(
                t!(app::alerts::enable_title),
                t!(app::alerts::enable_note),
                self.alert_switch("alerts", settings.enabled, |a, on| a.enabled = on, cx),
                colors,
            ),
        ];
        list.push(card(
            t!(timeline::serious_title),
            t!(timeline::serious_note),
            self.alert_switch(
                "alert-serious",
                settings.serious_events,
                |a, on| a.serious_events = on,
                cx,
            ),
            colors,
        ));
        let clear = segment(
            "incidents-clear",
            t!(timeline::incidents_clear),
            false,
            colors,
        )
        .tab_index(0)
        .test_support()
        .on_click(cx.listener(|m, _, w, cx| m.ask_clear_incidents(w, cx)));
        let note = t!(timeline::incidents_note(self.incident_count()));
        let snapshots = card(t!(timeline::incidents_title), note, clear, colors);
        let ignored = !settings.ignored.is_empty() || !settings.serious_ignored.is_empty();
        let past = card(
            t!(app::alerts::history_title),
            t!(app::alerts::history_note),
            segment("past-alerts", t!(app::alerts::view), false, colors)
                .tab_index(0)
                .test_support()
                .on_click(cx.listener(|m, _, w, cx| m.past_alerts(w, cx))),
            colors,
        );
        if !settings.enabled {
            // 提醒關著也看得到紀錄、拿得掉忽略的程式。
            if ignored {
                list.push(self.ignored_card(colors, cx));
            }
            list.push(past);
            list.push(snapshots);
            return list;
        }
        for limit in &LIMITS {
            let control = self.limit_control(limit, colors, cx);
            list.push(card((limit.title)(), (limit.note)(), control, colors));
        }
        let mut times = div().flex().flex_wrap().gap(px(6.));
        for (seconds, label) in [
            (10, t!(app::alerts::seconds_10)),
            (30, t!(app::alerts::seconds_30)),
            (60, t!(app::alerts::minute_1)),
            (300, t!(app::alerts::minutes_5)),
        ] {
            times = times.child(
                segment(
                    SharedString::from(format!("alert-for-{seconds}")),
                    label,
                    settings.for_seconds == seconds,
                    colors,
                )
                .tab_index(0)
                .focus_visible(move |s| s.border_2().border_color(colors.text))
                .test_support()
                .on_click(cx.listener(move |m, _, _, cx| {
                    m.change_alerts(|a| a.for_seconds = seconds, cx);
                })),
            );
        }
        list.push(card(
            t!(app::alerts::duration_title),
            t!(app::alerts::duration_note),
            times,
            colors,
        ));
        list.push(self.ignored_card(colors, cx));
        list.push(past);
        list.push(snapshots);
        list
    }

    fn ask_clear_incidents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = Dialog::new(
            t!(timeline::incidents_title),
            t!(timeline::incidents_clear_body),
            t!(timeline::incidents_clear_ok),
            Command::ClearIncidents,
        );
        self.ask(dialog, window, cx);
    }

    fn ignored_card(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let mut rows = div().flex().flex_col().gap(px(4.)).max_w(px(460.));
        let alerts = &self.settings.alerts;
        if alerts.ignored.is_empty() && alerts.serious_ignored.is_empty() {
            rows = rows.child(div().text_color(colors.muted).child(t!(app::alerts::none)));
        }
        for (index, path) in self.settings.alerts.ignored.iter().enumerate() {
            let remove = path.clone();
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(crate::ui::clean(path.clone(), false)),
                    )
                    .child(
                        popup::button(("unignore", index), t!(app::alerts::remove), false, colors)
                            .h(px(24.))
                            .min_w(px(56.))
                            .tab_index(0)
                            .test_support()
                            .on_click(cx.listener(move |m, _, _, cx| {
                                m.change_alerts(|a| a.ignored.retain(|p| *p != remove), cx);
                            })),
                    ),
            );
        }
        for (index, key) in self.settings.alerts.serious_ignored.iter().enumerate() {
            let remove = key.clone();
            let name = match key.as_str() {
                "crash" => t!(timeline::ignored_crash).to_owned(),
                "disk" => t!(timeline::ignored_disk).to_owned(),
                "hardware" => t!(timeline::ignored_hardware).to_owned(),
                other => t!(timeline::ignored_program(
                    other.strip_prefix("program:").unwrap_or(other)
                )),
            };
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(crate::ui::clean(name, false)),
                    )
                    .child(
                        popup::button(
                            ("unignore-serious", index),
                            t!(app::alerts::remove),
                            false,
                            colors,
                        )
                        .h(px(24.))
                        .min_w(px(56.))
                        .tab_index(0)
                        .test_support()
                        .on_click(cx.listener(move |m, _, _, cx| {
                            m.change_alerts(|a| a.serious_ignored.retain(|k| *k != remove), cx);
                        })),
                    ),
            );
        }
        card(
            t!(app::alerts::ignored_title),
            t!(app::alerts::ignored_note),
            rows,
            colors,
        )
    }
}
