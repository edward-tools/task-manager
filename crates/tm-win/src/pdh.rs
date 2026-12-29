//! 效能計數器（英文名稱，同一個查詢重複用）。

use std::collections::HashMap;

use windows::Win32::System::Performance::*;
use windows::core::PCWSTR;

use crate::sys::{from_pwstr, wide};

pub struct Query {
    query: PDH_HQUERY,
    buffer: Vec<u64>,
    collected: bool,
    rates_ready: bool,
}

// SAFETY: PDH 的查詢控制代碼沒有執行緒親和性；Query 一次只給一個執行緒用（&mut）。
unsafe impl Send for Query {}

#[derive(Clone, Copy)]
pub struct Counter(Option<PDH_HCOUNTER>);

pub type Values = HashMap<String, Option<f64>>;

// SAFETY: 只是查詢裡一個計數器的代號，跟著 Query 走。
unsafe impl Send for Counter {}

impl Query {
    pub fn new() -> Self {
        let mut query = PDH_HQUERY::default();
        // SAFETY: query 是輸出。
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } != 0 {
            query = PDH_HQUERY::default();
        }
        Self {
            query,
            buffer: Vec::new(),
            collected: false,
            rates_ready: false,
        }
    }

    pub fn add(&self, path: &str) -> Counter {
        let mut counter = PDH_HCOUNTER::default();
        let path = wide(path);
        // SAFETY: 路徑以 0 結尾。
        let status =
            unsafe { PdhAddEnglishCounterW(self.query, PCWSTR(path.as_ptr()), 0, &mut counter) };
        Counter((status == 0).then_some(counter))
    }

    pub fn collect(&mut self, restarted: bool) {
        // SAFETY: 查詢在 self 存活期間有效。
        let success = unsafe { PdhCollectQueryData(self.query) == 0 };
        self.record_collection(success, restarted);
    }

    fn record_collection(&mut self, success: bool, restarted: bool) {
        self.rates_ready = success && self.collected && !restarted;
        self.collected = success;
    }

    pub fn rates_ready(&self) -> bool {
        self.rates_ready
    }

    pub fn rates(&mut self, counter: Counter) -> Option<Values> {
        self.rates_ready.then(|| self.values(counter)).flatten()
    }

    /// 保留每個實例的狀態；同名實例相加，任一筆無效時同名合計也無效。
    pub fn values(&mut self, counter: Counter) -> Option<Values> {
        if !self.collected {
            return None;
        }
        let handle = counter.0?;
        // 0x8000 = PDH_FMT_NOCAP100
        let format = PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000);
        let (mut size, mut count) = (0u32, 0u32);
        // SAFETY: 先問大小。
        let status =
            unsafe { PdhGetFormattedCounterArrayW(handle, format, &mut size, &mut count, None) };
        match status {
            PDH_CSTATUS_NO_INSTANCE => return Some(HashMap::new()),
            0 if count == 0 && size == 0 => return Some(HashMap::new()),
            PDH_MORE_DATA if size != 0 => {}
            _ => return None,
        }
        if self.buffer.len() * 8 < size as usize {
            self.buffer.resize(size as usize / 8 + 1024, 0);
        }
        size = (self.buffer.len() * 8) as u32;
        let items = self
            .buffer
            .as_mut_ptr()
            .cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        // SAFETY: 緩衝大小即 size。
        let status = unsafe {
            PdhGetFormattedCounterArrayW(handle, format, &mut size, &mut count, Some(items))
        };
        if status == PDH_CSTATUS_NO_INSTANCE {
            return Some(HashMap::new());
        }
        if status != 0 {
            return None;
        }
        let mut out = HashMap::with_capacity(count as usize);
        for i in 0..count as usize {
            // SAFETY: PDH 寫了 count 筆。
            let item = unsafe { &*items.add(i) };
            // SAFETY: 名稱指在同一塊緩衝裡，以 0 結尾。
            let name = unsafe { from_pwstr(item.szName) };
            // 0 = VALID_DATA、1 = NEW_DATA；只有這兩個狀態可以讀 double。
            let value = if item.FmtValue.CStatus <= 1 {
                Some(unsafe { item.FmtValue.Anonymous.doubleValue }).filter(|v| v.is_finite())
            } else {
                None
            };
            let total = out.entry(name).or_insert(Some(0.0));
            *total = total.zip(value).map(|(a, b)| a + b);
        }
        Some(out)
    }

    /// 單一實例。
    pub fn value(&mut self, counter: Counter) -> Option<f64> {
        self.values(counter)?.into_values().next().flatten()
    }
}

impl Default for Query {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        // SAFETY: 只有這個物件擁有它。
        unsafe { PdhCloseQuery(self.query) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_collection_or_restart_rebases_rates() {
        let mut q = Query::new();
        q.record_collection(true, false);
        assert!(!q.rates_ready);
        q.record_collection(true, false);
        assert!(q.rates_ready);
        q.record_collection(false, false);
        assert!(!q.collected && !q.rates_ready);
        q.record_collection(true, false);
        assert!(q.collected && !q.rates_ready);
        q.record_collection(true, false);
        assert!(q.rates_ready);
        q.record_collection(true, true);
        assert!(q.collected && !q.rates_ready);
        q.record_collection(true, false);
        assert!(q.rates_ready);
    }
}
