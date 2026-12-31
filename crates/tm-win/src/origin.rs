//! 「這是怎麼啟動的」要系統查的部分：啟動項目、排程工作、事件記錄。全部只讀。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use tm_core::origin::{self, OriginFacts, OriginQuery, ServiceEvent};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::TaskScheduler::{
    IExecAction, ITaskFolder, ITaskService, TASK_ACTION_EXEC, TASK_ENUM_HIDDEN, TaskScheduler,
};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BSTR, Interface, PCWSTR, w};

use crate::actions::proc::self_elevated;
use crate::classify::command_target;
use crate::power_log::events;
use crate::startup;
use crate::sys::local_time;

/// 當掉紀錄最多列幾筆。
const SHOWN: usize = 8;

enum Part {
    Startup(Option<Vec<String>>, bool),
    Tasks(Option<Vec<String>>, bool),
    Crashes(Option<Vec<String>>),
}

const SOURCES: [&str; 3] = [origin::STARTUP, origin::TASKS, origin::CRASHES];

/// 各來源有沒有查詢執行緒還在跑。超時丟下的查不掉，所以同一個來源最多同時一個。
static BUSY: [AtomicBool; 3] = [const { AtomicBool::new(false) }; 3];

/// 執行緒結束（包括當掉）時放掉。
struct Free(usize);

impl Drop for Free {
    fn drop(&mut self) {
        BUSY[self.0].store(false, Ordering::Release);
    }
}

fn start(index: usize, query: &OriginQuery, send: Sender<Part>) {
    let busy = Free(index);
    let (path, image) = (query.path.clone(), query.image.clone());
    let lang = tm_core::i18n::pinned();
    std::thread::spawn(move || {
        let _lang = tm_core::i18n::pin_opt(lang);
        let part = match index {
            0 => match path.map(|path| startup_items(&path)) {
                Some((found, complete)) => Part::Startup(Some(found), !complete),
                None => Part::Startup(None, false),
            },
            1 => match path.and_then(|path| tasks(&path)) {
                Some((found, partial)) => Part::Tasks(Some(found), partial),
                None => Part::Tasks(None, false),
            },
            _ => Part::Crashes(crashes(&image)),
        };
        // 先放掉再回報：拿到結果的人馬上再查也查得到。
        drop(busy);
        let _ = send.send(part);
    });
}

/// 三個來源各自查；超過 `limit` 還沒回來的不等。
pub fn facts(query: &OriginQuery) -> OriginFacts {
    let until = query.limit.map(|limit| Instant::now() + limit);
    let (send, parts) = channel();
    let mut waiting = vec![0, 1, 2];
    // 沒提權時，看不到的排程工作連列都不會列出來。
    let mut facts = OriginFacts {
        partial: !self_elevated(),
        late: SOURCES.to_vec(),
        ..OriginFacts::default()
    };
    while !facts.late.is_empty() {
        // 上一次的還沒跑完的來源，等它空出來再開。
        waiting.retain(|&index| {
            let free = !BUSY[index].swap(true, Ordering::Acquire);
            if free {
                start(index, query, send.clone());
            }
            !free
        });
        let mut wait = Duration::from_millis(20);
        if let Some(until) = until {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            wait = wait.min(left);
        }
        let Ok(part) = parts.recv_timeout(wait) else {
            continue;
        };
        let done = match part {
            Part::Startup(found, partial) => {
                facts.startup = found;
                facts.partial |= partial;
                origin::STARTUP
            }
            Part::Tasks(found, partial) => {
                facts.tasks = found;
                facts.partial |= partial;
                origin::TASKS
            }
            Part::Crashes(found) => {
                facts.crashes = found;
                origin::CRASHES
            }
        };
        facts.late.retain(|&one| one != done);
    }
    facts
}

