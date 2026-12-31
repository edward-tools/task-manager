//! `overview`、`report`、`events` 的出事存證、`task`、`job` 的 `wait_seconds` 與 MCP
//! 提示；全部用假資料。

mod common;

use std::io::Cursor;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use serde_json::{Value, json};
use tm_ai::service::{Answer, Event, Service};
use tm_ai::tools::Code;
use tm_core::alert::{Record, Told};
use tm_core::fake::FakeActions;
use tm_core::i18n::Localized;
use tm_core::incident;

fn setup(name: &str) -> (Arc<FakeActions>, Events, Service, std::path::PathBuf) {
    let world = Shared::default();
    world.lock().unwrap().processes = vec![
        process(100, 11, "busy.exe", 50.0),
        process(300, 33, "csrss.exe", 0.5),
    ];
    let fake = Arc::new(FakeActions::new());
    let events = Events::default();
    let service = service(&world, fake.clone(), &events);
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/testdata")
        .join(format!("recent-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    service.log_to(folder.join(tm_core::ailog::FILE_NAME));
    (fake, events, service, folder)
}

fn data(answer: Answer) -> Value {
    match answer {
        Answer::Data(data) => data,
        other => panic!("{other:?}"),
    }
}

fn now() -> u64 {
    std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as u64
}

#[test]
fn a_task_id_is_checked_and_written_down() {
    let (_, _, service, folder) = setup("task");
    for bad in ["has space", "", &"x".repeat(41)] {
        let answer = service.handle(&ask("performance", json!({"task": bad})));
        assert!(
            matches!(
                answer,
                Answer::Error {
                    code: Code::BadRequest,
                    ..
                }
            ),
            "{bad}: {answer:?}"
        );
    }
    let done = data(service.handle(&ask(
        "end_process",
        json!({"pid": 100, "created_filetime": "11", "task": "slow-0101"}),
    )));
    assert_eq!(done["job"]["task"], "slow-0101");
    let log = std::fs::read_to_string(folder.join(tm_core::ailog::FILE_NAME)).unwrap();
    let line: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    assert_eq!(line["task"], "slow-0101");
    // 沒帶的照舊沒有這一欄。
    data(service.handle(&ask(
        "end_process",
        json!({"pid": 100, "created_filetime": "11"}),
    )));
    let log = std::fs::read_to_string(folder.join(tm_core::ailog::FILE_NAME)).unwrap();
    let line: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    assert_eq!(line.get("task"), None);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn overview_says_what_the_screen_says() {
    let (_, _, service, folder) = setup("overview");
    let found = data(service.handle(&ask("overview", json!({}))));
    assert_eq!(found["why_slow"], "目前沒有看到讓電腦變慢的狀況");
    assert!(
        found["events_range"]
            .as_str()
            .unwrap()
            .starts_with("24 小時內")
    );
    assert_eq!(found["busiest"][0]["name"], "busy");
    assert_eq!(found["busiest"][0]["pid"], 100);
    assert!(found["security_findings"].as_array().unwrap().is_empty());
    assert!(found["open_alerts"].as_array().unwrap().is_empty());
    service.set_screen(
        Some(Localized {
            zh: "記憶體快滿了".into(),
            en: "Memory is nearly full".into(),
        }),
        vec![Record {
            told: Told::Unclean,
            top: Vec::new(),
        }],
    );
    let found = data(service.handle(&ask("overview", json!({}))));
    assert_eq!(found["why_slow"], "記憶體快滿了");
    assert_eq!(found["open_alerts"].as_array().unwrap().len(), 1);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn report_and_events_include_both_apps_and_saved_snapshots() {
    let (fake, _, service, folder) = setup("report");
    let now = now();
    fake.set_events(tm_core::events::demo(now, false));
    let kept = incident::folder_in(&folder);
    for one in incident::demo(now) {
        incident::save(&kept, &one, now).unwrap();
    }
    let report = data(service.handle(&ask("report", json!({"minutes": 180}))));
    let text = report["text"].as_str().unwrap();
    assert!(text.contains("檔案總管 FM"), "{text}");
    assert!(text.contains("photo-editor.exe"), "{text}");
    assert_eq!(report["snapshots"].as_array().unwrap().len(), 2);

    let events = data(service.handle(&ask("events", json!({"minutes": 180}))));
    let id = events["snapshots"][0]["id"].as_u64().unwrap();
    let apps: Vec<&str> = events["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["ai"]["app"].as_str())
        .collect();
    assert!(apps.contains(&"fm") && apps.contains(&"tm"), "{apps:?}");
    let one = data(service.handle(&ask("events", json!({"snapshot": id}))));
    assert_eq!(one["snapshot"]["records"], 240);
    assert!(one["snapshot"]["points"].as_array().unwrap().len() <= 40);
    assert_eq!(one["snapshot"]["programs"][0]["name"], "video-export.exe");
    let missing = service.handle(&ask("events", json!({"snapshot": 1})));
    assert!(matches!(
        missing,
        Answer::Error {
            code: Code::NotFound,
            ..
        }
    ));
    std::fs::remove_dir_all(folder).unwrap();
}

/// 要使用者按確認的工作：`wait_seconds` 不空等，立刻回並說明在等他按；按了之後查得到
/// 結果。重複的查詢不在畫面上一筆一筆列。
#[test]
fn a_job_waiting_for_the_user_is_returned_at_once() {
    let (_, events, service, folder) = setup("wait");
    let waiting = data(service.handle(&ask(
        "end_process",
        json!({"pid": 300, "created_filetime": "33"}),
    )));
    assert_eq!(waiting["job"]["awaiting_confirmation"], true);
    let id = waiting["job"]["id"].as_u64().unwrap();
    let job = ask("job", json!({"id": id, "wait_seconds": 50}));
    let started = Instant::now();
    let asked = data(tm_ai::wait::ask(&job, &mut |a| service.handle(a), || false));
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(asked["job"]["status"], "waiting_user");
    assert_eq!(asked["job"]["awaiting_confirmation"], true);
    service.answer(id, true);
    let done = data(tm_ai::wait::ask(&job, &mut |a| service.handle(a), || false));
    assert_eq!(done["job"]["status"], "done");
    assert_eq!(done["job"].get("awaiting_confirmation"), None);
    let logged = events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| matches!(e, Event::Log { what, .. } if what.starts_with("job ")))
        .count();
    assert_eq!(logged, 2);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn the_prompts_are_listed_and_filled_in() {
    let requests = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
        json!({"jsonrpc":"2.0","id":2,"method":"prompts/list"}),
        json!({"jsonrpc":"2.0","id":3,"method":"prompts/get","params":{"name":"slow_computer"}}),
        json!({"jsonrpc":"2.0","id":4,"method":"prompts/get","params":{"name":"cannot_delete","arguments":{"path":"D:\\a.txt"}}}),
        json!({"jsonrpc":"2.0","id":5,"method":"prompts/get","params":{"name":"nope"}}),
        json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"job","arguments":{"id":1,"wait_seconds":50}}}),
        json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"performance"}}),
    ];
    let input: String = requests.iter().map(|r| format!("{r}\n")).collect();
    let mut output = Vec::new();
    // `job` 一直回「等使用者」，直到別的查詢做過。
    let asked = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let connect = move || {
        let asked = asked.clone();
        move |a: &tm_ai::service::Ask| {
            use std::sync::atomic::Ordering;
            let status = if a.tool != "job" {
                asked.store(true, Ordering::SeqCst);
                "other"
            } else if asked.load(Ordering::SeqCst) {
                "done"
            } else {
                "waiting_user"
            };
            Answer::Data(json!({"job": {"status": status}}))
        }
    };
    tm_ai::mcp::serve(Cursor::new(input.into_bytes()), &mut output, connect).unwrap();
    let replies: Vec<Value> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let by_id = |id: u64| replies.iter().find(|r| r["id"] == id).unwrap();
    assert!(by_id(1)["result"]["capabilities"]["prompts"].is_object());
    let names: Vec<&str> = by_id(2)["result"]["prompts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["slow_computer", "cannot_delete"]);
    let text = |id| {
        by_id(id)["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
    };
    assert!(text(3).contains("overview"));
    assert!(text(4).contains("D:\\a.txt") && text(4).contains("who_locks"));
    assert!(by_id(5)["error"].is_object());
    // 等待中的 `job` 沒有擋住後面的查詢，而且比它晚回。
    let order: Vec<u64> = replies.iter().filter_map(|r| r["id"].as_u64()).collect();
    let at = |id| order.iter().position(|&o| o == id).unwrap();
    assert!(at(7) < at(6), "{order:?}");
}

#[test]
fn a_long_report_says_how_many_are_not_listed() {
    let (fake, _, service, folder) = setup("cut");
    let now = now();
    let mut events = tm_core::events::demo(now, false);
    let one = events.events.last().unwrap().clone();
    events.events = (0..320)
        .map(|i| {
            let mut event = one.clone();
            event.at_ms = now - (320 - i) * 1000;
            // 連續相同的會併成一項：每筆名稱不同。
            event.what = tm_core::events::Happened::ProgramCrash(format!("p{i}.exe"));
            event
        })
        .collect();
    fake.set_events(events);
    let report = data(service.handle(&ask("report", json!({"minutes": 30}))));
    let total = report["entries"].as_u64().unwrap();
    assert!(total >= 320, "{total}");
    assert_eq!(report["entries_not_listed"], total - 300);
    let text = report["text"].as_str().unwrap();
    assert!(
        text.contains(&format!("還有 {} 筆沒列", total - 300)),
        "{text}"
    );
    std::fs::remove_dir_all(folder).unwrap();
}

/// 很大的一份存證併到 MCP 交得出去，觸發那一點原樣留著。
#[test]
fn a_big_snapshot_is_thinned_and_keeps_the_trigger_point() {
    let (_, _, service, folder) = setup("big");
    let now = now();
    let mut one = incident::demo(now).remove(0);
    let name = "a-rather-long-program-name-".repeat(3);
    let programs: Vec<tm_core::daylog::Program> = (0..5)
        .map(|i| tm_core::daylog::Program {
            name: format!("{name}{i}.exe"),
            value: 1.0,
        })
        .collect();
    for point in &mut one.points {
        point.top_cpu = programs.clone();
        point.top_memory = programs.clone();
        point.top_disk = Some(programs.clone());
        point.top_network = Some(programs.clone());
        point.top_gpu = Some(programs.clone());
    }
    let trigger = one
        .points
        .iter()
        .position(|p| p.at_ms.abs_diff(one.id) < 500)
        .unwrap();
    one.points[trigger].cpu_percent = Some(99.5);
    incident::save(&incident::folder_in(&folder), &one, now).unwrap();
    let found = data(service.handle(&ask("events", json!({"snapshot": one.id}))));
    assert!(found.to_string().chars().count() <= tm_ai::mcp::CHARS);
    let points = found["snapshot"]["points"].as_array().unwrap();
    assert_eq!(found["snapshot"]["merged"], true);
    assert!(
        points
            .iter()
            .any(|p| p["at_unix_ms"] == one.points[trigger].at_ms && p["cpu_percent"] == 99.5),
        "{points:?}"
    );
    std::fs::remove_dir_all(folder).unwrap();
}

/// 很多件、路徑很長的事件也算進大小：整份放得下，寫明省略幾件，觸發那一點還在。
#[test]
fn long_events_count_toward_the_snapshot_size() {
    let (_, _, service, folder) = setup("long-events");
    let now = now();
    let mut one = incident::demo(now).remove(0);
    let path = format!("D:\\{}", "very-long-folder-name\\".repeat(150));
    one.events = (0..60)
        .map(|i| incident::Noted {
            at_ms: one.id + i,
            what: tm_core::events::Happened::ProgramCrash(format!("{path}{i}.exe")),
        })
        .collect();
    incident::save(&incident::folder_in(&folder), &one, now).unwrap();
    let found = data(service.handle(&ask("events", json!({"snapshot": one.id}))));
    let size = found.to_string().chars().count();
    assert!(size <= tm_ai::mcp::CHARS, "{size}");
    let snapshot = &found["snapshot"];
    let listed = snapshot["events"].as_array().unwrap().len();
    assert!(listed > 0 && listed < 30, "{listed}");
    assert_eq!(snapshot["events_total"], 60);
    assert_eq!(snapshot["events_omitted"], 60 - listed);
    let trigger = one
        .points
        .iter()
        .min_by_key(|p| p.at_ms.abs_diff(one.id))
        .unwrap()
        .at_ms;
    assert!(
        snapshot["points"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["at_unix_ms"] == trigger)
    );
    std::fs::remove_dir_all(folder).unwrap();
}
