//! 「這是怎麼啟動的」：上層程式、服務、啟動項目、排程工作、當掉紀錄排成幾行字。

use crate::model::{Process, ProcessKey};

/// 要背景去查的對象。
#[derive(Clone, Debug, Default)]
pub struct OriginQuery {
    /// 檔名（當掉紀錄是照檔名找的）。
    pub image: String,
    /// 完整路徑；讀不到就沒辦法比對啟動項目與排程工作。
    pub path: Option<String>,
    /// 最多等多久；到時還沒查完的來源列在 `late`。`None`＝等到查完。
    pub limit: Option<std::time::Duration>,
}

/// 背景查到的東西；`None`＝讀不到。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OriginFacts {
    /// 指向同一個檔案的啟動項目。
    pub startup: Option<Vec<String>>,
    /// 執行同一個檔案的排程工作。
    pub tasks: Option<Vec<String>>,
    /// 同檔名最近的當掉或沒有回應，新的在前。
    pub crashes: Option<Vec<String>>,
    /// 有些項目沒有權限讀。
    pub partial: bool,
    /// 太慢、這次沒查完的來源。
    pub late: Vec<&'static str>,
}

/// 來源代號（`OriginFacts::late` 裡的值）；顯示用 [`source_name`]。
pub const STARTUP: &str = "startup";
pub const TASKS: &str = "tasks";
pub const CRASHES: &str = "crashes";

/// 來源的名稱，照目前語言。
pub fn source_name(source: &str) -> &str {
    match source {
        STARTUP => crate::t!(core::origin::source_startup),
        TASKS => crate::t!(core::origin::source_tasks),
        CRASHES => crate::t!(core::origin::source_crashes),
        other => other,
    }
}

/// 一次服務停止或當掉。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceEvent {
    /// 本地時間。
    pub at: String,
    pub what: String,
}

/// 上層程式，近的在前。父程序一定比子程序早建立：PID 被別人用掉的不算。
pub fn parents(processes: &[Process], key: ProcessKey) -> Vec<String> {
    let mut chain = Vec::new();
    let mut child = processes.iter().find(|p| p.key == key);
    while let Some(current) = child {
        let Some(pid) = current.info.parent_pid.filter(|&pid| pid != 0) else {
            break;
        };
        let parent = processes.iter().find(|p| {
            p.key.pid == pid && p.key != current.key && p.key.created <= current.key.created
        });
        match parent {
            Some(parent) => chain.push(crate::t!(core::origin::parent(
                &crate::i18n::relabel_program(&parent.info.display_name()),
                pid
            ))),
            None => chain.push(crate::t!(core::origin::parent_ended(pid))),
        }
        // 建立時間相同的互指不能繞圈。
        if chain.len() >= 32 {
            break;
        }
        child = parent;
    }
    chain
}

fn section(lines: &mut Vec<String>, title: &str, found: Option<&[String]>, none: &str) {
    lines.push(title.to_owned());
    match found {
        None => lines.push(crate::t!(core::origin::unreadable).to_owned()),
        Some([]) => lines.push(format!("{}{none}", crate::t!(core::origin::indent))),
        Some(found) => lines.extend(
            found
                .iter()
                .map(|line| format!("{}{line}", crate::t!(core::origin::indent))),
        ),
    }
}

/// 畫面上的幾行。
pub fn report(parents: &[String], services: &[String], facts: &OriginFacts) -> Vec<String> {
    let mut lines = Vec::new();
    section(
        &mut lines,
        crate::t!(core::origin::parents),
        Some(parents),
        crate::t!(core::origin::none),
    );
    section(
        &mut lines,
        crate::t!(core::origin::services),
        Some(services),
        crate::t!(core::origin::not_service),
    );
    let late = [crate::t!(core::origin::late).to_owned()];
    for (title, source, found, none) in [
        (
            crate::t!(core::origin::startup),
            STARTUP,
            facts.startup.as_deref(),
            crate::t!(core::origin::no_startup),
        ),
        (
            crate::t!(core::origin::tasks),
            TASKS,
            facts.tasks.as_deref(),
            crate::t!(core::origin::no_tasks),
        ),
        (
            crate::t!(core::origin::crashes),
            CRASHES,
            facts.crashes.as_deref(),
            crate::t!(core::origin::none),
        ),
    ] {
        let found = if facts.late.contains(&source) {
            Some(late.as_slice())
        } else {
            found
        };
        section(&mut lines, title, found, none);
    }
    if facts.partial {
        lines.push(crate::t!(core::origin::partial).to_owned());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_and_empty_sections_say_so() {
        let facts = OriginFacts {
            startup: None,
            tasks: Some(Vec::new()),
            crashes: Some(vec!["昨天 當掉".to_owned()]),
            ..OriginFacts::default()
        };
        let lines = report(&["a（PID 1）".to_owned()], &[], &facts);
        assert_eq!(lines[1], "　a（PID 1）");
        assert_eq!(lines[3], "　不是服務");
        assert_eq!(lines[5], "　讀不到");
        assert_eq!(lines[9], "　昨天 當掉");
        assert_eq!(lines.len(), 10);
        let facts = OriginFacts {
            partial: true,
            late: vec![TASKS],
            ..OriginFacts::default()
        };
        let lines = report(&[], &[], &facts);
        assert_eq!(lines[7], "　查太久，這次沒查完");
        assert_eq!(lines[10], "有些項目沒有權限讀，可能不完整");
    }
}
