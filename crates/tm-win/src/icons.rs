//! 32×32 圖示。在自己的執行緒取：執行檔用它自己的圖示、市集應用用封裝的標誌圖，
//! 都沒有就用 Windows 的預設程式圖示。依路徑（或套件）快取，同一個鍵共用同一個 `Arc`。

use std::collections::HashSet;
use std::ffi::c_void;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::Arc;
#[cfg(test)]
use std::time::Duration;

use tm_core::{IconImage, Reading};
use windows::Foundation::Uri;
use windows::Management::Deployment::PackageManager;
use windows::Win32::Foundation::{GENERIC_READ, HANDLE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR};

use crate::background::Cache;
use crate::sys::wide;

const SIZE: u32 = 32;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Package {
    FullName(String),
    Family(String),
}

/// 要哪一個圖示。兩個都沒有＝預設圖示。
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Source {
    pub path: Option<String>,
    pub package: Option<Package>,
}

impl Source {
    /// 快取的鍵：有路徑就只看路徑（不分大小寫）。
    fn key(&self) -> Source {
        match &self.path {
            Some(path) => Source {
                path: Some(path.to_lowercase()),
                package: None,
            },
            None => self.clone(),
        }
    }
}

type Icon = Reading<Arc<IconImage>>;

#[derive(Clone)]
struct Request {
    key: Source,
    source: Source,
}

impl From<&Source> for Request {
    fn from(source: &Source) -> Self {
        Self {
            key: source.key(),
            source: source.clone(),
        }
    }
}

impl PartialEq for Request {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl Eq for Request {}

impl Hash for Request {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key.hash(state);
    }
}

pub struct Icons(Cache<Request, Icon>);

impl Icons {
    pub fn new() -> Self {
        Self(Cache::new(|| {
            let mut reader = Reader::new();
            move |job: &Request| reader.read(&job.source)
        }))
    }

    pub fn poll(&mut self) {
        self.0.poll();
    }

    /// 還沒取到回 Unsupported，之後再問一次。
    pub fn get(&mut self, source: &Source, remote: bool) -> Icon {
        self.0
            .get(&Request::from(source), remote)
            .cloned()
            .unwrap_or_default()
    }

    #[cfg(test)]
    pub fn wait(&mut self, limit: Duration) {
        self.0.wait(limit);
    }

    pub fn keep<'a>(&mut self, used: impl Iterator<Item = &'a Source>) {
        let used: HashSet<Request> = used.map(Request::from).collect();
        self.0.retain(&used);
    }
}

struct Reader {
    initialized: bool,
    fallback: Option<Arc<IconImage>>,
    packages: Option<PackageManager>,
}

impl Reader {
    fn new() -> Self {
        // SAFETY: 成功才對應地 CoUninitialize。
        let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        Self {
            initialized,
            fallback: default_icon().map(Arc::new),
            packages: None,
        }
    }

    fn read(&mut self, source: &Source) -> Icon {
        let found = source
            .package
            .as_ref()
            .and_then(|p| {
                if self.packages.is_none() {
                    self.packages = PackageManager::new().ok();
                }
                logo(self.packages.as_ref()?, p)
            })
            .or_else(|| file_icon(source.path.as_deref()?));
        found
            .map(Arc::new)
            .or_else(|| self.fallback.clone())
            .map_or(Reading::Unsupported, Reading::Value)
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.packages.take();
        if self.initialized {
            // SAFETY: 與上面的初始化成對；COM 物件都已釋放。
            unsafe { CoUninitialize() };
        }
    }
}

fn image(bgra: Vec<u8>) -> IconImage {
    IconImage {
        width: SIZE,
        height: SIZE,
        bgra: bgra.into(),
    }
}

fn default_icon() -> Option<IconImage> {
    // SAFETY: LR_SHARED 的系統圖示不用銷毀。
    let icon = unsafe {
        LoadImageW(
            None,
            IDI_APPLICATION,
            IMAGE_ICON,
            SIZE as i32,
            SIZE as i32,
            LR_SHARED,
        )
    }
    .ok()?;
    pixels(HICON(icon.0))
}

