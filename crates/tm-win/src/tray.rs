//! 系統匣圖示與全域快捷鍵。
//!
//! 自己一條執行緒、一個看不見的視窗（不用 message-only 視窗：`TaskbarCreated`、
//! 螢幕改變只廣播給最上層視窗）。畫面那邊只丟指令，按了什麼用 [`Event`] 送回去。
//! 放掉 [`Tray`] 時圖示、快捷鍵、視窗與執行緒都收掉。

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::thread::JoinHandle;
use std::time::Duration;

use tm_core::hotkey::Hotkey;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIIF_RESPECT_QUIET_TIME,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_SELECT, NOTIFYICON_VERSION_4,
    NOTIFYICONDATAW, NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, ChangeWindowMessageFilterEx, CreateIconIndirect, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, EndMenu,
    GetMessageW, HICON, ICONINFO, KillTimer, MF_CHECKED, MF_STRING, MF_UNCHECKED, MSG,
    MSGFLT_ALLOW, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
    SM_CXSMICON, SPI_SETWORKAREA, SetForegroundWindow, SetMenuDefaultItem, SetTimer,
    TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, TranslateMessage,
    WINDOW_EX_STYLE, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_DISPLAYCHANGE, WM_HOTKEY,
    WM_NULL, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, w};

/// 視窗類別名稱（截圖腳本靠它找到這個看不見的視窗）。
const CLASS: PCWSTR = w!("TaskManagerTm.Tray");
const ICON_ID: u32 = 1;
const HOTKEY_ID: i32 = 1;
/// 圖示回報事件用的訊息。
const ICON_MESSAGE: u32 = WM_APP + 1;
/// 有新指令。
const COMMAND_MESSAGE: u32 = WM_APP + 2;
/// 不搶焦點地打開右鍵選單（截圖用）；送 `WM_CANCELMODE` 關掉。
const PREVIEW_MENU_MESSAGE: u32 = WM_APP + 3;
/// `NIN_SELECT | NINF_KEY`。
const NIN_KEYSELECT: u32 = NIN_SELECT + 1;
const NIN_BALLOONUSERCLICK: u32 = 0x405;
/// 圖示平常不顯示時，發了通知要掛多久（按了通知就提早收）。
const NOTICE_TIMER: usize = 1;
const NOTICE_LINGER_MS: u32 = 60_000;

const MENU_RESTORE: usize = 1;
const MENU_TOPMOST: usize = 2;
const MENU_QUIT: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// 按圖示，或選「還原」。
    Open,
    /// 選「關閉」。
    Quit,
    /// 選「最上層顯示」。
    ToggleTopmost,
    /// 按了通知。
    Notification,
    /// 按了全域快捷鍵。
    Hotkey,
    /// 螢幕插拔、解析度或工作列改了。
    DisplayChanged,
}

/// 滑過圖示看到的四個百分比；拿不到是 `None`。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Status {
    pub cpu: Option<f32>,
    pub memory: Option<f32>,
    pub disk: Option<f32>,
    pub network: Option<f32>,
}

pub fn tooltip(status: Status) -> String {
    let text = |v: Option<f32>| v.map_or_else(|| "—".to_owned(), |v| format!("{v:.0}%"));
    tm_core::t!(win::tray::tip(
        &text(status.cpu),
        &text(status.memory),
        &text(status.disk),
        &text(status.network)
    ))
}

/// 圖示裡的長條要幾格高（`0..=size-2`）；有在用就至少一格。
pub fn icon_level(cpu: Option<f32>, size: u32) -> u32 {
    let inner = size.saturating_sub(2);
    let Some(cpu) = cpu.filter(|v| *v > 0.0) else {
        return 0;
    };
    ((cpu.min(100.0) / 100.0 * inner as f32).round() as u32).clamp(1, inner)
}

/// `size`×`size` 的 ARGB，由上往下：深底、灰框、由下往上長的長條。
pub fn icon_pixels(size: u32, level: u32) -> Vec<u32> {
    const BACK: u32 = 0xFF20_2020;
    const FRAME: u32 = 0xFF9A_9A9A;
    const BAR: u32 = 0xFF4C_C2FF;
    let mut pixels = Vec::with_capacity((size * size) as usize);
    for y in 0..size {
        for x in 0..size {
            let edge = x == 0 || y == 0 || x == size - 1 || y == size - 1;
            pixels.push(if edge {
                FRAME
            } else if y >= size - 1 - level {
                BAR
            } else {
                BACK
            });
        }
    }
    pixels
}

