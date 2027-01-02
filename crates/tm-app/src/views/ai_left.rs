//! 「處理程序」頁的「AI 留下的」：清單、勾選、結束、留著。判斷在 `tm_core::ai_left`。

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::*;
use tm_core::action::Action;
use tm_core::ai_left::AiLeft;
use tm_core::format;
use tm_core::{Process, ProcessKey, t};

use super::{Command, Dialog, Main, Page};
use crate::ui::table::{CellData, Column, DataTable, RowKey, RowMeta};

/// 記住幾個「留著」的。
const KEPT: usize = 200;

const COLUMNS: [(&str, f32, bool); 7] = [
    ("name", 220., false),
    ("pid", 64., true),
    ("by", 100., false),
    ("age", 100., true),
    ("memory", 90., true),
    ("recent", 100., false),
    ("why", 366., false),
];

fn title(id: &str) -> &'static str {
    match id {
        "name" => t!(app::ai_left::name),
        "pid" => "PID",
        "by" => t!(app::ai_left::by),
        "age" => t!(app::ai_left::age),
        "memory" => t!(app::ai_left::memory),
        "recent" => t!(app::ai_left::recent),
        _ => t!(app::ai_left::why),
    }
}

pub(super) fn new_table(cx: &mut Context<DataTable>) -> DataTable {
    let columns = COLUMNS
        .iter()
        .map(|&(id, width, numeric)| Column::new(id, title(id), width, numeric, true))
        .collect();
    let mut table = DataTable::new(columns, Some(("memory", true)), cx);
    // 單純點一下就是選或取消。
    table.toggle_click = true;
    table
}

fn by_text(row: &AiLeft) -> String {
    if row.guessed {
        t!(app::ai_left::maybe(row.tool.name()))
    } else {
        row.tool.name().to_owned()
    }
}

fn why_text(row: &AiLeft) -> String {
    let mut text = if row.ended {
        t!(app::ai_left::ended)
    } else {
        t!(app::ai_left::idle)
    }
    .to_owned();
    if row.terminal {
        text.push_str(t!(app::ai_left::terminal));
    }
    if row.listening {
        text.push_str(t!(app::ai_left::listening));
    }
    text
}

fn name_text(row: &AiLeft, process: &Process) -> String {
    let name = process.info.display_name();
    match row.members.len() - 1 {
        0 => name.into_owned(),
        more => t!(app::ai_left::with_children(&name, more)),
    }
}

impl Main {
    /// 正在看「AI 留下的」。
    pub fn showing_ai_left(&self) -> bool {
        self.ai_only && self.page == Page::Processes
    }

