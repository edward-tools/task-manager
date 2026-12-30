//! 對單一程序的動作。一律先開控制代碼，在**同一個控制代碼**上核對建立時間，再動手。
//! 控制代碼開著的期間 PID 不會被重用。

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::c_void;
use std::sync::{Mutex, PoisonError};

use tm_core::action::*;
use tm_core::i18n;
use tm_core::{Priority, ProcessKey};
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use windows::core::PWSTR;

use crate::nt::{self, ProcessList};
use crate::query;
pub use crate::sys::Handle;
use crate::sys::open_process;

pub type Result<T> = std::result::Result<T, ActionError>;

const SYNCHRONIZE: PROCESS_ACCESS_RIGHTS = PROCESS_ACCESS_RIGHTS(0x0010_0000);

/// `what` 是做什麼失敗（語言檔的字），組訊息時兩種語言各叫一次。
pub fn failed(what: fn() -> &'static str, error: &windows::core::Error) -> ActionError {
    ActionError::failed(|| {
        tm_core::t!(win::proc::failed(
            what(),
            error.message().trim(),
            error.code().0 as u32
        ))
    })
}

pub fn is_code(error: &windows::core::Error, code: WIN32_ERROR) -> bool {
    error.code() == code.to_hresult()
}

/// 自己這個程序有沒有提權。
pub fn self_elevated() -> bool {
    let mut token = HANDLE::default();
    // SAFETY: 虛擬控制代碼不用關；開到的權杖交給 Handle 關。
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.is_err() {
        return false;
    }
    let token = Handle(token);
    query::token_elevated(token.0).unwrap_or(false)
}

/// 被擋下時：已經提權就是系統不讓做，否則提權再試。
fn blocked() -> ActionError {
    if self_elevated() {
        ActionError::Denied
    } else {
        ActionError::NeedsAdmin
    }
}

fn protected(handle: HANDLE) -> bool {
    let mut info = PROCESS_PROTECTION_LEVEL_INFORMATION::default();
    // SAFETY: 大小相符。
    unsafe {
        GetProcessInformation(
            handle,
            ProcessProtectionLevelInfo,
            (&mut info as *mut PROCESS_PROTECTION_LEVEL_INFORMATION).cast::<c_void>(),
            size_of::<PROCESS_PROTECTION_LEVEL_INFORMATION>() as u32,
        )
    }
    .is_ok()
        && info.ProtectionLevel != PROTECTION_LEVEL_NONE
}

fn exited(handle: HANDLE) -> bool {
    // SAFETY: 只等 0 毫秒。
    unsafe { WaitForSingleObject(handle, 0) == WAIT_OBJECT_0 }
}

/// 正在結束中：結束代碼已經定了、控制代碼還沒亮起來。這時對它動手 Windows 會回
/// 「拒絕存取」，但它是快沒了，不是權限不夠。
fn exiting(handle: HANDLE) -> bool {
    let mut code = 0;
    // SAFETY: 只讀結束代碼。
    unsafe { GetExitCodeProcess(handle, &mut code) }.is_ok() && code != STILL_ACTIVE.0 as u32
}

/// 清單裡還有沒有這個程序（打不開時用）。
fn missing(key: ProcessKey) -> Option<ActionError> {
    let mut list = ProcessList::default();
    if !list.refresh() {
        return None;
    }
    match list.raw.iter().find(|r| r.pid == key.pid) {
        None => Some(ActionError::Gone),
        Some(r) if r.key() != key => Some(ActionError::Replaced),
        Some(_) => None,
    }
}

fn identity(handle: HANDLE, key: ProcessKey) -> Result<()> {
    match query::creation_time(handle) {
        Some(created) if created == key.created => Ok(()),
        Some(_) => Err(ActionError::Replaced),
        None => Err(ActionError::failed(|| {
            tm_core::t!(win::proc::no_created_time).to_owned()
        })),
    }
}