fn create_icon(size: u32, level: u32) -> Option<HICON> {
    let header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            // 負的＝由上往下。
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let pixels = icon_pixels(size, level);
    let mut bits = std::ptr::null_mut();
    // SAFETY: header 完整；bits 指向 size*size 個 u32，寫入長度與它相同。建出來的兩張
    // 點陣圖在 CreateIconIndirect 複製之後就刪掉。
    unsafe {
        let color = CreateDIBSection(None, &header, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(color.into());
            return None;
        }
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u32>(), pixels.len());
        // 遮罩全 0＝全部照彩色圖的透明度畫。
        let zeros = vec![0u8; (size.div_ceil(16) * 2 * size) as usize];
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, Some(zeros.as_ptr().cast()));
        let info = ICONINFO {
            fIcon: true.into(),
            hbmMask: mask,
            hbmColor: color,
            ..Default::default()
        };
        let icon = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}

fn icon_size() -> u32 {
    // SAFETY: 唯讀查詢。
    let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()) };
    u32::try_from(size).ok().filter(|s| *s >= 8).unwrap_or(16)
}

enum Command {
    Show(bool),
    Update(String, Option<f32>),
    Topmost(bool),
    Notify(String, String),
    Hotkey(Option<Hotkey>, SyncSender<Result<(), u32>>),
}

/// 測試看得到的狀態。
#[derive(Default)]
struct Seen {
    /// 成功加上圖示幾次。
    added: AtomicU32,
    /// 圖示現在在不在（以我們成功的呼叫為準）。
    present: AtomicBool,
}

struct State {
    commands: Receiver<Command>,
    events: async_channel::Sender<Event>,
    seen: Arc<Seen>,
    taskbar_created: u32,
    wanted: bool,
    /// 為了剛發的通知暫時掛著。
    noticing: bool,
    added: bool,
    tip: String,
    cpu: Option<f32>,
    level: u32,
    icon: Option<HICON>,
    topmost: bool,
    hotkey: bool,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// 只在借用期間碰狀態。呼叫 Windows 之前一定要先放掉：
/// 它可能等別的程式回應，期間又叫回我們的視窗程序。
fn with<R>(work: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|state| state.borrow_mut().as_mut().map(work))
}

/// 放進固定大小的欄位（留結尾的 0），不把一個字切成一半。
fn copy_into(target: &mut [u16], text: &str) {
    let mut used = 0;
    for c in text.chars() {
        let mut units = [0; 2];
        let units = c.encode_utf16(&mut units);
        if used + units.len() >= target.len() {
            break;
        }
        target[used..used + units.len()].copy_from_slice(units);
        used += units.len();
    }
    target[used..].fill(0);
}

fn data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: ICON_ID,
        ..Default::default()
    }
}

/// 照目前要的樣子加上、更新或拿掉圖示。
fn apply(window: HWND, redraw: bool) {
    let Some((wanted, added, tip, cpu, old, seen)) = with(|s| {
        (
            s.wanted || s.noticing,
            s.added,
            s.tip.clone(),
            s.cpu,
            (s.icon, s.level),
            s.seen.clone(),
        )
    }) else {
        return;
    };
    let mut item = data(window);
    if !wanted {
        if added {
            // SAFETY: 只拿掉自己的圖示。
            let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &item) };
            with(|s| s.added = false);
            seen.present.store(false, Ordering::SeqCst);
        }
        return;
    }
    let size = icon_size();
    let level = icon_level(cpu, size);
    let (mut icon, old_level) = old;
    let mut replaced = None;
    if (icon.is_none() || level != old_level || redraw)
        && let Some(new) = create_icon(size, level)
    {
        replaced = icon.replace(new);
        with(|s| {
            s.icon = icon;
            s.level = level;
        });
    }
    item.uFlags = NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
    item.uCallbackMessage = ICON_MESSAGE;
    copy_into(&mut item.szTip, &tip);
    if let Some(icon) = icon {
        item.uFlags |= NIF_ICON;
        item.hIcon = icon;
    }
    // SAFETY: item 完整；系統會複製圖示與文字。
    unsafe {
        let mut ok = added && Shell_NotifyIconW(NIM_MODIFY, &item).as_bool();
        if !ok {
            // 還沒加過，或檔案總管重開後不見了。
            ok = Shell_NotifyIconW(NIM_ADD, &item).as_bool();
            if ok {
                let mut version = data(window);
                version.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &version);
                seen.added.fetch_add(1, Ordering::SeqCst);
            } else {
                // 圖示其實還在（DPI 改變也會廣播 `TaskbarCreated`）：加不上就改它，
                // 不然之後以為沒有圖示，更新與拿掉都不做。
                ok = Shell_NotifyIconW(NIM_MODIFY, &item).as_bool();
                if ok {
                    let mut version = data(window);
                    version.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                    let _ = Shell_NotifyIconW(NIM_SETVERSION, &version);
                }
            }
        }
        with(|s| s.added = ok);
        seen.present.store(ok, Ordering::SeqCst);
        if let Some(old) = replaced {
            let _ = DestroyIcon(old);
        }
    }
}

