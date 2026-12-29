//! 清單的多選：單按、Ctrl、Shift、方向鍵、全選。

use std::collections::HashSet;
use std::hash::Hash;

#[derive(Clone, Debug)]
pub struct Selection<K> {
    picked: HashSet<K>,
    /// Shift 範圍的起點。
    anchor: Option<K>,
    cursor: Option<K>,
}

impl<K> Default for Selection<K> {
    fn default() -> Self {
        Self {
            picked: HashSet::new(),
            anchor: None,
            cursor: None,
        }
    }
}

impl<K: Clone + Eq + Hash> Selection<K> {
    pub fn contains(&self, key: &K) -> bool {
        self.picked.contains(key)
    }

    pub fn len(&self) -> usize {
        self.picked.len()
    }

    pub fn is_empty(&self) -> bool {
        self.picked.is_empty()
    }

    pub fn cursor(&self) -> Option<&K> {
        self.cursor.as_ref()
    }

    pub fn iter(&self) -> impl Iterator<Item = &K> {
        self.picked.iter()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn click(&mut self, key: K, ctrl: bool, shift: bool, order: &[K]) {
        if shift && self.range_to(&key, ctrl, order) {
            self.cursor = Some(key);
            return;
        }
        if ctrl {
            if !self.picked.remove(&key) {
                self.picked.insert(key.clone());
            }
        } else {
            self.picked.clear();
            self.picked.insert(key.clone());
        }
        self.anchor = Some(key.clone());
        self.cursor = Some(key);
    }

    fn range_to(&mut self, key: &K, add: bool, order: &[K]) -> bool {
        let find = |k: &K| order.iter().position(|o| o == k);
        let (Some(from), Some(to)) = (self.anchor.as_ref().and_then(find), find(key)) else {
            return false;
        };
        if !add {
            self.picked.clear();
        }
        self.picked
            .extend(order[from.min(to)..=from.max(to)].iter().cloned());
        true
    }

    /// 游標移動 `step` 列（用很大的數字到頭尾）。回傳新的位置。
    pub fn step(&mut self, step: isize, extend: bool, order: &[K]) -> Option<usize> {
        if order.is_empty() {
            return None;
        }
        let now = self
            .cursor
            .as_ref()
            .and_then(|c| order.iter().position(|o| o == c));
        let target = match (step, now) {
            (isize::MIN, _) => 0,
            (isize::MAX, _) => order.len() - 1,
            (_, Some(now)) => now.saturating_add_signed(step).min(order.len() - 1),
            (_, None) if step < 0 => order.len() - 1,
            (_, None) => 0,
        };
        let key = order[target].clone();
        if extend && self.range_to(&key, false, order) {
            self.cursor = Some(key);
        } else {
            self.click(key, false, false, order);
        }
        Some(target)
    }

    pub fn all(&mut self, order: &[K]) {
        self.picked = order.iter().cloned().collect();
    }

    /// 結束掉的程式從選取裡拿掉。
    pub fn retain(&mut self, alive: &HashSet<K>) {
        self.retain_where(|key| alive.contains(key));
    }

    pub fn retain_where(&mut self, mut alive: impl FnMut(&K) -> bool) {
        self.picked.retain(&mut alive);
        for slot in [&mut self.anchor, &mut self.cursor] {
            if slot.as_ref().is_some_and(|k| !alive(k)) {
                *slot = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_shift_and_keys() {
        let order: Vec<u32> = (0..10).collect();
        let mut s = Selection::default();
        s.click(2, false, false, &order);
        s.click(5, false, true, &order);
        assert_eq!(s.len(), 4);
        s.click(8, true, false, &order);
        s.click(3, true, false, &order);
        assert_eq!(s.len(), 4);
        s.click(1, false, false, &order);
        assert_eq!(s.step(2, true, &order), Some(3));
        assert_eq!(s.len(), 3);
        assert_eq!(s.step(isize::MAX, false, &order), Some(9));
        assert_eq!(s.step(isize::MIN, false, &order), Some(0));
        s.all(&order);
        s.retain(&HashSet::from([1, 2]));
        assert_eq!(s.len(), 2);
        assert_eq!(s.cursor(), None);
    }

    #[test]
    fn home_and_end_work_without_an_existing_cursor() {
        let mut picked = Selection::default();
        assert_eq!(picked.step(isize::MIN, false, &[10, 20]), Some(0));
        picked.clear();
        assert_eq!(picked.step(isize::MAX, false, &[10, 20]), Some(1));
    }
}
