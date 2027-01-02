//! 用自己開的假程式核對。假程式就是這支測試執行檔（環境變數指定要做什麼），
//! 測完用它的控制代碼（確切的 PID）收掉；最長 60 秒自己也會結束。

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::os::windows::fs::OpenOptionsExt;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use tm_core::*;
use tm_win::WinSource;

const MIB: u64 = 1 << 20;

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn say(line: &str) {
    // 前面換行：跟測試框架印的字分開。
    println!("\nTM:{line}");
    std::io::stdout().flush().unwrap();
}

fn wait_for_go() {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
}

#[repr(C, align(4096))]
#[derive(Clone, Copy)]
struct Page([u8; 4096]);

fn write_file(unbuffered: bool) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("tm-test-{}.bin", std::process::id()));
    let pages = vec![Page([0x5a; 4096]); (MIB / 4096) as usize];
    // SAFETY: Page 只含位元組，長度 1 MiB。
    let block = unsafe { std::slice::from_raw_parts(pages.as_ptr().cast::<u8>(), MIB as usize) };
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    if unbuffered {
        // NO_BUFFERING | WRITE_THROUGH
        options.custom_flags(0x2000_0000 | 0x8000_0000);
    }
    let mut file = options.open(&path).unwrap();
    for _ in 0..200 {
        file.write_all(block).unwrap();
    }
    if !unbuffered {
        file.sync_all().unwrap();
    }
    path
}

fn loopback(megabytes: u64) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let receiver = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = vec![0u8; MIB as usize];
        let mut total = 0;
        while let Ok(read) = stream.read(&mut buffer) {
            if read == 0 {
                break;
            }
            total += read as u64;
        }
        total
    });
    let mut stream = TcpStream::connect(address).unwrap();
    let block = vec![7u8; MIB as usize];
    for _ in 0..megabytes {
        stream.write_all(&block).unwrap();
    }
    drop(stream);
    assert_eq!(receiver.join().unwrap(), megabytes * MIB);
}

/// 開一個放在螢幕外、不搶焦點、不上工作列的視窗。
fn open_window() {
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;
    // SAFETY: 用系統內建的視窗類別；視窗跟著程序結束。
    unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("STATIC"),
            w!("tm-win test window"),
            WS_POPUP | WS_VISIBLE,
            -32000,
            -32000,
            10,
            10,
            None,
            None,
            None,
            None,
        )
        .unwrap();
    }
}

/// 假程式本體。平常跑測試時什麼都不做。
#[test]
#[ignore = "只給其他測試當假程式"]
fn dummy_process() {
    let Ok(kind) = std::env::var("TM_DUMMY") else {
        return;
    };
    // 保險：測試中途死掉也不會一直留著。
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(60));
        std::process::exit(0);
    });
    match kind.as_str() {
        "cpu" => {
            say("READY");
            let mut x = 1u64;
            loop {
                x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));
            }
        }
        "memory" => {
            let mut data = vec![0u8; 500 * MIB as usize];
            for i in (0..data.len()).step_by(4096) {
                data[i] = 1;
            }
            say("READY");
            loop {
                let sum: u64 = data.iter().step_by(4096).map(|&b| u64::from(b)).sum();
                std::hint::black_box(sum);
                std::thread::sleep(Duration::from_millis(500));
            }
        }
        "unbuffered" | "cached" | "loopback" => {
            say("READY");
            wait_for_go();
            let path = match kind.as_str() {
                "loopback" => {
                    loopback(200);
                    None
                }
                other => Some(write_file(other == "unbuffered")),
            };
            say("DONE");
            wait_for_go();
            if let Some(path) = path {
                std::fs::remove_file(path).unwrap();
            }
        }
        "window" => {
            open_window();
            say("READY");
            std::thread::sleep(Duration::from_secs(60));
        }
        "orphan" => {
            // 開監聽，讓子程式繼承，自己結束；子程式還開著那個控制代碼。
            use std::os::windows::io::AsRawSocket;
            use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
            let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
            // SAFETY: 自己剛開的 socket。
            unsafe {
                SetHandleInformation(
                    HANDLE(tcp.as_raw_socket() as *mut _),
                    HANDLE_FLAG_INHERIT.0,
                    HANDLE_FLAG_INHERIT,
                )
                .unwrap();
            }
            let child = Command::new(std::env::current_exe().unwrap())
                .args(["dummy_process", "--exact", "--ignored", "--nocapture"])
                .env("TM_DUMMY", "heir")
                .stdin(Stdio::inherit())
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
            say(&format!(
                "READY {} {}",
                tcp.local_addr().unwrap().port(),
                child.id()
            ));
            std::process::exit(0);
        }
        "heir" => {
            // 測試關掉它的標準輸入（或 60 秒到了）就結束。
            let mut line = String::new();
            let _ = std::io::stdin().read_line(&mut line);
        }
        "holder" => {
            let path = std::env::var("TM_FILE").unwrap();
            let _file = std::fs::File::open(path).unwrap();
            say("READY");
            std::thread::sleep(Duration::from_secs(60));
        }
        "ports" => {
            let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
            let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
            say(&format!(
                "READY {} {}",
                tcp.local_addr().unwrap().port(),
                udp.local_addr().unwrap().port()
            ));
            std::thread::sleep(Duration::from_secs(60));
        }
        _ => {
            say("READY");
            std::thread::sleep(Duration::from_secs(60));
        }
    }
}

