//! 效能頁下方「最耗資源的程式」前 5 名。只用手上這一份取樣，不另外查。

use std::collections::HashMap;
use std::rc::Rc;
use tm_core::t;

use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tm_core::curves::Who;
use tm_core::format;
use tm_core::rows::{self, Field};
use tm_core::{Process, ProcessKey, Reading, Text};

use super::{Command, Device, Main, Page, columns};
use crate::theme::{self, Palette, SMALL};
use crate::ui::icons::Icon;
use crate::ui::table::{RowKey, backed_icon};
use crate::ui::{icon, line};

const COUNT: usize = 5;

/// 欄寬照放得下的最大數字：999,999.9 MB、9,999.9 MB/秒、9,999.9 Mbps。
fn chip_width(field: Field) -> f32 {
    match field {
        Field::Memory => 120.,
        Field::Disk => 116.,
        Field::Network => 112.,
        _ => 72.,
    }
}
/// 卡片窄於這個就只留 CPU、記憶體與目前排名的那一欄。
const NARROW: f32 = 760.;
/// NPU 那一欄只有看 NPU 卡片時才出現。
const FIELDS: [Field; 6] = [
    Field::Cpu,
    Field::Memory,
    Field::Disk,
    Field::Network,
    Field::Gpu,
    Field::Npu,
];

/// 同一個執行檔併成一列。
pub(super) struct Program {
    /// 點了要選的那個程序。
    pub key: ProcessKey,
    name: String,
    icon: Option<Icon>,
    /// 沒有圖示時用的通用圖示，跟處理程序頁一樣。
    fallback: IconName,
    /// 順序同 [`FIELDS`]。
    values: [Reading<f64>; 6],
}

/// 目前看的裝置用哪個數字排名；拿不到逐程序數字時同分比 CPU。
pub(super) fn ranked_by(device: Device) -> Field {
    match device {
        Device::Cpu => Field::Cpu,
        Device::Memory => Field::Memory,
        Device::Disk(_) => Field::Disk,
        Device::Network(_) => Field::Network,
        Device::Gpu(_) => Field::Gpu,
        Device::Npu(_) => Field::Npu,
        // 沒有「每個程式耗多少電」的即時數字，用 CPU 排。
        Device::Battery => Field::Cpu,
    }
}

