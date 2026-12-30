//! 網路介面：`GetIfTable2` 的累計值換速率，位址與 DNS 尾碼 `GetAdaptersAddresses`，
//! Wi-Fi 的 SSID 與訊號用 WLAN API。

use std::collections::HashMap;
use std::ffi::c_void;
use std::net::{Ipv4Addr, Ipv6Addr};

use tm_core::rate::Rate;
use tm_core::{NetworkDetails, NetworkSample, Reading, SourceView, Text, TrafficCount};
use windows::core::GUID;

use crate::background::Worker;
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::WiFi::*;
use windows::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6,
};

use crate::sys::{from_pwstr, from_wide};
use crate::track::reading;

/// 位址多久更新一次。
const ADDRESS_MS: u64 = 5_000;
/// Wi-Fi 名稱與訊號多久問一次（新版 Windows 每問一次算一次定位使用，不要每秒問）。
const WLAN_MS: u64 = 30_000;

#[derive(Clone, Default)]
struct Address {
    ipv4: Option<Text>,
    ipv6: Option<Text>,
    dns_suffix: Text,
}

#[derive(Clone)]
struct Wifi {
    ssid: Reading<Text>,
    signal: Reading<u8>,
    phy: Option<&'static str>,
}

#[derive(Default)]
struct Previous {
    send: Rate,
    receive: Rate,
    totals: Option<(u64, [u64; 6])>,
}

#[cfg(test)]
#[test]
fn interface_rows_check_count_and_read_both_entries() {
    #[repr(C)]
    struct Table {
        count: u32,
        rows: [MIB_IF_ROW2; 2],
    }
    let mut table = Table {
        count: 2,
        rows: [MIB_IF_ROW2::default(); 2],
    };
    table.rows[0].InterfaceIndex = 10;
    table.rows[1].InterfaceIndex = 20;
    // SAFETY: This test provides a complete two-row table.
    let rows = unsafe { interface_rows(std::ptr::from_ref(&table).cast()) }.unwrap();
    assert_eq!(
        rows.iter().map(|r| r.InterfaceIndex).collect::<Vec<_>>(),
        [10, 20]
    );
    // SAFETY: A null pointer must be rejected before dereferencing it.
    assert!(unsafe { interface_rows(std::ptr::null()) }.is_none());
}

struct Interfaces {
    at_ms: u64,
    epoch: u64,
    rows: Option<Vec<MIB_IF_ROW2>>,
}

pub struct Network {
    interfaces: Worker<(u64, u64), Interfaces>,
    last: Vec<NetworkSample>,
    epoch: u64,
    previous: HashMap<u64, Previous>,
    addresses: HashMap<u64, Address>,
    addresses_at: Option<u64>,
    address_worker: Worker<(), HashMap<u64, Address>>,
    addresses_pending: bool,
    selected: Option<u64>,
    wifi_worker: Worker<(u64, GUID), (u64, GUID, Wifi)>,
    wifi_pending: Option<(u64, GUID)>,
    wifi: Option<(u64, GUID, Wifi)>,
    wifi_at: Option<u64>,
    generation: u64,
}

