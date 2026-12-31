//! 主程式端的請求處理，全部用假資料來源與假動作（不碰任何真的程式、服務、啟動項目）。

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::*;
use serde_json::{Value, json};
use tm_ai::feed::{Feed, Own};
use tm_ai::service::{ActionState, Answer, Ask, Event, Service};
use tm_ai::tools::Code;
use tm_core::action::{
    Action, ActionError, Actions, AffinityInfo, Completer, Done, DumpJob, ElevatedStatus, Pending,
    ServiceOp, TreeMember, WaitThread,
};
use tm_core::daylog::{self, Recorder};
use tm_core::fake::FakeActions;
use tm_core::history::History;
use tm_core::settings::AiAllow;
use tm_core::{Priority, ProcessKey, Reading, Snapshot};

fn world() -> Shared {
    let shared = Shared::default();
    shared.lock().unwrap().processes = vec![
        process(100, 11, "busy.exe", 50.0),
        process(200, 22, "idle.exe", 1.0),
        process(300, 33, "csrss.exe", 0.5),
    ];
    shared
}

fn setup() -> (Shared, Arc<FakeActions>, Events, Service) {
    let world = world();
    let fake = Arc::new(FakeActions::new());
    let events = Events::default();
    let service = service(&world, fake.clone(), &events);
    (world, fake, events, service)
}

fn data(answer: Answer) -> Value {
    match answer {
        Answer::Data(data) => data,
        other => panic!("{other:?}"),
    }
}

fn code(answer: Answer) -> Code {
    match answer {
        Answer::Error { code, .. } => code,
        other => panic!("{other:?}"),
    }
}

fn end(service: &Service, pid: u32, created: &str) -> Answer {
    service.handle(&ask(
        "end_process",
        json!({"pid": pid, "created_filetime": created}),
    ))
}

#[test]
fn unknown_values_are_null_with_a_reason_and_lists_have_limits() {
    let (_, _, _, service) = setup();
    let found = data(service.handle(&ask("processes", json!({"limit": 2}))));
    assert_eq!(found["total"], 3);
    assert_eq!(found["has_more"], true);
    assert_eq!(found["next_offset"], 2);
    let first = &found["processes"][0];
    assert_eq!(first["pid"], 100);
    assert_eq!(first["created_filetime"], "11");
    assert_eq!(first["cpu_percent"], 50.0);
    assert_eq!(first["network_bits_per_second"], Value::Null);
    assert_eq!(
        first["unavailable"]["network_bits_per_second"],
        "需要系統管理員權限"
    );
    assert_eq!(first["gpu_percent"], Value::Null);
    assert_eq!(first["disk_bytes_per_second"], 0);
    let rest = data(service.handle(&ask("processes", json!({"offset": 2, "limit": 5000}))));
    assert_eq!(rest["processes"].as_array().unwrap().len(), 1);
    assert_eq!(rest["has_more"], false);
    let by_memory = data(service.handle(&ask("processes", json!({"sort": "memory"}))));
    assert_eq!(by_memory["processes"][0]["pid"], 300);
    let filtered = data(service.handle(&ask("processes", json!({"filter": "idle"}))));
    assert_eq!(filtered["total"], 1);
    let one = data(service.handle(&ask("process", json!({"pid": 200}))));
    assert_eq!(one["process"]["command_line"], Value::Null);
    assert!(one["process"]["unavailable"]["command_line"].is_string());
    let perf = data(service.handle(&ask("performance", json!({}))));
    assert_eq!(perf["cpu"]["total_percent"], Value::Null);
    assert!(perf["cpu"]["unavailable"]["total_percent"].is_string());
}

#[test]
fn a_missing_or_wrong_identity_changes_nothing() {
    let (_, fake, _, service) = setup();
    assert_eq!(
        code(service.handle(&ask("end_process", json!({"pid": 100})))),
        Code::BadRequest
    );
    assert_eq!(code(end(&service, 100, "12")), Code::Replaced);
    assert_eq!(code(end(&service, 101, "11")), Code::Gone);
    assert_eq!(
        code(service.handle(&ask(
            "process",
            json!({"pid": 100, "created_filetime": "9"})
        ))),
        Code::Replaced
    );
    let wrong_name = json!({"source": startup_source().key(), "name": "別的", "enabled": false});
    assert_eq!(
        code(service.handle(&ask("startup_set", wrong_name))),
        Code::NotFound
    );
    let no_service = json!({"name": "nothing", "op": "stop"});
    assert_eq!(
        code(service.handle(&ask("service_control", no_service))),
        Code::NotFound
    );
    assert!(fake.performed().is_empty());
}

#[test]
fn actions_reach_the_backend_with_the_checked_identity() {
    let (_, fake, events, service) = setup();
    let done = data(end(&service, 100, "11"));
    assert_eq!(done["job"]["status"], "done");
    let key = ProcessKey {
        pid: 100,
        created: 11,
    };
    assert_eq!(performed(&fake), Some(Action::EndProcess { key }));
    let priority = json!({"pid": 100, "created_filetime": "11", "priority": "high"});
    let done = data(service.handle(&ask("set_priority", priority)));
    assert_eq!(done["job"]["result"]["priority"], "high");
    assert_eq!(
        performed(&fake),
        Some(Action::SetPriority {
            key,
            priority: Priority::High
        })
    );
    let restart = json!({"name": "spooler", "op": "restart"});
    data(service.handle(&ask("service_control", restart)));
    assert_eq!(
        performed(&fake),
        Some(Action::Service {
            name: "Spooler".into(),
            op: ServiceOp::Restart
        })
    );
    let disable = json!({"source": startup_source().key(), "name": "範例", "enabled": false});
    data(service.handle(&ask("startup_set", disable)));
    assert_eq!(
        performed(&fake),
        Some(Action::Startup {
            source: startup_source(),
            enable: false
        })
    );
    let events = events.lock().unwrap();
    assert!(events.iter().any(|e| matches!(
        e,
        Event::Log { what, refused: None } if what.starts_with("end_process")
    )));
    assert!(events.iter().any(|e| matches!(e, Event::Done(_))));
}

