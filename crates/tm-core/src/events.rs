//! 事件時間軸：Windows 事件記錄與 AI 動作紀錄分類、合併、寫成一行白話。
//!
//! 這裡不碰 Windows：讀記錄的在 `tm_win::events`，拿到的欄位交給這裡判斷。
//! 只看事件的欄位，不解析會跟著 Windows 語言變的訊息文字。

use crate::t;

const MINUTE_MS: u64 = 60_000;
/// 同一次當機的兩筆（重新開機時一起記）最多差這麼久。
const SAME_CRASH_MS: u64 = 60 * MINUTE_MS;
/// 中間夾了別的事件時，隔多久以內的同一句還算同一列。
const SAME_RUN_MS: u64 = 10 * MINUTE_MS;
/// 看多久以內的事件。
pub const KEEP_MS: u64 = crate::daylog::KEEP_DAYS * 24 * 60 * MINUTE_MS;

pub const KERNEL_POWER: &str = "Microsoft-Windows-Kernel-Power";
pub const BUGCHECK: &str = "Microsoft-Windows-WER-SystemErrorReporting";
pub const STORNVME: &str = "stornvme";
pub const STORAHCI: &str = "storahci";
pub const DISK: &str = "disk";
pub const DISPLAY: &str = "Display";
pub const MEMORY: &str = "Microsoft-Windows-Resource-Exhaustion-Detector";
pub const APP_ERROR: &str = "Application Error";
pub const APP_HANG: &str = "Application Hang";
pub const SERVICES: &str = "Service Control Manager";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Crash,
    Disk,
    Display,
    Memory,
    Program,
    Service,
    Ai,
    Security,
}

impl Category {
    pub const ALL: [Self; 8] = [
        Self::Crash,
        Self::Disk,
        Self::Display,
        Self::Memory,
        Self::Program,
        Self::Service,
        Self::Ai,
        Self::Security,
    ];

    /// 給 AI 與程式判斷用的固定代號。
    pub fn code(self) -> &'static str {
        match self {
            Self::Crash => "crash",
            Self::Disk => "disk",
            Self::Display => "display",
            Self::Memory => "memory",
            Self::Program => "program",
            Self::Service => "service",
            Self::Ai => "ai",
            Self::Security => "security",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Crash => t!(events::category::crash),
            Self::Disk => t!(events::category::disk),
            Self::Display => t!(events::category::display),
            Self::Memory => t!(events::category::memory),
            Self::Program => t!(events::category::program),
            Self::Service => t!(events::category::service),
            Self::Ai => t!(events::category::ai),
            Self::Security => t!(security::filter),
        }
    }
}

/// 出事的是哪一顆磁碟。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiskRef {
    Named {
        number: u32,
        model: String,
    },
    Number(u32),
    /// 對不準：照 Windows 寫的。
    Raw(String),
}