/// 開程序並核對身分。`access` 之外一定帶查詢與等候權限。
pub fn open_checked(key: ProcessKey, access: PROCESS_ACCESS_RIGHTS) -> Result<Handle> {
    // 閒置、System、系統插斷。
    if key.pid == 0 || key.pid == 4 || key.pid == u32::MAX {
        return Err(ActionError::Denied);
    }
    let wanted = access | PROCESS_QUERY_LIMITED_INFORMATION;
    match open_process(wanted | SYNCHRONIZE, key.pid).or_else(|e| {
        if is_code(&e, ERROR_ACCESS_DENIED) {
            open_process(wanted, key.pid)
        } else {
            Err(e)
        }
    }) {
        Ok(handle) => {
            identity(handle.0, key)?;
            if exited(handle.0) {
                return Err(ActionError::Gone);
            }
            Ok(handle)
        }
        Err(error) if is_code(&error, ERROR_INVALID_PARAMETER) => Err(ActionError::Gone),
        Err(error) if is_code(&error, ERROR_ACCESS_DENIED) => {
            match open_process(PROCESS_QUERY_LIMITED_INFORMATION, key.pid) {
                Ok(handle) => {
                    identity(handle.0, key)?;
                    if protected(handle.0) {
                        Err(ActionError::Denied)
                    } else {
                        Err(blocked())
                    }
                }
                Err(_) => Err(missing(key).unwrap_or_else(blocked)),
            }
        }
        Err(error) => Err(failed(|| tm_core::t!(win::proc::open_failed), &error)),
    }
}

/// 控制代碼已經開好、身分核對過，之後的呼叫失敗。
fn refused(
    handle: HANDLE,
    what: fn() -> &'static str,
    error: &windows::core::Error,
) -> ActionError {
    if exited(handle) || exiting(handle) {
        ActionError::Gone
    } else if is_code(error, ERROR_ACCESS_DENIED) {
        if protected(handle) {
            ActionError::Denied
        } else {
            blocked()
        }
    } else {
        failed(what, error)
    }
}

fn terminate(handle: &Handle) -> Result<()> {
    // SAFETY: 身分核對過的控制代碼。
    if let Err(error) = unsafe { TerminateProcess(handle.0, 1) } {
        return Err(refused(
            handle.0,
            || tm_core::t!(win::proc::end_failed),
            &error,
        ));
    }
    // SAFETY: 有 SYNCHRONIZE 時等它真的結束；沒有就直接失敗回來。
    match unsafe { WaitForSingleObject(handle.0, 3000) } {
        WAIT_TIMEOUT => Err(ActionError::failed(|| {
            tm_core::t!(win::proc::still_running).to_owned()
        })),
        _ => Ok(()),
    }
}

pub fn end(key: ProcessKey) -> Result<Done> {
    let handle = open_checked(key, PROCESS_TERMINATE)?;
    terminate(&handle)?;
    Ok(Done::Ok)
}

/// `root` 和它的子孫，根在最前面、依層次。父 PID 會重用：子程序的建立時間不可以早於父程序。
pub fn descendants(list: &[(ProcessKey, u32)], root: ProcessKey) -> Vec<(ProcessKey, u32)> {
    let mut children: HashMap<u32, Vec<ProcessKey>> = HashMap::new();
    for &(key, parent) in list {
        if key.pid != 0 && parent != 0 {
            children.entry(parent).or_default().push(key);
        }
    }
    let mut out = Vec::new();
    if !list.iter().any(|(k, _)| *k == root) {
        return out;
    }
    let mut seen = HashSet::from([root.pid]);
    let mut queue = VecDeque::from([(root, 0u32)]);
    while let Some((parent, depth)) = queue.pop_front() {
        out.push((parent, depth));
        for &child in children.get(&parent.pid).into_iter().flatten() {
            if child.created >= parent.created && seen.insert(child.pid) {
                queue.push_back((child, depth + 1));
            }
        }
    }
    out
}

fn links(list: &ProcessList) -> Vec<(ProcessKey, u32)> {
    list.raw.iter().map(|r| (r.key(), r.parent_pid)).collect()
}

