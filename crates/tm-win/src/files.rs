//! 執行檔本身的資訊：版本資訊、資訊清單裡的作業系統內容、簽章發行者。
//! 由背景檔案查詢呼叫。

use std::ffi::c_void;
use std::os::windows::io::AsRawHandle;

use tm_core::Signature;
use windows::Win32::Foundation::{
    CERT_E_REVOCATION_FAILURE, CRYPT_E_FILE_ERROR, CRYPT_E_NO_REVOCATION_CHECK,
    CRYPT_E_REVOCATION_OFFLINE, FreeLibrary, HANDLE, HWND, TRUST_E_NOSIGNATURE,
    TRUST_E_PROVIDER_UNKNOWN, TRUST_E_SUBJECT_FORM_UNKNOWN,
};
use windows::Win32::Security::Cryptography::Catalog::{
    CATALOG_INFO, CryptCATAdminAcquireContext2, CryptCATAdminCalcHashFromFileHandle2,
    CryptCATAdminEnumCatalogFromHash, CryptCATAdminReleaseCatalogContext,
    CryptCATAdminReleaseContext, CryptCATCatalogInfoFromContext,
};
use windows::Win32::Security::Cryptography::{
    BCRYPT_SHA1_ALGORITHM, BCRYPT_SHA256_ALGORITHM, CERT_NAME_SIMPLE_DISPLAY_TYPE,
    CertGetNameStringW,
};
use windows::Win32::Security::WinTrust::*;
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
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

/// 檔案的大小與修改時間；讀不到是 0。用來認出同一個路徑換了檔案。
pub fn stamp(path: &str) -> (u64, u64) {
    let Ok(found) = std::fs::metadata(path) else {
        return (0, 0);
    };
    let modified = found
        .modified()
        .ok()
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as u64);
    (found.len(), modified)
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