impl DiskRef {
    fn text(&self) -> String {
        match self {
            Self::Named { number, model } => t!(events::text::disk_named(*number, model)),
            Self::Number(number) => t!(events::text::disk_number(*number)),
            Self::Raw(raw) => t!(events::text::disk_raw(raw)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// 129。
    Reset,
    /// 11。
    Controller,
    /// disk 7。
    BadBlock,
    /// disk 51。
    Paging,
    /// disk 153。
    Retried,
    /// disk 154。
    Failed,
}

/// AI 要求的一件事（`ai-log.jsonl` 的一行）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiAction {
    pub tool: String,
    /// 記的當下給人看的那句；參數不對的沒有。
    pub target: String,
    pub result: String,
    pub confirmation: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Happened {
    /// 有代碼的是藍屏。
    Crash {
        code: Option<u32>,
    },
    Disk {
        trouble: Trouble,
        disk: DiskRef,
    },
    Display,
    Memory,
    ProgramCrash(String),
    ProgramHang(String),
    Service(String),
    Ai(AiAction),
    /// 資安提醒記下的變動（新的啟動項目、排除清單…）。
    Security(crate::security::Change),
}

impl Happened {
    pub fn category(&self) -> Category {
        match self {
            Self::Crash { .. } => Category::Crash,
            Self::Disk { .. } => Category::Disk,
            Self::Display => Category::Display,
            Self::Memory => Category::Memory,
            Self::ProgramCrash(_) | Self::ProgramHang(_) => Category::Program,
            Self::Service(_) => Category::Service,
            Self::Ai(_) => Category::Ai,
            Self::Security(_) => Category::Security,
        }
    }

    /// 一行白話。
    pub fn text(&self) -> String {
        match self {
            Self::Crash { code: Some(code) } => t!(events::text::blue_screen(*code)),
            Self::Crash { code: None } => t!(events::text::unclean).to_owned(),
            Self::Disk { trouble, disk } => {
                let disk = disk.text();
                match trouble {
                    Trouble::Reset => t!(events::text::reset(&disk)),
                    Trouble::Controller => t!(events::text::controller(&disk)),
                    Trouble::BadBlock => t!(events::text::bad_block(&disk)),
                    Trouble::Paging => t!(events::text::paging(&disk)),
                    Trouble::Retried => t!(events::text::retried(&disk)),
                    Trouble::Failed => t!(events::text::failed(&disk)),
                }
            }
            Self::Display => t!(events::text::display).to_owned(),
            Self::Memory => t!(events::text::memory).to_owned(),
            Self::ProgramCrash(name) => t!(events::text::program_crash(name)),
            Self::ProgramHang(name) => t!(events::text::program_hang(name)),
            Self::Service(name) => t!(events::text::service(name)),
            Self::Ai(action) => ai_text(action),
            Self::Security(change) => change.text(),
        }
    }
}

fn ai_text(action: &AiAction) -> String {
    let what = if action.target.is_empty() {
        action.tool.as_str()
    } else {
        action.target.as_str()
    };
    let outcome = match action.result.as_str() {
        "done" => return t!(events::ai::done(what)),
        "failed" => t!(events::ai::failed),
        "cancelled" => t!(events::ai::cancelled),
        "declined" => t!(events::ai::declined),
        "timeout" => t!(events::ai::timeout),
        "not_allowed" => t!(events::ai::not_allowed),
        "unfinished" => t!(events::ai::unfinished),
        _ => t!(events::ai::refused),
    };
    t!(events::ai::asked(what, outcome))
}

/// 一筆原始紀錄。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// 提供者（AI 動作是 `ai-log.jsonl`）。
    pub provider: String,
    pub id: Option<u32>,
    /// Windows 的原文；拿不到時是各欄位的值。
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub at_ms: u64,
    pub what: Happened,
    /// 通常一筆；同一次當機的兩筆合在一起。
    pub sources: Vec<Source>,
}

/// 清單上的一列：連續相同的合在一起。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub what: Happened,
    pub first_ms: u64,
    pub last_ms: u64,
    pub count: usize,
    /// 最新那一筆的。
    pub sources: Vec<Source>,
}

/// 一個 Windows 記錄讀得怎樣。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Log {
    /// 讀不到（或整個是空的，分不出有沒有問題）。
    pub unreadable: bool,
    /// 紀錄裡最舊的一筆。
    pub since_ms: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Events {
    /// 舊的在前。
    pub events: Vec<Event>,
    pub system: Log,
    pub application: Log,
    /// AI 動作紀錄檔在但讀不到。
    pub ai_unreadable: bool,
}

impl Events {
    /// 排好時間、合併同一次當機。
    pub fn new(mut events: Vec<Event>, system: Log, application: Log) -> Self {
        // 同一毫秒時藍屏回報排在後面，配對才往前找得到 41。
        events.sort_by_key(|e| (e.at_ms, e.sources.iter().any(|s| s.provider == BUGCHECK)));
        Self {
            events: merge_crashes(events),
            system,
            application,
            ai_unreadable: false,
        }
    }