fn same_path(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// 第二個值：啟動項目是不是全部讀到了。
fn startup_items(path: &str) -> (Vec<String>, bool) {
    let (items, complete) = startup::items();
    let found = items
        .into_iter()
        .filter(|(_, source)| source.path.as_deref().is_some_and(|p| same_path(p, path)))
        .map(|(item, _)| {
            let state = if item.enabled {
                tm_core::t!(win::origin::enabled)
            } else {
                tm_core::t!(win::origin::disabled)
            };
            tm_core::t!(win::origin::item(&item.name, &item.kind, state))
        })
        .collect();
    (found, complete)
}

/// 執行 `path` 的排程工作（完整名稱）與有沒有讀不到的。`None`＝工作排程器連不上。
fn tasks(path: &str) -> Option<(Vec<String>, bool)> {
    // SAFETY: 成功才對應地 CoUninitialize；COM 物件都在那之前釋放。
    unsafe {
        let initialized = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let found = (|| {
            let service: ITaskService =
                CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER).ok()?;
            let empty = VARIANT::default();
            service.Connect(&empty, &empty, &empty, &empty).ok()?;
            let root = service.GetFolder(&BSTR::from("\\")).ok()?;
            let mut found = Vec::new();
            let mut partial = false;
            folder(&root, path, &mut found, &mut partial);
            Some((found, partial))
        })();
        if initialized {
            CoUninitialize();
        }
        found
    }
}

/// 一個資料夾與它底下的；看不到的跳過，記下有沒看到的。
fn folder(at: &ITaskFolder, path: &str, found: &mut Vec<String>, partial: &mut bool) {
    // SAFETY: COM 呼叫；索引照集合的數量（從 1 開始）。
    unsafe {
        if let Ok(list) = at.GetTasks(TASK_ENUM_HIDDEN.0) {
            for index in 1..=list.Count().unwrap_or(0) {
                let Ok(task) = list.get_Item(&VARIANT::from(index)) else {
                    *partial = true;
                    continue;
                };
                let runs = (|| {
                    let actions = task.Definition().ok()?.Actions().ok()?;
                    let mut count = 0;
                    actions.Count(&mut count).ok()?;
                    Some((1..=count).any(|i| {
                        let Ok(action) = actions.get_Item(i) else {
                            return false;
                        };
                        let mut kind = Default::default();
                        if action.Type(&mut kind).is_err() || kind != TASK_ACTION_EXEC {
                            return false;
                        }
                        let Ok(exec) = action.cast::<IExecAction>() else {
                            return false;
                        };
                        let mut program = BSTR::new();
                        exec.Path(&mut program).is_ok() && targets(&program.to_string(), path)
                    }))
                })();
                *partial |= runs.is_none();
                if runs == Some(true)
                    && let Ok(name) = task.Path()
                {
                    found.push(name.to_string());
                }
            }
        } else {
            *partial = true;
        }
        if let Ok(list) = at.GetFolders(0) {
            for index in 1..=list.Count().unwrap_or(0) {
                if let Ok(child) = list.get_Item(&VARIANT::from(index)) {
                    folder(&child, path, found, partial);
                } else {
                    *partial = true;
                }
            }
        } else {
            *partial = true;
        }
    }
}

/// 工作裡寫的程式（可能加引號、用環境變數、只寫檔名）是不是 `path`。
fn targets(program: &str, path: &str) -> bool {
    let program = startup::expand(program.trim().trim_matches('"'));
    if same_path(&program, path) {
        return true;
    }
    command_target(&program).is_some_and(|(found, _)| same_path(&found, path))
}

/// Application Error 1000（當掉）、Application Hang 1002（沒有回應）。
pub(crate) const CRASHES: PCWSTR = w!(
    "*[System[((Provider[@Name='Application Error'] and EventID=1000) or \
     (Provider[@Name='Application Hang'] and EventID=1002)) \
     and TimeCreated[timediff(@SystemTime) <= 2592000000]]]"
);

fn crashes(image: &str) -> Option<Vec<String>> {
    let found = events(w!("Application"), CRASHES, 2_000)?;
    Some(
        found
            .iter()
            .filter(|e| e.data.first().is_some_and(|name| same_path(name, image)))
            .take(SHOWN)
            .map(|e| {
                let what = match (e.id, e.data.get(6)) {
                    (1000, Some(code)) => tm_core::t!(win::origin::crash_code(code)),
                    (1000, None) => tm_core::t!(win::origin::crash).to_owned(),
                    _ => tm_core::t!(win::origin::hang).to_owned(),
                };
                tm_core::t!(win::origin::event(
                    &local_time(e.at).unwrap_or_default(),
                    &what
                ))
            })
            .collect(),
    )
}

