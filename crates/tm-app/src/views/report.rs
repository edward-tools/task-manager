//! 蓋在畫面上的一頁：「整理剛才發生什麼」（E3）與打開的出事存證（E4）。

use std::rc::Rc;

use gpui_kit::TestSupportExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::format;
use tm_core::i18n;
use tm_core::incident::{Incident, SPAN_MS};
use tm_core::report::{self, Kind, Report};
use tm_core::t;

use super::events::{date, without_security};
use super::longview::when;
use super::{Main, now_ms};
use crate::theme::{self, Palette, SMALL};
use crate::ui::chart::{ChartArea, ChartSpec, Curve, Series, chart};
use crate::ui::{clean, line, popup};

#[derive(Clone)]
pub(super) enum Sheet {
    /// `report` 是 `None`：還在整理。
    Report {
        generation: u64,
        report: Option<Rc<Report>>,
    },
    Incident(Rc<Incident>),
}

#[derive(Default)]
pub(super) struct SheetState {
    pub open: Option<Sheet>,
    generation: u64,
    scroll: ScrollHandle,
    area: ChartArea,
}

impl Main {
    fn show_sheet(&mut self, sheet: Sheet, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.capture = None;
        self.sheet.scroll = ScrollHandle::new();
        self.sheet.open = Some(sheet);
        window.focus(&self.overlay_focus, cx);
        cx.notify();
    }

    pub(super) fn show_incident(
        &mut self,
        found: Option<Incident>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match found {
            Some(incident) => self.show_sheet(Sheet::Incident(Rc::new(incident)), window, cx),
            None => {
                self.notice = Some(t!(timeline::incident_gone).into());
                self.refresh_incidents(cx);
                cx.notify();
            }
        }
    }

