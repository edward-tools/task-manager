//! AI 服務拿資料的唯一入口。主程式接的是畫面那套取樣（不另建第二套）；測試用 [`Own`]。

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use tm_core::action::Action;
use tm_core::rate::MAX_GAP_MS;
use tm_core::{Snapshot, Source};

/// 一次取樣的結果（清單是共用的，不複製）。
#[derive(Clone, Debug)]
pub struct Shot {
    pub snapshot: Arc<Snapshot>,
    /// 重新起算之後連續取了幾次（用量要兩次以上才算得出來）。
    pub run: u32,
}

/// 在資料來源上做一件事。
pub type Job = Box<dyn FnOnce(&mut dyn Source) + Send>;

/// 拿不到（畫面那邊沒回）都是 `None`。
pub trait Feed: Send + Sync {
    /// 最近一次取樣；還沒取過是 `None`。
    fn latest(&self) -> Option<Shot>;
    /// 要一份時間不早於 `not_before` 的：手上的夠新就給手上的，不然現在取。
    fn sample(&self, not_before: u64) -> Option<Shot>;
    /// 在資料來源上做一件事，不等它做完。
    fn run(&self, job: Job);
    /// 一個動作成功了：讓資料來源丟掉舊的快取，有畫面的話也跟著重讀。
    fn applied(&self, action: &Action) {
        let action = action.clone();
        self.run(Box::new(move |source| source.applied(&action)));
    }
}

/// 記住最近一次取樣。
#[derive(Default)]
pub struct Latest(Option<Shot>);

impl Latest {
    pub fn get(&self) -> Option<Shot> {
        self.0.clone()
    }

    pub fn at_least(&self, not_before: u64) -> Option<Shot> {
        self.0
            .as_ref()
            .filter(|shot| shot.snapshot.at_ms >= not_before)
            .cloned()
    }

    pub fn push(&mut self, snapshot: Arc<Snapshot>) -> Shot {
        let at = snapshot.at_ms;
        let run = match &self.0 {
            Some(last)
                if !snapshot.restarted
                    && at
                        .checked_sub(last.snapshot.at_ms)
                        .is_some_and(|gap| gap <= MAX_GAP_MS) =>
            {
                last.run.saturating_add(1)
            }
            _ => 1,
        };
        let shot = Shot { snapshot, run };
        self.0 = Some(shot.clone());
        shot
    }
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

pub type Factory = Box<dyn FnOnce() -> Box<dyn Source> + Send>;

#[derive(Default)]
struct Owned {
    factory: Option<Factory>,
    source: Option<Box<dyn Source>>,
    latest: Latest,
}

impl Owned {
    fn source(&mut self) -> &mut dyn Source {
        if self.source.is_none() {
            let factory = self.factory.take().expect("來源只建一次");
            self.source = Some(factory());
        }
        self.source.as_deref_mut().expect("剛建好")
    }
}

/// 自己開一份資料來源（用到才建立）。主程式不用這個。
pub struct Own(Mutex<Owned>);

impl Own {
    pub fn new(factory: Factory) -> Self {
        Self(Mutex::new(Owned {
            factory: Some(factory),
            ..Owned::default()
        }))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Owned> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Feed for Own {
    fn latest(&self) -> Option<Shot> {
        self.lock().latest.get()
    }

    fn sample(&self, not_before: u64) -> Option<Shot> {
        let mut owned = self.lock();
        if let Some(shot) = owned.latest.at_least(not_before) {
            return Some(shot);
        }
        let snapshot = Arc::new(owned.source().snapshot(now_ms()));
        Some(owned.latest.push(snapshot))
    }

    fn run(&self, job: Job) {
        job(self.lock().source());
    }
}
