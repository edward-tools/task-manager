//! 提權檢查。先 `cargo build --workspace --all-targets`，再執行這支：
//!
//! - `admin_check.exe`：不提權啟動 `tm-admin.exe`，驗同一套邏輯。
//! - `admin_check.exe --elevate`：跳一次 Windows 的確認視窗；按「是」跑提權的檢查，
//!   按「否」確認什麼都沒做。
//!
//! 只對自己開的假程式做動作；不改服務、啟動項目、工作階段。結果印出來並存成
//! 同資料夾的 `admin_check-result.txt`。

#[cfg(windows)]
fn main() {
    check::main();
}

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
mod check {
    use std::fmt::Write as _;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    use tm_core::action::*;
    use tm_core::admin::{Command as Ask, ProcessOp, Reply};
    use tm_core::{Priority, ProcessKey, Source};
    use tm_win::actions::proc;
    use tm_win::admin::{AdminClient, ElevatedLauncher, Launcher, PlainLauncher, sha256};

    struct Report {
        text: String,
        failed: u32,
    }

    impl Report {
        fn line(&mut self, ok: bool, what: &str, detail: impl std::fmt::Debug) {
            let mark = if ok { "通過" } else { "不符" };
            self.failed += u32::from(!ok);
            let line = format!("[{mark}] {what}：{detail:?}");
            println!("{line}");
            let _ = writeln!(self.text, "{line}");
        }
    }

    struct Fake(Child);

    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// 假程式就是這支自己，最多活兩分鐘。
    fn fake() -> Option<(Fake, ProcessKey)> {
        let child = Command::new(std::env::current_exe().ok()?)
            .arg("--sleep")
            .stdout(Stdio::null())
            .spawn()
            .ok()?;
        let child = Fake(child);
        let key = tm_win::WinSource::new()
            .snapshot(0)
            .processes
            .iter()
            .find(|p| p.key.pid == child.0.id())?
            .key;
        Some((child, key))
    }

    /// 把要用的兩個執行檔複製到這支旁邊（小程式只認同一個資料夾的父程式）。
    fn place(folder: &Path) -> std::io::Result<()> {
        for name in ["tm-admin.exe", "tm-dump.exe"] {
            let built = folder.parent().unwrap_or(folder).join(name);
            std::fs::copy(built, folder.join(name))?;
        }
        Ok(())
    }

    pub fn main() {
        let argument = std::env::args().nth(1).unwrap_or_default();
        if argument == "--sleep" {
            std::thread::sleep(Duration::from_secs(120));
            return;
        }
        let elevate = argument == "--elevate";
        let exe = std::env::current_exe().expect("找不到自己");
        let folder: PathBuf = exe.parent().expect("找不到資料夾").to_path_buf();
        if let Err(error) = place(&folder) {
            println!("找不到 tm-admin.exe／tm-dump.exe，先建置整個工作區（{error}）");
            std::process::exit(1);
        }
        let mut report = Report {
            text: String::new(),
            failed: 0,
        };
        run(&mut report, &folder, elevate);
        let _ = writeln!(report.text, "不符 {} 項", report.failed);
        println!("不符 {} 項", report.failed);
        let _ = std::fs::write(folder.join("admin_check-result.txt"), &report.text);
        std::process::exit(i32::from(report.failed > 0));
    }

