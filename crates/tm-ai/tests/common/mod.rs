//! 假的主程式資料來源：內容固定，測試可以改。
#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use tm_ai::feed::Own;
use tm_ai::service::{Ask, Config, Event, Service};
use tm_core::action::{Action, Actions};
use tm_core::{
    Category, Connection, FileUser, FileUserStatus, Process, ProcessInfo, ProcessKey, Reading,
    ServiceState, Snapshot, Source, StartupImpact, StartupItem, StartupScope, StartupSource, Text,
};

pub fn text(value: &str) -> Text {
    value.into()
}

pub fn process(pid: u32, created: u64, image: &str, cpu: f32) -> Process {
    Process {
        key: ProcessKey { pid, created },
        info: Arc::new(ProcessInfo {
            kind: Default::default(),
            name: image.trim_end_matches(".exe").into(),
            image: image.into(),
            category: Category::Background,
            parent_pid: None,
            publisher: Reading::Value(text("測試")),
            signature: Reading::Value(tm_core::Signature::Verified),
            description: Reading::Unsupported,
            path: Reading::Value(format!(r"C:\test\{image}").into()),
            command_line: Reading::NeedsAdmin,
            user: Reading::Value(text("tester")),
            architecture: Reading::Value(text("x64")),
            role: None,
            traits: Default::default(),
            icon: Reading::Unsupported,
        }),
        status: Default::default(),
        efficiency: false,
        cpu: Reading::Value(cpu),
        cpu_seconds: Reading::Value(1),
        memory: Reading::Value(u64::from(pid) * 1000),
        working_set: Reading::Value(1),
        commit: Reading::Value(1),
        disk: Reading::Value(0),
        network: Reading::NeedsAdmin,
        gpu: Reading::Unsupported,
        gpu_engine: Reading::Unsupported,
        gpu_engines: Arc::from([]),
        npu: Reading::Unsupported,
        npu_engine: Reading::Unsupported,
        power: Reading::Unsupported,
        power_trend: Reading::Unsupported,
        power_trend_score: 0.0,
        threads: Reading::Value(1),
        handles: Reading::Value(1),
        ports: Arc::from([]),
        counters: Default::default(),
        windows: Arc::from([]),
        services: Arc::from([]),
    }
}

/// 測試放進假來源的東西。
#[derive(Default)]
pub struct World {
    pub processes: Vec<Process>,
    /// (連接埠, 擁有者)。
    pub listening: Vec<(u16, ProcessKey)>,
    pub locks: Vec<(String, ProcessKey)>,
    pub snapshots: usize,
    /// 重新起算（暖機）幾次。
    pub restarts: usize,
    /// 明確問了幾次顯示卡溫度。
    pub temperature_queries: usize,
    /// 那次查詢要多久。
    pub query_takes: std::time::Duration,
    pub gpu_asleep: bool,
    /// 休眠中的卡回的舊溫度（沒查到過就是沒有）。
    pub gpu_last: Reading<f32>,
    /// 模仿真的來源：顯示卡在背景查，重新取樣後第幾次才拿得到（0：沒有顯示卡）。
    pub gpu_after: usize,
    since_restart: usize,
    /// 被告知「做過（或可能做了一半）」的動作。
    pub applied: Vec<Action>,
}

pub type Shared = Arc<Mutex<World>>;

struct Fake(Shared);

impl Source for Fake {
    fn snapshot(&mut self, now_ms: u64) -> Snapshot {
        let mut world = self.0.lock().unwrap();
        world.snapshots += 1;
        world.since_restart += 1;
        let mut perf = tm_core::PerfSample::default();
        if world.gpu_after > 0 && world.since_restart >= world.gpu_after {
            perf.gpus = vec![tm_core::AcceleratorSample {
                name: "GPU 0".into(),
                utilization: Reading::Value(7.0),
                adapter_id: 1,
                model: "測試卡".into(),
                integrated: Default::default(),
                engines: Vec::new(),
                dedicated_used: Default::default(),
                dedicated_total: Default::default(),
                shared_used: Default::default(),
                shared_total: Default::default(),
                temperature_c: Default::default(),
                asleep: false,
                driver_version: Default::default(),
                directx: Default::default(),
                location: Default::default(),
                driver_date: Default::default(),
                reserved_memory: Default::default(),
                link: None,
            }];
        }
        let mut processes = world.processes.clone();
        for p in &mut processes {
            p.ports = world
                .listening
                .iter()
                .filter(|l| l.1 == p.key)
                .map(|l| l.0)
                .collect();
        }
        perf.cpu.core_ghz = vec![Some(3.456), None, Some(0.0)];
        Snapshot {
            at_ms: now_ms,
            processes,
            perf: Arc::new(perf),
            ..Snapshot::default()
        }
    }