/// 「結束處理程序樹狀目錄」前列給使用者看的清單。
pub fn tree(key: ProcessKey) -> Result<Vec<TreeMember>> {
    let mut list = ProcessList::default();
    if !list.refresh() {
        return Err(ActionError::failed(|| {
            tm_core::t!(win::proc::list_failed).to_owned()
        }));
    }
    let found = descendants(&links(&list), key);
    if found.is_empty() {
        return Err(missing(key).unwrap_or(ActionError::Gone));
    }
    let bytes = list.bytes();
    Ok(found
        .into_iter()
        .map(|(key, depth)| TreeMember {
            key,
            depth,
            name: list
                .raw
                .iter()
                .find(|r| r.key() == key)
                .map(|r| r.name(bytes))
                .unwrap_or_default(),
        })
        .collect())
}

/// 結束整棵樹的結果：結束了幾個、哪些沒成功。
#[derive(Debug)]
pub struct TreeResult {
    pub ended: u32,
    pub failed: Vec<(TreeMember, ActionError)>,
}

/// 先把看得到的成員全部開好（PID 就不會換人），再由根往下結束；
/// 之後再掃一次，收掉結束過程中新生出來的子程序。
pub fn end_tree(key: ProcessKey) -> Result<TreeResult> {
    // 根身分不對就什麼都不做。控制代碼握到整個動作結束，根的編號就不會換人。
    let _root = open_checked(key, PROCESS_ACCESS_RIGHTS(0))?;
    Ok(walk_tree(
        key,
        std::process::id(),
        || {
            let mut list = ProcessList::default();
            if !list.refresh() {
                return None;
            }
            let bytes = list.bytes();
            Some(
                list.raw
                    .iter()
                    .map(|r| (r.key(), r.parent_pid, r.name(bytes)))
                    .collect(),
            )
        },
        |member| open_checked(member, PROCESS_TERMINATE),
        terminate,
    ))
}

/// [`end_tree`] 的本體；列程序、開控制代碼、結束由呼叫端給，才能測「PID 換人」。
fn walk_tree<H>(
    key: ProcessKey,
    me: u32,
    mut scan: impl FnMut() -> Option<Vec<(ProcessKey, u32, String)>>,
    mut open: impl FnMut(ProcessKey) -> Result<H>,
    mut end: impl FnMut(&H) -> Result<()>,
) -> TreeResult {
    let mut held: HashMap<ProcessKey, Option<H>> = HashMap::new();
    let mut result = TreeResult {
        ended: 0,
        failed: Vec::new(),
    };
    let mut roots = vec![key];
    let mut last = Vec::new();
    for _round in 0..3 {
        let Some(list) = scan() else {
            break;
        };
        let mut now: Vec<(ProcessKey, u32)> = list.iter().map(|r| (r.0, r.1)).collect();
        // 已經結束的父程序不在清單裡了，用手上握著的身分補回去找它的子程序。
        for root in &roots {
            if !now.iter().any(|(k, _)| k == root) {
                now.push((*root, 0));
            }
        }
        let mut fresh: Vec<(TreeMember, Result<H>)> = Vec::new();
        for root in &roots {
            for (member, depth) in descendants(&now, *root) {
                if held.contains_key(&member) || fresh.iter().any(|(m, _)| m.key == member) {
                    continue;
                }
                let name = list
                    .iter()
                    .find(|r| r.0 == member)
                    .map(|r| r.2.clone())
                    .unwrap_or_default();
                let opened = open(member);
                fresh.push((
                    TreeMember {
                        key: member,
                        name,
                        depth,
                    },
                    opened,
                ));
            }
        }
        if fresh.is_empty() {
            break;
        }
        // 自己最後才結束，不然後面的沒人做。
        fresh.sort_by_key(|(m, _)| m.key.pid == me);
        for (member, opened) in fresh {
            last.push(member.key);
            match opened.and_then(|handle| {
                let outcome = end(&handle);
                held.insert(member.key, Some(handle));
                outcome
            }) {
                Ok(()) => result.ended += 1,
                // 本來就要它結束。
                Err(ActionError::Gone) => {}
                Err(error) => {
                    held.entry(member.key).or_insert(None);
                    result.failed.push((member, error));
                }
            }
        }
        // 只有根和真的握著控制代碼的成員進下一輪：沒握著的，編號可能已經是別人的。
        roots = last
            .iter()
            .copied()
            .filter(|k| *k == key || matches!(held.get(k), Some(Some(_))))
            .collect();
    }
    result
}

