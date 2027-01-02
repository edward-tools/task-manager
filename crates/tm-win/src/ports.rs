//! TCP／UDP 的連接埠表（IPv4 與 IPv6）。

use std::collections::HashMap;
use std::ffi::c_void;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use tm_core::{Connection, ConnectionSample, ProcessKey};

use crate::nt::{ProcessList, stable_keys};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_DATA};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub udp: bool,
    pub local: IpAddr,
    pub local_port: u16,
    pub remote: Option<(IpAddr, u16)>,
    /// MIB_TCP_STATE；UDP 是 0。
    pub state: u32,
    pub pid: u32,
    pub created: u64,
}

#[derive(Clone, Copy)]
enum Table {
    Tcp4,
    Tcp6,
    Udp4,
    Udp6,
}

fn v4(address: u32) -> IpAddr {
    Ipv4Addr::from(address.to_ne_bytes()).into()
}

fn v6(address: [u8; 16]) -> IpAddr {
    Ipv6Addr::from(address).into()
}

fn port(value: u32) -> u16 {
    u16::from_be(value as u16)
}

impl Row {
    fn tcp(
        local: IpAddr,
        local_port: u32,
        remote: IpAddr,
        remote_port: u32,
        state: u32,
        pid: u32,
    ) -> Self {
        Self {
            udp: false,
            local,
            local_port: port(local_port),
            remote: (state != 2).then(|| (remote, port(remote_port))),
            state,
            pid,
            created: 0,
        }
    }

    fn udp(local: IpAddr, local_port: u32, pid: u32) -> Self {
        Self {
            udp: true,
            local,
            local_port: port(local_port),
            remote: None,
            state: 0,
            pid,
            created: 0,
        }
    }
}

/// 開頭是列數，首列偏移與列長都照 Windows 結構（含對齊填補）。
// SAFETY: T 必須是所有位元組組合均有效的結構，且大小大於零。
unsafe fn parse<T>(
    bytes: &[u8],
    offset: usize,
    out: &mut Vec<Row>,
    row: impl Fn(T) -> Row,
) -> bool {
    let Some(count) = crate::sys::read_u32(bytes, 0) else {
        return false;
    };
    let records = bytes
        .get(offset..)
        .unwrap_or_default()
        .chunks_exact(size_of::<T>());
    let complete = count as usize <= records.len();
    for record in records.take(count as usize) {
        // SAFETY: 呼叫端只以所有位元組都有效的 Windows 整數結構讀取完整的一列。
        out.push(row(unsafe { record.as_ptr().cast::<T>().read_unaligned() }));
    }
    complete
}