/// 版本資訊裡的產品名稱與檔案版本（互通時認對方用）。
pub fn product_version(path: &str) -> Option<(String, (u16, u16, u16))> {
    let path = wide(path);
    // SAFETY: 路徑以 0 結尾；緩衝大小照系統回報；VerQueryValueW 的指標指在 data 裡。
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(path.as_ptr()), None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(PCWSTR(path.as_ptr()), None, size, data.as_mut_ptr().cast()).ok()?;
        let query = |key: &str| -> Option<(*const c_void, u32)> {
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
            .then_some((pointer.cast_const(), length))
            .filter(|(p, l)| !p.is_null() && *l > 0)
        };
        let (fixed, length) = query(r"\")?;
        if (length as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let fixed = std::ptr::read_unaligned(fixed.cast::<VS_FIXEDFILEINFO>());
        let version = (
            (fixed.dwFileVersionMS >> 16) as u16,
            fixed.dwFileVersionMS as u16,
            (fixed.dwFileVersionLS >> 16) as u16,
        );
        let (translation, length) = query(r"\VarFileInfo\Translation")?;
        if length < 4 {
            return None;
        }
        let [language, page] = std::ptr::read_unaligned(translation.cast::<[u16; 2]>());
        let (text, length) = query(&format!(
            r"\StringFileInfo\{language:04x}{page:04x}\ProductName"
        ))?;
        let text = std::slice::from_raw_parts(text.cast::<u16>(), length as usize);
        Some((from_wide(text).trim().to_owned(), version))
    }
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

/// 檔案的數位簽章與（驗證通過時的）簽署者。內嵌簽章沒有就找型錄簽章（Windows 系統檔
/// 多半是這種）。只用本機快取，不連網路；網路位置上的檔案不檢查。
pub fn signature(path: &str) -> (Signature, Option<String>) {
    if crate::query::Devices::load().remote(path) {
        return (Signature::NotCheckedNetwork, None);
    }
    // 打不開就不下結論。
    if std::fs::File::open(path).is_err() {
        return (Signature::Unreadable, None);
    }
    let wide_path = wide(path);
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(wide_path.as_ptr()),
        ..Default::default()
    };
    let (status, name) = verify(WTD_CHOICE_FILE, WINTRUST_DATA_0 { pFile: &mut file });
    match status {
        0 => (Signature::Verified, name),
        _ if no_embedded(status) => catalog(path),
        _ if unreadable(status) => (Signature::Unreadable, None),
        _ => (Signature::Invalid, None),
    }
}

fn no_embedded(status: i32) -> bool {
    [
        TRUST_E_NOSIGNATURE,
        TRUST_E_SUBJECT_FORM_UNKNOWN,
        TRUST_E_PROVIDER_UNKNOWN,
    ]
    .iter()
    .any(|e| e.0 == status)
}

fn unreadable(status: i32) -> bool {
    status == CRYPT_E_FILE_ERROR.0 || (status as u32 & 0xFFFF_0000) == 0x8007_0000
}

/// 撤銷狀態快取裡沒有（離線、沒查過）不算失敗；快取說撤銷了才算。
fn verify(choice: WINTRUST_DATA_UNION_CHOICE, subject: WINTRUST_DATA_0) -> (i32, Option<String>) {
    let (status, name) = verify_once(
        choice,
        subject,
        WTD_REVOKE_WHOLECHAIN,
        WTD_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT,
    );
    let unknown = [
        CERT_E_REVOCATION_FAILURE,
        CRYPT_E_REVOCATION_OFFLINE,
        CRYPT_E_NO_REVOCATION_CHECK,
    ]
    .iter()
    .any(|e| e.0 == status);
    if unknown {
        // 兩個旗標都要關：只關一個，鏈上的撤銷照樣會查、照樣失敗。
        verify_once(choice, subject, WTD_REVOKE_NONE, WTD_REVOCATION_CHECK_NONE)
    } else {
        (status, name)
    }
}

fn verify_once(
    choice: WINTRUST_DATA_UNION_CHOICE,
    subject: WINTRUST_DATA_0,
    revocation: WINTRUST_DATA_REVOCATION_CHECKS,
    checks: WINTRUST_DATA_PROVIDER_FLAGS,
) -> (i32, Option<String>) {
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: revocation,
        dwUnionChoice: choice,
        Anonymous: subject,
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL | checks,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: 結構與它指到的資料在整個呼叫期間有效；最後一定用 STATEACTION_CLOSE 釋放。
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
        (status, name)
    }
}

/// 型錄簽章：檔案的雜湊登記在某個簽過的 `.cat` 裡。可能登記在好幾個，
/// 有一個驗得過就算驗證通過。
fn catalog(path: &str) -> (Signature, Option<String>) {
    let Ok(file) = std::fs::File::open(path) else {
        return (Signature::Unreadable, None);
    };
    let handle = HANDLE(file.as_raw_handle());
    let (mut listed, mut failed) = (false, false);
    for algorithm in [BCRYPT_SHA256_ALGORITHM, BCRYPT_SHA1_ALGORITHM] {
        let mut admin = 0isize;
        // SAFETY: 輸出指標有效；取得的控制代碼在每一條路上都會釋放。
        unsafe {
            if CryptCATAdminAcquireContext2(&mut admin, None, algorithm, None, None).is_err() {
                failed = true;
                continue;
            }
            let found = in_catalog(admin, handle, path);
            let _ = CryptCATAdminReleaseContext(admin, 0);
            match found {
                Found::Verified(name) => return (Signature::Verified, name),
                Found::Invalid => listed = true,
                Found::NotListed => {}
                Found::Failed => failed = true,
            }
        }
    }
    let state = if listed {
        Signature::Invalid
    } else if failed {
        Signature::Unreadable
    } else {
        Signature::Unsigned
    };
    (state, None)
}

enum Found {
    Verified(Option<String>),
    /// 型錄裡有，但每一個都驗不過。
    Invalid,
    NotListed,
    /// 算不出雜湊或讀不到型錄。
    Failed,
}

