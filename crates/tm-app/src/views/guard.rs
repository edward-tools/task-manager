//! 出事存證的畫面這一半：清單、打開、清除。存的時機與寫檔在 `crate::evidence`。

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::*;
use tm_core::incident::{self, Incident, Summary};
use tm_core::t;

use super::Main;

#[derive(Default)]
pub(super) struct Guard {
    /// 存證放哪；`None` 是示範畫面，只看記憶體裡那兩份。
    folder: Option<PathBuf>,
    memory: Vec<Incident>,
    /// 清單，新的在前。
    pub list: Rc<Vec<Summary>>,
}

impl Guard {
    pub fn new(config: Option<&Path>, demo: bool, now_ms: u64) -> Self {
        let mut guard = Self {
            folder: config.filter(|_| !demo).map(incident::folder_in),
            ..Self::default()
        };
        if demo {
            guard.memory = incident::demo(now_ms);
            guard.list = Rc::new(guard.memory.iter().map(Incident::summary).collect());
        }
        guard
    }
}

impl Main {
    /// 測試用：存證改看、改存這個設定資料夾，事件照真的資料那樣處理。
    #[doc(hidden)]
    pub fn evidence_in(&mut self, config: PathBuf, cx: &mut Context<Self>) {
        self.guard.folder = Some(incident::folder_in(&config));
        self.guard.memory.clear();
        self.guard.list = Rc::default();
        self.evidence = crate::evidence::Evidence::new(Some(config), self.backend.clone());
        self.refresh_incidents(cx);
    }

    /// 測試用：清單上有幾份存證。
    #[doc(hidden)]
    pub fn incident_count(&self) -> usize {
        self.guard.list.len()
    }

    pub(super) fn refresh_incidents(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.guard.folder.clone() else {
            return;
        };
        // 排著還沒寫完的存證寫完才列。
        let queued = self.evidence.list();
        let read = cx.background_executor().spawn(async move {
            queued
                .and_then(|listed| listed.recv().ok())
                .unwrap_or_else(|| incident::list(&folder))
        });
        cx.spawn(async move |this, cx| {
            if let Ok(list) = read.await {
                let _ = this.update(cx, |main, cx| {
                    if *main.guard.list != list {
                        main.guard.list = Rc::new(list);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    /// 打開一份存證看。
    pub(super) fn open_incident(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.guard.folder.clone() else {
            let found = self.guard.memory.iter().find(|i| i.id == id).cloned();
            self.show_incident(found, window, cx);
            return;
        };
        let read = cx
            .background_executor()
            .spawn(async move { incident::load(&folder, id) });
        cx.spawn_in(window, async move |this, cx| {
            let loaded = read.await;
            let _ = this.update_in(cx, |main, window, cx| match loaded {
                Ok(found) => main.show_incident(found, window, cx),
                Err(error) => {
                    let why = error.to_string();
                    main.notice = Some(t!(timeline::incident_unreadable(&why)).into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn clear_incidents(&mut self, cx: &mut Context<Self>) {
        self.guard.memory.clear();
        let Some(folder) = self.guard.folder.clone() else {
            self.guard.list = Rc::default();
            cx.notify();
            return;
        };
        // 跟寫入排同一條隊，正在收的那一份一起丟掉。
        let queued = self.evidence.clear();
        let clear = cx.background_executor().spawn(async move {
            queued
                .and_then(|cleared| cleared.recv().ok())
                .unwrap_or_else(|| {
                    let cleared = incident::clear(&folder);
                    (cleared, incident::list(&folder).unwrap_or_default())
                })
        });
        cx.spawn(async move |this, cx| {
            let (cleared, left) = clear.await;
            let _ = this.update(cx, |main, cx| {
                main.guard.list = Rc::new(left);
                if let Err(error) = cleared {
                    let why = error.to_string();
                    main.notice = Some(t!(timeline::incidents_clear_failed(&why)).into());
                }
                cx.notify();
            });
        })
        .detach();
    }
}
