//! 畫面跟資料之間唯一的接口。假資料與之後的 `tm-win` 都實作它。

use crate::action::Action;
use crate::model::*;
use crate::reading::Reading;

/// 畫面目前需要的選取資料。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SourceView {
    #[default]
    Other,
    /// 正在看效能頁。
    Performance,
    Network {
        interface_id: u64,
    },
}

/// 畫面上看得到哪些硬體讀數。沒人看的不查：查了可能叫醒硬碟或獨立顯示卡。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Watch {
    /// 看得到溫度的顯示卡與 NPU（`adapter_id`）。
    pub gpus: Vec<u64>,
    /// 看得到磁碟剩餘空間，或開了空間提醒。
    pub disk_space: bool,
    pub disk_temperature: bool,
    /// 看得到處理器瓦數（效能頁開著）：每次取樣都讀；否則幾秒讀一次。
    pub power: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GpuReading {
    /// `asleep` 時是休眠前最後一次查到的（沒查到過就沒有）。
    pub temperature_c: Reading<f32>,
    /// 休眠中：沒有去查。
    pub asleep: bool,
}

#[derive(Clone, Debug, Default)]
pub struct DiskReading {
    pub temperature_c: Reading<f32>,
    pub volumes: Vec<Volume>,
    pub asleep: bool,
}

/// 有人明確要（AI 工具）時查到的溫度與剩餘空間。
#[derive(Clone, Debug, Default)]
pub struct Readings {
    /// 照 `adapter_id`。
    pub gpus: std::collections::HashMap<u64, GpuReading>,
    /// 照磁碟編號。
    pub disks: std::collections::HashMap<u32, DiskReading>,
}

pub type HardwareQuery = Box<dyn FnOnce() -> Readings + Send>;

pub type FileUserQuery = Box<dyn FnMut(&str) -> Result<Vec<FileUser>, String> + Send>;

/// 除了 `snapshot` 以外都是用到才問。`snapshot` 在背景執行緒呼叫。
pub type ContainerQuery = Box<dyn FnOnce(&mut [Connection]) + Send>;

pub trait Source: Send {
    fn snapshot(&mut self, now_ms: u64) -> Snapshot;
    fn services(&mut self) -> Reading<Vec<Service>>;
    fn startup(&mut self) -> Reading<Vec<StartupItem>>;
    fn users(&mut self) -> Reading<Vec<User>>;
    fn connections(&mut self) -> Reading<Vec<Connection>>;
    fn app_history(&mut self) -> Reading<Vec<AppHistory>>;

    fn set_view(&mut self, _view: SourceView) {}

    /// 給連接埠清單填 Docker 容器名稱的工作；會等查詢，在取樣執行緒之外跑。
    fn container_query(&self) -> ContainerQuery {
        Box::new(|_| {})
    }

    /// 使用者按過「留著」的，之後的 `ai_left` 不再列。
    fn set_ai_kept(&mut self, _kept: Vec<crate::ProcessKey>) {}

    fn restart_sampling(&mut self) {}

    /// 畫面上現在看得到哪些硬體讀數。
    fn set_watch(&mut self, _watch: Watch) {}

    /// 有人明確要溫度與剩餘空間（AI 工具）時查一次；沒在看畫面時取樣裡沒有它們。
    /// 回傳的工作可離開取樣執行緒跑。
    fn hardware_query(&self) -> HardwareQuery {
        Box::new(Default::default)
    }

    /// 暫停更新時補查：只查最後一次 `set_watch` 說看得到的。
    fn watched_query(&self) -> HardwareQuery {
        Box::new(Default::default)
    }

    fn cancel_startup(&mut self) {}

    /// 使用者要求重新整理：有快取的清單丟掉重查。
    fn refresh(&mut self) {}

    fn startup_sample(&mut self) -> Reading<StartupSample> {
        self.startup().map(|items| StartupSample {
            items,
            complete: true,
        })
    }

    /// 可離開資料來源的取樣執行緒呼叫。
    fn file_user_query(&self) -> FileUserQuery {
        Box::new(|_| Err(crate::t!(core::source::demo_unsupported).to_owned()))
    }

    /// 螢幕關著：這時不取資料。
    fn display_off(&self) -> bool {
        false
    }

    /// 哪些程序開著這個檔案；錯誤是查不到的原因（空清單＝沒有人占用）。
    fn file_users(&mut self, path: &str) -> Result<Vec<FileUser>, String> {
        self.file_user_query()(path)
    }

    fn connections_sample(&mut self) -> Reading<ConnectionSample> {
        self.connections().map(|items| ConnectionSample {
            items,
            complete: true,
            table_error: None,
        })
    }

    fn app_history_sample(&mut self) -> Reading<AppHistorySample> {
        self.app_history().map(|items| AppHistorySample {
            items,
            complete: true,
            started_at_unix_ms: None,
            started_date: None,
            note: None,
            cpu_since: None,
            cpu_note: None,
            querying: false,
        })
    }

    /// 一個動作成功了（服務、啟動項目失敗但可能做了一半時也會叫）。
    /// 假資料照著改自己；真資料下一次取樣就看得到。
    fn applied(&mut self, _action: &Action) {}
}