/// # Safety
/// `admin` 與 `file` 是開著的控制代碼。
unsafe fn in_catalog(admin: isize, file: HANDLE, path: &str) -> Found {
    // SAFETY: 呼叫端保證控制代碼有效；緩衝大小照傳入的長度。
    unsafe {
        let mut hash = [0u8; 64];
        let mut size = hash.len() as u32;
        if CryptCATAdminCalcHashFromFileHandle2(
            admin,
            file,
            &mut size,
            Some(hash.as_mut_ptr()),
            None,
        )
        .is_err()
        {
            return Found::Failed;
        }
        let Some(hash) = hash.get_mut(..size as usize) else {
            return Found::Failed;
        };
        let tag: String = hash.iter().map(|b| format!("{b:02X}")).collect();
        let (tag, member) = (wide(&tag), wide(path));
        let mut result = Found::NotListed;
        // 傳上一個進去，系統會放掉它；中途離開才要自己放。
        let mut previous = 0isize;
        loop {
            let entry = CryptCATAdminEnumCatalogFromHash(admin, hash, None, Some(&mut previous));
            if entry == 0 {
                return result;
            }
            previous = entry;
            let mut info = CATALOG_INFO {
                cbStruct: size_of::<CATALOG_INFO>() as u32,
                ..Default::default()
            };
            if CryptCATCatalogInfoFromContext(entry, &mut info, 0).is_err() {
                result = match result {
                    Found::Invalid => Found::Invalid,
                    _ => Found::Failed,
                };
                continue;
            }
            let mut catalog = WINTRUST_CATALOG_INFO {
                cbStruct: size_of::<WINTRUST_CATALOG_INFO>() as u32,
                pcwszCatalogFilePath: PCWSTR(info.wszCatalogFile.as_ptr()),
                pcwszMemberTag: PCWSTR(tag.as_ptr()),
                pcwszMemberFilePath: PCWSTR(member.as_ptr()),
                hMemberFile: file,
                pbCalculatedFileHash: hash.as_mut_ptr(),
                cbCalculatedFileHash: size,
                hCatAdmin: admin,
                ..Default::default()
            };
            let subject = WINTRUST_DATA_0 {
                pCatalog: &mut catalog,
            };
            let (status, name) = verify(WTD_CHOICE_CATALOG, subject);
            if status == 0 {
                let _ = CryptCATAdminReleaseCatalogContext(admin, entry, 0);
                return Found::Verified(name);
            }
            result = Found::Invalid;
        }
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

    #[test]
    fn system_files_are_verified_through_their_catalog_and_plain_files_are_unsigned() {
        let system = std::env::var("SystemRoot").unwrap();
        // notepad、cmd 這類系統檔沒有內嵌簽章，靠型錄。
        for name in [r"System32\cmd.exe", r"System32\svchost.exe", "explorer.exe"] {
            let path = format!(r"{system}\{name}");
            let (state, signer) = signature(&path);
            assert_eq!(state, Signature::Verified, "{path}");
            assert!(signer.unwrap().contains("Microsoft"), "{path}");
        }
        let folder =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-signature");
        std::fs::create_dir_all(&folder).unwrap();
        // 自己編出來的測試程式沒有簽章。
        let own = std::env::current_exe().unwrap();
        assert_eq!(
            signature(own.to_str().unwrap()),
            (Signature::Unsigned, None)
        );
        // 簽過的檔被改過一個位元組：驗證失敗。
        let changed = folder.join("changed.exe");
        let mut bytes = std::fs::read(format!(r"{system}\explorer.exe")).unwrap();
        let at = bytes.len() / 2;
        bytes[at] ^= 1;
        std::fs::write(&changed, &bytes).unwrap();
        let found = signature(changed.to_str().unwrap()).0;
        assert_ne!(found, Signature::Verified);
        assert_eq!(signature(r"C:\no\such\file.exe").0, Signature::Unreadable);
        // 網路位置不去讀。
        assert_eq!(
            signature(r"\\no-such-host\share\a.exe").0,
            Signature::NotCheckedNetwork
        );
        let _ = std::fs::remove_dir_all(folder);
    }
}