fn addresses() -> HashMap<u64, Address> {
    let mut size = 32 * 1024u32;
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    for _ in 0..3 {
        let mut buffer = vec![0u64; size as usize / 8 + 1];
        let first = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: 緩衝大小即 size。
        let status = unsafe {
            GetAdaptersAddresses(u32::from(AF_UNSPEC.0), flags, None, Some(first), &mut size)
        };
        if status == 111 {
            continue; // 緩衝太小
        }
        let mut out = HashMap::new();
        if status != 0 {
            return out;
        }
        let mut at = first as *const IP_ADAPTER_ADDRESSES_LH;
        while !at.is_null() {
            // SAFETY: 清單裡的指標都指在 buffer 內。
            let adapter = unsafe { &*at };
            let mut address = Address {
                // SAFETY: 以 0 結尾。
                dns_suffix: unsafe { from_pwstr(adapter.DnsSuffix) }.into(),
                ..Address::default()
            };
            let mut unicast = adapter.FirstUnicastAddress;
            while !unicast.is_null() {
                // SAFETY: 同上。
                let entry = unsafe { &*unicast };
                let socket = entry.Address.lpSockaddr;
                // SAFETY: 位址結構依 family 轉型。
                unsafe {
                    if !socket.is_null() && (*socket).sa_family == AF_INET {
                        let v4 = &*socket.cast::<SOCKADDR_IN>();
                        let ip = Ipv4Addr::from(v4.sin_addr.S_un.S_addr.to_ne_bytes());
                        address.ipv4.get_or_insert_with(|| ip.to_string().into());
                    } else if !socket.is_null() && (*socket).sa_family == AF_INET6 {
                        let v6 = &*socket.cast::<SOCKADDR_IN6>();
                        let ip = Ipv6Addr::from(v6.sin6_addr.u.Byte);
                        let text: Text = ip.to_string().into();
                        // 有全域位址就不用連結本機位址。
                        if !ip.is_unicast_link_local() {
                            if address.ipv6.as_ref().is_none_or(|a| a.starts_with("fe80")) {
                                address.ipv6 = Some(text);
                            }
                        } else {
                            address.ipv6.get_or_insert(text);
                        }
                    }
                }
                unicast = entry.Next;
            }
            // SAFETY: Luid 是 u64。
            out.insert(unsafe { adapter.Luid.Value }, address);
            at = adapter.Next;
        }
        return out;
    }
    HashMap::new()
}

fn phy_name(phy: i32) -> Option<&'static str> {
    Some(match phy {
        4 => "802.11a",
        5 => "802.11b",
        6 => "802.11g",
        7 => "802.11n",
        8 => "802.11ac",
        9 => "802.11ad",
        10 => "802.11ax",
        11 => "802.11be",
        _ => return None,
    })
}

fn wifi(interface: &GUID) -> Wifi {
    let missing = |status| {
        let reason: Reading<()> = if status == ERROR_ACCESS_DENIED.0 {
            Reading::NeedsLocationPermission
        } else {
            Reading::Unsupported
        };
        Wifi {
            ssid: reason.map(|()| "".into()),
            signal: reason.map(|()| 0),
            phy: None,
        }
    };
    let mut version = 0;
    let mut handle = HANDLE::default();
    // SAFETY: 開了一定關；回傳的記憶體用 WlanFreeMemory 釋放。
    unsafe {
        let status = WlanOpenHandle(2, None, &mut version, &mut handle);
        if status != 0 {
            return missing(status);
        }
        let (mut size, mut data) = (0u32, std::ptr::null_mut::<c_void>());
        let status = WlanQueryInterface(
            handle,
            interface,
            wlan_intf_opcode_current_connection,
            None,
            &mut size,
            &mut data,
            None,
        );
        let found = if status == 0
            && !data.is_null()
            && size as usize >= size_of::<WLAN_CONNECTION_ATTRIBUTES>()
        {
            let connection = &*data.cast::<WLAN_CONNECTION_ATTRIBUTES>();
            let a = &connection.wlanAssociationAttributes;
            let length = (a.dot11Ssid.uSSIDLength as usize).min(a.dot11Ssid.ucSSID.len());
            let ssid = String::from_utf8_lossy(&a.dot11Ssid.ucSSID[..length]).into_owned();
            Wifi {
                ssid: Reading::Value(ssid.into()),
                signal: Reading::Value(a.wlanSignalQuality.min(100) as u8),
                phy: phy_name(a.dot11PhyType.0),
            }
        } else {
            missing(status)
        };
        if !data.is_null() {
            WlanFreeMemory(data);
        }
        let _ = WlanCloseHandle(handle, None);
        found
    }
}

fn percent_of(bits_per_second: f64, link_bps: u64) -> Reading<f32> {
    reading(
        (link_bps > 0 && link_bps != u64::MAX)
            .then(|| (bits_per_second / link_bps as f64 * 100.0).min(100.0) as f32),
    )
}

