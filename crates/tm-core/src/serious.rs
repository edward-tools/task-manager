//! 嚴重事件提醒（E2）的規則：藍屏或不正常關機、磁碟錯誤、硬體錯誤、同一個程式短時間內
//! 一直當掉。只看事件，不碰 Windows。
//!
//! - 同一種 6 小時內只提醒一次（程式當掉是「同一個程式」算一種）。
//! - 看到哪裡、哪一種提醒過，存在設定資料夾；TM 沒開時發生的，下次打開每一種補一則。

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::{fs, io};

use serde::{Deserialize, Serialize};

use crate::alert::{Alert, Kind, Record, Told};
use crate::events::{Event, Happened, KEEP_MS};

pub const FILE_NAME: &str = "serious.json";
/// 同一種多久內不再提醒。
pub const AGAIN_MS: u64 = 6 * 60 * 60 * 1000;
/// 同一個程式在 [`CRASH_WINDOW_MS`] 內當掉這麼多次才提醒。
pub const CRASHES: usize = 3;
pub const CRASH_WINDOW_MS: u64 = 10 * 60 * 1000;

/// 一種嚴重事件（「別再提醒」記的也是它的 [`Group::key`]）。
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    /// 藍屏與不正常關機。
    Crash,
    Disk,
    Hardware,
    /// 同一個程式一直當掉（小寫的執行檔名稱）。
    Program(String),
}

impl Group {
    pub fn key(&self) -> String {
        match self {
            Self::Crash => "crash".to_owned(),
            Self::Disk => "disk".to_owned(),
            Self::Hardware => "hardware".to_owned(),
            Self::Program(name) => format!("program:{name}"),
        }
    }

    /// 提醒列用的種類（`Kind` 要可以複製）。
    pub fn kind(&self) -> Kind {
        let mut hasher = DefaultHasher::new();
        self.hash_into(&mut hasher);
        Kind::Serious(hasher.finish())
    }

    fn hash_into(&self, hasher: &mut DefaultHasher) {
        self.key().hash(hasher);
    }
}

/// 兩個 Windows 記錄各自讀到第幾筆（記錄編號）；`None`：那一個還沒讀成功過。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cursors {
    pub system: Option<u64>,
    pub application: Option<u64>,
}

/// 一次讀嚴重事件的結果。
#[derive(Clone, Debug, Default)]
pub struct Recent {
    /// 上次讀到的位置之後才寫進記錄的，舊的在前。
    pub new: Vec<Event>,
    /// 連看過的一起（數當掉次數用），舊的在前。
    pub all: Vec<Event>,
    /// 下次從哪裡接著讀；讀不到的那一個照舊。
    pub cursors: Cursors,
    /// 照編號接著讀的那一段還沒讀完（逾時或一次太多）：過一下要再讀。
    pub unfinished: bool,
}

/// 看到哪裡了、哪一種什麼時候提醒過。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// 這個時刻以前（含）的事件不補；某個記錄還沒有編號可接時用它。
    pub seen_ms: u64,
    pub cursors: Cursors,
    /// [`Group::key`] → 上次實際提醒的時刻。
    pub told: BTreeMap<String, u64>,
}

impl State {
    /// 第一次用：以前發生的不補。
    pub fn starting(now_ms: u64) -> Self {
        Self {
            seen_ms: now_ms,
            ..Self::default()
        }
    }

    /// 另一個視窗存下的併進來：兩邊看過、提醒過的都算。
    pub fn merge(&mut self, other: &Self) {
        self.seen_ms = self.seen_ms.max(other.seen_ms);
        self.cursors.system = self.cursors.system.max(other.cursors.system);
        self.cursors.application = self.cursors.application.max(other.cursors.application);
        for (key, &at) in &other.told {
            let held = self.told.entry(key.clone()).or_insert(at);
            *held = (*held).max(at);
        }
    }

    /// 沒有檔案或讀不懂是 `None`。
    pub fn load(folder: &Path) -> Option<Self> {
        serde_json::from_slice(&fs::read(folder.join(FILE_NAME)).ok()?).ok()
    }

    pub fn save(&self, folder: &Path) -> io::Result<()> {
        fs::create_dir_all(folder)?;
        let temp = folder.join(format!("{FILE_NAME}.{}.tmp", std::process::id()));
        let bytes = serde_json::to_vec(self).map_err(io::Error::other)?;
        let written =
            fs::write(&temp, bytes).and_then(|()| fs::rename(&temp, folder.join(FILE_NAME)));
        if written.is_err() {
            let _ = fs::remove_file(&temp);
        }
        written
    }
}

/// 要提醒的一件事。
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub group: Group,
    /// 事情發生的時刻。
    pub at_ms: u64,
    pub told: Told,
    /// 一直當掉的程式的執行檔路徑（讀得到時）。
    pub path: Option<String>,
}