fn notice_data(window: HWND, title: &str, text: &str) -> NOTIFYICONDATAW {
    let mut item = data(window);
    item.uFlags = NIF_INFO;
    item.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
    copy_into(&mut item.szInfoTitle, title);
    copy_into(&mut item.szInfo, text);
    item
}

/// 發通知。通知只能掛在圖示上，圖示平常不顯示就先掛一陣子。
fn notify(window: HWND, title: &str, text: &str) {
    with(|s| s.noticing = true);
    apply(window, false);
    let item = notice_data(window, title, text);
    // SAFETY: item 完整。圖示不在時這個呼叫只會失敗；計時器掛在自己的視窗上。
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &item);
        SetTimer(Some(window), NOTICE_TIMER, NOTICE_LINGER_MS, None);
    }
}

/// 通知的事過去了：圖示回到平常該有的樣子。
fn notice_over(window: HWND) {
    // SAFETY: 解除自己的計時器。
    let _ = unsafe { KillTimer(Some(window), NOTICE_TIMER) };
    with(|s| s.noticing = false);
    apply(window, false);
}

fn set_hotkey(window: HWND, wanted: Option<Hotkey>) -> Result<(), u32> {
    if with(|s| std::mem::take(&mut s.hotkey)) == Some(true) {
        // SAFETY: 解除自己登記的。
        let _ = unsafe { UnregisterHotKey(Some(window), HOTKEY_ID) };
    }
    let Some(hotkey) = wanted else {
        return Ok(());
    };
    let mut modifiers = MOD_NOREPEAT;
    for (held, flag) in [
        (hotkey.ctrl, MOD_CONTROL),
        (hotkey.alt, MOD_ALT),
        (hotkey.shift, MOD_SHIFT),
        (hotkey.win, MOD_WIN),
    ] {
        if held {
            modifiers |= flag;
        }
    }
    // SAFETY: 視窗是這條執行緒的。
    unsafe { RegisterHotKey(Some(window), HOTKEY_ID, modifiers, hotkey.key) }
        .map_err(|e| (e.code().0 & 0xFFFF) as u32)?;
    with(|s| s.hotkey = true);
    Ok(())
}

fn run_commands(window: HWND) {
    while let Some(Ok(command)) = with(|s| s.commands.try_recv()) {
        match command {
            Command::Show(on) => {
                with(|s| s.wanted = on);
                apply(window, false);
            }
            Command::Update(tip, cpu) => {
                with(|s| {
                    s.tip = tip;
                    s.cpu = cpu;
                });
                apply(window, false);
            }
            Command::Topmost(on) => {
                with(|s| s.topmost = on);
            }
            Command::Notify(title, text) => notify(window, &title, &text),
            Command::Hotkey(hotkey, reply) => {
                let _ = reply.send(set_hotkey(window, hotkey));
            }
        }
    }
}

fn send(event: Event) {
    with(|s| {
        let _ = s.events.try_send(event);
    });
}

/// 右鍵選單：還原、最上層顯示、關閉。`activate` 為假時不搶焦點（截圖用）。
fn menu(window: HWND, at: POINT, activate: bool) {
    let topmost = with(|s| s.topmost).unwrap_or(false);
    // SAFETY: 選單在這個函式裡建立、用完就刪。
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let check = if topmost { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            MENU_RESTORE,
            &HSTRING::from(tm_core::t!(win::tray::restore)),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING | check,
            MENU_TOPMOST,
            &HSTRING::from(tm_core::t!(win::tray::topmost)),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            MENU_QUIT,
            &HSTRING::from(tm_core::t!(win::tray::close)),
        );
        let _ = SetMenuDefaultItem(menu, MENU_RESTORE as u32, 0);
        if activate {
            // 沒有這一步，點選單以外的地方關不掉它。
            let _ = SetForegroundWindow(window);
        }
        let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN;
        let chosen = TrackPopupMenuEx(menu, flags.0, at.x, at.y, window, None).0 as usize;
        let _ = DestroyMenu(menu);
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        match chosen {
            MENU_RESTORE => send(Event::Open),
            MENU_TOPMOST => send(Event::ToggleTopmost),
            MENU_QUIT => send(Event::Quit),
            _ => {}
        }
    }
}

