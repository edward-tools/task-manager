//! 開發用：印一次快照的摘要，量耗時與自身用量。
//! 不印路徑、命令列、帳號名稱、位址與 SSID。
//!
//! `cargo run --release --example tm-dumpdata`            摘要
//! `cargo run --release --example tm-dumpdata -- 60`      再每秒取一次、共 60 次，量自己吃多少

use std::time::{Duration, Instant};

use tm_core::*;
use tm_win::WinSource;
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::{
    GR_GDIOBJECTS, GetCurrentProcess, GetGuiResources, GetProcessHandleCount, GetProcessTimes,
};

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// （CPU 秒、私有位元組、控制代碼數、GDI 物件）
fn own() -> (f64, u64, u32, u32) {
    // SAFETY: 全部問自己，輸出都是本地變數。
    unsafe {
        let me = GetCurrentProcess();
        let (mut created, mut exited, mut kernel, mut user) = Default::default();
        let _ = GetProcessTimes(me, &mut created, &mut exited, &mut kernel, &mut user);
        let time = |t: windows::Win32::Foundation::FILETIME| {
            (u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)) as f64 / 1e7
        };
        let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
        let _ = GetProcessMemoryInfo(
            me,
            (&mut memory as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(),
            size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        );
        let mut handles = 0;
        let _ = GetProcessHandleCount(me, &mut handles);
        (
            time(kernel) + time(user),
            memory.PrivateUsage as u64,
            handles,
            GetGuiResources(me, GR_GDIOBJECTS),
        )
    }
}

fn mb(bytes: u64) -> f64 {
    bytes as f64 / 1048576.0
}

/// 拿不到的計數：（有值, 需要權限, 不支援）。
fn tally<T>(values: impl Iterator<Item = Reading<T>>) -> (usize, usize, usize) {
    values.fold((0, 0, 0), |mut t, v| {
        match v {
            Reading::Value(_) => t.0 += 1,
            Reading::NeedsAdmin => t.1 += 1,
            Reading::Unsupported
            | Reading::NeedsLocationPermission
            | Reading::Incomplete
            | Reading::TimedOut
            | Reading::Loading => t.2 += 1,
        }
        t
    })
}

fn timed<T>(name: &str, run: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let out = run();
    println!("  {name}: {:.1} ms", start.elapsed().as_secs_f64() * 1000.0);
    out
}