    /// `from_ms..=to_ms` 的事件合成清單，新的在前。
    pub fn rows(&self, from_ms: u64, to_ms: u64, category: Option<Category>) -> Vec<Row> {
        let mut rows: Vec<Row> = Vec::new();
        // 上一筆事件落在哪一列（合到前面的列之後，不是最後一列）。
        let mut previous = None;
        for event in self
            .events
            .iter()
            .filter(|e| (from_ms..=to_ms).contains(&e.at_ms))
            .filter(|e| category.is_none_or(|c| e.what.category() == c))
        {
            // 緊鄰的同一句一定合；中間夾了別的，間隔 10 分鐘內也合（兩支程式輪流當掉）。
            let same = rows
                .iter()
                .rposition(|r| r.what == event.what)
                .filter(|&i| {
                    previous == Some(i)
                        || event.at_ms.saturating_sub(rows[i].last_ms) <= SAME_RUN_MS
                });
            previous = Some(same.unwrap_or(rows.len()));
            match same.map(|i| &mut rows[i]) {
                Some(row) => {
                    row.last_ms = event.at_ms;
                    row.count += 1;
                    row.sources.clone_from(&event.sources);
                }
                _ => rows.push(Row {
                    what: event.what.clone(),
                    first_ms: event.at_ms,
                    last_ms: event.at_ms,
                    count: 1,
                    sources: event.sources.clone(),
                }),
            }
        }
        // 照最後一次的時刻，新的在前。
        rows.sort_by_key(|r| r.last_ms);
        rows.reverse();
        rows
    }

    /// 範圍是 `from_ms` 起時要講的事：哪個記錄讀不到、哪個只剩一部分。
    /// 只看一類時只講跟那一類有關的紀錄。`date` 把時刻寫成日期。
    pub fn notes(
        &self,
        from_ms: u64,
        category: Option<Category>,
        date: impl Fn(u64) -> String,
    ) -> Vec<String> {
        let mut notes = Vec::new();
        let wanted = |log: fn(Category) -> bool| category.is_none_or(log);
        let system =
            wanted(|c| !matches!(c, Category::Program | Category::Ai | Category::Security));
        let application = wanted(|c| c == Category::Program);
        let logs = [
            (system, self.system, t!(events::note::system)),
            (application, self.application, t!(events::note::application)),
        ];
        for (_, log, what) in logs.into_iter().filter(|l| l.0) {
            if log.unreadable {
                notes.push(t!(events::note::unreadable(what)));
            } else if let Some(since) = log.since_ms.filter(|&since| since > from_ms) {
                notes.push(t!(events::note::since(what, &date(since))));
            }
        }
        if self.ai_unreadable && wanted(|c| c == Category::Ai) {
            notes.push(t!(events::note::unreadable(t!(events::note::ai_log))));
        }
        notes
    }