fn decode(table: Table, module: bool, bytes: &[u8], out: &mut Vec<Row>) -> bool {
    macro_rules! rows {
        ($table:ty, |$r:ident: $row:ty| $body:expr) => {
            // SAFETY: 這些 Windows 表格的列只含整數、陣列與整數聯集。
            unsafe { parse::<$row>(bytes, std::mem::offset_of!($table, table), out, |$r| $body) }
        };
    }
    macro_rules! module_rows {
        ($table:ty, |$r:ident: $row:ty| $body:expr) => {
            rows!($table, |$r: $row| Row {
                created: $r.liCreateTimestamp.max(0) as u64,
                ..$body
            })
        };
    }
    macro_rules! tcp4 {
        ($r:ident, $state:expr) => {
            Row::tcp(
                v4($r.dwLocalAddr),
                $r.dwLocalPort,
                v4($r.dwRemoteAddr),
                $r.dwRemotePort,
                $state,
                $r.dwOwningPid,
            )
        };
    }
    macro_rules! tcp6 {
        ($r:ident, $state:expr) => {
            Row::tcp(
                v6($r.ucLocalAddr),
                $r.dwLocalPort,
                v6($r.ucRemoteAddr),
                $r.dwRemotePort,
                $state,
                $r.dwOwningPid,
            )
        };
    }
    match (table, module) {
        (Table::Tcp4, true) => module_rows!(
            MIB_TCPTABLE_OWNER_MODULE,
            |r: MIB_TCPROW_OWNER_MODULE| tcp4!(r, r.dwState)
        ),
        (Table::Tcp6, true) => module_rows!(
            MIB_TCP6TABLE_OWNER_MODULE,
            |r: MIB_TCP6ROW_OWNER_MODULE| tcp6!(r, r.dwState)
        ),
        (Table::Udp4, true) => {
            module_rows!(MIB_UDPTABLE_OWNER_MODULE, |r: MIB_UDPROW_OWNER_MODULE| {
                Row::udp(v4(r.dwLocalAddr), r.dwLocalPort, r.dwOwningPid)
            })
        }
        (Table::Udp6, true) => {
            module_rows!(MIB_UDP6TABLE_OWNER_MODULE, |r: MIB_UDP6ROW_OWNER_MODULE| {
                Row::udp(v6(r.ucLocalAddr), r.dwLocalPort, r.dwOwningPid)
            })
        }
        (Table::Tcp4, false) => rows!(MIB_TCPTABLE_OWNER_PID, |r: MIB_TCPROW_OWNER_PID| tcp4!(
            r, r.dwState
        )),
        (Table::Tcp6, false) => rows!(MIB_TCP6TABLE_OWNER_PID, |r: MIB_TCP6ROW_OWNER_PID| tcp6!(
            r, r.dwState
        )),
        (Table::Udp4, false) => rows!(MIB_UDPTABLE_OWNER_PID, |r: MIB_UDPROW_OWNER_PID| Row::udp(
            v4(r.dwLocalAddr),
            r.dwLocalPort,
            r.dwOwningPid
        )),
        (Table::Udp6, false) => rows!(
            MIB_UDP6TABLE_OWNER_PID,
            |r: MIB_UDP6ROW_OWNER_PID| Row::udp(v6(r.ucLocalAddr), r.dwLocalPort, r.dwOwningPid)
        ),
    }
}

fn read(
    table: Table,
    listeners: bool,
    module: bool,
    buffer: &mut Vec<u64>,
    out: &mut Vec<Row>,
) -> Result<bool, u32> {
    let tcp_class = match (listeners, module) {
        (true, true) => TCP_TABLE_OWNER_MODULE_LISTENER,
        (false, true) => TCP_TABLE_OWNER_MODULE_ALL,
        (true, false) => TCP_TABLE_OWNER_PID_LISTENER,
        (false, false) => TCP_TABLE_OWNER_PID_ALL,
    };
    let udp_class = if module {
        UDP_TABLE_OWNER_MODULE
    } else {
        UDP_TABLE_OWNER_PID
    };
    let family = match table {
        Table::Tcp4 | Table::Udp4 => AF_INET,
        Table::Tcp6 | Table::Udp6 => AF_INET6,
    };
    for _ in 0..5 {
        buffer.fill(0);
        let mut size = u32::try_from(buffer.len() * size_of::<u64>())
            .map_err(|_| ERROR_INSUFFICIENT_BUFFER.0)?;
        let pointer = (!buffer.is_empty()).then(|| buffer.as_mut_ptr().cast::<c_void>());
        // SAFETY: 緩衝大小即 size；不夠時系統回需要的大小。
        let status = unsafe {
            match table {
                Table::Tcp4 | Table::Tcp6 => {
                    GetExtendedTcpTable(pointer, &mut size, false, family.0.into(), tcp_class, 0)
                }
                Table::Udp4 | Table::Udp6 => {
                    GetExtendedUdpTable(pointer, &mut size, false, family.0.into(), udp_class, 0)
                }
            }
        };
        match status {
            0 => {
                let size = (size as usize).min(buffer.len() * size_of::<u64>());
                // SAFETY: 這是已初始化的緩衝區，長度已核對。
                let bytes =
                    unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), size) };
                let before = out.len();
                let complete = decode(table, module, bytes, out);
                return if complete || out.len() > before {
                    Ok(complete)
                } else {
                    Err(ERROR_INVALID_DATA.0)
                };
            }
            code if code == ERROR_INSUFFICIENT_BUFFER.0 => {
                buffer.resize((size as usize).div_ceil(size_of::<u64>()) + 256, 0)
            }
            code => return Err(code),
        }
    }
    Err(ERROR_INSUFFICIENT_BUFFER.0)
}

