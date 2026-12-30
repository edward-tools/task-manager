//! 「在背景時一律使用效率模式」的判斷：什麼時候開、什麼時候還原。只記自己開過的，
//! 使用者自己開的不碰；被使用者或別的程式改過的，那個處理程序之後都不再碰。

use std::collections::{HashMap, HashSet};

use crate::model::{Priority, ProcessKey};

/// 勾選清單裡某個程式正在跑的一個處理程序。
#[derive(Clone, Debug)]
pub struct Seen {
    pub key: ProcessKey,
    pub parent: Option<u32>,
    /// 它所屬的程式（不只這一個處理程序）是前景視窗的主人。
    pub front: bool,
    /// 現在已經是效率模式。
    pub efficient: bool,
    /// 效率模式與優先順序都還是「開效率模式」設成的樣子。
    pub intact: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// 開效率模式。
    On(ProcessKey),
    /// 還原成原本的優先順序。
    Off(ProcessKey, Priority),
}

#[derive(Default)]
pub struct Kept {
    /// 自己開的，以及開之前的優先順序。
    ours: HashMap<ProcessKey, Priority>,
    /// 使用者改過或改不動的：這個處理程序結束前都不再碰。
    left: HashSet<ProcessKey>,
    /// 別人開的效率模式：它被關掉就是使用者的意思。
    theirs: HashSet<ProcessKey>,
}

impl Kept {
    /// `seen` 是清單上的程式現在在跑的全部；`allowed` 是現在該不該開（例如只在用電池時）。
    pub fn plan(&mut self, seen: &[Seen], allowed: bool) -> Vec<Step> {
        for one in seen {
            let ours = self.ours.contains_key(&one.key);
            if ours && !one.intact || self.theirs.contains(&one.key) && !one.efficient {
                self.leave(one.key);
            }
        }
        // 效率模式中的程式生的子程序一出生就是低優先：算自己開的，照父程序還原。
        for child in seen.iter().filter(|s| s.intact) {
            if !self.ours.contains_key(&child.key)
                && !self.left.contains(&child.key)
                && let Some(before) = child.parent.and_then(|pid| {
                    self.ours
                        .iter()
                        .find(|(key, _)| key.pid == pid && key.created <= child.key.created)
                        .map(|(_, &before)| before)
                })
            {
                self.ours.insert(child.key, before);
            }
        }
        let wanted: HashSet<ProcessKey> = seen
            .iter()
            .filter(|s| allowed && !s.front)
            .map(|s| s.key)
            .collect();
        let mut steps = Vec::new();
        // 到前景、取消勾選、接上電源：自己開的還原。
        self.ours.retain(|&key, &mut before| {
            let keep = wanted.contains(&key);
            if !keep {
                steps.push(Step::Off(key, before));
            }
            keep
        });
        for one in seen {
            if self.ours.contains_key(&one.key) || self.left.contains(&one.key) {
                continue;
            }
            if one.efficient {
                self.theirs.insert(one.key);
            } else if allowed && !one.front {
                steps.push(Step::On(one.key));
            }
        }
        steps
    }

    /// `Step::On` 做成了。
    pub fn applied(&mut self, key: ProcessKey, before: Priority) {
        self.ours.insert(key, before);
    }

    /// 使用者自己改了這個處理程序，或改不動：不再算自己的。
    pub fn leave(&mut self, key: ProcessKey) {
        self.ours.remove(&key);
        self.theirs.remove(&key);
        self.left.insert(key);
    }

    /// 結束前：自己開的全部還原。
    pub fn release(&mut self) -> Vec<Step> {
        self.ours
            .drain()
            .map(|(key, before)| Step::Off(key, before))
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.ours.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(pid: u32) -> ProcessKey {
        ProcessKey {
            pid,
            created: u64::from(pid),
        }
    }

    fn seen(pid: u32, front: bool, efficient: bool) -> Seen {
        Seen {
            key: key(pid),
            parent: None,
            front,
            efficient,
            intact: efficient,
        }
    }

    #[test]
    fn on_in_the_background_and_back_in_the_foreground() {
        let mut kept = Kept::default();
        assert_eq!(
            kept.plan(&[seen(8, false, false)], true),
            [Step::On(key(8))]
        );
        kept.applied(key(8), Priority::Normal);
        assert_eq!(kept.plan(&[seen(8, false, true)], true), []);
        assert_eq!(
            kept.plan(&[seen(8, true, true)], true),
            [Step::Off(key(8), Priority::Normal)]
        );
        assert!(kept.is_empty());
    }

    #[test]
    fn what_the_user_turned_on_stays_on() {
        let mut kept = Kept::default();
        assert_eq!(kept.plan(&[seen(8, false, true)], true), []);
        assert_eq!(kept.plan(&[seen(8, true, true)], true), []);
        assert_eq!(kept.release(), []);
    }

    #[test]
    fn what_the_user_changed_is_left_alone_for_as_long_as_it_runs() {
        let mut kept = Kept::default();
        kept.applied(key(8), Priority::Normal);
        kept.leave(key(8));
        for front in [false, true, false] {
            assert_eq!(kept.plan(&[seen(8, front, false)], true), []);
        }
        // 清單上拿掉又加回來也一樣。
        assert_eq!(kept.plan(&[], true), []);
        assert_eq!(kept.plan(&[seen(8, false, false)], true), []);
    }

    #[test]
    fn changes_made_elsewhere_are_not_undone() {
        let mut kept = Kept::default();
        // 自己開的被別的程式關掉。
        kept.applied(key(8), Priority::Normal);
        assert_eq!(kept.plan(&[seen(8, false, false)], true), []);
        assert_eq!(kept.release(), []);
        // 優先順序被改掉（EcoQoS 還開著）：不還原，也不再開。
        kept.applied(key(9), Priority::Normal);
        let changed = Seen {
            intact: false,
            ..seen(9, true, true)
        };
        assert_eq!(kept.plan(&[changed], true), []);
        assert_eq!(kept.plan(&[seen(9, false, false)], true), []);
        // 使用者自己開、後來自己關掉的。
        assert_eq!(kept.plan(&[seen(10, false, true)], true), []);
        assert_eq!(kept.plan(&[seen(10, false, false)], true), []);
    }

    #[test]
    fn unticking_plugging_in_and_quitting_restore_only_ours() {
        let mut kept = Kept::default();
        kept.applied(key(8), Priority::High);
        kept.applied(key(9), Priority::Normal);
        // 8 取消勾選了（不在清單裡）。
        assert_eq!(
            kept.plan(&[seen(9, false, true)], true),
            [Step::Off(key(8), Priority::High)]
        );
        // 只在用電池時，接上了電源。
        assert_eq!(
            kept.plan(&[seen(9, false, true)], false),
            [Step::Off(key(9), Priority::Normal)]
        );
        kept.applied(key(9), Priority::Normal);
        assert_eq!(kept.release(), [Step::Off(key(9), Priority::Normal)]);
    }

    #[test]
    fn a_child_born_efficient_is_restored_with_its_parent() {
        let mut kept = Kept::default();
        kept.applied(key(8), Priority::Normal);
        let child = Seen {
            parent: Some(8),
            ..seen(12, false, true)
        };
        assert_eq!(kept.plan(&[seen(8, false, true), child.clone()], true), []);
        assert_eq!(kept.release().len(), 2);
    }
}
