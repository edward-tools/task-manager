//! 執行檔本身的資訊：版本資訊、資訊清單裡的作業系統內容、簽章發行者。
//! 由背景檔案查詢呼叫。

use std::ffi::c_void;

use windows::Win32::Foundation::{FreeLibrary, HWND};
use windows::Win32::Security::Cryptography::{CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW};
use windows::Win32::Security::WinTrust::*;
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::LibraryLoader::{
    FindResourceW, LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE, LoadLibraryExW,
    LoadResource, LockResource, SizeofResource,
};
use windows::core::PCWSTR;

use crate::sys::{from_wide, wide};

#[derive(Debug, Default)]
pub struct FileInfo {
    pub description: Option<String>,
    pub company: Option<String>,
    /// 資訊清單宣告支援到哪一版；讀不到清單是 `None`。
    pub os_context: Option<&'static str>,
}

pub fn properties(path: &str) -> FileInfo {
    let mut info = version_info(path);
    info.os_context = os_context(path);
    info
}

pub fn version_info(path: &str) -> FileInfo {
    let mut out = FileInfo::default();
    let path = wide(path);
    // SAFETY: 路徑以 0 結尾；緩衝大小照系統回報；VerQueryValueW 的指標指在 data 裡。
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(path.as_ptr()), None);
        if size == 0 {
            return out;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(PCWSTR(path.as_ptr()), None, size, data.as_mut_ptr().cast()).is_err()
        {
            return out;
        }
        let query = |key: &str| -> Option<(*const u16, u32)> {
            let key = wide(key);
            let mut pointer = std::ptr::null_mut::<c_void>();
            let mut length = 0u32;
            VerQueryValueW(
                data.as_ptr().cast(),
                PCWSTR(key.as_ptr()),
                &mut pointer,
                &mut length,
            )
            .as_bool()
            .then_some((pointer as *const u16, length))
            .filter(|(p, l)| !p.is_null() && *l > 0)
        };
        let Some((translation, length)) = query(r"\VarFileInfo\Translation") else {
            return out;
        };
        if length < 4 {
            return out;
        }
        let language = std::slice::from_raw_parts(translation, 2);
        let text = |name: &str| {
            let key = format!(
                r"\StringFileInfo\{:04x}{:04x}\{name}",
                language[0], language[1]
            );
            query(&key)
                .map(|(p, l)| from_wide(std::slice::from_raw_parts(p, l as usize)))
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty())
        };
        out.description = text("FileDescription");
        out.company = text("CompanyName");
    }
    out
}

/// 資訊清單裡 `supportedOS` 的最高版本。
pub fn supported_os(manifest: &str) -> &'static str {
    let manifest = manifest.to_ascii_lowercase();
    [
        ("8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a", "Windows 10"),
        ("1f676c76-80e1-4239-95bb-83d0f6d0da78", "Windows 8.1"),
        ("4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38", "Windows 8"),
        ("35138b9a-5d96-4fbd-8e2d-a2440225f93a", "Windows 7"),
        ("e2011457-1546-43c5-a5fe-008deee3d3f0", "Windows Vista"),
    ]
    .iter()
    .find(|(id, _)| manifest.contains(id))
    .map_or("", |(_, name)| name)
}

/// 把執行檔當資料檔讀它的資訊清單資源（不執行裡面任何程式碼）。
fn os_context(path: &str) -> Option<&'static str> {
    let path = wide(path);
    // SAFETY: 只當資料檔載入；資源指標在 FreeLibrary 之前使用完。
    unsafe {
        let module = LoadLibraryExW(
            PCWSTR(path.as_ptr()),
            None,
            LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE,
        )
        .ok()?;
        // RT_MANIFEST = 24；CREATEPROCESS_MANIFEST_RESOURCE_ID = 1
        let resource = FindResourceW(
            Some(module),
            PCWSTR(std::ptr::without_provenance(1)),
            PCWSTR(std::ptr::without_provenance(24)),
        );
        let found = if resource.is_invalid() {
            Some("")
        } else {
            LoadResource(Some(module), resource).ok().map(|loaded| {
                let data = LockResource(loaded) as *const u8;
                let size = SizeofResource(Some(module), resource) as usize;
                if data.is_null() {
                    ""
                } else {
                    let bytes = std::slice::from_raw_parts(data, size.min(1 << 20));
                    supported_os(&String::from_utf8_lossy(bytes))
                }
            })
        };
        let _ = FreeLibrary(module);
        found
    }
}

/// 通過驗證的內嵌簽章的簽署者名稱。只用本機快取，不連網路。
pub fn signer(path: &str) -> Option<String> {
    let path = wide(path);
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path.as_ptr()),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: 結構在整個呼叫期間有效；最後一定用 STATEACTION_CLOSE 釋放。
    unsafe {
        let status = WinVerifyTrust(
            HWND::default(),
            &mut action,
            (&mut data as *mut WINTRUST_DATA).cast(),
        );
        let mut name = None;
        if status == 0 {
            let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
            if !provider.is_null() {
                let signer = WTHelperGetProvSignerFromChain(provider, 0, false, 0);
                if !signer.is_null() && (*signer).csCertChain > 0 {
                    let certificate = (*(*signer).pasCertChain).pCert;
                    let mut buffer = [0u16; 256];
                    let length = CertGetNameStringW(
                        certificate,
                        CERT_NAME_SIMPLE_DISPLAY_TYPE,
                        0,
                        None,
                        Some(&mut buffer),
                    );
                    if length > 1 {
                        name = Some(from_wide(&buffer));
                    }
                }
            }
        }
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(
            HWND::default(),
            &mut action,
            (&mut data as *mut WINTRUST_DATA).cast(),
        );
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highest_supported_os_wins() {
        let manifest = r#"<supportedOS Id="{35138b9a-5d96-4fbd-8e2d-a2440225f93a}"/>
            <supportedOS Id="{8E0F7A12-BFB3-4FE8-B9A5-48FD50A15A9A}"/>"#;
        assert_eq!(supported_os(manifest), "Windows 10");
        assert_eq!(supported_os("<assembly/>"), "");
    }
}