pub fn rows(listeners_only: bool, buffer: &mut Vec<u64>, out: &mut Vec<Row>) -> bool {
    read_rows(listeners_only, buffer, out) == Ok(true)
}

fn read_rows(listeners_only: bool, buffer: &mut Vec<u64>, out: &mut Vec<Row>) -> Result<bool, u32> {
    out.clear();
    all_tables(|table| {
        read(table, listeners_only, true, buffer, out)
            .or_else(|_| read(table, listeners_only, false, buffer, out))
    })
}

fn all_tables(mut read: impl FnMut(Table) -> Result<bool, u32>) -> Result<bool, u32> {
    let mut all = true;
    let mut any = false;
    let mut error = ERROR_INVALID_DATA.0;
    for table in [Table::Tcp4, Table::Tcp6, Table::Udp4, Table::Udp6] {
        match read(table) {
            Ok(complete) => {
                all &= complete;
                any = true;
            }
            Err(code) => {
                all = false;
                error = code;
            }
        }
    }
    if any { Ok(all) } else { Err(error) }
}

fn owner(row: &Row, keys: &HashMap<u32, ProcessKey>) -> Option<ProcessKey> {
    keys.get(&row.pid).copied().filter(|key| {
        key.pid != 0 && (row.created == 0 || key.created == 0 || key.created <= row.created)
    })
}

/// 每個已核對身分的程序在聽的連接埠（排序、不重複）。
pub fn by_process(rows: &[Row], keys: &HashMap<u32, ProcessKey>) -> HashMap<ProcessKey, Vec<u16>> {
    let mut out: HashMap<ProcessKey, Vec<u16>> = HashMap::new();
    for row in rows {
        if let Some(key) = owner(row, keys) {
            out.entry(key).or_default().push(row.local_port);
        }
    }
    for ports in out.values_mut() {
        ports.sort_unstable();
        ports.dedup();
    }
    out
}

pub fn state_text(state: u32) -> &'static str {
    match state {
        1 => tm_core::t!(win::ports::closed),
        2 => tm_core::t!(win::ports::listen),
        3 => tm_core::t!(win::ports::syn_sent),
        4 => tm_core::t!(win::ports::syn_received),
        5 => tm_core::t!(win::ports::established),
        6 => tm_core::t!(win::ports::fin_wait_1),
        7 => tm_core::t!(win::ports::fin_wait_2),
        8 => tm_core::t!(win::ports::close_wait),
        9 => tm_core::t!(win::ports::closing),
        10 => tm_core::t!(win::ports::last_ack),
        11 => tm_core::t!(win::ports::time_wait),
        12 => tm_core::t!(win::ports::delete),
        _ => "",
    }
}

pub fn connections() -> ConnectionSample {
    let mut processes = ProcessList::default();
    let before_ok = processes.refresh();
    let before = processes.identities();
    let mut list = Vec::new();
    let tables = read_rows(false, &mut Vec::new(), &mut list);
    if let Err(code) = tables {
        return ConnectionSample {
            items: Vec::new(),
            complete: false,
            table_error: Some(code),
        };
    }
    let after_ok = processes.refresh();
    let keys = stable_keys(&before, &processes.identities());
    ConnectionSample {
        items: list.iter().map(|r| connection(r, &keys)).collect(),
        // 單列的擁有者不明（已結束、PID 換人）不算查詢失敗。
        complete: tables == Ok(true) && before_ok && after_ok,
        table_error: None,
    }
}

