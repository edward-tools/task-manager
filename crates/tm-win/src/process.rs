//! 固定程序屬性在背景讀取，結果以 PID 與建立時間識別。

use std::sync::Arc;

use tm_core::*;
use windows::Win32::System::Threading::{
    PROCESS_NAME_NATIVE, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::classify;
use crate::icons;
use crate::nt::{self, ProcessList};
use crate::query;
use crate::sys::{Handle, open_process};

pub struct Properties {
    pub info: ProcessInfo,
    /// 一般權限打不開（要系統管理員）。
    pub denied: bool,
    pub handle: Option<Handle>,
    pub icon: icons::Source,
    pub sid: Option<String>,
    pub remote: bool,
}

pub fn initial(raw: &nt::Raw, image: String, extension_ok: bool) -> ProcessInfo {
    ProcessInfo {
        kind: ProcessKind::Normal,
        name: classify::display_name(&image, None).into(),
        image: image.into(),
        category: Category::Background,
        parent_pid: (raw.parent_pid != 0).then_some(raw.parent_pid),
        publisher: Reading::Loading,
        signature: Reading::Loading,
        description: Reading::Loading,
        path: Reading::Loading,
        command_line: Reading::Loading,
        user: Reading::Loading,
        architecture: Reading::Loading,
        role: None,
        traits: Traits {
            session_id: Reading::Value(raw.session),
            job_object_id: crate::track::reading(
                raw.extension
                    .filter(|_| extension_ok)
                    .map(|e| e.job_object_id),
            ),
            package_name: Reading::Loading,
            os_context: Reading::Loading,
            platform: Reading::Loading,
            elevated: Reading::Loading,
            uac_virtualization: Reading::Loading,
            data_execution_prevention: Reading::Loading,
            stack_protection: Reading::Loading,
            control_flow_guard: Reading::Loading,
            dpi_awareness: Reading::Loading,
            isolation: Reading::Loading,
            ..Traits::default()
        },
        icon: Reading::Unsupported,
    }
}

pub fn properties(
    key: ProcessKey,
    info: Arc<ProcessInfo>,
    devices: &mut query::Devices,
) -> Properties {
    let opened = open_process(PROCESS_QUERY_LIMITED_INFORMATION, key.pid);
    let denied = opened.as_ref().err().is_some_and(|error| {
        error.code() == windows::Win32::Foundation::ERROR_ACCESS_DENIED.to_hresult()
    });
    let (handle, path) = query::checked_path(
        opened,
        key,
        |handle| query::creation_time(handle.0),
        |handle| {
            query::image_path(handle.0, PROCESS_NAME_WIN32)
                .or_else(|| query::image_path(handle.0, PROCESS_NAME_NATIVE))
        },
        || {
            // 清單緩衝有 1 MB 多，只有打不開的程序用得到：用完就放掉，不讓每個背景執行緒一直留一份。
            let mut processes = ProcessList::default();
            if !processes.contains(key) {
                return None;
            }
            let path = nt::image_path_by_pid(key.pid)?;
            processes.contains(key).then_some(path)
        },
    );
    let mut info = Arc::unwrap_or_clone(info);
    // 先全部回到「拿不到」，下面讀到什麼填什麼。
    let why = || match denied {
        true => Reading::NeedsAdmin,
        false => Reading::Unsupported,
    };
    info.command_line = why();
    info.user = why();
    info.architecture = why();
    info.traits.package_name = why();
    info.traits.platform = why();
    info.traits.elevated = match denied {
        true => Reading::NeedsAdmin,
        false => Reading::Unsupported,
    };
    info.traits.uac_virtualization = why();
    info.traits.data_execution_prevention = why();
    info.traits.stack_protection = why();
    info.traits.control_flow_guard = why();
    info.traits.dpi_awareness = why();
    info.traits.isolation = why();
    info.path = path.map(|path| {
        if path.starts_with(r"\Device\") || path.starts_with(r"\??\") {
            devices
                .to_drive(&path)
                .or_else(|| {
                    *devices = query::Devices::load();
                    devices.to_drive(&path)
                })
                .unwrap_or_else(|| path.to_string())
                .into()
        } else {
            path
        }
    });
    let mut sid = None;
    if let Some(handle) = &handle {
        info.command_line = crate::track::reading(nt::command_line(handle.0).map(Text::from));
        let token = query::token(handle.0);
        // 帳戶名稱另外查，查到之前留空（不先顯示 SID）。
        info.user = match &token.sid {
            Reading::Value(_) => Reading::Loading,
            other => other.as_ref().map(|s| Text::from(s.as_str())),
        };
        sid = match token.sid {
            Reading::Value(sid) => Some(sid),
            _ => None,
        };
        info.traits.elevated = token.elevated;
        info.traits.uac_virtualization = token.virtualization.map(Text::from);
        // Silo 沒有公開做法可以分辨，只認 AppContainer。
        info.traits.isolation = token
            .app_container
            .map(|a| Text::from(if a { "AppContainer" } else { "" }));
        let (machine, platform) = query::machine(handle.0);
        info.architecture = machine;
        let is_32_bit = platform.get().map(|p| **p == *tm_core::i18n::code::BITS32);
        info.traits.platform = platform;
        info.traits.package_name = query::package_name(handle.0);
        info.traits.dpi_awareness = query::dpi_awareness(handle.0);
        let mitigations = query::mitigations(key, is_32_bit);
        info.traits.data_execution_prevention = mitigations.dep;
        info.traits.stack_protection = mitigations.stack_protection;
        info.traits.control_flow_guard = mitigations.control_flow_guard;
    }
    // 有路徑的，描述與發行者等檔案資訊讀到再填。
    let pending = info.path.get().is_some();
    let file = |current: Reading<Text>| match pending {
        true => current,
        false => Reading::Unsupported,
    };
    info.publisher = file(info.publisher);
    info.description = file(info.description);
    info.traits.os_context = file(info.traits.os_context);
    let icon = icons::Source {
        path: info.path.get().map(ToString::to_string),
        package: info
            .traits
            .package_name
            .get()
            .filter(|p| !p.is_empty())
            .map(|p| icons::Package::FullName(p.to_string())),
    };
    let remote = icon.path.as_deref().is_some_and(|p| {
        devices.refresh_drive(p);
        devices.remote(p)
    });
    Properties {
        info,
        denied,
        handle,
        icon,
        sid,
        remote,
    }
}

pub fn system_row(kind: ProcessKind, raw: Option<&nt::Raw>, cpu: Reading<f32>) -> Process {
    let (pid, name) = match kind {
        ProcessKind::SystemIdle => (0, tm_core::t!(win::names::idle)),
        ProcessKind::SystemInterrupts => (u32::MAX, tm_core::t!(win::names::interrupts)),
        ProcessKind::ShortLived => (u32::MAX - 1, tm_core::t!(win::names::short_lived)),
        ProcessKind::Normal => unreachable!(),
    };
    Process {
        key: ProcessKey {
            pid,
            created: raw.map_or(0, |r| r.created),
        },
        info: Arc::new(ProcessInfo {
            kind,
            name: name.into(),
            image: name.into(),
            category: Category::Windows,
            parent_pid: None,
            publisher: Reading::Unsupported,
            signature: Reading::Unsupported,
            description: Reading::Unsupported,
            path: Reading::Unsupported,
            command_line: Reading::Unsupported,
            user: Reading::Unsupported,
            architecture: Reading::Unsupported,
            role: None,
            traits: Traits::default(),
            icon: Reading::Unsupported,
        }),
        status: Status::Running,
        efficiency: false,
        cpu,
        cpu_seconds: crate::track::reading(raw.map(|r| r.cpu_time / 10_000_000)),
        memory: Reading::Unsupported,
        working_set: Reading::Unsupported,
        commit: Reading::Unsupported,
        disk: Reading::Unsupported,
        network: Reading::Unsupported,
        gpu: Reading::Unsupported,
        gpu_engine: Reading::Unsupported,
        gpu_engines: Arc::from([]),
        npu: Reading::Unsupported,
        npu_engine: Reading::Unsupported,
        power: Reading::Unsupported,
        power_trend: Reading::Unsupported,
        power_trend_score: 0.0,
        threads: crate::track::reading(raw.map(|r| r.threads)),
        handles: Reading::Unsupported,
        ports: Arc::from([]),
        counters: Counters::default(),
        windows: Arc::from([]),
        services: Arc::from([]),
    }
}
