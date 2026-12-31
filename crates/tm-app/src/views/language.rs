//! 換畫面語言：設定頁那一列、第一次開啟的詢問，以及換了之後要重新取字的地方。

use std::sync::Arc;

use gpui_kit::TestSupportExt as _;
use gpui_kit::*;
use tm_core::i18n::{self, Lang, Language};
use tm_core::settings::{TableSetting, UpdateSpeed};
use tm_core::{Snapshot, Text, t};

use super::dialogs::Form;
use super::sampler::Request;
use super::settings::card;
use super::{Command, Dialog, Main, Page};
use crate::language::{self, LanguageContext};
use crate::theme::Palette;
use crate::ui::{popup, segment};

/// 語言名稱兩邊都照原文。
fn label(choice: Language) -> &'static str {
    match choice {
        Language::System => t!(app::settings::language_system),
        Language::Zh => t!(app::language::chinese),
        Language::En => t!(app::language::english),
    }
}

pub(super) fn context(cx: &App) -> LanguageContext {
    cx.try_global::<LanguageContext>()
        .copied()
        .unwrap_or_default()
}

/// 取樣時 TM 自己取的名稱換成目前語言：程序資料是快取住的，切換後還是舊語言。
pub(super) fn relabel_names(snapshot: &mut Arc<Snapshot>) {
    let differs = |text: &Text| i18n::relabel_program(text).as_ref() != &**text;
    let hardware = |text: &Text| i18n::relabel_hardware(text).as_ref() != &**text;
    let names = snapshot.processes.iter().any(|p| differs(&p.info.name));
    let disks = snapshot.perf.disks.iter().any(|d| hardware(&d.name));
    if !(names || disks) {
        return;
    }
    let out = Arc::make_mut(snapshot);
    for process in &mut out.processes {
        if differs(&process.info.name) {
            let name: Text = i18n::relabel_program(&process.info.name).as_ref().into();
            Arc::make_mut(&mut process.info).name = name;
        }
    }
    if disks {
        for disk in &mut Arc::make_mut(&mut out.perf).disks {
            disk.name = i18n::relabel_hardware(&disk.name).as_ref().into();
            disk.kind = disk
                .kind
                .clone()
                .map(|kind| i18n::relabel_hardware(&kind).as_ref().into());
        }
    }
}

impl Main {
    pub(super) fn language_card(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let shown = context(cx).shown(self.settings.language);
        let mut choices = div().flex().flex_wrap().gap(px(6.));
        for value in Language::ALL {
            choices = choices.child(
                segment(
                    SharedString::from(format!("language-{value:?}")),
                    label(value),
                    shown == value,
                    colors,
                )
                .test_support()
                .on_click(cx.listener(move |m, _, w, cx| m.choose_language(value, w, cx))),
            );
        }
        card(
            t!(app::settings::language),
            t!(app::settings::language_note),
            choices,
            colors,
        )
    }

    /// 第一次開啟（免安裝版）問一次；兩種語言並列。
    pub(super) fn ask_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut dialog = Dialog::new(
            t!(app::language::ask_title),
            t!(app::language::ask_body),
            "",
            Command::Close,
        );
        dialog.cancel = "";
        dialog.form = Some(Form::Language);
        self.ask(dialog, window, cx);
    }

    pub(super) fn language_choices(&self, colors: Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut list = div().flex().flex_col().gap(px(8.));
        for value in Language::ALL {
            let text = match value {
                Language::System => t!(app::language::system_both),
                Language::Zh => t!(app::language::chinese),
                Language::En => t!(app::language::english),
            };
            list = list.child(
                popup::button(
                    SharedString::from(format!("ask-language-{value:?}")),
                    text,
                    false,
                    colors,
                )
                .tab_index(0)
                .test_support()
                .on_click(cx.listener(move |m, _, w, cx| m.run(Command::Language(value), w, cx))),
            );
        }
        list.into_any_element()
    }

    /// 使用者選了語言：存起來、立刻換。
    pub fn choose_language(
        &mut self,
        choice: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut context = context(cx);
        context.forced = None;
        context.ask = false;
        cx.set_global(context);
        self.settings.language = Some(choice);
        self.apply_language(context.effective(Some(choice)), window, cx);
        self.save(cx);
    }

    /// 整個畫面改用 `lang`：快取住的字全部重取。
    pub(super) fn apply_language(
        &mut self,
        lang: Lang,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        language::apply(lang);
        self.security_language();
        // 舊語言組好的訊息收掉。
        self.notice = None;
        self.menu = None;
        window.set_window_title(t!(app::main::window_title));
        self.search.update(cx, |input, cx| {
            input.set_placeholder(t!(app::main::search_placeholder), window, cx);
        });
        self.retitle_tables(cx);
        if let Some(mini) = self.mini_window() {
            let _ = mini.update(cx, |_, window, _| {
                window.set_window_title(t!(app::mini::window_title));
            });
        }
        // 圖示提示與快捷鍵的說明重給。
        self.sent.2 = None;
        self.hotkey_problem = None;
        self.apply_hotkey(cx);
        self.sync_shell(cx);
        relabel_names(&mut self.snapshot);
        if let Some(held) = &mut self.held {
            relabel_names(held);
        }
        // 效能頁快取的清單與跨日紀錄的訊息也重取。
        self.perf.invalidate_curves();
        self.reload_long(cx);
        // 清單重讀（啟動類型、連線狀態是讀的時候組的）；沒暫停就順便重新取樣。
        self.list_revision = self.list_revision.wrapping_add(1);
        let request = if self.settings.speed == UpdateSpeed::Paused {
            Request::Show(self.page, self.list_revision)
        } else {
            Request::Refresh(self.list_revision)
        };
        let _ = self.requests.send(request);
        if self.page != Page::Settings {
            self.refresh_view(cx);
        }
        self.notify_mini(cx);
        cx.notify();
        cx.refresh_windows();
    }

    /// 欄名、欄頭說明、沒拉過的欄寬照目前語言；拉過的欄寬、順序、顯示與否不動。
    fn retitle_tables(&mut self, cx: &mut Context<Self>) {
        for (page, table) in self.tables.clone() {
            let Some((fresh, _)) = super::table_columns(page) else {
                continue;
            };
            table.update(cx, |table, cx| {
                for column in &mut table.columns {
                    if let Some(new) = fresh.iter().find(|c| c.id == column.id) {
                        column.title = new.title.clone();
                        if !column.custom {
                            column.width = new.width;
                        }
                        column.tip = new.tip;
                        column.summary = None;
                    }
                }
                cx.notify();
            });
        }
    }
}

/// 1.1.2 以前的設定沒記欄寬是不是使用者拉的：跟任一語言的預設一樣就當沒拉過。
pub(super) fn mark_custom_widths(page: Page, saved: &mut TableSetting) {
    if saved.columns.iter().all(|c| c.custom.is_some()) {
        return;
    }
    let defaults = [Lang::Zh, Lang::En].map(|lang| {
        let _pin = i18n::pin(lang);
        super::table_columns(page)
    });
    for setting in saved.columns.iter_mut().filter(|c| c.custom.is_none()) {
        let default = defaults
            .iter()
            .flatten()
            .flat_map(|(columns, _)| columns)
            .any(|c| c.id == setting.id && c.width == setting.width);
        setting.custom = Some(!default);
    }
}