    fn applied(&mut self, action: &Action) {
        self.0.lock().unwrap().applied.push(action.clone());
    }

    fn restart_sampling(&mut self) {
        let mut world = self.0.lock().unwrap();
        world.since_restart = 0;
        world.restarts += 1;
    }

    fn services(&mut self) -> Reading<Vec<tm_core::Service>> {
        let service = |name: &str, state| tm_core::Service {
            name: text(name),
            pid: None,
            process_key: None,
            description: text(&format!("{name} 服務")),
            state,
            group: text(""),
        };
        Reading::Value(vec![
            service("Spooler", ServiceState::Running),
            service("W32Time", ServiceState::Stopped),
        ])
    }

    fn startup(&mut self) -> Reading<Vec<StartupItem>> {
        Reading::Value(vec![StartupItem {
            name: text("範例"),
            publisher: Reading::Unsupported,
            signature: Reading::Unsupported,
            enabled: true,
            impact: Reading::Value(StartupImpact::Low),
            source: startup_source(),
            kind: text("登錄機碼"),
            disk_bytes: Reading::NeedsAdmin,
            cpu_ms: Reading::NeedsAdmin,
            running: false,
            command_line: Reading::Value(text(r"C:\test\sample.exe")),
            disabled_at: Reading::Unsupported,
            disabled_at_ms: Reading::Unsupported,
            icon: Reading::Unsupported,
        }])
    }

    fn users(&mut self) -> Reading<Vec<tm_core::User>> {
        Reading::Unsupported
    }

    fn connections(&mut self) -> Reading<Vec<Connection>> {
        Reading::Value(
            self.0
                .lock()
                .unwrap()
                .listening
                .iter()
                .map(|&(port, key)| Connection {
                    protocol: text("TCP"),
                    local_address: text("127.0.0.1"),
                    local_port: port,
                    remote: None,
                    state: text("聆聽"),
                    pid: key.pid,
                    process_key: Some(key),
                    container: None,
                })
                .collect(),
        )
    }

    fn app_history(&mut self) -> Reading<Vec<tm_core::AppHistory>> {
        Reading::Unsupported
    }

    fn hardware_query(&self) -> tm_core::source::HardwareQuery {
        let world = self.0.clone();
        Box::new(move || {
            let (delay, asleep) = {
                let mut world = world.lock().unwrap();
                world.temperature_queries += 1;
                (world.query_takes, world.gpu_asleep)
            };
            std::thread::sleep(delay);
            let card = tm_core::source::GpuReading {
                temperature_c: if asleep {
                    world.lock().unwrap().gpu_last
                } else {
                    Reading::Value(41.0)
                },
                asleep,
            };
            tm_core::source::Readings {
                gpus: [(1, card)].into(),
                ..Default::default()
            }
        })
    }

    fn file_user_query(&self) -> tm_core::source::FileUserQuery {
        let world = self.0.clone();
        Box::new(move |path| {
            if path.ends_with("unknown.txt") {
                return Err("拒絕存取".to_owned());
            }
            Ok(world
                .lock()
                .unwrap()
                .locks
                .iter()
                .filter(|l| l.0 == path)
                .map(|l| FileUser {
                    key: l.1,
                    name: text("locker"),
                    status: FileUserStatus::Active,
                })
                .collect())
        })
    }
}

pub fn startup_source() -> StartupSource {
    StartupSource::Registry {
        scope: StartupScope::CurrentUser,
        view_32_bit: false,
        key: text(r"Software\Test\Run"),
        value_name: text("SampleEntry"),
    }
}

pub type Events = Arc<Mutex<Vec<Event>>>;

pub fn source(world: Shared) -> Box<dyn Source> {
    Box::new(Fake(world))
}

pub fn config(world: &Shared, actions: Arc<dyn Actions>, events: &Events) -> Config {
    let world = world.clone();
    let events = events.clone();
    Config {
        source: Arc::new(Own::new(Box::new(move || Box::new(Fake(world))))),
        actions,
        history_dir: None,
        events: Box::new(move |event| events.lock().unwrap().push(event)),
    }
}

pub fn service(world: &Shared, actions: Arc<dyn Actions>, events: &Events) -> Service {
    Service::new(config(world, actions, events))
}

pub fn ask(tool: &str, args: serde_json::Value) -> Ask {
    Ask {
        tool: tool.to_owned(),
        args: args.as_object().unwrap().clone(),
    }
}

/// 動作清單裡最後一個。
pub fn performed(fake: &tm_core::fake::FakeActions) -> Option<Action> {
    fake.performed().last().cloned()
}