/// 服務控制管理員記下的停止、當掉、啟動失敗。
const SERVICE_EVENTS: PCWSTR = w!("*[System[Provider[@Name='Service Control Manager'] and \
     (EventID=7000 or EventID=7009 or EventID=7011 or EventID=7022 or EventID=7023 or \
     EventID=7024 or EventID=7031 or EventID=7034) \
     and TimeCreated[timediff(@SystemTime) <= 2592000000]]]");

/// 服務進入某個狀態。
const STATE_EVENTS: PCWSTR = w!("*[System[Provider[@Name='Service Control Manager'] and \
     EventID=7036 and TimeCreated[timediff(@SystemTime) <= 2592000000]]]");

/// 名稱或顯示名稱是
/// `name`／`display` 的服務最近 30 天的事件，新的在前。
pub fn service_events(name: &str, display: &str) -> Option<Vec<ServiceEvent>> {
    let mut found = events(w!("System"), SERVICE_EVENTS, 2_000)?;
    // 「進入停止狀態」很多電腦不記；有記的話一起列。
    if let Some(changes) = events(w!("System"), STATE_EVENTS, 5_000) {
        found.extend(changes.into_iter().filter(|e| {
            e.data
                .get(1)
                .is_some_and(|state| state.contains("停止") || same_path(state, "stopped"))
        }));
        found.sort_by_key(|e| std::cmp::Reverse(e.at));
    }
    Some(
        found
            .iter()
            .filter_map(|e| {
                // 7009、7011 的第一欄是毫秒數，服務名稱在第二欄。
                let service = e.data.get(usize::from(matches!(e.id, 7009 | 7011)))?;
                if !same_path(service, name) && !same_path(service, display) {
                    return None;
                }
                Some(ServiceEvent {
                    at: local_time(e.at).unwrap_or_default(),
                    what: describe(e.id).to_owned(),
                })
            })
            .take(20)
            .collect(),
    )
}

fn describe(id: u16) -> &'static str {
    match id {
        7000 => tm_core::t!(win::origin::start_failed),
        7009 => tm_core::t!(win::origin::start_timeout),
        7011 => tm_core::t!(win::origin::control_timeout),
        7022 => tm_core::t!(win::origin::start_hung),
        7023 => tm_core::t!(win::origin::stop_error),
        7024 => tm_core::t!(win::origin::stop_own_error),
        7036 => tm_core::t!(win::origin::stopped),
        _ => tm_core::t!(win::origin::unexpected),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 這台電腦的事件記錄與排程工作讀得到（只讀）。
    #[test]
    fn reads_tasks_and_event_logs() {
        let program = std::env::current_exe().unwrap();
        let found = facts(&OriginQuery {
            image: "no-such-program.exe".into(),
            path: Some(program.to_string_lossy().into_owned()),
            limit: None,
        });
        assert!(found.late.is_empty());
        assert_eq!(found.startup, Some(Vec::new()));
        assert_eq!(found.tasks, Some(Vec::new()));
        // 時間到了就不等。
        let late = facts(&OriginQuery {
            image: "no-such-program.exe".into(),
            path: Some(program.to_string_lossy().into_owned()),
            limit: Some(std::time::Duration::ZERO),
        });
        assert!(late.late.contains(&origin::TASKS));
        // 那個來源還有查詢在跑：不再開新的，時間到就說沒查完。
        while BUSY[1].swap(true, Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let stuck = facts(&OriginQuery {
            image: "no-such-program.exe".into(),
            path: Some(program.to_string_lossy().into_owned()),
            limit: Some(Duration::from_secs(3)),
        });
        assert_eq!(stuck.late, vec![origin::TASKS]);
        BUSY[1].store(false, Ordering::Release);
        assert_eq!(found.crashes, Some(Vec::new()));
        assert_eq!(
            service_events("no-such-service", "no-such-service"),
            Some(Vec::new())
        );
    }

    #[test]
    fn task_programs_are_compared_after_quotes_and_variables() {
        let root = std::env::var("SystemRoot").unwrap();
        let path = format!(r"{root}\System32\cmd.exe");
        assert!(targets(r#""%SystemRoot%\System32\cmd.exe""#, &path));
        assert!(!targets(r"%SystemRoot%\System32\whoami.exe", &path));
    }
}