/// 訊息參數的低、高 16 位元當有號座標。
fn point_of(value: usize) -> POINT {
    POINT {
        x: i32::from(value as u16 as i16),
        y: i32::from((value >> 16) as u16 as i16),
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        ICON_MESSAGE => match (lparam.0 as u32) & 0xFFFF {
            NIN_SELECT | NIN_KEYSELECT => send(Event::Open),
            NIN_BALLOONUSERCLICK => {
                send(Event::Notification);
                notice_over(window);
            }
            WM_CONTEXTMENU => menu(window, point_of(wparam.0), true),
            _ => {}
        },
        COMMAND_MESSAGE => run_commands(window),
        PREVIEW_MENU_MESSAGE => menu(window, point_of(lparam.0 as usize), false),
        WM_TIMER if wparam.0 == NOTICE_TIMER => notice_over(window),
        WM_HOTKEY => send(Event::Hotkey),
        WM_DISPLAYCHANGE => send(Event::DisplayChanged),
        WM_SETTINGCHANGE if wparam.0 == SPI_SETWORKAREA.0 as usize => send(Event::DisplayChanged),
        WM_CLOSE => {
            // SAFETY: 收掉自己的選單、圖示、快捷鍵與視窗。
            unsafe {
                let _ = EndMenu();
                with(|s| {
                    s.wanted = false;
                    s.noticing = false;
                });
                apply(window, false);
                let _ = set_hotkey(window, None);
                if let Some(Some(icon)) = with(|s| s.icon.take()) {
                    let _ = DestroyIcon(icon);
                }
                let _ = DestroyWindow(window);
            }
        }
        // SAFETY: 結束這條執行緒的訊息迴圈。
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => {
            if with(|s| s.taskbar_created == message) == Some(true) {
                // 檔案總管重開：之前的圖示已經沒了。
                with(|s| s.added = false);
                apply(window, true);
            }
            // SAFETY: 其他訊息照預設處理。
            return unsafe { DefWindowProcW(window, message, wparam, lparam) };
        }
    }
    LRESULT(0)
}

fn create_window() -> Option<HWND> {
    // SAFETY: 類別與視窗屬於這個行程；重複登記類別只會失敗，沿用舊的。
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0),
            CLASS,
            &HSTRING::from("TaskManagerTm tray"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .ok()
    }
}

pub struct Tray {
    window: isize,
    commands: Sender<Command>,
    seen: Arc<Seen>,
    thread: Option<JoinHandle<()>>,
}

