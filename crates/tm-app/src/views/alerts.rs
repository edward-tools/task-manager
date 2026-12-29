//! 超過門檻提醒：判斷在 `tm_core::alert`，這裡只管顯示、通知與設定。

use gpui_kit::TestSupportExt as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::*;
use tm_core::alert::{Alert, AlertSettings, Kind, Watcher};
use tm_core::settings::UpdateSpeed;
use tm_core::{ProcessKey, Snapshot, format};

use super::settings::{card, heading};
use super::{Command, Device, Main, Notified, Page};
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
}

#[derive(Default)]
pub(super) struct AlertUi {
    watcher: Watcher,
    /// (對象, 一行字)。
    lines: Vec<(Kind, String)>,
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
    }
}

/// 記憶體不足時連占最多的程式一起寫。
fn line(alert: &Alert) -> String {
    if alert.top.is_empty() {
        return alert.text.clone();
    }
    let top: Vec<String> = alert
        .top
        .iter()
        .map(|(name, bytes)| format!("{name} {}", format::bytes(*bytes)))
        .collect();
    format!("{}。占最多：{}", alert.text, top.join("、"))
}

type Read = fn(&AlertSettings) -> Option<u64>;
type Write = fn(&mut AlertSettings, Option<u64>);

/// 一個門檻：開關加減號。
struct Limit {
    ids: [&'static str; 3],
    title: &'static str,
    note: &'static str,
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
        title: "整台電腦的 CPU",
        note: "使用率到這個數字以上",
        read: |a| read_percent(a.cpu_percent),
        write: |a, v| a.cpu_percent = v.map(|v| v as f32),
        start: 90,
        step: 5,
        range: (5, 100),
        show: percent,
    },
    Limit {
        ids: ["alert-memory", "alert-memory-less", "alert-memory-more"],
        title: "記憶體不足",
        note: "已使用到這個比例以上，並列出占最多的程式",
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
        title: "單一程式的 CPU",
        note: "占整台電腦到這個比例以上",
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
        title: "單一程式的記憶體",
        note: "用到這麼多以上",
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
        title: "磁碟剩不到",
        note: "任何一個磁碟代號的剩餘空間比這個少",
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
            return;
        }
        let Some(first) = alerts.first() else {
            return;
        };
        for alert in &alerts {
            self.alerts.lines.retain(|(kind, _)| *kind != alert.kind);
            self.alerts.lines.push((alert.kind, line(alert)));
        }
        let extra = self.alerts.lines.len().saturating_sub(LINES);
        self.alerts.lines.drain(..extra);
        let first = target(first.kind);
        self.alerts.target = Some(first);
        // 停在不會每秒重畫的頁面也要看得到。
        cx.notify();
        // 兩個視窗只有記錄者發通知；剛發過就不再發。
        let now = snapshot.at_ms;
        let recent = self
            .alerts
            .toasted_at
            .is_some_and(|at| now.saturating_sub(at) < TOAST_EVERY_MS);
        if notify && !recent {
            self.alerts.toasted_at = Some(now);
            let body: Vec<String> = alerts.iter().map(line).collect();
            self.notify(
                Notified::Alert(first),
                "工作管理員 TM 提醒",
                &body.join("\n"),
            );
        }
    }

    pub(super) fn alert_text(&self) -> Option<String> {
        let lines: Vec<String> = self
            .alerts
            .lines
            .iter()
            .map(|(_, text)| format!("提醒：{}", crate::ui::clean(text.clone(), false)))
            .collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    pub(super) fn dismiss_alerts(&mut self, cx: &mut Context<Self>) {
        self.alerts.lines.clear();
        cx.notify();
    }

    /// 關掉提醒：列出來的收掉。
    pub(super) fn clear_alerts(&mut self, cx: &mut Context<Self>) {
        if !self.alerts.lines.is_empty() {
            cx.notify();
        }
        self.alerts.lines.clear();
        self.alerts.target = None;
    }

    /// 暫停：持續時間重新起算。
    pub(super) fn interrupt_alerts(&mut self) {
        self.alerts.watcher.interrupt();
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
            return control.child(div().text_color(colors.muted).child("不看"));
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
            .child(step(more_id, "＋", more, cx));
        control
    }

    pub(super) fn alert_settings(&self, colors: Palette, cx: &mut Context<Self>) -> Vec<Div> {
        let settings = &self.settings.alerts;
        let mut list = vec![
            heading("提醒"),
            card(
                "超過門檻時提醒我",
                "列在視窗上方，另外發 Windows 通知（全螢幕或勿擾時照 Windows 的規則）。暫停更新時不提醒。",
                self.alert_switch("alerts", settings.enabled, |a, on| a.enabled = on, cx),
                colors,
            ),
        ];
        if !settings.enabled {
            return list;
        }
        for limit in &LIMITS {
            let control = self.limit_control(limit, colors, cx);
            list.push(card(limit.title, limit.note, control, colors));
        }
        let mut times = div().flex().flex_wrap().gap(px(6.));
        for (seconds, label) in [
            (10, "10 秒"),
            (30, "30 秒"),
            (60, "1 分鐘"),
            (300, "5 分鐘"),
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
        list.push(card("持續多久才提醒", "短暫衝高不算", times, colors));
        list
    }
}
