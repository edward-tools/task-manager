//! 在背景取只帶 PID 的資料，前後核對程序清單。
//!
//! 背景執行緒只讀 GPU 計數器與連接埠。取樣之後那一次核對直接用畫面執行緒下一次讀到的
//! 程序清單（一定晚於背景取樣），不為了核對另外再列舉一次全部程序。

use std::collections::HashMap;

use tm_core::ProcessKey;

use crate::background::Worker;
use crate::{gpu, nt, ports};

pub struct Request {
    pub epoch: u64,
    pub before: HashMap<u32, ProcessKey>,
    pub before_ok: bool,
}

/// 背景讀回來、還沒核對身分的資料。
pub struct Raw {
    request: Request,
    listening: bool,
    rows: Vec<ports::Row>,
    counts: gpu::Counts,
}

#[derive(Default)]
pub struct Sample {
    pub epoch: u64,
    pub ports: HashMap<ProcessKey, Vec<u16>>,
    pub ports_complete: bool,
    pub graphics: gpu::Frame,
}

pub fn worker() -> Worker<Request, Raw> {
    Worker::new(1, 1, || {
        let mut gpu = gpu::Gpu::new();
        let mut buffer = Vec::new();
        let mut rows = Vec::new();
        let mut last_epoch = 0;
        move |request: Request| {
            let listening = ports::rows(true, &mut buffer, &mut rows);
            let restarted = request.epoch != last_epoch;
            last_epoch = request.epoch;
            Raw {
                listening,
                rows: std::mem::take(&mut rows),
                counts: gpu.sample(restarted),
                request,
            }
        }
    })
}

pub struct Assembler {
    devices: gpu::Devices,
    /// 上一份資料核對過的身分。
    previous: HashMap<u32, ProcessKey>,
}

impl Assembler {
    /// 畫面上看得到溫度的顯示卡。
    pub fn watch(&mut self, gpus: Vec<u64>) {
        self.devices.watch(gpus);
    }

    pub fn query(
        &self,
        only: Option<&[u64]>,
    ) -> impl FnOnce() -> HashMap<u64, tm_core::source::GpuReading> + Send + use<> {
        self.devices.query(only)
    }

    pub fn new() -> Self {
        Self {
            devices: gpu::Devices::new(),
            previous: HashMap::new(),
        }
    }

    /// `after` 是背景取樣完成之後才讀的程序清單：前後身分不一樣的 PID 不算給任何程序。
    pub fn finish(&mut self, raw: Raw, after: &HashMap<u32, ProcessKey>, after_ok: bool) -> Sample {
        let Raw {
            request,
            listening,
            rows,
            mut counts,
        } = raw;
        let stable = nt::stable_keys(&request.before, after);
        counts.invalidate_reused_engines(&self.previous, &stable);
        self.previous = stable;
        Sample {
            epoch: request.epoch,
            ports: ports::by_process(&rows, &self.previous),
            ports_complete: request.before_ok && after_ok && listening,
            graphics: self.devices.assemble(counts, &self.previous),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use super::*;

    #[test]
    fn a_pid_reused_between_the_two_lists_gets_nothing() {
        let old = ProcessKey { pid: 7, created: 1 };
        let new = ProcessKey { pid: 7, created: 2 };
        let same = ProcessKey { pid: 8, created: 1 };
        let row = |pid, port| ports::Row {
            udp: true,
            local: IpAddr::V4(Ipv4Addr::LOCALHOST),
            local_port: port,
            remote: None,
            state: 0,
            pid,
            created: 0,
        };
        let raw = || Raw {
            request: Request {
                epoch: 3,
                before: HashMap::from([(7, old), (8, same)]),
                before_ok: true,
            },
            listening: true,
            rows: vec![row(7, 70), row(8, 80)],
            counts: gpu::Counts::default(),
        };
        let mut assembler = Assembler::new();
        let sample = assembler.finish(raw(), &HashMap::from([(7, new), (8, same)]), true);
        assert_eq!(sample.ports, HashMap::from([(same, vec![80])]));
        assert!(sample.ports_complete && sample.epoch == 3);
        // 事後那次清單讀失敗：誰都不歸、也不算完整。
        let sample = assembler.finish(raw(), &HashMap::new(), false);
        assert!(sample.ports.is_empty() && !sample.ports_complete);
    }
}