#[test]
fn a_critical_process_waits_for_the_user_on_screen() {
    let (_, fake, events, service) = setup();
    let waiting = data(end(&service, 300, "33"));
    assert_eq!(waiting["job"]["status"], "waiting_user");
    assert!(fake.performed().is_empty());
    let id = waiting["job"]["id"].as_u64().unwrap();
    // 再叫一次不會多跳一個確認框。
    assert_eq!(data(end(&service, 300, "33"))["job"]["id"], id);
    let confirms = |events: &Events| {
        events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| matches!(e, Event::Confirm { job, .. } if *job == id))
            .count()
    };
    assert_eq!(confirms(&events), 1);
    service.answer(id, false);
    let declined = data(service.handle(&ask("job", json!({"id": id}))));
    assert_eq!(declined["job"]["status"], "failed");
    assert_eq!(declined["job"]["error"]["code"], "user_declined");
    assert!(fake.performed().is_empty());

    let again = data(end(&service, 300, "33"));
    let id = again["job"]["id"].as_u64().unwrap();
    service.answer(id, true);
    let done = data(service.handle(&ask("job", json!({"id": id}))));
    assert_eq!(done["job"]["status"], "done");
    assert_eq!(fake.performed().len(), 1);
    // 即時優先順序也要確認。
    let realtime = json!({"pid": 100, "created_filetime": "11", "priority": "realtime"});
    let waiting = data(service.handle(&ask("set_priority", realtime)));
    assert_eq!(waiting["job"]["status"], "waiting_user");
    assert_eq!(fake.performed().len(), 1);
}

#[test]
fn the_screen_is_told_how_every_requested_action_ended() {
    let (_world, _actions, events, service) = setup();
    let states = |events: &Events| -> Vec<(Option<u64>, String, ActionState)> {
        events
            .lock()
            .unwrap()
            .drain(..)
            .filter_map(|e| match e {
                Event::Action {
                    job, what, state, ..
                } => Some((job, what, state)),
                _ => None,
            })
            .collect()
    };
    // 沒開始做就拒絕的也要說。
    end(&service, 999_999, "1");
    let refused = states(&events);
    assert_eq!(refused.len(), 1);
    assert_eq!(
        (refused[0].0, refused[0].1.as_str()),
        (None, "結束 PID 999999")
    );
    assert!(matches!(refused[0].2, ActionState::Failed(_)));
    // 查詢不算動作。
    service.handle(&Ask {
        tool: "processes".to_owned(),
        args: Default::default(),
    });
    assert!(states(&events).is_empty());
    assert!(!service.poll());
}

#[test]
fn an_unanswered_confirmation_expires_without_doing_anything() {
    let world = world();
    let fake = Arc::new(FakeActions::new());
    let events = Events::default();
    let service = Service::with_waits(
        config(&world, fake.clone(), &events),
        Duration::from_secs(1),
        Duration::ZERO,
    );
    let id = data(end(&service, 300, "33"))["job"]["id"]
        .as_u64()
        .unwrap();
    service.answer(id, true);
    let expired = data(service.handle(&ask("job", json!({"id": id}))));
    assert_eq!(expired["job"]["error"]["code"], "user_declined");
    assert!(fake.performed().is_empty());
}

/// 動作卡著（等 Windows 的確認視窗）的假實作。
#[derive(Default)]
struct Waiting {
    calls: AtomicUsize,
    pending: std::sync::Mutex<Option<Completer<Done>>>,
}

impl Actions for Waiting {
    fn perform(&self, _action: Action) -> Pending<Done> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let (done, pending) = tm_core::action::pending();
        *self.pending.lock().unwrap() = Some(done);
        pending
    }
    fn dump(&self, _: ProcessKey, _: String) -> DumpJob {
        unimplemented!()
    }
    fn tree(&self, _: ProcessKey) -> Pending<Vec<TreeMember>> {
        unimplemented!()
    }
    fn affinity(&self, _: ProcessKey) -> Pending<AffinityInfo> {
        unimplemented!()
    }
    fn wait_chain(&self, _: ProcessKey) -> Pending<Vec<WaitThread>> {
        unimplemented!()
    }
    fn power_requests(&self) -> Pending<String> {
        unimplemented!()
    }
    fn elevated_status(&self) -> ElevatedStatus {
        ElevatedStatus::default()
    }
    fn debugger_available(&self) -> bool {
        false
    }
    fn suggest_dump_path(&self, _: &str) -> String {
        String::new()
    }
}

#[test]
fn a_slow_action_says_waiting_and_is_not_repeated() {
    for (result, status, code) in [
        (Ok(Done::Ok), "done", Value::Null),
        (
            Err(ActionError::Cancelled),
            "failed",
            json!("user_declined"),
        ),
        (Err(ActionError::Denied), "failed", json!("denied")),
    ] {
        let world = world();
        let actions = Arc::new(Waiting::default());
        let events = Events::default();
        let service = Service::with_waits(
            config(&world, actions.clone(), &events),
            Duration::from_millis(100),
            Duration::from_secs(60),
        );
        let stop = json!({"name": "Spooler", "op": "stop"});
        let first = data(service.handle(&ask("service_control", stop.clone())));
        assert_eq!(first["job"]["status"], "waiting_user");
        let again = data(service.handle(&ask("service_control", stop)));
        assert_eq!(again["job"]["id"], first["job"]["id"]);
        assert_eq!(actions.calls.load(Ordering::SeqCst), 1);
        actions
            .pending
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .complete(result);
        let after = data(service.handle(&ask("job", json!({"id": first["job"]["id"]}))));
        assert_eq!(after["job"]["status"], status);
        assert_eq!(after["job"]["error"]["code"], code);
    }
}