fn show(snapshot: &Snapshot) {
    let p = &snapshot.processes;
    let count = |c| p.iter().filter(|x| x.info.category == c).count();
    println!(
        "程序 {}（應用程式 {}、背景 {}、Windows {}）；已暫停 {}、沒有回應 {}、效率模式 {}；有連接埠 {}",
        p.len(),
        count(Category::App),
        count(Category::Background),
        count(Category::Windows),
        p.iter().filter(|x| x.status == Status::Suspended).count(),
        p.iter()
            .filter(|x| x.status == Status::NotResponding)
            .count(),
        p.iter().filter(|x| x.efficiency).count(),
        p.iter().filter(|x| !x.ports.is_empty()).count(),
    );
    println!("欄位（有值, 需要權限, 不支援）：");
    macro_rules! field {
        ($name:literal, $e:expr) => {
            println!("  {}: {:?}", $name, tally(p.iter().map($e)));
        };
    }
    field!("路徑", |x: &Process| x.info.path.as_ref().map(|_| ()));
    field!("命令列", |x: &Process| x
        .info
        .command_line
        .as_ref()
        .map(|_| ()));
    field!("使用者", |x: &Process| x.info.user.as_ref().map(|_| ()));
    field!("發行者", |x: &Process| x
        .info
        .publisher
        .as_ref()
        .map(|_| ()));
    field!("描述", |x: &Process| x
        .info
        .description
        .as_ref()
        .map(|_| ()));
    field!("圖示", |x: &Process| x.info.icon.as_ref().map(|_| ()));
    field!("架構", |x: &Process| x
        .info
        .architecture
        .as_ref()
        .map(|_| ()));
    field!("DEP", |x: &Process| x
        .info
        .traits
        .data_execution_prevention
        .as_ref()
        .map(|_| ()));
    field!("堆疊保護", |x: &Process| x
        .info
        .traits
        .stack_protection
        .as_ref()
        .map(|_| ()));
    field!("DPI", |x: &Process| x
        .info
        .traits
        .dpi_awareness
        .as_ref()
        .map(|_| ()));
    field!("作業系統內容", |x: &Process| x
        .info
        .traits
        .os_context
        .as_ref()
        .map(|_| ()));
    field!("工作物件", |x: &Process| x
        .info
        .traits
        .job_object_id
        .as_ref()
        .map(|_| ()));
    field!("CPU", |x: &Process| x.cpu);
    field!("磁碟", |x: &Process| x.disk);
    field!("網路", |x: &Process| x.network);
    field!("GPU", |x: &Process| x.gpu);
    field!("NPU", |x: &Process| x.npu);
    field!("USER 物件", |x: &Process| x.counters.user_objects);

    let mut top: Vec<&Process> = p.iter().collect();
    top.sort_by(|a, b| {
        b.cpu
            .get()
            .unwrap_or(&0.0)
            .total_cmp(a.cpu.get().unwrap_or(&0.0))
    });
    println!("CPU 前 5（檔名、分類、CPU%、私有工作集 MB、磁碟 B/s、GPU%、用電量）：");
    for x in top.iter().take(5) {
        println!(
            "  {} [{}] {} / {:.0} / {} / {} / {}",
            x.info.image,
            x.info.category.label(),
            x.cpu.text(|v| format!("{v:.1}")),
            mb(x.memory.get().copied().unwrap_or(0)),
            x.disk.text(|v| v.to_string()),
            x.gpu.text(|v| format!("{v:.1}")),
            x.power.text(|v| v.label().to_owned()),
        );
    }
    let mut vram: Vec<&Process> = p.iter().collect();
    vram.sort_by_key(|x| std::cmp::Reverse(x.counters.gpu_dedicated.get().copied()));
    println!("專用 GPU 記憶體前 3（檔名、專用 MB、共用 MB）：");
    for x in vram.iter().take(3) {
        println!(
            "  {} {:.0} / {:.0}",
            x.info.image,
            mb(x.counters.gpu_dedicated.get().copied().unwrap_or(0)),
            mb(x.counters.gpu_shared.get().copied().unwrap_or(0)),
        );
    }
    let hosts = p
        .iter()
        .filter(|x| matches!(x.info.role, Some(Role::ServiceHost(_))))
        .count();
    let children = p
        .iter()
        .filter(|x| matches!(x.info.role, Some(Role::Child(_))))
        .count();
    println!("服務主機有服務名稱 {hosts}、瀏覽器子程序 {children}");
    // 只印數量，不印標題。
    println!(
        "有視窗標題的程序 {}、有服務的程序 {}、不同的圖示 {}",
        p.iter().filter(|x| !x.windows.is_empty()).count(),
        p.iter().filter(|x| !x.services.is_empty()).count(),
        p.iter()
            .filter_map(|x| x.info.icon.get().map(std::sync::Arc::as_ptr))
            .collect::<std::collections::HashSet<_>>()
            .len(),
    );
    println!("應用程式名稱：");
    let mut apps: Vec<&str> = p
        .iter()
        .filter(|x| x.info.category == Category::App)
        .map(|x| &*x.info.name)
        .collect();
    apps.sort();
    apps.dedup();
    println!("  {}", apps.join("、"));

    let perf = &snapshot.perf;
    let c = &perf.cpu;
    println!(
        "CPU total={:?} kernel={:?} utility={:?} speed={:?} 邏輯={:?} 停駐={:?} 程序/執行緒/控制代碼={:?}/{:?}/{:?}",
        c.total,
        c.kernel,
        c.utility,
        c.speed_ghz,
        c.logical.get().map(Vec::len),
        c.parked
            .get()
            .map(|v| v.iter().flatten().filter(|p| **p).count()),
        c.processes,
        c.threads,
        c.handles
    );
    println!("記憶體 {:?}", perf.memory);
    for d in &perf.disks {
        println!(
            "{} {} {:?} 容量={:?} 格式化={:?} 作用={:?} 讀={:?} 寫={:?} 回應={:?} 系統={:?} 分頁檔={:?}",
            d.name,
            d.model,
            d.kind,
            d.capacity,
            d.formatted,
            d.active,
            d.read,
            d.write,
            d.response_ms,
            d.system_disk,
            d.page_file
        );
    }
    for n in &perf.networks {
        println!(
            "網路 {} [{:?}] 連線={} 送={:?} 收={:?} 連結={:?}",
            n.name, n.connection_type, n.connected, n.send_bps, n.receive_bps, n.details.link_bps
        );
    }
    for g in perf.gpus.iter().chain(&perf.npus) {
        println!(
            "{} {} 使用率={:?} 引擎={} 專用={:?}/{:?} 共用={:?}/{:?} 溫度={:?} 驅動={:?} {:?} DirectX={:?} 位置={:?}",
            g.name,
            g.model,
            g.utilization,
            g.engines.len(),
            g.dedicated_used,
            g.dedicated_total,
            g.shared_used,
            g.shared_total,
            g.temperature_c,
            g.driver_version,
            g.driver_date,
            g.directx,
            g.location
        );
    }
}