/// 擁有者已結束或身分對不上時列照留、PID 照給，但不歸給任何程式。
fn connection(r: &Row, keys: &HashMap<u32, ProcessKey>) -> Connection {
    Connection {
        protocol: match (r.udp, r.local.is_ipv6()) {
            (false, false) => "TCP",
            (false, true) => "TCPv6",
            (true, false) => "UDP",
            (true, true) => "UDPv6",
        }
        .into(),
        local_address: r.local.to_string().into(),
        local_port: r.local_port,
        remote: r.remote.map(|(ip, port)| (ip.to_string().into(), port)),
        state: state_text(r.state).into(),
        pid: r.pid,
        process_key: owner(r, keys),
        container: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reused_pid_is_never_used_for_an_older_socket() {
        let key = ProcessKey {
            pid: 77,
            created: 200,
        };
        let keys = HashMap::from([(77, key)]);
        let mut row = Row {
            udp: true,
            local: IpAddr::V4(Ipv4Addr::LOCALHOST),
            local_port: 80,
            remote: None,
            state: 0,
            pid: 77,
            created: 100,
        };
        assert_eq!(connection(&row, &keys).process_key, None);
        assert!(by_process(&[row], &keys).is_empty());
        row.created = 200;
        assert_eq!(connection(&row, &keys).process_key, Some(key));
        row.created = 0;
        assert_eq!(connection(&row, &keys).process_key, Some(key));
    }

    fn parse_pid(table: Table, words: &[u32], out: &mut Vec<Row>) {
        let bytes: Vec<_> = words.iter().flat_map(|w| w.to_ne_bytes()).collect();
        decode(table, false, &bytes, out);
    }

    #[test]
    fn module_row_reads_aligned_timestamp() {
        let mut words = vec![
            0;
            (std::mem::offset_of!(MIB_TCPTABLE_OWNER_MODULE, table)
                + size_of::<MIB_TCPROW_OWNER_MODULE>())
                / 4
        ];
        words[0] = 1;
        words[(std::mem::offset_of!(MIB_TCPTABLE_OWNER_MODULE, table)
            + std::mem::offset_of!(MIB_TCPROW_OWNER_MODULE, liCreateTimestamp))
            / 4] = 1234;
        let mut out = Vec::new();
        let bytes: Vec<_> = words.iter().flat_map(|w: &u32| w.to_ne_bytes()).collect();
        assert!(decode(Table::Tcp4, true, &bytes, &mut out));
        assert_eq!(out[0].created, 1234);
    }

    #[test]
    fn parses_each_layout() {
        let localhost = u32::from_ne_bytes([127, 0, 0, 1]);
        let port = |p: u16| u32::from(p.to_be());
        let mut out = Vec::new();
        parse_pid(
            Table::Tcp4,
            &[1, 2, localhost, port(8009), 0, 0, 77],
            &mut out,
        );
        let mut six = vec![1];
        six.extend([0, 0, 0, u32::from_ne_bytes([0, 0, 0, 1]), 0, port(80)]);
        six.extend([0, 0, 0, 0, 0, 0, 2, 88]);
        parse_pid(Table::Tcp6, &six, &mut out);
        parse_pid(Table::Udp4, &[1, localhost, port(53), 77], &mut out);
        parse_pid(Table::Udp6, &[1, 0, 0, 0, 0, 0, port(53), 77], &mut out);
        assert_eq!(out.len(), 4);
        assert_eq!(
            (out[0].local.to_string().as_str(), out[0].local_port),
            ("127.0.0.1", 8009)
        );
        assert_eq!(out[0].remote, None);
        assert_eq!((out[1].local.to_string().as_str(), out[1].pid), ("::1", 88));
        assert!(out[2].udp && out[3].udp);
        let key = ProcessKey {
            pid: 77,
            created: 3,
        };
        let keys = HashMap::from([(77, key)]);
        assert_eq!(by_process(&out, &keys)[&key], [53, 8009]);
        assert!(by_process(&out, &HashMap::new()).is_empty());
        // 列數比緩衝多：只讀得到的部分。
        parse_pid(Table::Udp4, &[9, 1, 2], &mut out);
        assert_eq!(out.len(), 4);
    }
    #[test]
    fn one_failed_table_leaves_a_partial_result() {
        let mut read = 0;
        assert_eq!(
            all_tables(|table| {
                read += 1;
                if matches!(table, Table::Tcp6) {
                    Err(5)
                } else {
                    Ok(true)
                }
            }),
            Ok(false)
        );
        assert_eq!(all_tables(|_| Err(5)), Err(5));
        assert_eq!(read, 4);
    }
}