#[test]
fn switched_off_means_nothing_works() {
    let (_, fake, _, service) = setup();
    let id = data(end(&service, 300, "33"))["job"]["id"]
        .as_u64()
        .unwrap();
    service.stop();
    service.answer(id, true);
    for (tool, args) in [
        ("processes", json!({})),
        ("end_process", json!({"pid": 100, "created_filetime": "11"})),
        ("job", json!({"id": id})),
    ] {
        assert_eq!(
            code(service.handle(&ask(tool, args))),
            Code::AiOff,
            "{tool}"
        );
    }
    assert!(fake.performed().is_empty());
}

#[test]
fn ask_first_holds_every_change_until_the_user_agrees_once() {
    let (_, fake, events, service) = setup();
    service.set_ask_first(true);
    let changes = [
        ("end_process", json!({"pid": 100, "created_filetime": "11"})),
        (
            "set_priority",
            json!({"pid": 100, "created_filetime": "11", "priority": "high"}),
        ),
        ("service_control", json!({"name": "spooler", "op": "stop"})),
        (
            "startup_set",
            json!({"source": startup_source().key(), "name": "範例", "enabled": false}),
        ),
    ];
    let mut jobs = Vec::new();
    for (tool, args) in changes {
        let waiting = data(service.handle(&ask(tool, args.clone())));
        assert_eq!(waiting["job"]["status"], "waiting_user", "{tool}");
        jobs.push(waiting["job"]["id"].as_u64().unwrap());
        // 同一件事再叫一次不多問。
        assert_eq!(
            data(service.handle(&ask(tool, args)))["job"]["id"],
            waiting["job"]["id"]
        );
    }
    // 本來就要確認的系統關鍵程式也只問一次。
    let critical = data(end(&service, 300, "33"))["job"]["id"]
        .as_u64()
        .unwrap();
    assert!(fake.performed().is_empty());
    let asked = events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| matches!(e, Event::Confirm { .. }))
        .count();
    assert_eq!(asked, 5);
    service.answer(critical, false);
    service.answer(jobs[1], false);
    assert!(fake.performed().is_empty());
    service.answer(jobs[0], true);
    assert_eq!(fake.performed().len(), 1);
}

/// 另一個視窗剛打開開關、這個視窗還沒跟上：照設定檔問。
#[test]
fn the_shared_setting_is_read_right_before_acting() {
    let (_, fake, _, service) = setup();
    let on = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let shared = on.clone();
    service.also_ask_first(move || shared.load(std::sync::atomic::Ordering::SeqCst));
    on.store(true, std::sync::atomic::Ordering::SeqCst);
    let waiting = data(service.handle(&ask(
        "service_control",
        json!({"name": "spooler", "op": "stop"}),
    )));
    assert_eq!(waiting["job"]["status"], "waiting_user");
    assert!(fake.performed().is_empty());
}

#[test]
fn passwords_in_command_lines_are_masked_and_cannot_be_searched_for() {
    let (world, _, _, service) = setup();
    {
        let mut world = world.lock().unwrap();
        let mut info = (*world.processes[0].info).clone();
        info.command_line = Reading::Value("busy.exe --password hunter2".into());
        world.processes[0].info = Arc::new(info);
    }
    let one = data(service.handle(&ask("process", json!({"pid": 100}))));
    assert_eq!(one["process"]["command_line"], "busy.exe --password ***");
    let found = |filter: &str| {
        data(service.handle(&ask("processes", json!({"filter": filter}))))["total"].clone()
    };
    assert_eq!(found("--password"), 1);
    assert_eq!(found("hunter2"), 0);
}

#[test]
fn startup_is_found_by_entry_name_and_says_how_to_read_the_impact() {
    let (_, _, _, service) = setup();
    let list = |filter: &str| data(service.handle(&ask("startup", json!({"filter": filter}))));
    assert_eq!(list("沒有這個")["total"], 0);
    let found = list("sampleentry");
    assert_eq!(found["total"], 1);
    let item = &found["items"][0];
    assert_eq!(item["name"], "範例");
    assert_eq!(item["impact"], "low");
    for name in ["startup_disk_bytes", "startup_cpu_ms"] {
        assert_eq!(item[name], Value::Null);
        let why = item["unavailable"][name].as_str().unwrap();
        assert!(why.contains("讀取啟動影響"), "{why}");
    }
    assert_eq!(item["unavailable"].get("impact"), None);
}