    pub fn complete(&self) -> bool {
        !self.system.unreadable && !self.application.unreadable
    }
}

/// 系統沒有正常關機（41）與藍屏回報（1001）是同一次時合成一筆。
fn merge_crashes(events: Vec<Event>) -> Vec<Event> {
    let mut merged: Vec<Event> = Vec::with_capacity(events.len());
    for event in events {
        if let Happened::Crash { code } = event.what
            && event.sources.iter().any(|s| s.provider == BUGCHECK)
        {
            // 往前找還沒配過對的 41（傾印寫得慢時回報晚很多）：代碼相同的優先，再找沒有代碼的。
            // 回報自己沒代碼時配最近的一筆。
            let waiting = |e: &Event| match (&e.what, &e.sources[..]) {
                (Happened::Crash { code: held }, [s]) if s.provider == KERNEL_POWER => Some(*held),
                _ => None,
            };
            let recent = merged
                .iter()
                .rposition(|e| event.at_ms.saturating_sub(e.at_ms) > SAME_CRASH_MS)
                .map_or(0, |i| i + 1);
            let find = |fits: &dyn Fn(Option<u32>) -> bool| {
                merged[recent..]
                    .iter()
                    .rposition(|e| waiting(e).is_some_and(fits))
            };
            let found = match code {
                Some(_) => find(&|held| held == code).or_else(|| find(&|held| held.is_none())),
                None => find(&|_| true),
            };
            let unpaired = found.map(|i| {
                let e = &mut merged[recent + i];
                (&mut e.what, &mut e.sources)
            });
            if let Some((what, sources)) = unpaired {
                if let Happened::Crash { code: held } = what {
                    *held = held.or(code);
                }
                sources.extend(event.sources);
                continue;
            }
        }
        merged.push(event);
    }
    merged
}

/// 讀到的一筆 Windows 事件。
#[derive(Clone, Debug, Default)]
pub struct Raw {
    pub provider: String,
    pub id: u32,
    pub at_ms: u64,
    /// `EventData` 依序的值。
    pub data: Vec<String>,
    /// `EventData` 的 `BugcheckCode`（只有 Kernel-Power 41 有）。
    pub bugcheck: Option<u32>,
    pub message: String,
}

/// 這是規格要收的哪一種；不收的是 `None`。
pub fn classify(raw: Raw, disks: &Disks) -> Option<Event> {
    let first = || raw.data.first().filter(|s| !s.is_empty()).cloned();
    let what = match (raw.provider.as_str(), raw.id) {
        (KERNEL_POWER, 41) => Happened::Crash {
            code: raw.bugcheck.filter(|&code| code != 0),
        },
        // 第一欄是「0x00000154 (…)」。
        (BUGCHECK, 1001) => Happened::Crash {
            code: first().and_then(|text| {
                let hex = text.split_whitespace().next()?.strip_prefix("0x")?;
                u32::from_str_radix(hex, 16).ok()
            }),
        },
        (STORNVME | STORAHCI, 129 | 11) | (DISK, 7 | 11 | 51 | 153 | 154) => {
            let trouble = match raw.id {
                129 => Trouble::Reset,
                7 => Trouble::BadBlock,
                51 => Trouble::Paging,
                153 => Trouble::Retried,
                154 => Trouble::Failed,
                _ => Trouble::Controller,
            };
            Happened::Disk {
                trouble,
                disk: disks.find(&raw.data, raw.at_ms),
            }
        }
        (DISPLAY, 4101) => Happened::Display,
        (MEMORY, 2004) => Happened::Memory,
        (APP_ERROR, 1000) => Happened::ProgramCrash(first()?),
        (APP_HANG, 1002) => Happened::ProgramHang(first()?),
        (SERVICES, 7031 | 7034) => Happened::Service(first()?),
        _ => return None,
    };
    let message = if raw.message.trim().is_empty() {
        raw.data.join("\n")
    } else {
        raw.message.trim().to_owned()
    };
    Some(Event {
        at_ms: raw.at_ms,
        what,
        sources: vec![Source {
            provider: raw.provider,
            id: Some(raw.id),
            message,
        }],
    })
}

/// 磁碟分割記錄（Partition/Diagnostic 1006）的一筆：某個磁碟編號那時是哪一顆。
#[derive(Clone, Debug, Default)]
pub struct DiskSeen {
    pub at_ms: u64,
    pub number: u32,
    /// SCSI 連接埠編號。
    pub adapter: u32,
    pub model: String,
    pub serial: String,
    /// 0 是拔掉了。
    pub capacity: u64,
    pub usb: bool,
}

/// 把事件裡的裝置名稱對到磁碟型號要用的資料。
#[derive(Clone, Debug, Default)]
pub struct Disks {
    /// 舊的在前。
    pub seen: Vec<DiskSeen>,
    /// 現在的（`\Device\RaidPortM`, SCSI 連接埠編號）。
    pub ports: Vec<(String, u32)>,
}

impl Disks {
    /// `at_ms` 那時各個編號上的磁碟。
    fn at(&self, at_ms: u64) -> Vec<&DiskSeen> {
        let mut state: Vec<&DiskSeen> = Vec::new();
        for seen in self.seen.iter().take_while(|s| s.at_ms <= at_ms) {
            // 同一顆換了編號：舊編號那筆不算了。
            let moved = seen.capacity > 0 && !seen.serial.is_empty();
            state.retain(|s| s.number != seen.number && !(moved && s.serial == seen.serial));
            if seen.capacity > 0 {
                state.push(seen);
            }
        }
        state
    }

    /// 那時那個連接埠上唯一的一顆（USB 的編號是另一套，不算）。
    fn on_port(&self, port: u32, at_ms: u64) -> Option<&DiskSeen> {
        let mut on = self
            .at(at_ms)
            .into_iter()
            .filter(|s| !s.usb && s.adapter == port);
        let one = on.next()?;
        on.next().is_none().then_some(one)
    }