fn class(priority: Priority) -> PROCESS_CREATION_FLAGS {
    match priority {
        Priority::Low => IDLE_PRIORITY_CLASS,
        Priority::BelowNormal => BELOW_NORMAL_PRIORITY_CLASS,
        Priority::Normal => NORMAL_PRIORITY_CLASS,
        Priority::AboveNormal => ABOVE_NORMAL_PRIORITY_CLASS,
        Priority::High => HIGH_PRIORITY_CLASS,
        Priority::Realtime => REALTIME_PRIORITY_CLASS,
    }
}

fn from_class(value: u32) -> Option<Priority> {
    [
        Priority::Low,
        Priority::BelowNormal,
        Priority::Normal,
        Priority::AboveNormal,
        Priority::High,
        Priority::Realtime,
    ]
    .into_iter()
    .find(|p| class(*p).0 == value)
}

fn read_priority(handle: HANDLE) -> Result<Priority> {
    // SAFETY: 只讀。
    let value = unsafe { GetPriorityClass(handle) };
    from_class(value).ok_or_else(|| {
        refused(
            handle,
            || tm_core::t!(win::proc::priority_unreadable),
            &windows::core::Error::from_thread(),
        )
    })
}

pub fn priority_of(key: ProcessKey) -> Result<Priority> {
    let handle = open_checked(key, PROCESS_ACCESS_RIGHTS(0))?;
    read_priority(handle.0)
}

fn write_priority(handle: HANDLE, priority: Priority) -> Result<()> {
    // SAFETY: 身分核對過的控制代碼。
    unsafe { SetPriorityClass(handle, class(priority)) }
        .map_err(|e| refused(handle, || tm_core::t!(win::proc::priority_failed), &e))
}

/// 開啟自己權杖裡的權限（管理員才有；沒有就沒事）。
pub fn enable_privilege(name: windows::core::PCWSTR) {
    let mut token = HANDLE::default();
    // SAFETY: 權杖交給 Handle 關。
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &mut token).is_err() {
            return;
        }
        let token = Handle(token);
        let mut set = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            ..Default::default()
        };
        if LookupPrivilegeValueW(None, name, &mut set.Privileges[0].Luid).is_ok() {
            set.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
            let _ = AdjustTokenPrivileges(token.0, false, Some(&set), 0, None, None);
        }
    }
}