impl Found {
    /// 做成跟其他提醒一樣的樣子。
    pub fn alert(&self) -> Alert {
        let record = Record {
            told: self.told.clone(),
            top: Vec::new(),
        };
        Alert {
            kind: self.group.kind(),
            text: record.text(),
            record,
            path: self.path.as_deref().map(Into::into),
            top: Vec::new(),
        }
    }
}

/// 回要提醒的，舊的在前，並記下讀到哪裡。`ignored(種類, 執行檔路徑)` 是使用者按過
/// 「別再提醒」的。
pub fn judge(
    state: &mut State,
    recent: &Recent,
    now_ms: u64,
    ignored: impl Fn(&Group, Option<&str>) -> bool,
) -> Vec<Found> {
    let oldest = now_ms.saturating_sub(KEEP_MS);
    let new = recent.new.iter().filter(|e| e.at_ms >= oldest);
    // 每一種只留最新的一件。
    let mut found: BTreeMap<Group, Found> = BTreeMap::new();
    for event in new {
        let (group, told) = match &event.what {
            Happened::Crash { code } => (
                Group::Crash,
                match code {
                    Some(code) => Told::BlueScreen { code: *code },
                    None => Told::Unclean,
                },
            ),
            Happened::Disk { trouble, disk } => (
                Group::Disk,
                Told::DiskError {
                    trouble: *trouble,
                    disk: disk.clone(),
                },
            ),
            Happened::Hardware => (Group::Hardware, Told::Hardware),
            Happened::ProgramCrash(name) => {
                let count = recent
                    .all
                    .iter()
                    .filter(|other| {
                        other.at_ms <= event.at_ms
                            && event.at_ms - other.at_ms <= CRASH_WINDOW_MS
                            && matches!(&other.what, Happened::ProgramCrash(n) if n.eq_ignore_ascii_case(name))
                    })
                    .count();
                if count < CRASHES {
                    continue;
                }
                (
                    Group::Program(name.to_lowercase()),
                    Told::Crashing {
                        name: name.clone(),
                        count: count as u32,
                    },
                )
            }
            _ => continue,
        };
        if ignored(&group, event.path.as_deref()) {
            continue;
        }
        let key = group.key();
        if let Some(&last) = state.told.get(&key)
            && now_ms.saturating_sub(last) < AGAIN_MS
        {
            continue;
        }
        match found.get_mut(&group) {
            // 同一批裡的同一種：只跳一次，寫最新的那件。
            Some(held) => {
                held.at_ms = event.at_ms;
                held.told = told;
                held.path = event.path.clone().or_else(|| held.path.take());
            }
            None => {
                found.insert(
                    group.clone(),
                    Found {
                        group,
                        at_ms: event.at_ms,
                        told,
                        path: event.path.clone(),
                    },
                );
            }
        }
    }
    state.cursors = recent.cursors;
    // 兩邊都讀到過才往前：讀不到的那一邊之後照樣補得回來。
    if recent.cursors.system.is_some() && recent.cursors.application.is_some() {
        let newest = recent.new.iter().map(|e| e.at_ms).max();
        state.seen_ms = state.seen_ms.max(newest.unwrap_or(0));
    }
    let mut found: Vec<Found> = found.into_values().collect();
    for one in &found {
        state.told.insert(one.group.key(), now_ms);
    }
    state
        .told
        .retain(|_, at| now_ms.saturating_sub(*at) < AGAIN_MS);
    found.sort_by_key(|f| f.at_ms);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{DiskRef, Trouble};

    const HOUR: u64 = 60 * 60 * 1000;
    const MINUTE: u64 = 60_000;
    const NOW: u64 = 1_000 * HOUR;

    fn event(at_ms: u64, what: Happened) -> Event {
        Event {
            at_ms,
            what,
            sources: Vec::new(),
            path: None,
        }
    }

    fn disk(at: u64) -> Event {
        event(
            at,
            Happened::Disk {
                trouble: Trouble::Reset,
                disk: DiskRef::Number(1),
            },
        )
    }

    fn crash(at: u64, name: &str) -> Event {
        Event {
            path: Some(format!(r"C:\apps\{name}")),
            ..event(at, Happened::ProgramCrash(name.into()))
        }
    }

    /// 照時間分新舊，跟沒有記錄編號時一樣。
    fn judge(
        state: &mut State,
        events: &[Event],
        now_ms: u64,
        ignored: impl Fn(&Group, Option<&str>) -> bool,
    ) -> Vec<Found> {
        let recent = Recent {
            new: events
                .iter()
                .filter(|e| e.at_ms > state.seen_ms)
                .cloned()
                .collect(),
            all: events.to_vec(),
            cursors: Cursors {
                system: Some(1),
                application: Some(1),
            },
            unfinished: false,
        };
        super::judge(state, &recent, now_ms, ignored)
    }

    fn keys(found: &[Found]) -> Vec<String> {
        found.iter().map(|f| f.group.key()).collect()
    }

    #[test]
    fn each_kind_once_every_six_hours() {
        let mut state = State::starting(NOW);
        let mut events = vec![disk(NOW - HOUR)];
        let none = |_: &Group, _: Option<&str>| false;
        // 打開以前的不補。
        assert!(judge(&mut state, &events, NOW, none).is_empty());
        events.push(disk(NOW + 1));
        events.push(disk(NOW + 2));
        events.push(event(NOW + 3, Happened::Hardware));
        events.push(event(NOW + 4, Happened::Crash { code: None }));
        events.push(event(NOW + 5, Happened::Display));
        let found = judge(&mut state, &events, NOW + 10, none);
        assert_eq!(keys(&found), ["disk", "hardware", "crash"]);
        assert_eq!(found[0].at_ms, NOW + 2);
        // 看過的不再看；6 小時內的同一種不再跳。
        assert!(judge(&mut state, &events, NOW + 20, none).is_empty());
        events.push(disk(NOW + HOUR));
        assert!(judge(&mut state, &events, NOW + HOUR, none).is_empty());
        events.push(disk(NOW + 7 * HOUR));
        assert_eq!(
            keys(&judge(&mut state, &events, NOW + 7 * HOUR, none)),
            ["disk"]
        );
    }

    #[test]
    fn a_program_has_to_crash_three_times_in_ten_minutes() {
        let none = |_: &Group, _: Option<&str>| false;
        let mut state = State::starting(NOW);
        let events = [
            crash(NOW + MINUTE, "a.exe"),
            crash(NOW + 2 * MINUTE, "b.exe"),
            crash(NOW + 12 * MINUTE, "a.exe"),
            crash(NOW + 13 * MINUTE, "A.EXE"),
        ];
        assert!(judge(&mut state.clone(), &events, NOW + HOUR, none).is_empty());
        let mut events = events.to_vec();
        events.push(crash(NOW + 20 * MINUTE, "a.exe"));
        let found = judge(&mut state, &events, NOW + HOUR, none);
        assert_eq!(keys(&found), ["program:a.exe"]);
        assert_eq!(found[0].path.as_deref(), Some(r"C:\apps\a.exe"));
        assert_eq!(
            found[0].told,
            Told::Crashing {
                name: "a.exe".into(),
                count: 3
            }
        );
    }

    #[test]
    fn what_happened_while_closed_is_told_once_and_dismissed_kinds_never() {
        let mut state = State::starting(NOW);
        let events = [disk(NOW + HOUR), disk(NOW + 20 * HOUR), crash(NOW, "x")];
        let found = judge(&mut state.clone(), &events, NOW + 30 * HOUR, |_, _| false);
        assert_eq!(keys(&found), ["disk"]);
        assert!(
            judge(&mut state, &events, NOW + 30 * HOUR, |g, _| *g
                == Group::Disk)
            .is_empty()
        );
        // 看過的位置照樣往前，之後取消「別再提醒」也不補舊的。
        assert_eq!(state.seen_ms, NOW + 20 * HOUR);
    }

    /// 補報舊的之後，6 小時照通知的時間算。
    #[test]
    fn six_hours_count_from_when_it_was_told() {
        let none = |_: &Group, _: Option<&str>| false;
        let mut state = State::starting(NOW);
        let mut events = vec![disk(NOW + HOUR)];
        // 過了 10 小時才打開：補報一次。
        let opened = NOW + 11 * HOUR;
        assert_eq!(keys(&judge(&mut state, &events, opened, none)), ["disk"]);
        events.push(disk(opened + MINUTE));
        assert!(judge(&mut state, &events, opened + MINUTE, none).is_empty());
        events.push(disk(opened + 7 * HOUR));
        assert_eq!(
            keys(&judge(&mut state, &events, opened + 7 * HOUR, none)),
            ["disk"]
        );
    }

    #[test]
    fn another_windows_state_is_taken_over() {
        let mut mine = State::starting(5);
        mine.cursors.system = Some(10);
        let mut theirs = State::starting(9);
        theirs.cursors.application = Some(3);
        theirs.told.insert("disk".into(), 8);
        mine.merge(&theirs);
        assert_eq!(mine.seen_ms, 9);
        assert_eq!(
            mine.cursors,
            Cursors {
                system: Some(10),
                application: Some(3)
            }
        );
        assert_eq!(mine.told.get("disk"), Some(&8));
    }

    #[test]
    fn the_state_survives_a_restart() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/testdata")
            .join(format!("serious-{}", std::process::id()));
        assert!(State::load(&folder).is_none());
        let mut state = State::starting(5);
        state.told.insert("disk".into(), 4);
        state.save(&folder).unwrap();
        assert_eq!(State::load(&folder), Some(state));
        fs::remove_dir_all(folder).unwrap();
    }
}