/// 用完就銷毀。
fn take(icon: HICON) -> Option<IconImage> {
    let out = pixels(icon);
    // SAFETY: 這個圖示是我們的。
    unsafe {
        let _ = DestroyIcon(icon);
    }
    out
}

/// 檔案自己的圖示。執行檔沒有圖示回 `None`（用預設的）。
fn file_icon(path: &str) -> Option<IconImage> {
    if !Path::new(path).is_file() {
        return None;
    }
    let text = wide(path);
    let mut name = [0u16; 260];
    if text.len() <= name.len() {
        name[..text.len()].copy_from_slice(&text);
        let mut icons = [HICON::default()];
        // SAFETY: 取到的圖示由 take 銷毀。
        let count = unsafe {
            PrivateExtractIconsW(
                &name,
                0,
                SIZE as i32,
                SIZE as i32,
                Some(&mut icons),
                None,
                0,
            )
        };
        if count == 1 && !icons[0].is_invalid() {
            return take(icons[0]);
        }
    }
    let program = Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    if program {
        return None;
    }
    // 指令檔之類：用系統給這種檔案的圖示。
    let mut info = SHFILEINFOW::default();
    // SAFETY: info 是輸出；圖示由 take 銷毀。
    unsafe {
        let found = SHGetFileInfoW(
            PCWSTR(text.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if found == 0 || info.hIcon.is_invalid() {
            return None;
        }
    }
    take(info.hIcon)
}

/// 圖示轉成 32×32、由上到下、非預乘的 BGRA。
fn pixels(icon: HICON) -> Option<IconImage> {
    // 系統快取的圖示不一定是要的大小（跟著顯示比例走），先做一份 32×32 的。
    // SAFETY: 副本在讀完後銷毀。
    let sized = unsafe {
        CopyImage(
            HANDLE(icon.0),
            IMAGE_ICON,
            SIZE as i32,
            SIZE as i32,
            IMAGE_FLAGS(0),
        )
    }
    .ok()?;
    let out = read_pixels(HICON(sized.0));
    // SAFETY: CopyImage 給的副本。
    unsafe {
        let _ = DestroyIcon(HICON(sized.0));
    }
    out
}

fn read_pixels(icon: HICON) -> Option<IconImage> {
    let mut parts = ICONINFO::default();
    // SAFETY: 成功時兩個點陣圖要自己刪。
    unsafe { GetIconInfo(icon, &mut parts) }.ok()?;
    let mut color = bits(parts.hbmColor);
    if let Some(color) = &mut color
        && color.chunks(4).all(|p| p[3] == 0)
    {
        // 舊式圖示沒有透明度：看遮罩（白色＝透明）。
        let mask = bits(parts.hbmMask);
        for (i, pixel) in color.chunks_mut(4).enumerate() {
            let hidden = mask.as_ref().is_some_and(|m| m[i * 4] != 0);
            pixel[3] = if hidden { 0 } else { 255 };
        }
    }
    // SAFETY: GetIconInfo 給的副本。
    unsafe {
        let _ = DeleteObject(parts.hbmColor.into());
        let _ = DeleteObject(parts.hbmMask.into());
    }
    color.map(image)
}

/// 點陣圖的 32 位元內容；大小不是 32×32 回 `None`。
fn bits(bitmap: HBITMAP) -> Option<Vec<u8>> {
    if bitmap.is_invalid() {
        return None;
    }
    let mut shape = BITMAP::default();
    // SAFETY: 大小就是 BITMAP。
    let read = unsafe {
        GetObjectW(
            bitmap.into(),
            size_of::<BITMAP>() as i32,
            Some((&mut shape as *mut BITMAP).cast::<c_void>()),
        )
    };
    if read == 0 || shape.bmWidth != SIZE as i32 || shape.bmHeight != SIZE as i32 {
        return None;
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE as i32,
            // 負的＝由上到下。
            biHeight: -(SIZE as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut data = vec![0u8; (SIZE * SIZE * 4) as usize];
    // SAFETY: 緩衝正好是 32×32×4；DC 用完就刪。
    unsafe {
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(
            dc,
            bitmap,
            0,
            SIZE,
            Some(data.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        (lines == SIZE as i32).then_some(data)
    }
}

/// 封裝的標誌圖。
fn logo(manager: &PackageManager, package: &Package) -> Option<IconImage> {
    let user = HSTRING::new();
    let found = match package {
        Package::FullName(name) => manager
            .FindPackageByUserSecurityIdPackageFullName(&user, &HSTRING::from(name))
            .ok()?,
        Package::Family(name) => manager
            .FindPackagesByUserSecurityIdPackageFamilyName(&user, &HSTRING::from(name))
            .ok()?
            .into_iter()
            .next()?,
    };
    let uri = found.Logo().ok()?;
    let path = Uri::UnescapeComponent(&uri.Path().ok()?)
        .ok()?
        .to_string_lossy();
    decode(&path.trim_start_matches('/').replace('/', "\\")).ok()
}

/// 圖檔縮成 32×32。
fn decode(path: &str) -> windows::core::Result<IconImage> {
    // SAFETY: COM 已在這個執行緒初始化；介面離開時釋放；緩衝大小即 slice。
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let path = wide(path);
        let decoder = factory.CreateDecoderFromFilename(
            PCWSTR(path.as_ptr()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        let convert = |source: &IWICBitmapSource, format| -> windows::core::Result<_> {
            let converter = factory.CreateFormatConverter()?;
            converter.Initialize(
                source,
                format,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            Ok(converter)
        };
        // 縮小要在預乘的格式做，邊緣才不會帶到透明處的顏色。
        let premultiplied = convert(&frame.into(), &GUID_WICPixelFormat32bppPBGRA)?;
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&premultiplied, SIZE, SIZE, WICBitmapInterpolationModeFant)?;
        let straight = convert(&scaler.into(), &GUID_WICPixelFormat32bppBGRA)?;
        let mut data = vec![0u8; (SIZE * SIZE * 4) as usize];
        straight.CopyPixels(std::ptr::null(), SIZE * 4, &mut data)?;
        Ok(image(data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Threading::{
        GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources,
    };

    fn objects() -> (u32, u32) {
        // SAFETY: 問自己。
        unsafe {
            let me = GetCurrentProcess();
            (
                GetGuiResources(me, GR_GDIOBJECTS),
                GetGuiResources(me, GR_USEROBJECTS),
            )
        }
    }

    fn explorer() -> String {
        format!(r"{}\explorer.exe", std::env::var("SystemRoot").unwrap())
    }

    #[test]
    fn extracts_and_releases() {
        let own = default_icon().unwrap();
        assert_eq!(own.bgra.len(), 32 * 32 * 4);
        let shell = file_icon(&explorer()).unwrap();
        assert_ne!(shell, own);
        assert!(shell.bgra.chunks(4).any(|p| p[3] == 255));
        assert!(shell.bgra.chunks(4).any(|p| p[3] == 0));
        // 沒有圖示的執行檔。
        assert_eq!(file_icon(r"C:\nonexistent.exe"), None);

        let before = objects();
        for _ in 0..500 {
            file_icon(&explorer()).unwrap();
            default_icon().unwrap();
        }
        let after = objects();
        // 數的是整個行程：同時跑的測試第一次載入系統元件會多幾十個；真的漏掉會多 500 個以上。
        assert!(after.0 < before.0 + 100, "GDI {before:?} -> {after:?}");
        assert!(after.1 < before.1 + 100, "USER {before:?} -> {after:?}");
    }

    #[test]
    fn same_path_same_image() {
        let mut icons = Icons::new();
        let source = |path: &str| Source {
            path: Some(path.to_owned()),
            package: None,
        };
        let lower = source(&explorer().to_lowercase());
        assert_eq!(icons.get(&source(&explorer()), false), Reading::Unsupported);
        icons.wait(Duration::from_secs(10));
        let (first, second) = (
            icons.get(&source(&explorer()), false),
            icons.get(&lower, false),
        );
        assert!(Arc::ptr_eq(first.get().unwrap(), second.get().unwrap()));
        icons.keep([].into_iter());
        assert_eq!(icons.get(&lower, false), Reading::Unsupported);
    }
}
