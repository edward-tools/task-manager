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

pub const STARTUP: &str = "啟動項目";
pub const TASKS: &str = "排程工作";
pub const CRASHES: &str = "當掉紀錄";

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
            Some(parent) => chain.push(format!("{}（PID {pid}）", parent.info.display_name())),
            None => chain.push(format!("PID {pid}（已經結束）")),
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
        None => lines.push("　讀不到".to_owned()),
        Some([]) => lines.push(format!("　{none}")),
        Some(found) => lines.extend(found.iter().map(|line| format!("　{line}"))),
    }
}

/// 畫面上的幾行。
pub fn report(parents: &[String], services: &[String], facts: &OriginFacts) -> Vec<String> {
    let mut lines = Vec::new();
    section(&mut lines, "上層程式", Some(parents), "沒有");
    section(&mut lines, "所屬服務", Some(services), "不是服務");
    let late = ["查太久，這次沒查完".to_owned()];
    for (title, source, found, none) in [
        (
            "啟動項目（比對路徑，可能來自）",
            STARTUP,
            facts.startup.as_deref(),
            "沒有指向這個檔案的",
        ),
        (
            "排程工作（比對路徑，可能來自）",
            TASKS,
            facts.tasks.as_deref(),
            "沒有找到執行這個檔案的",
        ),
        (
            "最近 30 天同檔名的當掉紀錄",
            CRASHES,
            facts.crashes.as_deref(),
            "沒有",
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
        lines.push("有些項目沒有權限讀，可能不完整".to_owned());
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