    /// 事件欄位裡的 `\Device\HarddiskN\DRx` 或 `\Device\RaidPortM` 是哪一顆。
    fn find(&self, data: &[String], at_ms: u64) -> DiskRef {
        for value in data {
            let number = value
                .strip_prefix(r"\Device\Harddisk")
                .and_then(|rest| rest.split('\\').next())
                .and_then(|n| n.parse::<u32>().ok());
            if let Some(number) = number {
                let found = self.at(at_ms).into_iter().find(|s| s.number == number);
                return match found {
                    Some(seen) => DiskRef::Named {
                        number,
                        model: seen.model.clone(),
                    },
                    None => DiskRef::Number(number),
                };
            }
            if value.starts_with(r"\Device\RaidPort") {
                // 編號只知道現在的對應：那時跟現在那個連接埠上是同一顆才寫型號。
                let port = self.ports.iter().find(|p| p.0 == *value).map(|p| p.1);
                let then = port.and_then(|port| self.on_port(port, at_ms));
                let now = port.and_then(|port| self.on_port(port, u64::MAX));
                return match (then, now) {
                    // 沒有序號就認不出是不是同一顆。
                    (Some(then), Some(now))
                        if !then.serial.is_empty() && then.serial == now.serial =>
                    {
                        DiskRef::Named {
                            number: then.number,
                            model: then.model.clone(),
                        }
                    }
                    _ => DiskRef::Raw(value.clone()),
                };
            }
        }
        // disk 154 之類的第一欄直接是磁碟編號。
        match data.first().and_then(|v| v.parse::<u32>().ok()) {
            Some(number) => DiskRef::Number(number),
            None => DiskRef::Raw(data.first().cloned().unwrap_or_default()),
        }
    }
}

/// 示範畫面與測試用的資料（`now_ms` 往回算）。`partial`：程式的紀錄只剩最近 9 天。
pub fn demo(now_ms: u64, partial: bool) -> Events {
    let ago = |minutes: u64| now_ms.saturating_sub(minutes * MINUTE_MS);
    let event = |minutes: u64, what: Happened, provider: &str, id: u32, message: &str| Event {
        at_ms: ago(minutes),
        what,
        sources: vec![Source {
            provider: provider.to_owned(),
            id: Some(id),
            message: message.to_owned(),
        }],
    };
    let disk = |trouble| Happened::Disk {
        trouble,
        disk: DiskRef::Named {
            number: 1,
            model: "Example NVMe SSD 2TB".to_owned(),
        },
    };
    let mut events = vec![
        event(
            12,
            Happened::ProgramCrash("photo-editor.exe".into()),
            APP_ERROR,
            1000,
            "Faulting application name: photo-editor.exe",
        ),
        event(
            21,
            Happened::Ai(AiAction {
                tool: "service_control".into(),
                target: t!(win::ai::stop_service("Spooler")),
                result: "declined".into(),
                confirmation: "declined".into(),
            }),
            "ai-log.jsonl",
            0,
            "service_control",
        ),
        event(
            300,
            Happened::Display,
            DISPLAY,
            4101,
            "Display driver stopped responding and has successfully recovered.",
        ),
        event(
            1_500,
            Happened::Service("Example Sync Service".into()),
            SERVICES,
            7034,
            "The Example Sync Service service terminated unexpectedly.",
        ),
        event(
            2 * 1_440,
            Happened::Memory,
            MEMORY,
            2004,
            "Windows successfully diagnosed a low virtual memory condition.",
        ),
        event(
            5 * 1_440,
            Happened::Crash { code: Some(0x154) },
            KERNEL_POWER,
            41,
            "The system has rebooted without cleanly shutting down first.",
        ),
        event(
            12 * 1_440,
            Happened::ProgramHang("browser.exe".into()),
            APP_HANG,
            1002,
            "The program browser.exe stopped interacting with Windows.",
        ),
    ];
    for i in 0..20 {
        events.push(event(
            3 * 1_440 + i * 30,
            disk(Trouble::Reset),
            STORNVME,
            129,
            r"Reset to device, \Device\RaidPort1, was issued.",
        ));
    }
    let application = Log {
        unreadable: false,
        since_ms: partial.then(|| ago(9 * 1_440)),
    };
    if partial {
        let since = ago(9 * 1_440);
        events.retain(|e| e.what.category() != Category::Program || e.at_ms >= since);
    }
    Events::new(events, Log::default(), application)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(provider: &str, id: u32, at_ms: u64, data: &[&str]) -> Raw {
        Raw {
            provider: provider.into(),
            id,
            at_ms,
            data: data.iter().map(|&s| s.to_owned()).collect(),
            ..Raw::default()
        }
    }

    fn text(raw: Raw) -> String {
        classify(raw, &Disks::default()).unwrap().what.text()
    }

    #[test]
    fn late_reports_pair_with_their_own_crash() {
        let crash = |minute: u64, provider: &str, code| Event {
            at_ms: minute * MINUTE_MS,
            what: Happened::Crash { code },
            sources: vec![Source {
                provider: provider.into(),
                id: None,
                message: String::new(),
            }],
        };
        let found = |events: Vec<Event>| {
            Events::new(events, Log::default(), Log::default())
                .events
                .into_iter()
                .map(|e| (e.at_ms / MINUTE_MS, e.what, e.sources.len()))
                .collect::<Vec<_>>()
        };
        let blue = |code| Happened::Crash { code: Some(code) };
        // 連續兩次、代碼不同，兩筆回報都晚到。
        let two = vec![
            crash(0, KERNEL_POWER, Some(0x9f)),
            crash(5, KERNEL_POWER, Some(0x154)),
            crash(12, BUGCHECK, Some(0x9f)),
            crash(13, BUGCHECK, Some(0x154)),
        ];
        assert_eq!(found(two), [(0, blue(0x9f), 2), (5, blue(0x154), 2)]);
        let late = vec![
            crash(0, KERNEL_POWER, None),
            crash(20, BUGCHECK, Some(0x154)),
        ];
        assert_eq!(found(late), [(0, blue(0x154), 2)]);
        // 代碼相同的優先於比較近、沒代碼的。
        let both = vec![
            crash(0, KERNEL_POWER, Some(0x154)),
            crash(5, KERNEL_POWER, None),
            crash(9, BUGCHECK, Some(0x154)),
        ];
        assert_eq!(
            found(both),
            [(0, blue(0x154), 2), (5, Happened::Crash { code: None }, 1)]
        );
        // 同一毫秒、回報先讀到。
        let same = vec![
            crash(1, BUGCHECK, Some(0x154)),
            crash(1, KERNEL_POWER, None),
        ];
        assert_eq!(found(same), [(1, blue(0x154), 2)]);
    }

    #[test]
    fn adjacent_means_the_row_the_previous_event_went_to() {
        let crash = |minute: u64, name: &str| Event {
            at_ms: minute * MINUTE_MS,
            what: Happened::ProgramCrash(name.into()),
            sources: Vec::new(),
        };
        let events = vec![crash(0, "a"), crash(1, "b"), crash(2, "a"), crash(30, "b")];
        let found = Events::new(events, Log::default(), Log::default());
        assert_eq!(found.rows(0, u64::MAX, None).len(), 3);
    }

    #[test]
    fn a_disk_that_moved_leaves_its_old_number() {
        let seen = |at_ms, number| DiskSeen {
            at_ms,
            number,
            adapter: 0,
            model: "X".into(),
            serial: "S".into(),
            capacity: 1,
            usb: false,
        };
        let disks = Disks {
            seen: vec![seen(0, 1), seen(10, 2)],
            ports: Vec::new(),
        };
        let numbers: Vec<u32> = disks.at(20).iter().map(|s| s.number).collect();
        assert_eq!(numbers, [2]);
    }

    #[test]
    fn two_crashes_with_different_codes_stay_two_and_no_serial_means_no_model() {
        let crash = |at_ms, provider: &str, code| Event {
            at_ms,
            what: Happened::Crash { code },
            sources: vec![Source {
                provider: provider.into(),
                id: None,
                message: String::new(),
            }],
        };
        let count = |a, b| {
            let both = vec![crash(0, KERNEL_POWER, a), crash(1_000, BUGCHECK, b)];
            Events::new(both, Log::default(), Log::default())
                .events
                .len()
        };
        assert_eq!(count(Some(0x154), Some(0x154)), 1);
        assert_eq!(count(None, Some(0x154)), 1);
        assert_eq!(count(Some(0x9f), Some(0x154)), 2);

        let disks = Disks {
            seen: vec![DiskSeen {
                at_ms: 0,
                number: 1,
                adapter: 1,
                model: "X".into(),
                serial: String::new(),
                capacity: 1,
                usb: false,
            }],
            ports: vec![(r"\Device\RaidPort1".into(), 1)],
        };
        let raw = r"\Device\RaidPort1".to_owned();
        assert_eq!(disks.find(std::slice::from_ref(&raw), 5), DiskRef::Raw(raw));
    }

    #[test]
    fn alternating_crashes_within_ten_minutes_are_two_rows() {
        let crash = |minute: u64, name: &str| Event {
            at_ms: minute * 60_000,
            what: Happened::ProgramCrash(name.into()),
            sources: Vec::new(),
        };
        let found = Events::new(
            vec![
                crash(0, "a"),
                crash(1, "b"),
                crash(2, "a"),
                crash(3, "b"),
                // 超過 10 分鐘又夾了別的：另起一列。
                crash(20, "a"),
            ],
            Log::default(),
            Log::default(),
        );
        let rows: Vec<(String, usize, u64)> = found
            .rows(0, u64::MAX, None)
            .into_iter()
            .map(|r| {
                let Happened::ProgramCrash(name) = r.what else {
                    unreachable!()
                };
                (name, r.count, r.last_ms / 60_000)
            })
            .collect();
        assert_eq!(
            rows,
            [("a".into(), 1, 20), ("b".into(), 2, 3), ("a".into(), 2, 2)]
        );
    }

    /// 每一類各一次，包含這台沒發生過的顯示卡、記憶體、藍屏。
    #[test]
    fn every_kind_becomes_one_plain_line() {
        let _zh = crate::i18n::pin(crate::i18n::Lang::Zh);
        let mut power = raw(KERNEL_POWER, 41, 1, &[]);
        power.bugcheck = Some(0x154);
        assert_eq!(text(power.clone()), "藍屏，代碼 0x154");
        power.bugcheck = Some(0);
        assert_eq!(text(power), "電腦沒有正常關機");
        assert_eq!(
            text(raw(BUGCHECK, 1001, 1, &["0x00000154 (0x1, 0x2)", "x"])),
            "藍屏，代碼 0x154"
        );
        assert_eq!(
            text(raw(STORNVME, 129, 1, &[r"\Device\RaidPort1"])),
            r"磁碟控制器（\Device\RaidPort1）沒有回應，Windows 重設連線"
        );
        for (id, said) in [
            (7, "有壞軌"),
            (11, "控制器發生錯誤"),
            (51, "分頁時讀寫出錯"),
            (153, "讀寫出錯，已重試"),
            (154, "硬體錯誤，讀寫失敗"),
        ] {
            let line = text(raw(DISK, id, 1, &[r"\Device\Harddisk2\DR2"]));
            assert!(line.starts_with("磁碟 2") && line.contains(said), "{line}");
        }
        assert_eq!(
            text(raw(DISPLAY, 4101, 1, &["nvlddmkm"])),
            "顯示卡沒有回應，已恢復"
        );
        assert_eq!(text(raw(MEMORY, 2004, 1, &[])), "記憶體快用完");
        assert_eq!(text(raw(APP_ERROR, 1000, 1, &["a.exe"])), "a.exe 當掉");
        assert_eq!(text(raw(APP_HANG, 1002, 1, &["a.exe"])), "a.exe 沒有回應");
        for id in [7031, 7034] {
            assert_eq!(
                text(raw(SERVICES, id, 1, &["服務甲"])),
                "服務「服務甲」意外停止"
            );
        }
        for (provider, id) in [(DISK, 32), (DISK, 34), ("Windows Error Reporting", 1001)] {
            assert!(classify(raw(provider, id, 1, &["x"]), &Disks::default()).is_none());
        }
        let _en = crate::i18n::pin(crate::i18n::Lang::En);
        assert_eq!(text(raw(MEMORY, 2004, 1, &[])), "Memory is almost full");
    }

    fn event(at_ms: u64, raw: Raw) -> Event {
        classify(Raw { at_ms, ..raw }, &Disks::default()).unwrap()
    }

    #[test]
    fn a_crash_is_one_event_and_repeats_are_one_row() {
        let power = raw(KERNEL_POWER, 41, 0, &[]);
        let report = raw(BUGCHECK, 1001, 0, &["0x00000154 (0x1)"]);
        let app = raw(APP_ERROR, 1000, 0, &["a.exe"]);
        let day = 24 * 60 * MINUTE_MS;
        let events = Events::new(
            vec![
                event(1_000, power.clone()),
                event(2_000, app.clone()),
                event(3_000, report.clone()),
                event(day, report),
                event(day + 100, app.clone()),
                event(day + 200, app.clone()),
                event(2 * day, power),
            ],
            Log::default(),
            Log::default(),
        );
        let rows = events.rows(0, u64::MAX, None);
        let summary: Vec<(u64, usize)> = rows.iter().map(|r| (r.first_ms, r.count)).collect();
        assert_eq!(
            summary,
            [
                (2 * day, 1),
                (day + 100, 2),
                (day, 1),
                (2_000, 1),
                (1_000, 1)
            ]
        );
        let first = rows.last().unwrap();
        assert_eq!(first.what, Happened::Crash { code: Some(0x154) });
        assert_eq!(first.sources.len(), 2);
        assert_eq!(rows[1].last_ms, day + 200);
        assert_eq!(events.rows(0, u64::MAX, Some(Category::Program)).len(), 1);
    }

    #[test]
    fn a_disk_is_named_only_when_it_surely_is_that_one() {
        let seen = |at_ms, number, adapter, serial: &str, capacity| DiskSeen {
            at_ms,
            number,
            adapter,
            model: format!("型號 {serial}"),
            serial: serial.into(),
            capacity,
            usb: false,
        };
        let disks = Disks {
            seen: vec![
                seen(10, 0, 0, "a", 1),
                seen(10, 1, 1, "b", 1),
                // 後來換了一顆。
                seen(100, 1, 1, "c", 1),
            ],
            ports: vec![(r"\Device\RaidPort1".into(), 1)],
        };
        let port = [r"\Device\RaidPort1".to_owned()];
        let number = [r"\Device\Harddisk1\DR1".to_owned()];
        let named = |model: &str| DiskRef::Named {
            number: 1,
            model: model.into(),
        };
        assert_eq!(disks.find(&number, 50), named("型號 b"));
        assert_eq!(disks.find(&number, 200), named("型號 c"));
        assert_eq!(disks.find(&number, 5), DiskRef::Number(1));
        assert_eq!(disks.find(&port, 200), named("型號 c"));
        // 那時那個連接埠上是別顆：照 Windows 的寫法。
        assert_eq!(disks.find(&port, 50), DiskRef::Raw(port[0].clone()));
        // 一個連接埠上兩顆（SATA）。
        let mut two = disks.clone();
        two.seen.push(seen(100, 2, 1, "d", 1));
        assert_eq!(two.find(&port, 200), DiskRef::Raw(port[0].clone()));
        // 拔掉了。
        let mut gone = disks;
        gone.seen.push(seen(300, 1, 1, "c", 0));
        assert_eq!(gone.find(&number, 400), DiskRef::Number(1));
    }

    #[test]
    fn partial_and_unreadable_logs_are_said() {
        let _zh = crate::i18n::pin(crate::i18n::Lang::Zh);
        let mut events = Events::new(
            Vec::new(),
            Log::default(),
            Log {
                unreadable: false,
                since_ms: Some(500),
            },
        );
        let date = |_| "12/22".to_owned();
        assert_eq!(events.notes(100, None, date), ["程式當掉的紀錄只到 12/22"]);
        assert!(events.notes(600, None, date).is_empty());
        events.system.unreadable = true;
        assert!(events.notes(600, None, date)[0].contains("讀不到"));
        assert!(!events.complete());
    }
}