fn eco(handle: HANDLE) -> bool {
    let mut state = PROCESS_POWER_THROTTLING_STATE {
        Version: 1,
        ..Default::default()
    };
    // SAFETY: 大小相符。
    unsafe {
        GetProcessInformation(
            handle,
            ProcessPowerThrottling,
            (&mut state as *mut PROCESS_POWER_THROTTLING_STATE).cast::<c_void>(),
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
    }
    .is_ok()
        && state.ControlMask & state.StateMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED != 0
}

/// 開＝要求 EcoQoS；關＝交還給系統決定。
fn set_eco(handle: HANDLE, on: bool) -> Result<()> {
    let mask = if on {
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED
    } else {
        0
    };
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: mask,
        StateMask: mask,
    };
    // SAFETY: 大小相符。
    unsafe {
        SetProcessInformation(
            handle,
            ProcessPowerThrottling,
            (&state as *const PROCESS_POWER_THROTTLING_STATE).cast::<c_void>(),
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
    }
    .map_err(|e| refused(handle, || tm_core::t!(win::proc::efficiency_failed), &e))
}

/// 回傳核心實際採用的優先順序。要即時卻只拿到高，就改回原本的並回報要提權。
pub fn set_priority(key: ProcessKey, priority: Priority) -> Result<Done> {
    let handle = open_checked(key, PROCESS_SET_INFORMATION)?;
    // 讀原值、寫、退回要一口氣做完：兩個要求交錯時，後面那個會把暫時的「高」當成原值退回去。
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let before = read_priority(handle.0)?;
    if priority == Priority::Realtime {
        enable_privilege(SE_INC_BASE_PRIORITY_NAME);
    }
    write_priority(handle.0, priority)?;
    let actual = read_priority(handle.0)?;
    if actual != priority {
        write_priority(handle.0, before)?;
        return Err(if self_elevated() {
            ActionError::failed(|| {
                tm_core::t!(win::proc::priority_clamped(
                    actual.label(),
                    priority.label()
                ))
            })
        } else {
            ActionError::NeedsAdmin
        });
    }
    // 調高優先順序就離開效率模式（內建也是）。
    if priority != Priority::Low && eco(handle.0) {
        set_eco(handle.0, false)?;
    }
    Ok(Done::Priority(actual))
}

/// 效率模式的兩步；抽出來才能測「第二步失敗要退回」。
pub trait Efficiency {
    fn priority(&mut self) -> Result<Priority>;
    fn set_priority(&mut self, priority: Priority) -> Result<()>;
    fn set_eco(&mut self, on: bool) -> Result<()>;
}

/// 開＝低優先＋EcoQoS；關＝拿掉 EcoQoS、優先順序改回 `restore`。一步失敗就退回另一步。
pub fn apply_efficiency(target: &mut dyn Efficiency, on: bool, restore: Priority) -> Result<()> {
    if on {
        let before = target.priority()?;
        target.set_priority(Priority::Low)?;
        target.set_eco(true).inspect_err(|_| {
            let _ = target.set_priority(before);
        })
    } else {
        target.set_eco(false)?;
        target.set_priority(restore).inspect_err(|_| {
            let _ = target.set_eco(true);
        })
    }
}

struct Live(Handle);

impl Efficiency for Live {
    fn priority(&mut self) -> Result<Priority> {
        read_priority(self.0.0)
    }
    fn set_priority(&mut self, priority: Priority) -> Result<()> {
        write_priority(self.0.0, priority)
    }
    fn set_eco(&mut self, on: bool) -> Result<()> {
        set_eco(self.0.0, on)
    }
}

pub fn set_efficiency(key: ProcessKey, on: bool, restore: Priority) -> Result<Done> {
    let mut target = Live(open_checked(key, PROCESS_SET_INFORMATION)?);
    apply_efficiency(&mut target, on, restore)?;
    Ok(Done::Ok)
}

/// EcoQoS 開著（不管優先順序）。
pub fn eco_on(key: ProcessKey) -> Result<bool> {
    let handle = open_checked(key, PROCESS_ACCESS_RIGHTS(0))?;
    Ok(eco(handle.0))
}

pub fn efficiency_on(key: ProcessKey) -> Result<bool> {
    let handle = open_checked(key, PROCESS_ACCESS_RIGHTS(0))?;
    Ok(eco(handle.0) && read_priority(handle.0)? == Priority::Low)
}

pub fn set_uac_virtualization(key: ProcessKey, on: bool) -> Result<Done> {
    let handle = open_checked(key, PROCESS_ACCESS_RIGHTS(0))?;
    let mut token = HANDLE::default();
    // SAFETY: 開到的權杖交給 Handle 關。
    unsafe { OpenProcessToken(handle.0, TOKEN_QUERY | TOKEN_ADJUST_DEFAULT, &mut token) }
        .map_err(|e| refused(handle.0, || tm_core::t!(win::proc::token_failed), &e))?;
    let token = Handle(token);
    // 讀回來的字照目前語言；這裡固定住，比到一半換語言才不會比錯。
    let _lang = i18n::pin_opt(Some(i18n::lang()));
    let now = query::token(handle.0).virtualization;
    if now.get() == Some(&tm_core::t!(win::query::not_allowed)) {
        return Err(ActionError::failed(|| {
            tm_core::t!(win::proc::uac_not_allowed).to_owned()
        }));
    }
    let value = u32::from(on);
    // SAFETY: 大小即 u32。
    unsafe {
        SetTokenInformation(
            token.0,
            TokenVirtualizationEnabled,
            (&value as *const u32).cast(),
            size_of::<u32>() as u32,
        )
    }
    .map_err(|e| refused(handle.0, || tm_core::t!(win::proc::uac_failed), &e))?;
    let expected = if on {
        tm_core::t!(win::query::enabled)
    } else {
        tm_core::t!(win::query::disabled)
    };
    if query::token(handle.0).virtualization.get() == Some(&expected) {
        Ok(Done::Ok)
    } else {
        Err(ActionError::failed(|| {
            tm_core::t!(win::proc::uac_unchanged).to_owned()
        }))
    }
}

/// 每個群組有幾個處理器。
pub fn group_sizes() -> Vec<u32> {
    // SAFETY: 只讀。
    unsafe {
        (0..GetActiveProcessorGroupCount())
            .map(|g| GetActiveProcessorCount(g))
            .collect()
    }
}

fn numa_nodes() -> HashMap<(u16, u8), u16> {
    let mut length = 0u32;
    // SAFETY: 第一次只問大小。
    let _ = unsafe { GetLogicalProcessorInformationEx(RelationNumaNode, None, &mut length) };
    let mut buffer = vec![0u64; (length as usize).div_ceil(8)];
    let mut out = HashMap::new();
    // SAFETY: 緩衝夠大且對齊 8。
    if unsafe {
        GetLogicalProcessorInformationEx(
            RelationNumaNode,
            Some(buffer.as_mut_ptr().cast()),
            &mut length,
        )
    }
    .is_err()
    {
        return out;
    }
    let mut at = 0usize;
    while at < length as usize {
        // SAFETY: 系統填的變長結構，Size 指到下一筆。
        let entry = unsafe {
            &*(buffer.as_ptr().cast::<u8>().add(at)
                as *const SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX)
        };
        // SAFETY: Relationship 是 NumaNode。
        let node = unsafe { &entry.Anonymous.NumaNode };
        let count = usize::from(node.GroupCount).max(1);
        // SAFETY: 群組遮罩陣列緊接著，長度是 GroupCount。
        let masks = unsafe {
            std::slice::from_raw_parts(
                std::ptr::addr_of!(node.Anonymous.GroupMask).cast::<GROUP_AFFINITY>(),
                count,
            )
        };
        for mask in masks {
            for bit in 0..64u8 {
                if mask.Mask >> bit & 1 == 1 {
                    out.insert((mask.Group, bit), node.NodeNumber as u16);
                }
            }
        }
        if entry.Size == 0 {
            break;
        }
        at += entry.Size as usize;
    }
    out
}

fn process_groups(handle: HANDLE) -> Result<Vec<u16>> {
    let mut groups = vec![0u16; 64];
    let mut count = groups.len() as u16;
    // SAFETY: 長度由 count 給。
    unsafe { GetProcessGroupAffinity(handle, &mut count, groups.as_mut_ptr()) }
        .ok()
        .map_err(|e| refused(handle, || tm_core::t!(win::proc::groups_unreadable), &e))?;
    groups.truncate(usize::from(count));
    Ok(groups)
}

fn mask_of(handle: HANDLE) -> Result<usize> {
    let (mut mask, mut system) = (0usize, 0usize);
    // SAFETY: 兩個都是輸出。
    unsafe { GetProcessAffinityMask(handle, &mut mask, &mut system) }
        .map_err(|e| refused(handle, || tm_core::t!(win::proc::affinity_unreadable), &e))?;
    Ok(mask)
}

pub fn affinity(key: ProcessKey) -> Result<AffinityInfo> {
    let handle = open_checked(key, PROCESS_ACCESS_RIGHTS(0))?;
    let groups = process_groups(handle.0)?;
    let mask = if groups.len() == 1 {
        mask_of(handle.0)? as u64
    } else {
        0
    };
    let nodes = numa_nodes();
    Ok(AffinityInfo {
        groups: group_sizes()
            .iter()
            .enumerate()
            .map(|(group, &count)| ProcessorGroup {
                group: group as u16,
                cpus: (0..count.min(64) as u8)
                    .map(|number| Cpu {
                        number,
                        node: nodes.get(&(group as u16, number)).copied().unwrap_or(0),
                    })
                    .collect(),
            })
            .collect(),
        current: Affinity {
            group: groups.first().copied().unwrap_or(0),
            mask,
        },
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum Plan {
    /// 程序本來就只在目標群組：直接設遮罩。
    Mask,
    /// 換群組：先把每個執行緒搬過去，再設遮罩。
    MoveThreads,
}

pub fn affinity_plan(sizes: &[u32], current: &[u16], target: Affinity) -> Result<Plan> {
    let Some(&count) = sizes.get(usize::from(target.group)) else {
        return Err(ActionError::failed(|| {
            tm_core::t!(win::proc::no_group).to_owned()
        }));
    };
    let all = u64::MAX >> (64 - count.clamp(1, 64));
    if target.mask == 0 {
        return Err(ActionError::failed(|| {
            tm_core::t!(win::proc::pick_processor).to_owned()
        }));
    }
    if target.mask & !all != 0 {
        return Err(ActionError::failed(|| {
            tm_core::t!(win::proc::bad_processor).to_owned()
        }));
    }
    Ok(if current == [target.group] {
        Plan::Mask
    } else {
        Plan::MoveThreads
    })
}

pub fn threads_of(pid: u32) -> Vec<u32> {
    let mut out = Vec::new();
    // SAFETY: 快照控制代碼交給 Handle 關。
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else {
            return out;
        };
        let snapshot = Handle(snapshot);
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut more = Thread32First(snapshot.0, &mut entry).is_ok();
        while more {
            if entry.th32OwnerProcessID == pid {
                out.push(entry.th32ThreadID);
            }
            more = Thread32Next(snapshot.0, &mut entry).is_ok();
        }
    }
    out
}

pub fn set_affinity(key: ProcessKey, target: Affinity) -> Result<Done> {
    let handle = open_checked(key, PROCESS_SET_INFORMATION)?;
    let plan = affinity_plan(&group_sizes(), &process_groups(handle.0)?, target)?;
    if plan == Plan::MoveThreads {
        let group = GROUP_AFFINITY {
            Mask: target.mask as usize,
            Group: target.group,
            ..Default::default()
        };
        for tid in threads_of(key.pid) {
            // SAFETY: 執行緒控制代碼交給 Handle 關。程序控制代碼開著，PID 不會換人。
            unsafe {
                let access = THREAD_SET_INFORMATION | THREAD_QUERY_INFORMATION;
                // 剛結束的執行緒略過。
                if let Ok(thread) = OpenThread(access, false, tid) {
                    let thread = Handle(thread);
                    if let Err(error) = SetThreadGroupAffinity(thread.0, &group, None).ok() {
                        return Err(refused(
                            handle.0,
                            || tm_core::t!(win::proc::group_failed),
                            &error,
                        ));
                    }
                }
            }
        }
    }
    // SAFETY: 身分核對過的控制代碼。
    unsafe { SetProcessAffinityMask(handle.0, target.mask as usize) }
        .map_err(|e| refused(handle.0, || tm_core::t!(win::proc::affinity_failed), &e))?;
    Ok(Done::Ok)
}

/// 執行檔路徑與命令列（重新啟動、開啟檔案位置用）。
pub fn image_and_command(key: ProcessKey) -> Result<(String, Option<String>)> {
    let handle = open_checked(key, PROCESS_ACCESS_RIGHTS(0))?;
    let path = query::image_path(handle.0, PROCESS_NAME_WIN32)
        .ok_or_else(|| ActionError::failed(|| tm_core::t!(win::proc::no_file_path).to_owned()))?;
    Ok((path.to_string(), nt::command_line(handle.0)))
}

/// 目標是不是提權的；讀不到當作是（需要提權才動得了它的視窗）。
pub fn target_elevated(key: ProcessKey) -> Result<bool> {
    let handle = open_checked(key, PROCESS_ACCESS_RIGHTS(0))?;
    Ok(query::token(handle.0)
        .elevated
        .get()
        .copied()
        .unwrap_or(true))
}

/// 傾印檔大小的估計。
pub fn dump_estimate(key: ProcessKey) -> u64 {
    let mut list = ProcessList::default();
    if !list.refresh() {
        return 1;
    }
    list.raw
        .iter()
        .find(|r| r.key() == key)
        .map_or(1, |r| r.commit.max(r.working_set) + (64 << 20))
}

/// 權杖裡的使用者 SID。
pub fn user_sid(process: &Handle) -> Option<String> {
    query::token(process.0).sid.get().cloned()
}

const ANY_SESSION: u32 = 0xFFFF_FFFE;

/// 從工作階段的程序清單查某個程序的使用者（打不開它的權杖時用；
/// 別的使用者的要系統管理員才查得到）。呼叫端要握著它的控制代碼，PID 才不會換人。
pub fn listed_user_sid(pid: u32) -> Option<String> {
    let mut level = 1u32;
    let mut list = PWSTR::null();
    let mut count = 0u32;
    // SAFETY: 層級 1 回 `WTS_PROCESS_INFO_EXW` 陣列，用 WTSFreeMemoryExW 釋放。
    unsafe {
        WTSEnumerateProcessesExW(None, &mut level, ANY_SESSION, &mut list, &mut count).ok()?;
        let found =
            std::slice::from_raw_parts(list.0.cast::<WTS_PROCESS_INFO_EXW>(), count as usize)
                .iter()
                .find(|p| p.ProcessId == pid && !p.pUserSid.0.is_null())
                .and_then(|p| query::sid_string(p.pUserSid));
        let _ = WTSFreeMemoryExW(WTSTypeProcessInfoLevel1, list.0.cast(), count);
        found
    }
}

/// 已經開好的控制代碼指的是哪個執行檔。
pub fn image_of(process: &Handle) -> Option<String> {
    query::image_path(process.0, PROCESS_NAME_WIN32).map(|path| path.to_string())
}

/// 每個打得開的程式的網路收送累計：（鑰匙, 收, 送），含本機迴路。
pub fn network_counters() -> Vec<(ProcessKey, u64, u64)> {
    let mut list = ProcessList::default();
    if !list.refresh() {
        return Vec::new();
    }
    list.raw
        .iter()
        .filter_map(|raw| {
            let key = raw.key();
            let handle = open_checked(key, PROCESS_ACCESS_RIGHTS(0)).ok()?;
            let [received, sent] =
                nt::query::<[u64; 2]>(handle.0, nt::PROCESS_NETWORK_IO_COUNTERS)?;
            Some((key, received, sent))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    fn key(pid: u32, created: u64) -> ProcessKey {
        ProcessKey { pid, created }
    }

    /// 沒握到控制代碼的成員，PID 可能已經換給別人：它的「子程序」不可以被結束。
    #[test]
    fn a_member_without_a_handle_is_not_followed_after_its_pid_is_reused() {
        let root = key(10, 100);
        let locked = key(11, 110);
        let stranger = key(11, 500);
        let strangers_child = key(12, 510);
        let mut rounds = vec![
            vec![(root, 1, String::new()), (locked, 10, String::new())],
            // 11 結束了，編號給了不相干的程式，它又開了子程序。
            vec![
                (stranger, 1, String::new()),
                (strangers_child, 11, String::new()),
            ],
        ]
        .into_iter();
        let ended = RefCell::new(Vec::new());
        walk_tree(
            root,
            999,
            || Some(rounds.next().unwrap_or_default()),
            |k| {
                if k == locked {
                    Err(ActionError::NeedsAdmin)
                } else {
                    Ok(k)
                }
            },
            |&k| {
                ended.borrow_mut().push(k);
                Ok(())
            },
        );
        assert_eq!(ended.into_inner(), [root]);
    }
}
