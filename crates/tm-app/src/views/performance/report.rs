//! 效能頁：複製效能資料的文字。

use super::*;

impl Main {
    /// 「複製」：目前裝置的名稱與數值，一行一項。
    pub(in crate::views) fn performance_text(&self) -> String {
        let perf = &self.snapshot.perf;
        let hw = &self.snapshot.hardware;
        let size = |v: &u64| format::bytes(*v);
        let rate = |v: &u64| t!(perf::value::per_second(&format::bytes(*v)));
        let bits = |v: &u64| format::network_rate(*v as f64);
        let percent = |v: &f32| percent_text(*v);
        let text = |v: &tm_core::Text| v.to_string();
        let mut out = Vec::new();
        let mut add = |label: &str, value: String| out.push(format!("{label}\t{value}"));
        match self.perf.device {
            Device::Cpu => {
                let cpu = &perf.cpu;
                add("CPU", hw.cpu_name.to_string());
                add(t!(perf::label::usage), cpu.total.text(percent));
                add(
                    t!(perf::label::speed),
                    cpu.speed_ghz.text(|v| format!("{v:.2} GHz")),
                );
                add(
                    t!(perf::label::package_power),
                    cpu.package_watts.text(|v| watts_text(*v)),
                );
                add(
                    t!(perf::label::performance_limit),
                    cpu.performance_limit.text(percent),
                );
                add(
                    t!(perf::label::processes),
                    cpu.processes.text(u32::to_string),
                );
                add(t!(perf::label::threads), cpu.threads.text(u32::to_string));
                add(t!(perf::label::handles), cpu.handles.text(u32::to_string));
                add(
                    t!(perf::label::uptime),
                    cpu.uptime_seconds.text(|v| format::uptime(*v)),
                );
                add(
                    t!(perf::label::base_speed),
                    hw.base_ghz.text(|v| format!("{v:.2} GHz")),
                );
                add(t!(perf::label::sockets), hw.sockets.text(u32::to_string));
                add(t!(perf::label::cores), hw.cores.text(u32::to_string));
                add(t!(perf::label::logical_processors), hw.logical.to_string());
            }
            Device::Memory => {
                let memory = &perf.memory;
                add(t!(perf::device::memory), format::bytes(hw.memory_total));
                add(t!(perf::label::in_use), memory.in_use.text(size));
                add(t!(perf::label::compressed), memory.compressed.text(size));
                add(t!(perf::label::available), memory.available.text(size));
                add(t!(perf::label::committed), memory.committed.text(size));
                add(t!(perf::label::cached), memory.cached.text(size));
                add(t!(perf::label::paged_pool), memory.paged_pool.text(size));
                add(
                    t!(perf::label::nonpaged_pool),
                    memory.nonpaged_pool.text(size),
                );
                add(
                    t!(perf::label::speed),
                    hw.memory_speed_mts.text(|v| format!("{v} MT/s")),
                );
                add(
                    t!(perf::label::hardware_reserved),
                    hw.memory_reserved.text(size),
                );
            }
            Device::Disk(i) => {
                if let Some(disk) = perf.disks.iter().find(|d| d.disk_number == i) {
                    add(&disk.name, disk.model.to_string());
                    add(t!(perf::label::active_time), disk.active.text(percent));
                    add(
                        t!(perf::label::response_time),
                        disk.response_ms
                            .text(|v| t!(perf::value::milliseconds(f64::from(*v)))),
                    );
                    add(t!(perf::label::read_speed), disk.read.text(rate));
                    add(t!(perf::label::write_speed), disk.write.text(rate));
                    add(t!(perf::label::capacity), disk.capacity.text(size));
                    add(t!(perf::label::kind), disk.kind.text(text));
                    add(
                        t!(perf::label::temperature),
                        disk.temperature_c.text(|t| format!("{t:.0}°C")),
                    );
                    if disk.asleep {
                        add(t!(perf::label::status), t!(perf::value::asleep).to_owned());
                    }
                    for volume in &disk.volumes {
                        add(t!(perf::label::free_space), space_text(volume));
                    }
                }
            }
            Device::Network(i) => {
                if let Some(net) = perf.networks.iter().find(|d| d.interface_id == i) {
                    add(&net.name, net.adapter.to_string());
                    add(t!(perf::label::send), net.send_bps.text(bits));
                    add(t!(perf::label::receive), net.receive_bps.text(bits));
                    add(
                        t!(perf::label::connection_type),
                        coded(&net.connection_type).text(text),
                    );
                    add(t!(perf::label::ipv4), net.ipv4.text(text));
                    add(t!(perf::label::ipv6), net.ipv6.text(text));
                }
            }
            Device::Gpu(i) | Device::Npu(i) => {
                let list = if matches!(self.perf.device, Device::Gpu(_)) {
                    &perf.gpus
                } else {
                    &perf.npus
                };
                if let Some(unit) = list.iter().find(|d| d.adapter_id == i) {
                    add(&unit.name, unit.model.to_string());
                    add(t!(perf::label::usage), unit.utilization.text(percent));
                    add(
                        t!(perf::label::dedicated_memory),
                        unit.dedicated_used.text(size),
                    );
                    add(t!(perf::label::shared_memory), unit.shared_used.text(size));
                    if let Some(heat) = heat(unit, " °C") {
                        add(t!(perf::label::temperature), heat);
                    }
                    add(
                        t!(perf::label::driver_version),
                        unit.driver_version.text(text),
                    );
                }
            }
            Device::Battery => {
                if let Some(battery) = &perf.battery {
                    add(
                        t!(perf::label::charge_level),
                        battery.percent.text(|v| percent_text(*v)),
                    );
                    add(
                        t!(perf::label::time_remaining),
                        remaining_text(battery, false),
                    );
                    add(
                        t!(perf::label::power_flow),
                        battery.watts.text(|v| watts_flow(*v)),
                    );
                    add(
                        t!(perf::label::design_capacity),
                        battery.designed_mwh.text(|v| watt_hours(*v)),
                    );
                    add(
                        t!(perf::label::full_capacity),
                        battery.full_mwh.text(|v| watt_hours(*v)),
                    );
                    add(
                        t!(perf::label::cycle_count),
                        battery.cycles.text(ToString::to_string),
                    );
                }
            }
        }
        out.join("\r\n")
    }
}