/// 依檔名合併後照 `by` 由大到小取前 5；拿不到數字的排最後，同分比 CPU。
fn top(processes: &[Process], by: Field) -> Vec<(Vec<usize>, Text)> {
    let mut groups: HashMap<Text, Vec<usize>> = HashMap::new();
    for (i, p) in processes.iter().enumerate() {
        // PID 0 是閒置時間，不是程式。
        if p.key.pid != 0 {
            groups
                .entry(rows::image_key(&p.info.image))
                .or_default()
                .push(i);
        }
    }
    let total = |members: &[usize], field| {
        rows::combined(members.iter().map(|&i| &processes[i]), field)
            .get()
            .copied()
            .unwrap_or(-1.)
    };
    let mut ranked: Vec<(f64, f64, Text, Vec<usize>)> = groups
        .into_iter()
        .map(|(image, members)| {
            (
                total(&members, by),
                total(&members, Field::Cpu),
                image,
                members,
            )
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| b.1.total_cmp(&a.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    ranked
        .into_iter()
        .take(COUNT)
        .map(|(_, _, image, members)| (members, image))
        .collect()
}

/// 「CPU · 記憶體」；讀不到是「—」。
fn usage(processes: &[Process], members: &[usize]) -> String {
    let total = |field| rows::combined(members.iter().map(|&i| &processes[i]), field);
    let cpu = total(Field::Cpu).text(|v| format::percent(*v));
    let memory = total(Field::Memory).text(|v| format::megabytes(*v));
    t!(app::top::usage(&cpu, &memory))
}

/// 這一組要顯示的名稱與圖示來源、點了要跳到哪一個：（目標, 代表, 名稱）。
fn represent(
    processes: &[Process],
    parents: &[Option<usize>],
    members: &[usize],
    image: &Text,
    by: Field,
) -> (usize, usize, String) {
    // 代表的那個：爸爸不是同一個執行檔的（瀏覽器的主程序）。
    let root = members
        .iter()
        .copied()
        .find(|&i| parents[i].is_none_or(|p| rows::image_key(&processes[p].info.image) != *image))
        .unwrap_or(members[0]);
    let first = &processes[root].info;
    // 幾個實例叫法不同（服務主機各掛不同服務）就用共同的名稱。
    let mut name = if members
        .iter()
        .all(|&i| processes[i].info.display_name() == first.display_name())
    {
        first.display_name().into_owned()
    } else {
        first.name.to_string()
    };
    if members.len() > 1 {
        name = format!("{name} ({})", members.len());
    }
    // 跳到排名欄用量最高的那一個；同分比 CPU，再同分留代表。
    let amount = |i: usize, field| {
        rows::combined(std::iter::once(&processes[i]), field)
            .get()
            .copied()
            .unwrap_or(-1.)
    };
    let mut target = root;
    for &i in members {
        if amount(i, by)
            .total_cmp(&amount(target, by))
            .then_with(|| amount(i, Field::Cpu).total_cmp(&amount(target, Field::Cpu)))
            .is_gt()
        {
            target = i;
        }
    }
    (target, root, name)
}

impl Main {
    /// 這一份取樣的前 5 名；同一份取樣、同一個排名欄只算一次。
    pub(super) fn top_programs(&mut self) -> Rc<Vec<Program>> {
        let by = ranked_by(self.perf.device);
        if let Some((field, list)) = &*self.perf.top.borrow()
            && *field == by
        {
            return list.clone();
        }
        let snapshot = self.snapshot.clone();
        let processes = &snapshot.processes;
        let parents = rows::parents(processes);
        let mut list = Vec::new();
        for (members, image) in top(processes, by) {
            let (target, root, name) = represent(processes, &parents, &members, &image, by);
            let first = &processes[root];
            list.push(Program {
                key: processes[target].key,
                name,
                icon: self.icons.get(&first.info.icon),
                fallback: columns::fallback_icon(first.info.category),
                values: FIELDS
                    .map(|field| rows::combined(members.iter().map(|&i| &processes[i]), field)),
            });
        }
        let list = Rc::new(list);
        *self.perf.top.borrow_mut() = Some((by, list.clone()));
        list
    }

    /// 小視窗用：CPU 最忙的幾個程式（同一個執行檔併一列），（名稱, 值）。
    pub(super) fn busiest_lines(&self, count: usize) -> Vec<(String, String)> {
        let processes = &self.snapshot.processes;
        let parents = rows::parents(processes);
        top(processes, Field::Cpu)
            .into_iter()
            .take(count)
            .map(|(members, image)| {
                let (.., name) = represent(processes, &parents, &members, &image, Field::Cpu);
                (name, usage(processes, &members))
            })
            .collect()
    }

    /// 小視窗用：釘住的程式；沒在執行的照樣列出來。
    pub(super) fn pinned_lines(&self) -> Vec<(String, String)> {
        let processes = &self.snapshot.processes;
        let parents = rows::parents(processes);
        self.settings
            .pinned
            .iter()
            .map(|path| {
                let who = Who::Path(path.to_lowercase());
                let members: Vec<usize> = (0..processes.len())
                    .filter(|&i| who.matches(&processes[i]))
                    .collect();
                if members.is_empty() {
                    let file = path.rsplit('\\').next().unwrap_or(path);
                    return (file.to_owned(), t!(app::top::not_running).to_owned());
                }
                let image = rows::image_key(&processes[members[0]].info.image);
                let (.., name) = represent(processes, &parents, &members, &image, Field::Cpu);
                (name, usage(processes, &members))
            })
            .collect()
    }

    pub(super) fn top_panel(
        &mut self,
        colors: Palette,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let by = ranked_by(self.perf.device);
        let narrow = width < NARROW;
        let shown: Vec<usize> = (0..FIELDS.len())
            .filter(|&i| FIELDS[i] == by || (FIELDS[i] != Field::Npu && (!narrow || i < 2)))
            .collect();
        let mut header = div().flex().items_center().px(px(10.)).pb(px(2.)).child(
            line(t!(app::top::heading))
                .flex_1()
                .font_weight(FontWeight::SEMIBOLD),
        );
        for &i in &shown {
            let field = FIELDS[i];
            header = header.child(
                div()
                    .w(px(chip_width(field)))
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .pr(px(10.))
                    .text_size(px(SMALL))
                    .when(field == by, |this| this.font_weight(FontWeight::SEMIBOLD))
                    .when(field != by, |this| this.text_color(colors.muted))
                    .child(field.title()),
            );
        }
        let mut panel = div()
            .id("top-programs")
            .test_support()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .px(px(theme::ROW_INSET))
            .pt(px(10.))
            .pb(px(12.))
            .child(header);
        for (at, program) in self.top_programs().iter().enumerate() {
            let key = program.key;
            let mut row = div()
                .id(("top", at))
                .test_support()
                .h(px(30.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .px(px(10.))
                .rounded(px(theme::ROW_RADIUS))
                .hover(|s| s.bg(colors.hover))
                .active(|s| s.bg(colors.pressed))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .size(px(16.))
                                .flex_shrink_0()
                                .child(match &program.icon {
                                    Some(picture) => backed_icon(picture, colors),
                                    None => icon(program.fallback, 15., colors.accent)
                                        .into_any_element(),
                                }),
                        )
                        .child(line(program.name.clone()).flex_1()),
                )
                .on_click(cx.listener(move |m, _, w, cx| m.run(Command::ShowProcess(key), w, cx)));
            for &i in &shown {
                let field = FIELDS[i];
                let reading = program.values[i];
                let level = columns::heat(field, reading);
                row = row.child(
                    div()
                        .w(px(chip_width(field)))
                        .flex_shrink_0()
                        .px(px(2.))
                        .child(
                            div()
                                .id(("top-chip", at * 10 + i))
                                .test_support()
                                .h(px(26.))
                                .flex()
                                .items_center()
                                .justify_end()
                                .px(px(6.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .rounded(px(theme::CHIP_RADIUS))
                                .when_some(level, |this, level| {
                                    this.bg(colors.heat[usize::from(level.min(5))])
                                })
                                .when(level.is_none(), |this| this.text_color(colors.muted))
                                .child(
                                    div()
                                        .id(("top-text", at * 10 + i))
                                        .test_support()
                                        .child(rows::number_text(field, reading)),
                                ),
                        ),
                );
            }
            panel = panel.child(row);
        }
        panel.into_any_element()
    }

    /// 跳到處理程序頁那一列：把擋住它的分組、上層都展開。
    pub(super) fn show_process(
        &mut self,
        key: ProcessKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 先確認還在，不在的話搜尋欄照舊。
        if !self.snapshot.processes.iter().any(|p| p.key == key) {
            self.notice = Some(t!(app::top::gone).into());
            cx.notify();
            return;
        }
        self.clear_search(window, cx);
        let processes = &self.snapshot.processes;
        let Some(mut at) = processes.iter().position(|p| p.key == key) else {
            return;
        };
        let tree = self.settings.tree_view;
        let parents = rows::parents(processes);
        let category = processes[at].info.category;
        let mut ancestors = Vec::new();
        // 上層鏈最多走程序數那麼多步，壞資料繞圈也停得下來。
        while let Some(parent) = parents[at]
            && ancestors.len() < processes.len()
        {
            // 分組模式只有同類型、同檔名的子程序收在爸爸底下（跟清單一樣）。
            let (child, above) = (&processes[at].info, &processes[parent].info);
            if !tree && (child.category != above.category || child.image != above.image) {
                break;
            }
            ancestors.push(processes[parent].key);
            at = parent;
        }
        self.expansion.collapsed_groups.remove(&category);
        for ancestor in ancestors {
            // 分組模式的 toggled 代表展開，樹狀模式代表摺疊。
            if tree {
                self.expansion.toggled.remove(&ancestor);
            } else {
                self.expansion.toggled.insert(ancestor);
            }
        }
        self.ai_only = false;
        self.show_page(Page::Processes, window, cx);
        if let Some(table) = self.table() {
            table.update(cx, |table, cx| {
                table.select(RowKey::Process(key), cx);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Device, Field, ranked_by, represent, top};
    use tm_core::{Reading, Source};

    #[test]
    fn programs_are_merged_by_image_and_ranked_by_the_viewed_device() {
        let mut source = crate::demo::DemoSource::new(10);
        let template = source.snapshot(1000).processes[0].clone();
        let make = |pid: u32, image: &str, cpu: f32, memory: u64| {
            let mut p = template.clone();
            p.key.pid = pid;
            let mut info = (*p.info).clone();
            info.image = image.into();
            p.info = std::sync::Arc::new(info);
            p.cpu = Reading::Value(cpu);
            p.memory = Reading::Value(memory);
            p
        };
        let processes = vec![
            make(0, "idle", 90., 1),
            make(4, "a.exe", 3., 10),
            make(8, "A.exe", 3., 10),
            make(12, "b.exe", 5., 500),
        ];
        let names = |by| -> Vec<String> {
            top(&processes, by)
                .into_iter()
                .map(|(_, image)| image.to_string())
                .collect()
        };
        // 兩個 a.exe 合起來 6% 贏過 b.exe 的 5%；PID 0 不算。
        assert_eq!(names(Field::Cpu), ["a.exe", "b.exe"]);
        assert_eq!(names(ranked_by(Device::Memory)), ["b.exe", "a.exe"]);
        assert_eq!(ranked_by(Device::Npu(0)), Field::Npu);
    }

    #[test]
    fn several_instances_jump_to_the_busiest_and_keep_the_common_name() {
        let mut source = crate::demo::DemoSource::new(10);
        let template = source.snapshot(1000).processes[0].clone();
        let processes: Vec<_> = [1.0, 0.0, 7.0]
            .into_iter()
            .zip(["網路服務", "本機系統", "音訊"])
            .enumerate()
            .map(|(i, (cpu, service))| {
                let mut p = template.clone();
                p.key.pid = 100 + i as u32;
                let mut info = (*p.info).clone();
                info.image = "svchost.exe".into();
                info.name = "服務主機".into();
                info.role = Some(tm_core::Role::ServiceHost(service.into()));
                p.info = std::sync::Arc::new(info);
                p.cpu = Reading::Value(cpu);
                p
            })
            .collect();
        let (target, _, name) = represent(
            &processes,
            &[None; 3],
            &[0, 1, 2],
            &"svchost.exe".into(),
            Field::Cpu,
        );
        assert_eq!((target, name.as_str()), (2, "服務主機 (3)"));
    }
}