/// SAFETY: 非空時，table 必須是 GetIfTable2 傳回且尚未釋放的配置。
unsafe fn interface_rows(table: *const MIB_IF_TABLE2) -> Option<Vec<MIB_IF_ROW2>> {
    if table.is_null() {
        return None;
    }
    // SAFETY: 只讀表頭，不借用宣告成單元素的 Table 欄位。
    let count = unsafe { std::ptr::addr_of!((*table).NumEntries).read() } as usize;
    let bytes = count.checked_mul(size_of::<MIB_IF_ROW2>())?;
    if bytes > isize::MAX as usize - std::mem::offset_of!(MIB_IF_TABLE2, Table) {
        return None;
    }
    if count == 0 {
        return Some(Vec::new());
    }
    // SAFETY: API 保證表頭後有 NumEntries 個對齊的列；上面已檢查長度。
    let first = unsafe { std::ptr::addr_of!((*table).Table) }.cast::<MIB_IF_ROW2>();
    Some(unsafe { std::slice::from_raw_parts(first, count) }.to_vec())
}

fn interfaces(at_ms: u64, epoch: u64) -> Interfaces {
    let mut table = std::ptr::null_mut();
    // SAFETY: 成功時用 FreeMibTable 釋放。
    let rows = if unsafe { GetIfTable2(&mut table) }.0 == 0 && !table.is_null() {
        // SAFETY: 表格由 GetIfTable2 配置；複製後才釋放。
        unsafe {
            let rows = interface_rows(table);
            FreeMibTable(table.cast::<c_void>());
            rows
        }
    } else {
        None
    };
    Interfaces { at_ms, epoch, rows }
}

fn clear_rates(sample: &mut NetworkSample) {
    sample.send_bps = Reading::Unsupported;
    sample.receive_bps = Reading::Unsupported;
    sample.details.utilization = Reading::Unsupported;
    for traffic in [
        &mut sample.details.bytes,
        &mut sample.details.unicast,
        &mut sample.details.non_unicast,
    ] {
        traffic.sent_per_interval = Reading::Unsupported;
        traffic.received_per_interval = Reading::Unsupported;
        traffic.sent_throughput = Reading::Unsupported;
        traffic.received_throughput = Reading::Unsupported;
    }
}

impl Default for Network {
    fn default() -> Self {
        Self {
            interfaces: Worker::new(1, 1, || |(at, epoch)| interfaces(at, epoch)),
            last: Vec::new(),
            epoch: 0,
            previous: HashMap::new(),
            addresses: HashMap::new(),
            addresses_at: None,
            address_worker: Worker::new(1, 1, || |()| addresses()),
            addresses_pending: false,
            selected: None,
            wifi_worker: Worker::new(1, 1, || {
                |(generation, guid)| (generation, guid, wifi(&guid))
            }),
            wifi_pending: None,
            wifi: None,
            wifi_at: None,
            generation: 0,
        }
    }
}

impl Network {
    pub fn set_view(&mut self, view: SourceView) {
        let selected = match view {
            SourceView::Network { interface_id } => Some(interface_id),
            SourceView::Other | SourceView::Performance => None,
        };
        if self.selected != selected {
            self.selected = selected;
            self.generation = self.generation.wrapping_add(1);
            self.wifi_worker.retain(|_| false);
            self.wifi_pending = None;
            self.wifi_at = None;
            self.wifi = None;
            for row in &mut self.last {
                row.ssid = Reading::Unsupported;
                row.signal_percent = Reading::Unsupported;
            }
        }
    }

    pub fn sample(&mut self, at_ms: u64, restarted: bool) -> Vec<NetworkSample> {
        if restarted {
            self.epoch = self.epoch.wrapping_add(1);
            self.previous.clear();
            self.last.iter_mut().for_each(clear_rates);
        }
        while let Some(found) = self.interfaces.poll() {
            if found.epoch == self.epoch {
                self.last = if let Some(rows) = found.rows {
                    self.assemble(found.at_ms, &rows)
                } else {
                    self.previous.clear();
                    Vec::new()
                };
            }
        }
        self.interfaces.retain(|_| false);
        self.interfaces.submit((at_ms, self.epoch));
        self.last.clone()
    }