    /// 進出「AI 留下的」。進去時先選好沒在接受連線、也不在終端機分頁裡的。
    pub fn set_ai_left(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.ai_only = on;
        self.ai_table.update(cx, |table, _| table.selection.clear());
        self.refresh_view(cx);
        if on {
            let ticked: Vec<ProcessKey> = self
                .snapshot
                .ai_left
                .iter()
                .filter(|row| !row.listening && !row.terminal)
                .map(|row| row.key)
                .collect();
            self.ai_table.update(cx, |table, cx| {
                for key in ticked {
                    table
                        .selection
                        .click(RowKey::Process(key), true, false, &[]);
                }
                cx.notify();
            });
        }
        if let Some(table) = self.table() {
            let focus = table.read(cx).focus.clone();
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    pub(super) fn refresh_ai_left(&mut self, cx: &mut Context<Self>) {
        let snapshot = self.snapshot.clone();
        let processes: HashMap<ProcessKey, &Process> =
            snapshot.processes.iter().map(|p| (p.key, p)).collect();
        let mut rows: Vec<(&AiLeft, &Process, [String; 7])> = snapshot
            .ai_left
            .iter()
            .filter_map(|row| {
                let process = *processes.get(&row.key)?;
                let cells = [
                    name_text(row, process),
                    row.key.pid.to_string(),
                    by_text(row),
                    t!(app::ai_left::duration(
                        row.age_ms / 3_600_000,
                        row.age_ms / 60_000 % 60
                    )),
                    format::bytes(row.memory),
                    if row.quiet {
                        t!(app::ai_left::quiet)
                    } else {
                        t!(app::ai_left::busy)
                    }
                    .to_owned(),
                    why_text(row),
                ];
                Some((row, process, cells))
            })
            .filter(|(_, _, cells)| {
                let texts: Vec<&str> = cells.iter().map(String::as_str).collect();
                self.query.matches_texts(&texts)
            })
            .collect();
        let (sort, hovered, shown) = {
            let table = self.ai_table.read(cx);
            let shown: HashMap<RowKey, usize> = table
                .rows
                .iter()
                .enumerate()
                .map(|(i, row)| (row.key.clone(), i))
                .collect();
            (table.sort, table.hovered, shown)
        };
        if let Some((id, descending)) = sort
            && let Some(at) = COLUMNS.iter().position(|c| c.0 == id)
        {
            rows.sort_by(|a, b| {
                let order = match id {
                    "pid" => a.0.key.pid.cmp(&b.0.key.pid),
                    "age" => a.0.age_ms.cmp(&b.0.age_ms),
                    "memory" => a.0.memory.cmp(&b.0.memory),
                    _ => tm_core::rows::compare_text(&a.2[at], &b.2[at]),
                };
                if descending { order.reverse() } else { order }
            });
        }
        // 滑鼠停在清單上時照畫面現在的順序。
        if hovered {
            rows.sort_by_key(|(row, ..)| {
                shown
                    .get(&RowKey::Process(row.key))
                    .copied()
                    .unwrap_or(usize::MAX)
            });
        }
        let metas: Vec<RowMeta> = rows
            .iter()
            .map(|(row, process, _)| RowMeta {
                key: RowKey::Process(row.key),
                depth: 0,
                expander: None,
                group: false,
                icon: Some(IconName::AppWindow),
                image: self.icons.get(&process.info.icon),
            })
            .collect();
        let cells: Rc<Vec<[String; 7]>> = Rc::new(rows.into_iter().map(|r| r.2).collect());
        self.ai_table.update(cx, |table, cx| {
            for column in &mut table.columns {
                column.title = title(column.id).into();
            }
            table.set_data(
                metas,
                Rc::new(move |row, column| {
                    COLUMNS
                        .iter()
                        .position(|c| c.0 == column)
                        .and_then(|at| cells.get(row).map(|r| CellData::text(r[at].clone())))
                        .unwrap_or_default()
                }),
                |_| false,
                cx,
            );
        });
    }

    /// 清單上方那一行：共幾個、占多少。
    pub(super) fn ai_left_summary(&self) -> String {
        let rows = &self.snapshot.ai_left;
        let processes = rows.iter().map(|r| r.members.len()).sum();
        let memory = rows.iter().map(|r| r.memory).sum();
        t!(app::ai_left::summary(
            rows.len(),
            processes,
            &format::bytes(memory)
        ))
    }

    /// 選到的那幾串。
    fn picked_ai_left(&self, cx: &App) -> Vec<AiLeft> {
        let keys = self.targets(cx);
        self.snapshot
            .ai_left
            .iter()
            .filter(|row| keys.contains(&row.key))
            .cloned()
            .collect()
    }

    /// 結束選到的，連同底下的；一定先問，寫出是哪些。
    pub(super) fn end_ai_left(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = self.picked_ai_left(cx);
        if picked.is_empty() {
            return;
        }
        // 只結束這裡列出來的那些，一個一個結束（不重新展開整棵樹）。
        let members: Vec<ProcessKey> = picked
            .iter()
            .flat_map(|row| row.members.iter().copied())
            .filter(|&key| self.process(key).is_some())
            .collect();
        let mut lines: Vec<String> = members
            .iter()
            .map(|&key| {
                let name = self
                    .process(key)
                    .map(|p| p.info.display_name().into_owned())
                    .unwrap_or_default();
                t!(app::ai_left::line(&name, key.pid))
            })
            .collect();
        let total = lines.len();
        lines.push(t!(app::actions::unsaved_lost).to_owned());
        let actions = members
            .into_iter()
            .map(|key| Action::EndProcess { key })
            .collect();
        let dialog = Dialog::new(
            t!(app::actions::confirm_end_many(total)),
            lines.join("\n"),
            t!(app::actions::end_task),
            Command::EndLeft(actions),
        );
        self.ask(dialog, window, cx);
    }

    /// 「留著」：選到的之後不再列。
    pub(super) fn keep_ai_left(&mut self, cx: &mut Context<Self>) {
        // 記整串：下次只剩其中幾個（或換一個代表）也認得。
        let keys: Vec<ProcessKey> = self
            .picked_ai_left(cx)
            .iter()
            .flat_map(|row| row.members.iter().copied())
            .collect();
        let kept = &mut self.settings.ai_kept;
        kept.retain(|key| !keys.contains(key));
        kept.extend(keys.iter().copied());
        let extra = kept.len().saturating_sub(KEPT);
        kept.drain(..extra);
        self.send_ai_kept();
        // 下一次取樣之前畫面上先拿掉。
        let mut snapshot = (*self.snapshot).clone();
        snapshot.ai_left = snapshot
            .ai_left
            .iter()
            .filter(|row| !row.members.iter().any(|key| keys.contains(key)))
            .cloned()
            .collect();
        self.snapshot = snapshot.into();
        self.save(cx);
        self.refresh_view(cx);
    }

    pub(super) fn send_ai_kept(&self) {
        let _ = self
            .requests
            .send(super::sampler::Request::Kept(self.settings.ai_kept.clone()));
    }
}