    /// 整理一段時間發生的事；讀檔與事件記錄都在背景。
    pub(super) fn open_report(
        &mut self,
        from_ms: u64,
        to_ms: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.load_past_alerts();
        self.sheet.generation += 1;
        let generation = self.sheet.generation;
        self.show_sheet(
            Sheet::Report {
                generation,
                report: None,
            },
            window,
            cx,
        );
        let now = now_ms();
        let backend = self.backend.clone();
        let file = self.ai_log_file();
        let folder = self.history_dir.clone();
        let live = self.shown_history().clone();
        let security_off = self.settings.security_off;
        let read = cx.background_executor().spawn(async move {
            let mut events = backend.event_log(file.as_deref(), now);
            tm_core::security::add_to(&mut events, file.as_deref());
            if security_off {
                without_security(&mut events);
            }
            report::load(folder.as_deref(), &live, &events, from_ms, to_ms, now, date)
        });
        cx.spawn(async move |this, cx| {
            let loaded = read.await;
            let _ = this.update(cx, |main, cx| {
                // 期間關掉或換了一份就丟掉。
                let waiting = matches!(
                    main.sheet.open,
                    Some(Sheet::Report { generation: g, .. }) if g == generation
                );
                if !waiting {
                    return;
                }
                match loaded {
                    Ok(report) => {
                        main.sheet.open = Some(Sheet::Report {
                            generation,
                            report: Some(Rc::new(report)),
                        });
                    }
                    Err(error) => {
                        main.sheet.open = None;
                        let why = error.to_string();
                        main.notice = Some(t!(timeline::report_failed(&why)).into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn report_text(&self) -> Option<String> {
        match &self.sheet.open {
            Some(Sheet::Report {
                report: Some(report),
                ..
            }) => Some(report.to_text(when)),
            _ => None,
        }
    }

    fn save_report(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.report_text() else {
            return;
        };
        let folder = std::env::var_os("USERPROFILE")
            .map(|p| std::path::PathBuf::from(p).join("Documents"))
            .unwrap_or_default();
        let name = format!("{}.txt", t!(timeline::report_file));
        let picked = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else {
                return;
            };
            // 記事本看得懂的換行。
            let text = crate::ui::for_copy(&text).replace('\n', "\r\n");
            let written = cx
                .background_executor()
                .spawn(async move { std::fs::write(path, text) })
                .await;
            let _ = this.update(cx, |main, cx| {
                main.notice = Some(match written {
                    Ok(()) => t!(timeline::report_saved).into(),
                    Err(error) => {
                        let why = error.to_string();
                        t!(timeline::report_save_failed(&why)).into()
                    }
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// 整頁（含灰底）；沒開是 `None`。
    pub(super) fn sheet_view(&self, colors: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let sheet = self.sheet.open.as_ref()?;
        let small = |text: String| {
            div()
                .text_size(px(SMALL))
                .text_color(colors.muted)
                .child(clean(text, false))
        };
        let button = |id: &'static str, label: &'static str| {
            popup::button(id, label, false, colors)
                .tab_index(0)
                .test_support()
        };
        let mut footer = Vec::new();
        let (title, body) = match sheet {
            Sheet::Report { report, .. } => {
                let mut body = div().flex().flex_col().gap(px(4.));
                match report {
                    None => {
                        body = body.child(
                            div()
                                .id("report-loading")
                                .test_support()
                                .child(t!(timeline::report_loading)),
                        );
                    }
                    Some(report) => {
                        body = body.child(small(t!(events::list::between(
                            &when(report.from_ms),
                            &when(report.to_ms)
                        ))));
                        if report.entries.is_empty() {
                            body = body.child(
                                div()
                                    .id("report-nothing")
                                    .test_support()
                                    .child(t!(events::report::nothing)),
                            );
                        }
                        for (index, entry) in report.entries.iter().enumerate() {
                            let color = match entry.kind {
                                Kind::Alert => colors.warning,
                                _ => colors.text,
                            };
                            body = body.child(
                                div()
                                    .id(("report-line", index))
                                    .test_support()
                                    .flex()
                                    .items_start()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .w(px(118.))
                                            .text_color(colors.muted)
                                            .child(when(entry.at_ms)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_color(color)
                                            .child(clean(entry.text.clone(), false)),
                                    ),
                            );
                        }
                        body = body.child(small(t!(events::list::remark).to_owned()));
                        for note in &report.notes {
                            body = body.child(
                                div()
                                    .text_size(px(SMALL))
                                    .text_color(colors.warning)
                                    .child(clean(note.clone(), false)),
                            );
                        }
                        footer.push(
                            button("report-save", t!(timeline::report_save))
                                .on_click(cx.listener(|m, _, w, cx| m.save_report(w, cx))),
                        );
                        footer.push(button("report-copy", t!(timeline::report_copy)).on_click(
                            cx.listener(|m, _, _, cx| {
                                if let Some(text) = m.report_text() {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        crate::ui::for_copy(&text),
                                    ));
                                    m.notice = Some(t!(timeline::report_copied).into());
                                    cx.notify();
                                }
                            }),
                        ));
                    }
                }
                (t!(timeline::report_title), body)
            }
            Sheet::Incident(incident) => (
                t!(timeline::incidents),
                self.incident_body(incident, colors),
            ),
        };
        footer.push(
            button("sheet-close", t!(timeline::close))
                .on_click(cx.listener(|m, _, w, cx| m.close_overlay(w, cx))),
        );
        let card = div()
            .id("sheet")
            .test_support()
            .w(px(760.))
            .max_w_full()
            .max_h_full()
            .flex()
            .flex_col()
            .rounded(px(theme::DIALOG_RADIUS))
            .border_1()
            .border_color(colors.border)
            .bg(colors.menu)
            .shadow_lg()
            .overflow_hidden()
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(22.))
                    .pt(px(18.))
                    .pb(px(10.))
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            // 只有這一層捲動：視窗再小，底下的按鈕也看得到。
            .child(
                div()
                    .id("sheet-body")
                    .min_h_0()
                    .max_h(px(520.))
                    .overflow_y_scroll()
                    .track_scroll(&self.sheet.scroll)
                    .child(body.px(px(22.)).pb(px(18.))),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .px(px(22.))
                    .py(px(14.))
                    .border_t_1()
                    .border_color(colors.border)
                    .bg(colors.chrome)
                    // 外框的圓角不會裁到裡面的底色。
                    .rounded_bl(px(theme::DIALOG_RADIUS - 1.))
                    .rounded_br(px(theme::DIALOG_RADIUS - 1.))
                    .children(footer),
            );
        Some(
            div()
                .flex()
                .items_center()
                .justify_center()
                .p(px(16.))
                .bg(black().opacity(0.4))
                .child(card),
        )
    }

    fn incident_body(&self, incident: &Incident, colors: Palette) -> Div {
        let heading = |text: &'static str| {
            div()
                .mt(px(8.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(text)
        };
        let muted = |text: &'static str| div().text_color(colors.muted).child(text);
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().text_color(colors.muted).child(when(incident.id)));
        for (index, trigger) in incident.triggers.iter().enumerate() {
            body = body.child(
                div()
                    .id(("incident-trigger", index))
                    .test_support()
                    .text_color(colors.warning)
                    .child(clean(trigger.text(), false)),
            );
        }
        if !incident.complete {
            body = body.child(muted(t!(timeline::incident_partial)));
        }

        body = body.child(heading(t!(timeline::incident_usage)));
        if incident.points.is_empty() {
            body = body.child(muted(t!(timeline::incident_no_usage)));
        } else {
            // 右邊緣是最後一點，左邊是觸發前 2 分鐘。
            let end = incident.points.last().map_or(incident.id, |p| p.at_ms);
            let from = incident.id.saturating_sub(SPAN_MS);
            let span = (end.saturating_sub(from) as f32 / 1000.).max(1.);
            let age = |at: u64| end.saturating_sub(at) as f32 / 1000.;
            let points = incident
                .points
                .iter()
                .map(|p| (age(p.at_ms), p.cpu_percent.map(|v| v as f32)))
                .collect();
            let spec = ChartSpec {
                series: vec![Series {
                    label: "CPU".into(),
                    color: colors.cpu,
                    fill: true,
                    curve: Rc::new(Curve::new(points)),
                }],
                max: 100.,
                span,
                format: |v| format!("{v:.0}%"),
                phase: 0.,
                grid: true,
                hover: None,
                marker: Some(age(incident.id)),
                selected: None,
                clock: Some(end),
                shades: Vec::new(),
                note: None,
                events: Vec::new(),
                marks: Default::default(),
            };
            body = body.child(div().h(px(90.)).child(chart(
                "incident-cpu",
                spec,
                &self.sheet.area,
                colors,
            )));
        }

        body = body.child(heading(t!(timeline::incident_programs)));
        let cell = |text: String| div().flex_shrink_0().w(px(90.)).child(text);
        let dash = || "—".to_owned();
        body = body.child(
            div()
                .flex()
                .gap(px(8.))
                .text_size(px(SMALL))
                .text_color(colors.muted)
                .child(div().flex_1().child(t!(timeline::column_name)))
                .child(cell("CPU".to_owned()))
                .child(cell(t!(timeline::column_memory).to_owned()))
                .child(cell(t!(timeline::column_disk).to_owned()))
                .child(cell(t!(timeline::column_network).to_owned())),
        );
        for (index, program) in incident.programs.iter().enumerate() {
            let mut name = i18n::relabel_program(&program.name).into_owned();
            if program.processes > 1 {
                name = format!("{name} ({})", program.processes);
            }
            body = body.child(
                div()
                    .id(("incident-program", index))
                    .test_support()
                    .flex()
                    .gap(px(8.))
                    .child(line(name).flex_1())
                    .child(cell(program.cpu_percent.map_or_else(dash, format::percent)))
                    .child(cell(
                        program.memory_bytes.map_or_else(dash, format::megabytes),
                    ))
                    .child(cell(
                        program
                            .disk_bytes_per_second
                            .map_or_else(dash, format::disk_rate),
                    ))
                    .child(cell(
                        program
                            .network_bits_per_second
                            .map_or_else(dash, format::network_rate),
                    )),
            );
        }

        body.when(!incident.events.is_empty(), |mut body| {
            body = body.child(heading(t!(timeline::incident_events)));
            for noted in &incident.events {
                body = body.child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_shrink_0()
                                .w(px(118.))
                                .text_color(colors.muted)
                                .child(when(noted.at_ms)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(clean(noted.what.text(), false)),
                        ),
                );
            }
            body
        })
    }
}