impl Tray {
    /// 起執行緒與隱藏視窗；圖示要 [`Tray::show`] 才出現。
    pub fn start(events: async_channel::Sender<Event>) -> Option<Self> {
        let (commands, receiver) = mpsc::channel();
        let (ready, started) = mpsc::sync_channel(1);
        let seen: Arc<Seen> = Arc::default();
        let shared = seen.clone();
        let thread = std::thread::Builder::new()
            .name("tray".into())
            .spawn(move || {
                let Some(window) = create_window() else {
                    let _ = ready.send(None);
                    return;
                };
                // SAFETY: 名稱是常數字串。
                let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
                // 以系統管理員執行時，一般權限的檔案總管送來的訊息要放行。
                for message in [taskbar_created, ICON_MESSAGE] {
                    // SAFETY: 只改自己視窗收不收這兩種訊息。
                    let _ =
                        unsafe { ChangeWindowMessageFilterEx(window, message, MSGFLT_ALLOW, None) };
                }
                STATE.with(|state| {
                    *state.borrow_mut() = Some(State {
                        commands: receiver,
                        events,
                        seen: shared,
                        taskbar_created,
                        wanted: false,
                        noticing: false,
                        added: false,
                        tip: tm_core::t!(win::tray::app_name).into(),
                        cpu: None,
                        level: 0,
                        icon: None,
                        topmost: false,
                        hotkey: false,
                    });
                });
                let _ = ready.send(Some(window.0 as isize));
                let mut message = MSG::default();
                // SAFETY: 一般的訊息迴圈，只在這條執行緒。
                unsafe {
                    while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                        let _ = TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
                STATE.with(|state| state.borrow_mut().take());
            })
            .ok()?;
        let window = started.recv().ok().flatten()?;
        Some(Self {
            window,
            commands,
            seen,
            thread: Some(thread),
        })
    }

    fn post(&self, message: u32) {
        // SAFETY: 送給自己開的視窗；視窗沒了只會失敗。
        let _ = unsafe {
            PostMessageW(
                Some(HWND(self.window as *mut _)),
                message,
                WPARAM(0),
                LPARAM(0),
            )
        };
    }

    fn command(&self, command: Command) {
        if self.commands.send(command).is_ok() {
            self.post(COMMAND_MESSAGE);
        }
    }

    pub fn show(&self, on: bool) {
        self.command(Command::Show(on));
    }

    /// 提示文字與圖示裡的 CPU 長條。
    pub fn update(&self, tip: String, cpu: Option<f32>) {
        self.command(Command::Update(tip, cpu));
    }

    /// 右鍵選單「最上層顯示」打勾與否。
    pub fn set_topmost_checked(&self, on: bool) {
        self.command(Command::Topmost(on));
    }

    /// 從圖示跳一則通知；被按時送 [`Event::Notification`]。圖示沒顯示著會暫時掛上。
    /// 全螢幕與勿擾時要不要出現由 Windows 決定。
    pub fn notify(&self, title: &str, text: &str) {
        self.command(Command::Notify(title.to_owned(), text.to_owned()));
    }

    /// 換成這組快捷鍵（`None`＝解除）。錯誤是 Windows 的錯誤碼，1409＝別人占用了。
    pub fn set_hotkey(&self, hotkey: Option<Hotkey>) -> Result<(), u32> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.command(Command::Hotkey(hotkey, reply));
        // 右鍵選單開著時指令照樣處理；等太久當作失敗（1460＝逾時）。
        answer
            .recv_timeout(Duration::from_secs(3))
            .unwrap_or(Err(1460))
    }

    /// 隱藏視窗的控制代碼（測試與截圖用）。
    pub fn window(&self) -> isize {
        self.window
    }

    /// 成功加上圖示的次數。
    pub fn times_added(&self) -> u32 {
        self.seen.added.load(Ordering::SeqCst)
    }

    /// 圖示現在是不是掛著；放掉 `Tray` 之後用事先拿的 [`Tray::presence`] 看。
    pub fn presence(&self) -> impl Fn() -> bool + use<> {
        let seen = self.seen.clone();
        move || seen.present.load(Ordering::SeqCst)
    }

    /// 問系統圖示在哪裡；查得到代表系統匣真的有它。
    pub fn registered(&self) -> bool {
        let identifier = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: HWND(self.window as *mut _),
            uID: ICON_ID,
            ..Default::default()
        };
        // SAFETY: 唯讀查詢。
        unsafe { Shell_NotifyIconGetRect(&identifier) }.is_ok()
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.post(WM_CLOSE);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_lists_four_figures_and_dashes_the_missing_ones() {
        let status = Status {
            cpu: Some(12.4),
            memory: Some(45.6),
            disk: None,
            network: Some(0.0),
        };
        assert_eq!(tooltip(status), "CPU 12%\n記憶體 46%\n磁碟 —\n網路 0%");
    }

    #[test]
    fn a_notice_respects_quiet_time_and_cuts_long_text_between_characters() {
        // 標題欄位 64 格：62 個字母之後的表情符號放不下，整個不放。
        let title = format!("{}😀尾", "a".repeat(62));
        let built = notice_data(HWND::default(), &title, &"很".repeat(400));
        let flags = { built.dwInfoFlags };
        assert!(flags.0 & NIIF_RESPECT_QUIET_TIME.0 != 0);
        let title = { built.szInfoTitle };
        assert_eq!(title.iter().position(|&c| c == 0), Some(62));
        let body = { built.szInfo };
        assert_eq!(body.iter().position(|&c| c == 0), Some(255));
    }

    #[test]
    fn the_bar_follows_cpu_and_never_leaves_the_frame() {
        assert_eq!(icon_level(None, 16), 0);
        assert_eq!(icon_level(Some(0.0), 16), 0);
        assert_eq!(icon_level(Some(1.0), 16), 1);
        assert_eq!(icon_level(Some(50.0), 16), 7);
        assert_eq!(icon_level(Some(250.0), 16), 14);
        let pixels = icon_pixels(16, 7);
        let bar = |y: usize| pixels[y * 16 + 8] == 0xFF4C_C2FF;
        assert_eq!((0..16).filter(|y| bar(*y)).count(), 7);
        assert!(bar(14) && bar(8) && !bar(7) && !bar(15));
    }
}
