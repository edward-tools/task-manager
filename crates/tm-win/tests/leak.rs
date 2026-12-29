//! 約一分鐘每秒取樣，期間不斷開開關關小程式：自己的控制代碼與私有記憶體不能一直長。
//! 單獨一個測試檔，量到的才不會混到別的測試。

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use tm_core::Source;
use tm_win::WinSource;
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::{
    GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources, GetProcessHandleCount,
};

/// （控制代碼, 私有位元組, GDI 物件, USER 物件）
fn own() -> (i64, i64, i64, i64) {
    // SAFETY: 問自己。
    unsafe {
        let me = GetCurrentProcess();
        let mut handles = 0;
        GetProcessHandleCount(me, &mut handles).unwrap();
        let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
        GetProcessMemoryInfo(
            me,
            (&mut memory as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(),
            size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        )
        .unwrap();
        (
            i64::from(handles),
            memory.PrivateUsage as i64,
            i64::from(GetGuiResources(me, GR_GDIOBJECTS)),
            i64::from(GetGuiResources(me, GR_USEROBJECTS)),
        )
    }
}

/// 比較後段各個時點之間的成長速率，取中位數以降低程序開關的雜訊。
fn handle_growth(samples: &[i64]) -> f64 {
    let mut slopes = Vec::new();
    for (i, &before) in samples.iter().enumerate() {
        for (j, &after) in samples.iter().enumerate().skip(i + 10) {
            slopes.push((after - before) as f64 / (j - i) as f64);
        }
    }
    slopes.sort_by(f64::total_cmp);
    slopes[slopes.len() / 2]
}

#[test]
fn trend_detects_one_handle_per_sample() {
    let clean: Vec<_> = (0..40).map(|i| 100 + (i % 5) - (i % 7)).collect();
    let leak: Vec<_> = clean
        .iter()
        .enumerate()
        .map(|(i, n)| n + i as i64)
        .collect();
    assert!(handle_growth(&clean) < 0.5);
    assert!(handle_growth(&leak) >= 0.5);
}

#[test]
fn a_minute_of_sampling_does_not_leak() {
    let mut source = WinSource::new();
    let began = Instant::now();
    let mut early = (0, 0, 0, 0);
    let mut last = (0, 0, 0, 0);
    let mut handles = Vec::new();
    let mut process_handles = Vec::new();
    for round in 0..60u64 {
        // 一個很快就結束的小程式。
        let mut child = Command::new("cmd")
            .args(["/c", "exit"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        let snapshot = source.snapshot(now);
        assert!(snapshot.processes.len() > 20);
        // 平台是以保存的 PROCESS_QUERY_LIMITED_INFORMATION 控制代碼取得。
        // 應扣掉這些合法的長期控制代碼，才能區分其他程序開關和取樣洩漏。
        let retained = snapshot
            .processes
            .iter()
            .filter(|p| p.info.traits.platform.get().is_some())
            .count() as i64;
        drop(snapshot);
        // 清單頁也會取圖示。
        if round % 10 == 0 {
            source.startup();
        }
        child.wait().unwrap();
        if round == 14 {
            early = own();
        }
        last = own();
        if round >= 20 {
            handles.push(last.0 - retained);
            process_handles.push(retained);
        }
        std::thread::sleep(
            (began + Duration::from_secs(round + 1)).saturating_duration_since(Instant::now()),
        );
    }
    println!("第 15 次 {early:?}，第 60 次 {last:?}");
    // 機器上的程式數會變（每個打得開的程式握一個控制代碼），留一點餘裕。
    let growth = handle_growth(&handles);
    assert!(
        growth < 0.5,
        "控制代碼每次取樣成長 {growth:.2} 個，扣除程序控制代碼後 {handles:?}，程序控制代碼 {process_handles:?}"
    );
    assert!(last.2 - early.2 < 20, "GDI 物件 {} -> {}", early.2, last.2);
    assert!(last.3 - early.3 < 20, "USER 物件 {} -> {}", early.3, last.3);
    assert!(
        last.1 - early.1 < 8 << 20,
        "私有位元組 {} -> {}",
        early.1,
        last.1
    );
}