#[test]
fn ports_and_file_locks() {
    let (world, _, _, service) = setup();
    let key = ProcessKey {
        pid: 100,
        created: 11,
    };
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("locks-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = |name: &str| {
        let path = folder.join(name);
        std::fs::write(&path, "x").unwrap();
        path.to_string_lossy().into_owned()
    };
    let (locked, free, unknown) = (file("locked.txt"), file("free.txt"), file("unknown.txt"));
    {
        let mut world = world.lock().unwrap();
        world.listening = vec![(8080, key)];
        world.locks = vec![(locked.clone(), key)];
    }
    let found = data(service.handle(&ask("ports", json!({"port": 8080}))));
    assert_eq!(found["connections"][0]["name"], "busy");
    assert_eq!(found["connections"][0]["created_filetime"], "11");
    assert_eq!(found["connections"][0]["remote_port"], Value::Null);
    let none = data(service.handle(&ask("ports", json!({"port": 1}))));
    assert_eq!(none["total"], 0);
    let locks = |path: &str| service.handle(&ask("who_locks", json!({"path": path})));
    assert_eq!(data(locks(&locked))["processes"][0]["pid"], 100);
    assert_eq!(data(locks(&free))["processes"], json!([]));
    // 查不到跟沒有人占用不一樣。
    assert_eq!(code(locks(&unknown)), Code::Failed);
    assert_eq!(code(locks("relative.txt")), Code::BadRequest);
    // 網路與裝置路徑不收，也不去碰它（碰了會是「找不到」或查詢失敗）。
    for path in [
        r"\\server\share\x",
        "//server/share/x",
        r"\\?\UNC\server\share\x",
        "//?/UNC/server/share/x",
        r"\\.\pipe\x",
        r"\\?\GLOBALROOT\Device\Null",
    ] {
        let Answer::Error { code, message } = locks(path) else {
            panic!("{path}");
        };
        assert_eq!(code, Code::BadRequest, "{path}");
        assert!(message.contains("網路路徑"), "{path}: {message}");
    }
    // `/` 與 `\\?\X:\` 照常。
    assert_eq!(
        data(locks(&free.replace('\\', "/")))["processes"],
        json!([])
    );
    assert_ne!(
        serde_json::to_value(locks(&format!(r"\\?\{free}"))).unwrap()["error"]["code"],
        "bad_request"
    );
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn history_covers_live_seconds_and_stored_minutes() {
    let world = world();
    let fake = Arc::new(FakeActions::new());
    let events = Events::default();
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("history-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let snapshot = |at_ms: u64, cpu: f32| {
        let mut perf = tm_core::PerfSample::default();
        perf.cpu.total = Reading::Value(cpu);
        Snapshot {
            at_ms,
            processes: vec![process(1, 1, "old.exe", cpu)],
            perf: Arc::new(perf),
            ..Snapshot::default()
        }
    };
    let day_ago = (now - 86_400_000) / daylog::MINUTE_MS * daylog::MINUTE_MS;
    let mut recorder = Recorder::new(folder.clone());
    recorder.push(&snapshot(day_ago, 40.0), true);
    drop(recorder);
    let mut settings = config(&world, fake, &events);
    settings.history_dir = Some(folder.clone());
    let service = Service::new(settings);
    let mut live = History::default();
    for second in (0..10).rev() {
        live.push(&snapshot(now - second * 1000, 10.0));
    }
    service.publish(&live);
    let recent = data(service.handle(&ask("history", json!({}))));
    assert_eq!(recent["points"].as_array().unwrap().len(), 10);
    assert_eq!(recent["includes_minute_records"], false);
    assert_eq!(recent["points"][0]["top_cpu"][0]["name"], "old");
    let week = data(service.handle(&ask("history", json!({"minutes": 10_080, "limit": 500}))));
    assert_eq!(week["includes_minute_records"], true);
    assert_eq!(week["points"][0]["cpu_percent"], 40.0);
    assert_eq!(week["points"][0]["at_unix_ms"], day_ago);
    let few = data(service.handle(&ask("history", json!({"limit": 2}))));
    assert!(few["points"].as_array().unwrap().len() <= 2);
    // 畫面在記曲線的程式，process 一併給。
    let processes = world.lock().unwrap().processes.clone();
    let who = tm_core::curves::Who::of(&processes[0]);
    let curves = Arc::new(std::sync::Mutex::new(tm_core::curves::Curves::default()));
    let watched = Snapshot {
        at_ms: now,
        processes,
        ..Snapshot::default()
    };
    let plain = data(service.handle(&ask("process", json!({"pid": 100}))));
    assert!(plain["curve"].is_null());
    // 接上之後，畫面再記的不用另外送。
    service.share_curves(curves.clone());
    curves
        .lock()
        .unwrap()
        .record(&watched, std::slice::from_ref(&who), None);
    let followed = data(service.handle(&ask("process", json!({"pid": 100}))));
    assert_eq!(followed["curve"][0]["cpu_percent"], 50.0);
    let moment = data(service.handle(&ask("history", json!({"at_unix_ms": day_ago + 500}))));
    assert_eq!(moment["point"]["cpu_percent"], 40.0);
    let nothing = data(service.handle(&ask("history", json!({"at_unix_ms": day_ago - 3_600_000}))));
    assert_eq!(nothing["point"], Value::Null);
    assert!(nothing["reason"].is_string());
    std::fs::remove_dir_all(&folder).unwrap();
}

/// 做完動作後清單要重取，但不是從頭暖機（重設速率基準、多等好幾秒）。
#[test]
fn an_action_does_not_start_sampling_over() {
    let (world, _, _, service) = setup();
    data(service.handle(&ask("processes", json!({}))));
    let before = {
        let world = world.lock().unwrap();
        (world.restarts, world.snapshots)
    };
    data(end(&service, 100, "11"));
    data(service.handle(&ask("processes", json!({}))));
    let world = world.lock().unwrap();
    assert_eq!(world.restarts, before.0);
    assert!(world.snapshots > before.1, "清單要重取");
}

/// 秒級紀錄中間空掉的那段（暫停時別的視窗記的）要用每分鐘的紀錄補上。
#[test]
fn minutes_recorded_elsewhere_during_a_pause_are_included() {
    let world = world();
    let events = Events::default();
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("history-gap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let at = |at_ms: u64| Snapshot {
        at_ms,
        ..Snapshot::default()
    };
    let minute = (now - 10 * daylog::MINUTE_MS) / daylog::MINUTE_MS * daylog::MINUTE_MS;
    let mut recorder = Recorder::new(folder.clone());
    recorder.push(&at(minute), true);
    drop(recorder);
    let mut settings = config(&world, Arc::new(FakeActions::new()), &events);
    settings.history_dir = Some(folder.clone());
    let service = Service::new(settings);
    let mut live = History::default();
    live.push(&at(now - 20 * daylog::MINUTE_MS));
    live.push(&at(now - 1000));
    service.publish(&live);
    let found = data(service.handle(&ask("history", json!({}))));
    let points = found["points"].as_array().unwrap();
    assert_eq!(points.len(), 3, "{found}");
    assert_eq!(points[1]["at_unix_ms"], minute);
    assert_eq!(found["interval_ms"], Value::Null);
    let merged = data(service.handle(&ask("history", json!({"limit": 1}))));
    // 照有紀錄的那段（20 分鐘前到 1 秒前）。
    assert_eq!(merged["interval_ms"], 20 * daylog::MINUTE_MS - 1000 + 1);
    std::fs::remove_dir_all(&folder).unwrap();
}

/// 紀錄太長：併成更少的點放進字數上限，整段時間都在（最新的不可以不見）。
#[test]
fn a_long_history_is_merged_to_fit_instead_of_cut() {
    let world = world();
    let events = Events::default();
    let service = Arc::new(service(&world, Arc::new(FakeActions::new()), &events));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let mut live = History::default();
    for second in (0..400u64).rev() {
        let processes = (1..=6)
            .map(|i| process(i, 1, &format!("{}{i}.exe", "long-name".repeat(6)), 5.0))
            .collect();
        live.push(&Snapshot {
            at_ms: now - second * 1000,
            processes,
            ..Snapshot::default()
        });
    }
    service.publish(&live);
    let call = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"history","arguments":{"limit":500}}}"#;
    let output = Output::default();
    let answers = service.clone();
    tm_ai::mcp::serve(std::io::Cursor::new(call), output.clone(), move || {
        let service = answers.clone();
        move |ask: &tm_ai::service::Ask| service.handle(ask)
    })
    .unwrap();
    let reply: Value = serde_json::from_slice(&output.0.lock().unwrap()).unwrap();
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.chars().count() <= tm_ai::mcp::CHARS + 20);
    let data = &serde_json::from_str::<Value>(text).unwrap()["data"];
    assert_eq!(data["truncated"], Value::Null, "不可以砍掉");
    assert!(data["interval_ms"].as_u64().unwrap() > 0);
    let points = data["points"].as_array().unwrap();
    assert!(points.len() > 20, "{}", points.len());
    let last = points.last().unwrap()["at_unix_ms"].as_u64().unwrap();
    assert!(
        now - last <= 2 * data["interval_ms"].as_u64().unwrap(),
        "{last}"
    );
}