fn main() {
    let rounds: u32 = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(0);
    let mut source = timed("WinSource::new", WinSource::new);
    timed("第一次快照", || source.snapshot(now_ms()));
    for (name, time) in source.timings() {
        println!("    {name}: {:.1} ms", time.as_secs_f64() * 1000.0);
    }
    std::thread::sleep(Duration::from_secs(2));
    source.set_watch(tm_core::source::Watch {
        gpus: Vec::new(),
        disk_space: true,
        disk_temperature: true,
        power: true,
    });
    source.snapshot(now_ms());
    std::thread::sleep(Duration::from_secs(2));
    let snapshot = timed("第二次快照", || source.snapshot(now_ms()));
    // 畫面上看得到時，取樣裡要有溫度與剩餘空間。
    source.set_watch(tm_core::source::Watch {
        gpus: snapshot.perf.gpus.iter().map(|g| g.adapter_id).collect(),
        disk_space: true,
        disk_temperature: true,
        power: true,
    });
    for _ in 0..3 {
        source.snapshot(now_ms());
        std::thread::sleep(Duration::from_secs(1));
    }
    let watched = source.snapshot(now_ms());
    for g in &watched.perf.gpus {
        println!(
            "看著時 {} 溫度={:?} 休眠={}",
            g.name, g.temperature_c, g.asleep
        );
    }
    for d in &watched.perf.disks {
        println!(
            "看著時 磁碟 {} 溫度={:?} 磁碟區={:?}",
            d.disk_number, d.temperature_c, d.volumes
        );
    }
    show(&snapshot);
    let h = &snapshot.hardware;
    println!("硬體 {h:?}");
    println!("清單頁耗時：");
    let services = timed("services", || source.services());
    let startup = timed("startup", || source.startup());
    timed("startup（市集清單快取）", || source.startup());
    let users = timed("users", || source.users());
    let connections = timed("connections", || source.connections_sample());
    // 不查應用程式歷程：那是系統的數據使用量服務在做，開發工具反覆查會讓它塞住。
    let startup_icons = startup
        .get()
        .map(|v| v.iter().map(|s| s.icon.clone()).collect::<Vec<_>>())
        .unwrap_or_default();
    println!(
        "  啟動圖示（有值, 需要權限, 不支援）：{:?}",
        tally(startup_icons.into_iter())
    );
    if let Reading::Value(v) = &services {
        println!(
            "服務 {}（執行中 {}、有群組 {}）",
            v.len(),
            v.iter().filter(|s| s.pid.is_some()).count(),
            v.iter().filter(|s| !s.group.is_empty()).count()
        );
    }
    if let Reading::Value(v) = &startup {
        for kind in ["登錄", "資料夾", "市集應用"] {
            let of: Vec<_> = v.iter().filter(|s| &*s.kind == kind).collect();
            println!(
                "啟動 {kind}: {}（啟用 {}、執行中 {}、有發行者 {}）",
                of.len(),
                of.iter().filter(|s| s.enabled).count(),
                of.iter().filter(|s| s.running).count(),
                of.iter().filter(|s| s.publisher.get().is_some()).count()
            );
        }
    }
    println!(
        "使用者 {:?}、連線 {:?}",
        users.get().map(Vec::len),
        connections.get().map(|v| (v.items.len(), v.complete))
    );

    if rounds == 0 {
        return;
    }
    println!("每秒一次、{rounds} 次：");
    let start = own();
    let began = Instant::now();
    let mut times = Vec::new();
    let mut parts: std::collections::BTreeMap<&str, f64> = Default::default();
    let mut early = start;
    for round in 0..rounds {
        let next = began + Duration::from_secs(u64::from(round) + 1);
        let at = Instant::now();
        let snapshot = source.snapshot(now_ms());
        times.push(at.elapsed().as_secs_f64() * 1000.0);
        for (name, time) in source.timings() {
            *parts.entry(name).or_default() += time.as_secs_f64() * 1000.0;
        }
        drop(snapshot);
        if round == 9 {
            early = own();
        }
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    let end = own();
    let wall = began.elapsed().as_secs_f64();
    let logical = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    times.sort_by(f64::total_cmp);
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    println!(
        "  快照耗時 平均 {mean:.1} ms、中位 {:.1}、95% {:.1}、最大 {:.1}",
        times[times.len() / 2],
        times[times.len() * 95 / 100],
        times[times.len() - 1]
    );
    for (name, total) in parts {
        println!("    {name}: 平均 {:.2} ms", total / f64::from(rounds));
    }
    println!(
        "  CPU {:.2} 秒 / {wall:.0} 秒 = 全機 {:.3}%",
        end.0 - start.0,
        (end.0 - start.0) / wall / logical * 100.0
    );
    println!(
        "  私有位元組 開始 {:.1} MB、第 10 次 {:.1}、結束 {:.1}",
        mb(start.1),
        mb(early.1),
        mb(end.1)
    );
    println!(
        "  控制代碼 開始 {}、第 10 次 {}、結束 {}；GDI 物件 {}、{}、{}",
        start.2, early.2, end.2, start.3, early.3, end.3
    );
}
