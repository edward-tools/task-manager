//! 讀電池：Windows 的電源狀態加上每顆電池的驅動程式查詢。全部只讀。

use std::time::{Duration, Instant};

use tm_core::battery::{BatterySample, Pack, Status, summarize};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces,
    SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Power::{
    BATTERY_CAPACITY_RELATIVE, BATTERY_INFORMATION, BATTERY_QUERY_INFORMATION, BATTERY_STATUS,
    BATTERY_WAIT_STATUS, BatteryInformation, GUID_DEVICE_BATTERY, GetSystemPowerStatus,
    IOCTL_BATTERY_QUERY_INFORMATION, IOCTL_BATTERY_QUERY_STATUS, IOCTL_BATTERY_QUERY_TAG,
    SYSTEM_POWER_STATUS,
};
use windows::core::PCWSTR;

use crate::sys::Handle;

/// 多久重讀一次。
const EVERY: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Battery {
    last: Option<(Instant, Option<BatterySample>)>,
}

impl Battery {
    pub fn sample(&mut self) -> Option<BatterySample> {
        match &self.last {
            Some((at, found)) if at.elapsed() < EVERY => found.clone(),
            _ => {
                let found = read();
                self.last = Some((Instant::now(), found.clone()));
                found
            }
        }
    }
}

fn read() -> Option<BatterySample> {
    let mut power = SYSTEM_POWER_STATUS::default();
    // SAFETY: 輸出有效。
    unsafe { GetSystemPowerStatus(&mut power) }.ok()?;
    let status = Status {
        flag: power.BatteryFlag,
        ac_line: power.ACLineStatus,
        percent: power.BatteryLifePercent,
        life_seconds: power.BatteryLifeTime,
    };
    // 沒有系統電池就不必列舉。
    if status.flag != 255 && status.flag & 128 != 0 {
        return None;
    }
    summarize(status, &packs())
}

/// 每一顆電池；打不開或查不到的那顆不算。
fn packs() -> Vec<Pack> {
    let mut found = Vec::new();
    // SAFETY: 清單用完就放掉；緩衝長度照實給。
    unsafe {
        let Ok(list) = SetupDiGetClassDevsW(
            Some(&GUID_DEVICE_BATTERY),
            None,
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        ) else {
            return found;
        };
        for index in 0..8 {
            let mut interface = SP_DEVICE_INTERFACE_DATA {
                cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInterfaces(list, None, &GUID_DEVICE_BATTERY, index, &mut interface)
                .is_err()
            {
                break;
            }
            // u64：對齊 SP_DEVICE_INTERFACE_DETAIL_DATA_W。
            let mut buffer = [0u64; 128];
            let detail = buffer
                .as_mut_ptr()
                .cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(
                list,
                &interface,
                Some(detail),
                size_of_val(&buffer) as u32,
                None,
                None,
            )
            .is_err()
            {
                continue;
            }
            let path = PCWSTR((&raw const (*detail).DevicePath).cast());
            found.extend(pack(path));
        }
        let _ = SetupDiDestroyDeviceInfoList(list);
    }
    found
}

/// # Safety
/// `path` 是結尾有零的字串。
unsafe fn pack(path: PCWSTR) -> Option<Pack> {
    // SAFETY: 呼叫端保證路徑；每個查詢的緩衝大小就是型別大小。
    unsafe {
        let device = Handle(
            CreateFileW(
                path,
                (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
            .ok()?,
        );
        let wait = 0u32;
        let tag: u32 = ask(&device, IOCTL_BATTERY_QUERY_TAG, &wait)?;
        (tag != 0).then_some(())?;
        let query = BATTERY_QUERY_INFORMATION {
            BatteryTag: tag,
            InformationLevel: BatteryInformation,
            AtRate: 0,
        };
        let about: BATTERY_INFORMATION = ask(&device, IOCTL_BATTERY_QUERY_INFORMATION, &query)?;
        let query = BATTERY_WAIT_STATUS {
            BatteryTag: tag,
            ..Default::default()
        };
        let now: BATTERY_STATUS = ask(&device, IOCTL_BATTERY_QUERY_STATUS, &query)?;
        Some(Pack {
            relative: about.Capabilities & BATTERY_CAPACITY_RELATIVE != 0,
            designed: about.DesignedCapacity,
            full: about.FullChargedCapacity,
            cycles: about.CycleCount,
            now: now.Capacity,
            rate: now.Rate,
        })
    }
}

/// # Safety
/// `In`、`Out` 是 `code` 要的型別。
unsafe fn ask<In, Out: Default>(device: &Handle, code: u32, input: &In) -> Option<Out> {
    let mut output = Out::default();
    let mut used = 0;
    // SAFETY: 呼叫端保證型別；大小照型別。
    unsafe {
        DeviceIoControl(
            device.0,
            code,
            Some((input as *const In).cast()),
            size_of::<In>() as u32,
            Some((&raw mut output).cast()),
            size_of::<Out>() as u32,
            Some(&mut used),
            None,
        )
    }
    .ok()?;
    (used as usize == size_of::<Out>()).then_some(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 這台有沒有電池照 Windows 說的；讀取本身不能出錯。
    #[test]
    fn reading_matches_the_power_status() {
        let mut power = SYSTEM_POWER_STATUS::default();
        // SAFETY: 輸出有效。
        unsafe { GetSystemPowerStatus(&mut power) }.unwrap();
        let found = Battery::default().sample();
        println!(
            "旗標 {}，電池 {}，{found:?}",
            power.BatteryFlag,
            packs().len()
        );
        if power.BatteryFlag & 128 != 0 && power.BatteryFlag != 255 {
            assert_eq!(found, None);
        }
    }
}