    fn run(report: &mut Report, folder: &Path, elevate: bool) {
        let admin = folder.join("tm-admin.exe");
        let launcher: Box<dyn Launcher> = if elevate {
            println!("接下來會跳 Windows 的確認視窗（程式名稱 tm-admin.exe）。");
            // 跟正式版一樣：核對雜湊、握住檔案，再跳確認視窗。
            let hash = std::fs::read(&admin)
                .ok()
                .and_then(|content| sha256(&content));
            report.line(hash.is_some(), "算小程式的雜湊", hash.is_some());
            Box::new(ElevatedLauncher(admin, hash))
        } else {
            Box::new(PlainLauncher(admin))
        };
        let client = AdminClient::new(launcher);
        let call = |ask| client.call(&ask, Instant::now());
        let Some((_child, key)) = fake() else {
            report.line(false, "開假程式", "失敗");
            return;
        };

        match call(Ask::Ping) {
            Ok(Reply::Pong { elevated, .. }) => {
                report.line(elevated == elevate, "連上小程式，提權", elevated);
            }
            Err(ActionError::Cancelled) => {
                let still = proc::priority_of(key);
                report.line(
                    elevate && still == Ok(Priority::Normal) && !client.connected(),
                    "按了「否」：沒有啟動小程式、假程式沒被動到",
                    still,
                );
                return;
            }
            other => {
                report.line(false, "連上小程式", other);
                return;
            }
        }
        let Some(helper) = client.helper_pid() else {
            report.line(false, "小程式 PID", "沒有");
            return;
        };

        let process = |op| call(Ask::Process { key, op });
        let priority = process(ProcessOp::Priority(Priority::Realtime));
        if elevate {
            report.line(
                priority.is_ok() && proc::priority_of(key) == Ok(Priority::Realtime),
                "假程式設成即時",
                priority,
            );
        } else {
            report.line(
                priority == Err(ActionError::NeedsAdmin),
                "沒提權設不了即時",
                priority,
            );
        }
        let normal = process(ProcessOp::Priority(Priority::Normal));
        report.line(normal.is_ok(), "改回正常", normal);

        let stale = ProcessKey {
            created: key.created + 1,
            ..key
        };
        let refused = call(Ask::Process {
            key: stale,
            op: ProcessOp::End,
        });
        report.line(
            refused == Err(ActionError::Replaced),
            "建立時間不對就拒絕",
            refused,
        );
        let waits = call(Ask::WaitChain { key });
        report.line(waits.is_ok(), "分析等候鏈結", waits.map(drop));

        let dump = std::env::temp_dir().join(format!("tm-check-{}.DMP", std::process::id()));
        let written = dump_through_helper(&client, key, &dump);
        let size = std::fs::metadata(&dump).map(|m| m.len()).ok();
        report.line(
            written.is_ok() && size.is_some_and(|s| s > 0),
            "提權小程式寫傾印檔（檢查完刪掉）",
            (written, size),
        );
        let _ = std::fs::remove_file(&dump);

        data(report, call(Ask::ElevatedData), elevate);

        let end = process(ProcessOp::End);
        report.line(end.is_ok(), "結束假程式", end);

        let helper_key = tm_win::WinSource::new()
            .snapshot(0)
            .processes
            .iter()
            .find(|p| p.key.pid == helper)
            .map(|p| p.key);
        // 跟按「立刻收回」一樣。
        client.release();
        let started = Instant::now();
        let alive = || {
            helper_key.is_some_and(|key| {
                proc::open_checked(key, Default::default()).err() != Some(ActionError::Gone)
            })
        };
        while alive() && started.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(100));
        }
        report.line(!alive(), "立刻收回後小程式自己結束", helper);
    }

    fn dump_through_helper(
        client: &AdminClient,
        key: ProcessKey,
        path: &Path,
    ) -> Result<(), ActionError> {
        let start = Ask::DumpStart {
            key,
            path: path.to_string_lossy().into_owned(),
        };
        let Reply::Dump { job } = client.call(&start, Instant::now())? else {
            return Err(ActionError::Failed("回應不對".into()));
        };
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(60) {
            if let Reply::DumpState {
                result: Some(result),
                ..
            } = client.call(&Ask::DumpPoll { job }, Instant::now())?
            {
                return result.map(drop);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err(ActionError::Failed("60 秒沒寫完".into()))
    }

    fn days_ago(filetime: u64) -> u64 {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        now.saturating_sub((filetime / 10_000_000).saturating_sub(11_644_473_600)) / 86_400
    }

    /// 只記筆數與日期，不把應用程式名稱寫進結果檔。
    fn data(report: &mut Report, reply: Result<Reply, ActionError>, elevate: bool) {
        let data = match reply {
            Ok(Reply::ElevatedData(data)) => data,
            other => {
                report.line(false, "讀提權資料", other.map(drop));
                return;
            }
        };
        match &data.boot {
            Ok(boot) => report.line(
                !boot.entries.is_empty(),
                "開機紀錄（筆數, 紀錄檔幾天前）",
                (boot.entries.len(), days_ago(boot.recorded)),
            ),
            Err(why) => report.line(!elevate, "開機紀錄", why),
        }
        report.line(!data.network.is_empty(), "網路累計筆數", data.network.len());
    }
}