    fn assemble(&mut self, at_ms: u64, rows: &[MIB_IF_ROW2]) -> Vec<NetworkSample> {
        let shown: Vec<&MIB_IF_ROW2> = rows
            .iter()
            .filter(|r| {
                let flags = r.InterfaceAndOperStatusFlags._bitfield;
                let (hardware, filter) = (flags & 1 != 0, flags & 2 != 0);
                // Wi-Fi 晶片另開的隱藏連接埠：同一張卡、永久位址是自編的（位元 1），沒連線就不列。
                let secondary = hardware
                    && r.Type == 71
                    && r.PermanentPhysicalAddress[0] & 2 != 0
                    && r.OperStatus.0 != 1;
                // 回送(24)、通道(131)、過濾層都不列；停用(AdminStatus≠1)、不存在(6)也不列。
                !filter
                    && !secondary
                    && r.Type != 24
                    && r.Type != 131
                    && r.AdminStatus.0 == 1
                    && r.OperStatus.0 != 6
                    && (hardware || r.OperStatus.0 == 1)
            })
            .collect();
        if let Some(found) = self.address_worker.poll() {
            self.addresses = found;
            self.addresses_pending = false;
            self.addresses_at = Some(at_ms);
        }
        if !self.addresses_pending
            && self
                .addresses_at
                .is_none_or(|t| at_ms.abs_diff(t) >= ADDRESS_MS)
        {
            self.addresses_pending = self.address_worker.submit(());
        }
        // 虛擬介面要有位址才列。
        let shown: Vec<&MIB_IF_ROW2> = shown
            .into_iter()
            .filter(|r| {
                // SAFETY: Luid 是 u64。
                let luid = unsafe { r.InterfaceLuid.Value };
                r.InterfaceAndOperStatusFlags._bitfield & 1 != 0
                    || self.addresses.get(&luid).is_some_and(|a| a.ipv4.is_some())
            })
            .collect();
        let selected_wifi = shown.iter().find_map(|r| {
            // SAFETY: Luid 是 u64。
            let id = unsafe { r.InterfaceLuid.Value };
            (self.selected == Some(id) && r.Type == 71 && r.OperStatus.0 == 1)
                .then_some((self.generation, r.InterfaceGuid))
        });
        if let Some((generation, guid, wifi)) = self.wifi_worker.poll()
            && self.wifi_pending == Some((generation, guid))
        {
            self.wifi_pending = None;
            if selected_wifi == Some((generation, guid)) {
                self.wifi = Some((generation, guid, wifi));
                self.wifi_at = Some(at_ms);
            }
        }
        if let Some(job) = selected_wifi
            && self.wifi_pending.is_none()
            && (self.wifi.as_ref().map(|(g, id, _)| (*g, *id)) != Some(job)
                || self.wifi_at.is_none_or(|at| at_ms.abs_diff(at) >= WLAN_MS))
            && self.wifi_worker.submit(job)
        {
            self.wifi_pending = Some(job);
        }
        let mut out = Vec::with_capacity(shown.len());
        let mut live = Vec::with_capacity(shown.len());
        for row in shown {
            // SAFETY: Luid 是 u64。
            let luid = unsafe { row.InterfaceLuid.Value };
            live.push(luid);
            let connected = row.OperStatus.0 == 1 && row.MediaConnectState.0 != 2;
            let (tx_link, rx_link) = (row.TransmitLinkSpeed, row.ReceiveLinkSpeed);
            let link =
                |speed| reading((connected && speed > 0 && speed != u64::MAX).then_some(speed));
            let counts = [
                row.OutOctets,
                row.InOctets,
                row.OutUcastPkts,
                row.InUcastPkts,
                row.OutNUcastPkts,
                row.InNUcastPkts,
            ];
            let previous = self.previous.entry(luid).or_default();
            let send = previous.send.update(at_ms, row.OutOctets).map(|v| v * 8.0);
            let receive = previous
                .receive
                .update(at_ms, row.InOctets)
                .map(|v| v * 8.0);
            let before = previous
                .totals
                .replace((at_ms, counts))
                .filter(|(then, _)| {
                    at_ms
                        .checked_sub(*then)
                        .is_some_and(|gap| (1..=tm_core::rate::MAX_GAP_MS).contains(&gap))
                });
            let per = |i: usize| reading(before.and_then(|(_, old)| counts[i].checked_sub(old[i])));
            let traffic = |sent: usize, received: usize, throughput: bool| TrafficCount {
                sent: Reading::Value(counts[sent]),
                received: Reading::Value(counts[received]),
                sent_per_interval: per(sent),
                received_per_interval: per(received),
                sent_throughput: match send {
                    Some(v) if throughput => percent_of(v, tx_link),
                    _ => Reading::Unsupported,
                },
                received_throughput: match receive {
                    Some(v) if throughput => percent_of(v, rx_link),
                    _ => Reading::Unsupported,
                },
            };
            let address = self.addresses.get(&luid).cloned().unwrap_or_default();
            let wifi = self
                .wifi
                .as_ref()
                .filter(|(generation, guid, _)| {
                    self.selected == Some(luid)
                        && connected
                        && *generation == self.generation
                        && *guid == row.InterfaceGuid
                })
                .map(|(_, _, wifi)| wifi);
            let kind: Option<&str> = match row.Type {
                71 => wifi.and_then(|w| w.phy).or(Some("Wi-Fi")),
                243 | 244 => Some(tm_core::i18n::code::CELLULAR),
                _ if row.PhysicalMediumType.0 == 10 => Some(tm_core::i18n::code::BLUETOOTH),
                6 => Some(tm_core::i18n::code::ETHERNET),
                _ => None,
            };
            let known = |v: Option<Text>| match v {
                Some(v) => Reading::Value(v),
                // 沒有位址就是沒有，不是查不到。
                None => Reading::Value("".into()),
            };
            out.push(NetworkSample {
                interface_id: luid,
                name: from_wide(&row.Alias).into(),
                adapter: from_wide(&row.Description).into(),
                send_bps: reading(send.map(|v| v.round() as u64)),
                receive_bps: reading(receive.map(|v| v.round() as u64)),
                ssid: wifi.map_or(Reading::Unsupported, |w| w.ssid.clone()),
                signal_percent: wifi.map_or(Reading::Unsupported, |w| w.signal),
                ipv4: known(address.ipv4),
                ipv6: known(address.ipv6),
                connected,
                connection_type: reading(kind.map(Text::from)),
                dns_name: Reading::Value(address.dns_suffix),
                domain_name: Reading::Unsupported,
                device_name: Reading::Unsupported,
                provider: Reading::Unsupported,
                is_virtual: row.InterfaceAndOperStatusFlags._bitfield & 1 == 0,
                details: NetworkDetails {
                    utilization: match (send, receive) {
                        (Some(s), Some(r)) => reading(
                            percent_of(s, tx_link)
                                .get()
                                .zip(percent_of(r, rx_link).get())
                                .map(|(s, r)| (s + r).min(100.0)),
                        ),
                        _ => Reading::Unsupported,
                    },
                    link_bps: link(tx_link),
                    transmit_link_bps: link(tx_link),
                    receive_link_bps: link(rx_link),
                    state: Reading::Value(connected),
                    bytes: traffic(0, 1, true),
                    unicast: traffic(2, 3, false),
                    non_unicast: traffic(4, 5, false),
                },
            });
        }
        self.previous.retain(|luid, _| live.contains(luid));
        out.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| a.name.cmp(&b.name))
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_and_download_use_their_own_link_rates() {
        let mut net = Network::default();
        let mut row = MIB_IF_ROW2 {
            Type: 6,
            TransmitLinkSpeed: 1000,
            ReceiveLinkSpeed: 4000,
            ..Default::default()
        };
        row.InterfaceAndOperStatusFlags._bitfield = 1;
        row.AdminStatus.0 = 1;
        row.OperStatus.0 = 1;
        let first = net.assemble(1000, &[row]);
        assert_eq!(first[0].details.utilization, Reading::Unsupported);
        row.InOctets = 100;
        row.OutOctets = 10;
        let second = net.assemble(2000, &[row]);
        let detail = second[0].details;
        assert_eq!(detail.bytes.sent_throughput, Reading::Value(8.0));
        assert_eq!(detail.bytes.received_throughput, Reading::Value(20.0));
        assert_eq!(detail.utilization, Reading::Value(28.0));
    }
}