#[derive(Clone, Default)]
struct Output(Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for Output {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// 顯示卡是背景查的：第一次回答不可以說成沒有顯示卡，也不可以把還沒算出來的說成不支援。
#[test]
fn the_first_answer_waits_for_the_background_device_sample() {
    let (world, _, _, service) = setup();
    world.lock().unwrap().gpu_after = 3;
    let perf = data(service.handle(&ask("performance", json!({}))));
    assert_eq!(perf["gpus"][0]["utilization_percent"], 7.0, "{perf}");
}

/// 關掉「AI 連線」時正在等的事（暖機、清單、檔案占用）要立刻放手，關視窗與重開才不會卡住。
#[test]
fn switching_off_ends_a_wait_in_progress() {
    let (world, _, _, service) = setup();
    // 顯示卡一直查不到：第一次回答要暖機好幾秒。
    world.lock().unwrap().gpu_after = 1000;
    let service = Arc::new(service);
    let asking = service.clone();
    let waiting = std::thread::spawn(move || asking.handle(&ask("performance", json!({}))));
    std::thread::sleep(Duration::from_millis(300));
    let stopped = std::time::Instant::now();
    service.stop();
    assert_eq!(code(waiting.join().unwrap()), Code::AiOff);
    assert!(
        stopped.elapsed() < Duration::from_millis(500),
        "{:?}",
        stopped.elapsed()
    );
}

/// 同一分鐘記憶體與紀錄檔都有時用涵蓋得多的那一邊；併點的長度要含最後一筆分鐘紀錄。
#[test]
fn the_side_that_covers_more_of_a_minute_wins() {
    let world = world();
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("history-cover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let at = |at_ms: u64, cpu: f32| {
        let mut perf = tm_core::PerfSample::default();
        perf.cpu.total = Reading::Value(cpu);
        Snapshot {
            at_ms,
            perf: Arc::new(perf),
            ..Snapshot::default()
        }
    };
    let first = (now - 10 * daylog::MINUTE_MS) / daylog::MINUTE_MS * daylog::MINUTE_MS;
    let second = first + daylog::MINUTE_MS;
    let mut recorder = Recorder::new(folder.clone());
    for second_of in 0..120 {
        recorder.push(&at(first + second_of * 1000, 10.0), true);
    }
    drop(recorder);
    let mut settings = config(&world, Arc::new(FakeActions::new()), &Events::default());
    settings.history_dir = Some(folder.clone());
    let service = Service::new(settings);
    // 記憶體裡：第一分鐘只剩最後一秒，第二分鐘整分鐘都有。
    let mut live = History::default();
    live.push(&at(second - 1000, 90.0));
    for second_of in 0..60 {
        live.push(&at(second + second_of * 1000, 30.0));
    }
    service.publish(&live);
    let args = json!({"from_unix_ms": first, "to_unix_ms": now, "limit": 500});
    let found = data(service.handle(&ask("history", args)));
    let points = found["points"].as_array().unwrap();
    assert_eq!(points[0]["at_unix_ms"], first, "{found}");
    assert_eq!(points[0]["cpu_percent"], 10.0);
    assert_eq!(points.len(), 61, "第二分鐘用秒級的：{found}");
    assert_eq!(points[1]["cpu_percent"], 30.0);

    // 只有兩筆分鐘紀錄併成一點：涵蓋兩分鐘。
    service.publish(&History::default());
    let args = json!({"from_unix_ms": first, "to_unix_ms": now, "limit": 1});
    let merged = data(service.handle(&ask("history", args)));
    assert_eq!(merged["interval_ms"], 2 * daylog::MINUTE_MS, "{merged}");
    std::fs::remove_dir_all(&folder).unwrap();
}

/// 暖機過的服務，加上它用的那份資料來源（測試扮演「畫面」也去取樣）。
fn warmed(actions: Arc<dyn Actions>, wait: Duration) -> (Shared, Arc<Own>, Service) {
    let world = world();
    let events = Events::default();
    let mut config = config(&world, actions, &events);
    let inner = world.clone();
    let feed = Arc::new(Own::new(Box::new(move || common::source(inner))));
    config.source = feed.clone();
    let service = Service::with_waits(config, wait, Duration::from_secs(60));
    data(service.handle(&ask("processes", json!({}))));
    (world, feed, service)
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

#[test]
fn a_snapshot_taken_after_the_action_is_used_as_is() {
    let (world, feed, service) = warmed(Arc::new(FakeActions::new()), Duration::from_secs(1));
    data(end(&service, 100, "11"));
    std::thread::sleep(Duration::from_millis(20));
    let screen = feed.sample(unix_ms()).unwrap();
    let taken = world.lock().unwrap().snapshots;
    let started = std::time::Instant::now();
    let seen = data(service.handle(&ask("processes", json!({}))));
    assert_eq!(seen["at_unix_ms"], screen.snapshot.at_ms);
    assert_eq!(world.lock().unwrap().snapshots, taken);
    assert!(started.elapsed() < Duration::from_millis(500));
}

#[test]
fn an_action_finishing_unnoticed_still_makes_older_snapshots_stale() {
    let actions = Arc::new(Waiting::default());
    let (_, _, service) = warmed(actions.clone(), Duration::from_millis(50));
    let first = data(end(&service, 100, "11"));
    assert_eq!(first["job"]["status"], "waiting_user");
    std::thread::sleep(Duration::from_millis(20));
    let done_at = unix_ms();
    actions
        .pending
        .lock()
        .unwrap()
        .take()
        .unwrap()
        .complete(Ok(Done::Ok));
    std::thread::sleep(Duration::from_millis(20));
    // 沒有先用 job 查，直接查清單。
    let seen = data(service.handle(&ask("processes", json!({}))));
    assert!(seen["at_unix_ms"].as_u64().unwrap() > done_at);
}

/// 重新啟動可能只停成功：回報失敗時手上的服務清單一樣要丟掉。取消的什麼都沒做。
#[test]
fn a_failed_service_or_startup_action_still_drops_the_cached_list() {
    let (world, fake, _, service) = setup();
    fake.answer_with(|action| match action {
        Action::Service { .. } => Err(ActionError::Failed("停了但開不回來".into())),
        _ => Err(ActionError::Cancelled),
    });
    let restart = json!({"name": "Spooler", "op": "restart"});
    data(service.handle(&ask("service_control", restart)));
    let disable = json!({"source": startup_source().key(), "name": "範例", "enabled": false});
    data(service.handle(&ask("startup_set", disable)));
    let start = std::time::Instant::now();
    while world.lock().unwrap().applied.is_empty() && start.elapsed().as_secs() < 2 {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(
        world.lock().unwrap().applied,
        [Action::Service {
            name: "Spooler".into(),
            op: ServiceOp::Restart
        }]
    );
}

#[test]
fn a_sleeping_card_or_a_stuck_query_says_so_without_holding_up_the_answer() {
    let (world, _, _, service) = setup();
    {
        let mut world = world.lock().unwrap();
        world.gpu_after = 1;
        world.gpu_asleep = true;
    }
    let perf = data(service.handle(&ask("performance", json!({}))));
    let card = &perf["gpus"][0];
    assert_eq!(card["sleeping"], true);
    assert_eq!(card["temperature_celsius"], Value::Null);
    assert!(
        card["unavailable"]["temperature_celsius"]
            .as_str()
            .unwrap()
            .contains("休眠")
    );
    // 之前查到過：給舊的溫度，並講明是舊的。
    world.lock().unwrap().gpu_last = Reading::Value(45.0);
    std::thread::sleep(std::time::Duration::from_millis(10));
    let perf = data(service.handle(&ask("performance", json!({}))));
    let card = &perf["gpus"][0];
    assert_eq!(card["temperature_celsius"], 45.0);
    assert_eq!(card["sleeping"], true);
    assert_eq!(card["temperature_is_old"], true);
    assert!(
        card["temperature_note"]
            .as_str()
            .unwrap()
            .contains("不是現在的")
    );

    world.lock().unwrap().query_takes = std::time::Duration::from_secs(6);
    let start = std::time::Instant::now();
    let perf = data(service.handle(&ask("performance", json!({}))));
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
    assert_eq!(
        perf["gpus"][0]["unavailable"]["temperature_celsius"],
        "這次讀不到"
    );
}

#[test]
fn performance_lists_the_clock_of_every_logical_processor() {
    let (_, _, _, service) = setup();
    let perf = data(service.handle(&ask("performance", json!({}))));
    assert_eq!(
        perf["cpu"]["logical_processors_ghz"],
        json!([3.46, null, null])
    );
}

#[test]
fn asking_for_performance_reads_the_gpu_temperature_that_nobody_was_watching() {
    let (world, _, _, service) = setup();
    world.lock().unwrap().gpu_after = 1;
    // 只問清單不查溫度。
    data(service.handle(&ask("processes", json!({}))));
    assert_eq!(world.lock().unwrap().temperature_queries, 0);
    let perf = data(service.handle(&ask("performance", json!({}))));
    assert_eq!(perf["gpus"][0]["temperature_celsius"], 41.0);
    assert_eq!(world.lock().unwrap().temperature_queries, 1);
}

fn changes() -> [(&'static str, Value); 4] {
    [
        ("end_process", json!({"pid": 100, "created_filetime": "11"})),
        (
            "set_priority",
            json!({"pid": 100, "created_filetime": "11", "priority": "high"}),
        ),
        ("service_control", json!({"name": "spooler", "op": "stop"})),
        (
            "startup_set",
            json!({"source": startup_source().key(), "name": "範例", "enabled": false}),
        ),
    ]
}

#[test]
fn what_the_user_has_not_allowed_is_refused_with_a_reason_not_an_error() {
    let none = AiAllow {
        processes: false,
        services: false,
        startup: false,
        commands: true,
    };
    for shared in [false, true] {
        let (_, fake, events, service) = setup();
        if shared {
            service.also_allow(move || none);
        } else {
            service.set_allow(none);
        }
        for (tool, args) in changes() {
            let reply = data(service.handle(&ask(tool, args)));
            assert_eq!(reply["status"], "not_allowed", "{tool}");
            let why = reply["message"].as_str().unwrap();
            assert!(why.contains("AI 連線") && why.contains("不要重試"), "{why}");
        }
        assert!(fake.performed().is_empty());
        let events = events.lock().unwrap();
        assert!(!events.iter().any(|e| matches!(e, Event::Confirm { .. })));
        let refused = events
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    Event::Log {
                        refused: Some(_),
                        ..
                    }
                )
            })
            .count();
        assert_eq!(refused, 4);
    }
}

#[test]
fn each_switch_closes_only_its_own_kind() {
    let kinds = [
        (
            AiAllow {
                processes: false,
                ..AiAllow::ALL
            },
            [false, false, true, true],
        ),
        (
            AiAllow {
                services: false,
                ..AiAllow::ALL
            },
            [true, true, false, true],
        ),
        (
            AiAllow {
                startup: false,
                ..AiAllow::ALL
            },
            [true, true, true, false],
        ),
    ];
    for (allow, open) in kinds {
        for ((tool, args), open) in changes().into_iter().zip(open) {
            let (_, fake, _, service) = setup();
            service.set_allow(allow);
            data(service.handle(&ask(tool, args)));
            assert_eq!(!fake.performed().is_empty(), open, "{tool} {allow:?}");
        }
    }
}

/// 等使用者確認的時候他把那一類關掉了：之後按允許也不做。
#[test]
fn switching_a_kind_off_while_waiting_cancels_the_action() {
    let (_, fake, events, service) = setup();
    service.set_ask_first(true);
    let (tool, args) = changes()[2].clone();
    let waiting = data(service.handle(&ask(tool, args)));
    let id = waiting["job"]["id"].as_u64().unwrap();
    service.set_allow(AiAllow {
        services: false,
        ..AiAllow::ALL
    });
    // 畫面定時叫的那一下就收掉確認框，不用等使用者按。
    assert!(!service.poll());
    assert!(events.lock().unwrap().iter().any(|e| matches!(
        e,
        Event::Action { job: Some(job), state: ActionState::Failed(_), .. } if *job == id
    )));
    service.answer(id, true);
    assert!(fake.performed().is_empty());
    let job = data(service.handle(&ask("job", json!({"id": id}))));
    assert_eq!(job["job"]["status"], "not_allowed");
}

#[test]
fn command_lines_and_window_titles_are_withheld_when_not_shared() {
    let (world, _, _, service) = setup();
    {
        let mut world = world.lock().unwrap();
        let mut info = (*world.processes[0].info).clone();
        info.command_line = Reading::Value("busy.exe --secret-flag".into());
        world.processes[0].info = Arc::new(info);
        world.processes[0].windows = vec![text("我的秘密文件")].into();
    }
    service.set_allow(AiAllow {
        commands: false,
        ..AiAllow::ALL
    });
    let one = data(service.handle(&ask("process", json!({"pid": 100}))));
    for field in ["command_line", "window_titles"] {
        assert_eq!(one["process"][field], Value::Null, "{field}");
        assert_eq!(one["process"]["unavailable"][field], "使用者沒有開放");
    }
    // 找得到等於看得到：命令列也不能拿來搜尋。
    let found = data(service.handle(&ask("processes", json!({"filter": "--secret-flag"}))));
    assert_eq!(found["total"], 0);
    let items = data(service.handle(&ask("startup", json!({}))));
    let item = &items["items"][0];
    assert_eq!(item["command_line"], Value::Null);
    assert_eq!(item["unavailable"]["command_line"], "使用者沒有開放");
    let text = format!("{one}{found}{items}");
    assert!(
        !text.contains("secret-flag") && !text.contains("秘密文件"),
        "{text}"
    );
}

/// 會改東西的要求一筆一筆記：做了、拒絕、逾時、沒開放、找不到；查詢不記，不記命令列。
#[test]
fn every_change_the_ai_asks_for_is_logged() {
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("ailog-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let file = folder.join("ai-log.jsonl");
    let world = world();
    let fake = Arc::new(FakeActions::new());
    let events = Events::default();
    let service = Service::with_waits(
        config(&world, fake.clone(), &events),
        Duration::from_secs(5),
        Duration::from_millis(300),
    );
    service.log_to(file.clone());
    data(service.handle(&ask("processes", json!({}))));
    data(end(&service, 100, "11"));
    code(end(&service, 101, "11"));
    service.handle(&ask("end_process", json!({"pid": 100})));
    // 要問的：第一次按不要，第二次沒人理。
    let job = data(end(&service, 300, "33"))["job"]["id"]
        .as_u64()
        .unwrap();
    service.answer(job, false);
    data(end(&service, 300, "33"));
    std::thread::sleep(Duration::from_millis(400));
    service.poll();
    // 等確認時關掉 AI 連線。
    data(end(&service, 300, "33"));
    service.set_allow(AiAllow {
        services: false,
        ..AiAllow::ALL
    });
    let stop = json!({"name": "Spooler", "op": "stop"});
    data(service.handle(&ask("service_control", stop)));
    service.stop();

    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains("command_line"));
    let lines: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let found: Vec<(&str, &str, &str)> = lines
        .iter()
        .map(|l| {
            let text = |key: &str| l[key].as_str().unwrap();
            (text("tool"), text("result"), text("confirmation"))
        })
        .collect();
    assert_eq!(
        found,
        [
            ("end_process", "done", "not_asked"),
            ("end_process", "refused", "not_asked"),
            ("end_process", "refused", "not_asked"),
            ("end_process", "declined", "declined"),
            ("end_process", "timeout", "no_reply"),
            ("service_control", "not_allowed", "not_asked"),
            ("end_process", "cancelled", "not_answered"),
        ]
    );
    assert!(lines[0]["target"].as_str().unwrap().contains("100"));
    assert_eq!(lines[0]["administrator"], false);
    assert_eq!(lines[0]["time"].as_str().unwrap().len(), 19);
    std::fs::remove_dir_all(folder).unwrap();
}

/// 紀錄寫不進去（路徑是個資料夾）時動作照做。
#[test]
fn an_unwritable_log_does_not_stop_the_action() {
    let (_, fake, _, service) = setup();
    service.log_to(std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")));
    assert_eq!(data(end(&service, 100, "11"))["job"]["status"], "done");
    assert_eq!(fake.performed().len(), 1);
}

#[test]
fn events_are_the_same_list_the_screen_shows() {
    use tm_core::events as timeline;

    let world = world();
    let fake = Arc::new(FakeActions::new());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let demo = timeline::demo(now, false);
    let rows = demo.rows(0, u64::MAX, None);
    fake.set_events(demo);
    let service = service(&world, fake.clone(), &Events::default());
    let folder = std::env::temp_dir().join(format!("tm-ai-security-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    service.log_to(folder.join("ai.log"));

    // 資安提醒從沒查過：清單與安全類都講缺了什麼。
    for (tool, missing) in [("security", 4), ("events", 2)] {
        let out = data(service.handle(&ask(tool, json!({}))));
        assert_eq!(out["complete"], false, "{tool}");
        assert_eq!(out["notes"].as_array().unwrap().len(), missing, "{tool}");
    }
    let disk = data(service.handle(&ask("events", json!({"category": "disk"}))));
    assert_eq!(disk["complete"], true);
    let book = tm_core::security::Book {
        answered: tm_core::security::CATEGORIES
            .into_iter()
            .map(str::to_owned)
            .collect(),
        ..Default::default()
    };
    book.save(&folder.join(tm_core::security::FILE_NAME))
        .unwrap();
    let security = data(service.handle(&ask("security", json!({}))));
    assert_eq!(security["complete"], true);
    assert_eq!(security.get("notes"), None);

    // 防護與接聽沒查到：時間軸用不到，清單才要講。
    let timeline_only = tm_core::security::Book {
        answered: ["entries", "events"].map(str::to_owned).into(),
        ..Default::default()
    };
    timeline_only
        .save(&folder.join(tm_core::security::FILE_NAME))
        .unwrap();
    let events = data(service.handle(&ask("events", json!({}))));
    assert_eq!(events["complete"], true);
    let security = data(service.handle(&ask("security", json!({}))));
    assert_eq!(security["notes"].as_array().unwrap().len(), 2);
    book.save(&folder.join(tm_core::security::FILE_NAME))
        .unwrap();

    let all = data(service.handle(&ask("events", json!({}))));
    assert_eq!(all["total"], rows.len());
    assert_eq!(all["complete"], true);
    for (item, row) in all["events"].as_array().unwrap().iter().zip(&rows) {
        assert_eq!(item["text"], row.what.text());
        assert_eq!(item["count"], row.count);
        assert_eq!(item["last_unix_ms"], row.last_ms);
        assert_eq!(item["category"], row.what.category().code());
    }
    let disk = data(service.handle(&ask("events", json!({"category": "disk", "limit": 1}))));
    assert_eq!(disk["events"][0]["category"], "disk");
    assert_eq!(disk["events"][0]["sources"][0]["event_id"], 129);
    let ai = data(service.handle(&ask("events", json!({"category": "ai"}))));
    assert!(ai["events"][0]["ai"]["result"].is_string());
    assert!(ai["events"][0]["ai"]["tool"].is_string());
    let next = data(service.handle(&ask("events", json!({"limit": 1, "offset": 1}))));
    assert_eq!(next["events"][0]["text"], rows[1].what.text());

    let older = data(service.handle(&ask("events", json!({"minutes": 100_000}))));
    assert_eq!(older["complete"], false);
    assert!(!older["notes"].as_array().unwrap().is_empty());
    let month = data(service.handle(&ask("events", json!({"minutes": 43_200}))));
    assert_eq!(month["complete"], true);
    let ten_days_ago = now - 10 * 24 * 60 * 60_000;
    let past = data(service.handle(&ask("events", json!({"to_unix_ms": ten_days_ago}))));
    assert_eq!(past["complete"], false);

    fake.set_events(timeline::demo(now, true));
    let partial = data(service.handle(&ask("events", json!({}))));
    assert_eq!(partial["complete"], false);
    assert!(!partial["notes"].as_array().unwrap().is_empty());
    std::fs::remove_dir_all(folder).unwrap();
}