struct Dummy {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    ready: String,
}

impl Dummy {
    fn start(kind: &str) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["dummy_process", "--exact", "--ignored", "--nocapture"])
            .env("TM_DUMMY", kind)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut dummy = Self {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
            ready: String::new(),
        };
        dummy.ready = dummy.line();
        dummy
    }

    /// 下一行 `TM:` 開頭的訊息。
    fn line(&mut self) -> String {
        loop {
            let mut line = String::new();
            assert_ne!(self.output.read_line(&mut line).unwrap(), 0, "假程式結束了");
            if let Some(rest) = line.trim().strip_prefix("TM:") {
                return rest.to_owned();
            }
        }
    }

    fn go(&mut self) {
        writeln!(self.input, "go").unwrap();
        self.input.flush().unwrap();
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }
}

impl Drop for Dummy {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn find(snapshot: &Snapshot, pid: u32) -> &Process {
    snapshot
        .processes
        .iter()
        .find(|p| p.key.pid == pid)
        .expect("清單裡沒有假程式")
}

fn wait_for_sample(source: &mut WinSource, ready: impl Fn(&Snapshot) -> bool) -> Snapshot {
    let began = Instant::now();
    loop {
        let snapshot = source.snapshot(now_ms());
        if ready(&snapshot) {
            return snapshot;
        }
        assert!(began.elapsed() < Duration::from_secs(10), "背景資料未就緒");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// 取兩次，中間隔 `wait`。
fn measure(source: &mut WinSource, wait: Duration) -> (Snapshot, Snapshot) {
    let first = wait_for_sample(source, |s| s.perf.cpu.total.get().is_some());
    std::thread::sleep(wait);
    (first, source.snapshot(now_ms()))
}

#[test]
fn one_busy_core() {
    let dummy = Dummy::start("cpu");
    let mut source = WinSource::new();
    let (_, snapshot) = measure(&mut source, Duration::from_secs(3));
    let process = find(&snapshot, dummy.pid());
    let logical = f32::from(snapshot.hardware.logical as u16);
    let cpu = *process.cpu.get().unwrap();
    let one = 100.0 / logical;
    // 機器上還有別的工作時，假程式不一定整段都排得到。
    assert!(
        cpu > one * 0.6 && cpu < one * 1.15,
        "CPU {cpu}%，一核是 {one}%"
    );
    assert_eq!(process.status, Status::Running);
    assert_eq!(process.info.category, Category::Background);
    assert!(
        process
            .info
            .command_line
            .get()
            .unwrap()
            .contains("dummy_process")
    );
    assert!(process.info.path.get().unwrap().ends_with(".exe"));
    // 帳戶名稱在背景查：屬性回來的那次取樣才送出查詢，下一次才看得到。
    let named = wait_for_sample(&mut source, |s| {
        find(s, dummy.pid()).info.user.get().is_some()
    });
    assert!(find(&named, dummy.pid()).info.user.get().is_some());
    assert_eq!(
        process.info.traits.platform.get().map(|p| &**p),
        Some(tm_core::i18n::code::BITS64)
    );
    assert_eq!(
        process
            .info
            .traits
            .data_execution_prevention
            .get()
            .map(|p| &**p),
        Some(tm_core::i18n::code::ENABLED)
    );
    assert!(process.counters.cycles.get().is_some_and(|c| *c > 0));
    assert!(process.power.get().is_some_and(|p| *p >= PowerLevel::Low));
}

#[test]
fn holds_500_mib() {
    let dummy = Dummy::start("memory");
    let mut source = WinSource::new();
    let snapshot = source.snapshot(now_ms());
    let process = find(&snapshot, dummy.pid());
    for value in [process.memory, process.working_set, process.commit] {
        let value = *value.get().unwrap();
        assert!(
            value.abs_diff(500 * MIB) <= 25 * MIB,
            "{} MiB",
            value as f64 / MIB as f64
        );
    }
}

/// 一般版 Windows 一定讀得到每個程式的磁碟量；只有伺服器版允許沒有
/// （這時要顯示「拿不到」，不能是 0），略過數值檢查並寫在輸出裡。
/// GitHub 的 Windows Server 2025 實測：寫了 4 MiB，自己的磁碟寫入計數沒有增加（整顆磁碟的
/// 使用率仍讀得到）。原因未確認：微軟文件沒有說明伺服器版的每程序磁碟計數。
fn disk_counters() -> bool {
    let Err(why) = tm_win::disk_counter_check() else {
        return true;
    };
    let edition = Command::new("reg")
        .args([
            "query",
            r"HKLM\SYSTEM\CurrentControlSet\Control\ProductOptions",
            "/v",
            "ProductType",
        ])
        .output()
        .unwrap();
    let edition = String::from_utf8_lossy(&edition.stdout);
    assert!(
        edition.contains("ServerNT") || edition.contains("LanmanNT"),
        "一般版 Windows 應該讀得到磁碟量：{why}"
    );
    // 直接寫出去：通過的測試用 println! 印的字不會顯示。
    let _ = writeln!(
        std::io::stdout(),
        "\n::notice title=略過每個程式的磁碟量::這台伺服器版 Windows 沒有這個來源：{why}"
    );
    false
}

/// 回傳（磁碟位元組, 網路位元組）：假程式做完那段期間的總量。沒有磁碟來源時第一個是 `None`。
fn traffic(kind: &str) -> (Option<u64>, u64) {
    let counted = disk_counters();
    let mut dummy = Dummy::start(kind);
    let mut source = WinSource::new();
    let before = wait_for_sample(&mut source, |s| {
        let process = find(s, dummy.pid());
        process.network.get().is_some() && process.info.path.get().is_some()
    });
    dummy.go();
    assert_eq!(dummy.line(), "DONE");
    // 網路計數有幾秒延遲。
    std::thread::sleep(Duration::from_secs(5));
    let after = source.snapshot(now_ms());
    dummy.go();
    let process = find(&after, dummy.pid());
    let seconds = (after.at_ms - before.at_ms) as f64 / 1000.0;
    let disk = if counted {
        Some((*process.disk.get().expect("磁碟拿不到") as f64 * seconds) as u64)
    } else {
        assert_eq!(process.disk, Reading::Unsupported);
        None
    };
    let network = *process.network.get().expect("網路拿不到") as f64 / 8.0 * seconds;
    (disk, network as u64)
}

#[test]
fn unbuffered_writes_count_as_disk() {
    let (Some(disk), _) = traffic("unbuffered") else {
        return;
    };
    eprintln!("直接寫 200 MiB：磁碟欄累計 {} MiB", disk / MIB);
    assert!((195 * MIB..215 * MIB).contains(&disk), "{}", disk / MIB);
}

#[test]
fn cached_writes_count_as_disk() {
    let (Some(disk), _) = traffic("cached") else {
        return;
    };
    eprintln!("快取寫 200 MiB：磁碟欄累計 {} MiB", disk / MIB);
    assert!((195 * MIB..215 * MIB).contains(&disk), "{}", disk / MIB);
}

#[test]
fn loopback_traffic_leaves_the_disk_alone() {
    let (disk, network) = traffic("loopback");
    eprintln!(
        "本機傳 200 MiB：磁碟欄 {disk:?} 位元組、網路欄累計 {} MiB",
        network / MIB
    );
    if let Some(disk) = disk {
        assert!(disk < MIB, "磁碟動了 {disk}");
    }
    assert!(network > 200 * MIB, "網路只有 {}", network / MIB);
}

#[test]
fn listening_ports_are_found() {
    let dummy = Dummy::start("ports");
    let ports: Vec<u16> = dummy
        .ready
        .split_whitespace()
        .skip(1)
        .map(|p| p.parse().unwrap())
        .collect();
    let mut source = WinSource::new();
    let snapshot = wait_for_sample(&mut source, |s| {
        let found = &find(s, dummy.pid()).ports;
        ports.iter().all(|port| found.contains(port))
    });
    let listening = &find(&snapshot, dummy.pid()).ports;
    for port in &ports {
        assert!(listening.contains(port), "{port} 不在 {listening:?}");
    }
    let connections = source.connections_sample();
    let connections = &connections.get().unwrap().items;
    let key = find(&snapshot, dummy.pid()).key;
    assert!(
        connections
            .iter()
            .filter(|c| c.pid == dummy.pid())
            .all(|c| c.process_key == Some(key))
    );
    assert!(connections.iter().any(|c| c.pid == dummy.pid()
        && c.local_port == ports[0]
        && &*c.protocol == "TCP"
        && &*c.state == "聆聽"
        && c.remote.is_none()));
    assert!(
        connections
            .iter()
            .any(|c| c.pid == dummy.pid() && c.local_port == ports[1] && &*c.protocol == "UDP")
    );
}

#[test]
fn inherited_listener_of_an_ended_parent_keeps_its_row() {
    let mut parent = Dummy::start("orphan");
    let mut words = parent.ready.split_whitespace().skip(1);
    let port: u16 = words.next().unwrap().parse().unwrap();
    parent.child.wait().unwrap();
    let owner = parent.pid();
    let mut source = WinSource::new();
    let Reading::Value(sample) = source.connections_sample() else {
        panic!("連接埠查不到");
    };
    assert!(sample.complete, "單列擁有者不明不算查詢失敗");
    assert!(!sample.items.is_empty());
    let row = sample
        .items
        .iter()
        .find(|c| c.local_port == port && c.protocol.as_ref() == "TCP")
        .expect("繼承的監聽還在表上");
    assert_eq!(row.pid, owner);
    assert_eq!(row.process_key, None);
    let Reading::Value(all) = source.connections() else {
        panic!("整份清單不可以變空");
    };
    assert!(all.iter().any(|c| c.local_port == port));
    let snapshot = wait_for_sample(&mut source, |s| s.ports_complete);
    assert!(snapshot.processes.iter().all(|p| !p.ports.contains(&port)));
    // `parent.input` 是子程式繼承的標準輸入；丟掉它子程式就結束。
}

#[test]
fn ended_process_disappears() {
    let mut dummy = Dummy::start("sleep");
    let mut source = WinSource::new();
    let snapshot = source.snapshot(now_ms());
    let key = find(&snapshot, dummy.pid()).key;
    assert!(key.created > 0);
    // 測試還握著它的控制代碼，清單裡也不能留著。
    dummy.child.kill().unwrap();
    dummy.child.wait().unwrap();
    let ended = Instant::now();
    loop {
        let snapshot = source.snapshot(now_ms());
        if !snapshot.processes.iter().any(|p| p.key == key) {
            break;
        }
        assert!(ended.elapsed() < Duration::from_secs(2), "結束後還在清單裡");
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
fn sleep_restarts_the_rates() {
    let mut source = WinSource::new();
    let warm = wait_for_sample(&mut source, |s| s.perf.cpu.total.get().is_some());
    let start = warm.at_ms;
    std::thread::sleep(Duration::from_millis(50));
    let running = source.snapshot(start + 1000);
    assert!(!running.restarted);
    assert!(running.perf.cpu.total.get().is_some());
    // 假的時鐘：睡了一小時。
    let woke = source.snapshot(start + 3_601_000);
    assert!(woke.restarted);
    assert!(woke.perf.cpu.total.get().is_none());
    assert!(woke.processes.iter().all(|p| p.cpu.get().is_none()
        && p.disk.get().is_none()
        && p.network.get().is_none()
        && p.power.get().is_none()));
    assert!(woke.perf.disks.iter().all(|d| d.read.get().is_none()));
    std::thread::sleep(Duration::from_secs(1));
    let after = source.snapshot(start + 3_602_000);
    assert!(!after.restarted);
    assert!(after.perf.cpu.total.get().is_some());
    assert!(find(&after, std::process::id()).cpu.get().is_some());
}

fn wait_for_startup(
    source: &mut WinSource,
    ready: impl Fn(&[StartupItem]) -> bool,
) -> Vec<StartupItem> {
    let began = Instant::now();
    loop {
        if let Reading::Value(items) = source.startup()
            && ready(&items)
        {
            return items;
        }
        assert!(began.elapsed() < Duration::from_secs(20), "啟動項目未就緒");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn system_data_is_present() {
    let mut source = WinSource::new();
    let (_, snapshot) = measure(&mut source, Duration::from_secs(1));
    let hardware = &snapshot.hardware;
    assert!(!hardware.cpu_name.is_empty() && hardware.memory_total > 0);
    let perf = &snapshot.perf;
    assert_eq!(
        perf.cpu.logical.get().map(Vec::len),
        Some(hardware.logical as usize)
    );
    assert!(perf.cpu.logical.get().unwrap().iter().any(Option::is_some));
    assert!(perf.memory.in_use.get().is_some_and(|v| *v > 0));
    assert!(perf.memory.standby.get().is_some());
    assert!(!perf.disks.is_empty());
    assert!(perf.disks.iter().all(|d| d.active.get().is_some()));
    // 打不開的程式要說需要權限，不是假的 0。
    let idle = find(&snapshot, 0);
    assert_eq!(idle.info.kind, ProcessKind::SystemIdle);
    assert!(idle.cpu.get().is_some());
    let interrupts = snapshot
        .processes
        .iter()
        .find(|p| p.info.kind == ProcessKind::SystemInterrupts)
        .unwrap();
    assert_eq!(interrupts.display_pid(), None);
    assert!(interrupts.cpu.get().is_some());
    let system = find(&snapshot, 4);
    assert_eq!(system.info.category, Category::Windows);
    assert!(system.cpu.get().is_some());
    if disk_counters() {
        assert!(system.disk.get().is_some());
    } else {
        assert_eq!(system.disk, Reading::Unsupported);
    }

    let services = source.services();
    assert!(services.get().is_some_and(|s| s.len() > 50));
    let users = source.users();
    assert!(users.get().is_some_and(|u| !u.is_empty()));
    let startup = wait_for_startup(&mut source, |_| true);
    assert!(startup.iter().all(|s| s.impact
        == Reading::Value(if s.enabled {
            StartupImpact::NotMeasured
        } else {
            StartupImpact::None
        })));
}

#[test]
fn icons_arrive_later_and_are_shared() {
    let first = Dummy::start("sleep");
    let second = Dummy::start("sleep");
    let mut source = WinSource::new();
    let snapshot = source.snapshot(now_ms());
    // 第一次還在取。
    assert_eq!(find(&snapshot, first.pid()).info.icon, Reading::Unsupported);
    let began = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(200));
        let snapshot = source.snapshot(now_ms());
        let icons = [first.pid(), second.pid()].map(|pid| find(&snapshot, pid).info.icon.clone());
        if let [Reading::Value(a), Reading::Value(b)] = &icons {
            assert_eq!((a.width, a.height, a.bgra.len()), (32, 32, 32 * 32 * 4));
            assert!(std::sync::Arc::ptr_eq(a, b));
            break;
        }
        assert!(began.elapsed() < Duration::from_secs(20), "圖示沒出現");
    }
    wait_for_startup(&mut source, |items| {
        items.iter().all(|s| s.icon.get().is_some())
    });
}

#[test]
fn window_titles_and_services() {
    let dummy = Dummy::start("window");
    let mut source = WinSource::new();
    let snapshot = wait_for_sample(&mut source, |s| {
        s.processes
            .iter()
            .any(|p| p.info.image.eq_ignore_ascii_case("svchost.exe") && !p.services.is_empty())
    });
    let process = find(&snapshot, dummy.pid());
    assert_eq!(process.windows.len(), 1);
    assert_eq!(&*process.windows[0], "tm-win test window");
    assert!(process.services.is_empty());
    // 只有工具視窗不算應用程式。
    assert_eq!(process.info.category, Category::Background);
    assert!(
        snapshot
            .processes
            .iter()
            .any(|p| p.info.image.eq_ignore_ascii_case("svchost.exe") && !p.services.is_empty())
    );
}

#[test]
#[ignore = "會真的向系統的數據使用量服務查歷程；要跑先確認服務正常"]
fn history_arrives_with_icons() {
    let mut source = WinSource::new();
    let began = Instant::now();
    let rows = loop {
        // 平常 7 秒左右；其他測試同時各查一次時，系統服務要排隊，會到 40 秒以上。
        if let Reading::Value(sample) = source.app_history_sample()
            && sample.complete
        {
            assert!(sample.started_at_unix_ms.is_some());
            break sample.items;
        }
        assert!(began.elapsed() < Duration::from_secs(120), "歷程查不到");
        std::thread::sleep(Duration::from_millis(500));
    };
    assert!(!rows.is_empty());
    std::thread::sleep(Duration::from_secs(1));
    let rows = source.app_history_sample();
    let rows = &rows.get().unwrap().items;
    let with_icon = rows.iter().filter(|r| r.icon.get().is_some()).count();
    println!("歷程 {} 列、有圖示 {with_icon}", rows.len());
    assert_eq!(with_icon, rows.len());
}

#[test]
fn file_users_tells_nobody_apart_from_unknown() {
    let path = std::env::temp_dir().join(format!("tm-occupied-{}.tmp", std::process::id()));
    std::fs::write(&path, b"x").unwrap();
    let text = path.display().to_string();
    let mut source = WinSource::new();
    assert_eq!(source.file_users(&text), Ok(Vec::new()));
    // 子程序的設定照 Dummy::start，另外帶檔案路徑。
    let mut holder = Command::new(std::env::current_exe().unwrap())
        .args(["dummy_process", "--exact", "--ignored", "--nocapture"])
        .env("TM_DUMMY", "holder")
        .env("TM_FILE", &text)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(holder.stdout.take().unwrap()).lines();
    assert!(lines.any(|line| line.unwrap().contains("READY")));
    let users = source.file_users(&text).unwrap();
    holder.kill().unwrap();
    holder.wait().unwrap();
    assert!(
        users
            .iter()
            .any(|u| u.key.pid == holder.id() && u.status == FileUserStatus::Active),
        "{users:?}"
    );
    assert_eq!(source.file_users(&text), Ok(Vec::new()));
    std::fs::remove_file(&path).unwrap();
    assert!(source.file_users(&text).is_err());
    assert!(
        source
            .file_users(&std::env::temp_dir().display().to_string())
            .is_err()
    );
}

/// 照畫面的節奏每秒取一次：新程式與結束的程式幾秒後反映。
#[test]
fn new_and_ended_processes_show_within_two_seconds() {
    let mut source = WinSource::new();
    let mut appeared = Vec::new();
    let mut left = Vec::new();
    for _ in 0..3 {
        wait_for_sample(&mut source, |s| s.perf.cpu.total.get().is_some());
        let started = Instant::now();
        let mut dummy = Dummy::start("sleep");
        let pid = dummy.pid();
        loop {
            std::thread::sleep(Duration::from_secs(1));
            if source
                .snapshot(now_ms())
                .processes
                .iter()
                .any(|p| p.key.pid == pid)
            {
                break;
            }
        }
        appeared.push(started.elapsed().as_secs_f32());
        dummy.child.kill().unwrap();
        dummy.child.wait().unwrap();
        let ended = Instant::now();
        loop {
            std::thread::sleep(Duration::from_secs(1));
            if !source
                .snapshot(now_ms())
                .processes
                .iter()
                .any(|p| p.key.pid == pid)
            {
                break;
            }
        }
        left.push(ended.elapsed().as_secs_f32());
    }
    eprintln!("出現 {appeared:?} 秒、消失 {left:?} 秒");
    assert!(appeared.iter().chain(&left).all(|s| *s < 2.0));
}

/// 自己產生約 10 秒的 GPU 負載（反覆複製大貼圖），看清單與效能頁讀得到。
#[test]
#[ignore = "要有 GPU，手動跑"]
fn gpu_load_is_visible() {
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};

    let mut source = WinSource::new();
    let idle = measure(&mut source, Duration::from_secs(2)).1;
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = stop.clone();
    // SAFETY: 裝置、貼圖都只在這條執行緒上用，離開時自動釋放。
    let load = std::thread::spawn(move || unsafe {
        let (mut device, mut context) = (None, None);
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            Default::default(),
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
        .unwrap();
        let (device, context) = (device.unwrap(), context.unwrap());
        let description = D3D11_TEXTURE2D_DESC {
            Width: 4096,
            Height: 4096,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            ..Default::default()
        };
        let texture = || {
            let mut texture = None;
            device
                .CreateTexture2D(&description, None, Some(&mut texture))
                .unwrap();
            texture.unwrap()
        };
        let (a, b) = (texture(), texture());
        while !flag.load(std::sync::atomic::Ordering::Relaxed) {
            for _ in 0..20 {
                context.CopyResource(&a, &b);
                context.CopyResource(&b, &a);
            }
            context.Flush();
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    // 跟畫面一樣每秒取一次（裝置計數在背景讀，晚一拍）。
    let mut busy = source.snapshot(now_ms());
    for _ in 0..8 {
        std::thread::sleep(Duration::from_secs(1));
        busy = source.snapshot(now_ms());
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    load.join().unwrap();
    let own = find(&busy, std::process::id());
    let total = |s: &Snapshot| {
        s.perf
            .gpus
            .first()
            .and_then(|g| g.utilization.get().copied())
    };
    eprintln!(
        "整張 GPU：閒置 {:?}、負載 {:?}；本行程 GPU {:?} 引擎 {:?} 專屬記憶體 {:?}",
        total(&idle),
        total(&busy),
        own.gpu,
        own.gpu_engine,
        own.counters.gpu_dedicated,
    );
    assert!(own.gpu.get().is_some_and(|v| *v > 5.0));
}

/// 對這台電腦實跑一次「AI 留下的」判斷（只讀；不印命令列）。
#[test]
#[ignore = "看這台電腦現在的結果"]
fn prints_what_ai_left_on_this_pc() {
    let mut source = WinSource::new();
    let (_, snapshot) = measure(&mut source, Duration::from_secs(3));
    for row in snapshot.ai_left.iter() {
        let names: Vec<String> = row
            .members
            .iter()
            .filter_map(|key| snapshot.processes.iter().find(|p| p.key == *key))
            .map(|p| format!("{}({})", p.info.image, p.key.pid))
            .collect();
        println!(
            "{} guessed={} ended={} quiet={} listening={} hours={:.1} mb={} {}",
            row.tool.name(),
            row.guessed,
            row.ended,
            row.quiet,
            row.listening,
            row.age_ms as f64 / 3_600_000.0,
            row.memory >> 20,
            names.join(" ")
        );
    }
    println!("{} rows", snapshot.ai_left.len());
}
