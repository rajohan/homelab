//! Native window, notification icon and keyboard-accessible recovery controls.
use super::{
    Event, Events,
    activation::{MAIN_CLASS, OPEN_EXISTING},
    placement,
    state::State,
};
use crate::{
    appearance::*,
    frame::{self, Frame},
};
#[path = "menu_frame.rs"]
mod menu_frame;
#[path = "recovery.rs"]
mod recovery;
pub(super) fn dialog_key(msg: &MSG) -> bool {
    recovery::dialog_key(msg)
}
use std::{
    cell::{Cell, RefCell},
    io,
    mem::size_of,
    ptr::{null, null_mut},
};
use windows::{
    Win32::Foundation::{HWND as WindowId, RECT as Bounds},
    core::w,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, RemoteDesktop::*},
    UI::{
        Controls::{
            DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_DISABLED, ODS_SELECTED, ODT_MENU,
            TTF_IDISHWND, TTF_SUBCLASS, TTM_ADDTOOLW, TTM_UPDATETIPTEXTW, TTS_ALWAYSTIP,
            TTTOOLINFOW,
        },
        Shell::*,
        WindowsAndMessaging::*,
    },
};

pub const WAKE: u32 = WM_APP + 1;
const TRAY: u32 = WM_APP + 2;
// Mirrors the Inno Setup callback. 101 means post-install checks are running.
const INSTALL_PROGRESS: u32 = WM_APP + 4;
pub const OPEN: u16 = 10;
pub const SETTINGS: u16 = 11;
pub const CONNECT: u16 = 12;
pub const UPDATE: u16 = 13;
pub const EXIT: u16 = 14;
pub const RETRY: u16 = 16;
pub const RUNTIME: u16 = 17;
pub const DISMISS: u16 = 18;
pub const ACCEPT: u16 = 19;
const SEPARATOR_A: u16 = 200;
const SEPARATOR_B: u16 = 201;
const TIMER_CHECK: usize = 1;
const TIMER_VERIFY: usize = 2;
const TIMER_DIALOG: usize = 3;
const TIMER_RESUME: usize = 4;
const TIMER_SIZE: usize = 5;
thread_local! {
    static SENDER:RefCell<Option<Events>>=const{RefCell::new(None)};
    static MENU:RefCell<Vec<(u16,String)>>=const{RefCell::new(Vec::new())};
}
fn emit(ev: Event) {
    SENDER.with_borrow(|s| {
        if let Some(s) = s {
            s.push(ev)
        }
    });
}
const NOTICE: windows::core::PCWSTR = w!("Homelab.Desktop.Notice");
fn notice_window(hwnd: HWND) -> bool {
    unsafe { !GetPropW(hwnd, NOTICE.as_ptr()).is_null() }
}
/// Explorer broadcasts this message when it starts again and has lost every notification icon.
fn taskbar_created() -> u32 {
    static MESSAGE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *MESSAGE
        .get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated").as_ptr()) })
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    let child = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CHILD != 0 };
    match msg {
        WAKE => (),
        INSTALL_PROGRESS
            if !child
                && !notice_window(hwnd)
                && w <= i32::MAX as usize
                && (0..=101).contains(&l) =>
        {
            emit(Event::InstallProgress(w as u32, l as u8))
        }
        created if created != 0 && created == taskbar_created() && !child => {
            emit(Event::TaskbarCreated)
        }
        OPEN_EXISTING if !child && !notice_window(hwnd) => emit(Event::Command(OPEN)),
        WM_LBUTTONUP if recovery::dismiss(hwnd) => (),
        WM_CLOSE => emit(Event::Close),
        WM_ENDSESSION if w != 0 => {
            placement::remember(hwnd);
            emit(Event::Close);
        }
        WM_SYSCOMMAND if w as u32 & 0xfff0 == SC_MINIMIZE => {
            placement::remember(hwnd);
            return unsafe { DefWindowProcW(hwnd, msg, w, l) };
        }
        WM_WTSSESSION_CHANGE => match w as u32 {
            WTS_CONSOLE_CONNECT | WTS_REMOTE_CONNECT | WTS_SESSION_LOGON
            | WTS_SESSION_UNLOCK => emit(Event::SessionChanged(true)),
            WTS_CONSOLE_DISCONNECT
            | WTS_REMOTE_DISCONNECT
            | WTS_SESSION_LOGOFF
            | WTS_SESSION_LOCK
            | WTS_SESSION_TERMINATE => emit(Event::SessionChanged(false)),
            WTS_SESSION_REMOTE_CONTROL => {
                emit(Event::SessionChanged(false));
                emit(Event::SessionChanged(true));
            }
            _ => (),
        },
        WM_POWERBROADCAST
            if matches!(
                w as u32,
                PBT_APMSUSPEND
                    | PBT_APMRESUMECRITICAL
                    | PBT_APMRESUMESUSPEND
                    | PBT_APMRESUMEAUTOMATIC
            ) =>
        {
            // Windows can report a critical resume without a preceding suspend.
            if w as u32 == PBT_APMRESUMECRITICAL {
                emit(Event::SessionChanged(false));
            }
            emit(Event::SessionChanged(w as u32 != PBT_APMSUSPEND))
        }
        WM_SIZE => {
            if !child && !notice_window(hwnd) && unsafe { IsWindowVisible(hwnd) } != 0 {
                // Coalesce resize events. Never persist the hidden startup window.
                unsafe { SetTimer(hwnd, TIMER_SIZE, 400, None) };
            }
            if w == SIZE_MINIMIZED as usize && !child {
                unsafe {
                    ShowWindow(hwnd, SW_HIDE);
                }
            }
            emit(Event::Resize);
        }
        WM_DPICHANGED if l != 0 && !child => {
            let r = unsafe { *(l as *const RECT) };
            unsafe {
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            emit(Event::Resize);
        }
        WM_GETMINMAXINFO if !child && l != 0 => unsafe {
            let m = &mut *(l as *mut MINMAXINFO);
            m.ptMinTrackSize = if notice_window(hwnd) {
                frame::minimum_size(hwnd, 355, 290)
            } else {
                frame::minimum_size(hwnd, 640, 520)
            };
        },
        WM_ACTIVATE if w & 0xffff != WA_INACTIVE as usize => emit(Event::Activate),
        WM_COMMAND if l != 0 && (w >> 16) == BN_CLICKED as usize => {
            emit(Event::Command((w & 65535) as u16))
        }
        WM_TIMER => match w {
            TIMER_SIZE if !child && !notice_window(hwnd) => {
                unsafe { KillTimer(hwnd, TIMER_SIZE) };
                placement::remember(hwnd);
            }
            TIMER_CHECK => emit(Event::Check),
            TIMER_VERIFY => emit(Event::VerifySize),
            TIMER_RESUME => emit(Event::SessionChanged(true)),
            TIMER_DIALOG => {
                unsafe {
                    KillTimer(hwnd, TIMER_DIALOG);
                }
                emit(Event::DialogDeadline);
            }
            _ => (),
        },
        TRAY => match l as u32 {
            WM_LBUTTONDBLCLK => emit(Event::Command(OPEN)),
            WM_RBUTTONUP | WM_CONTEXTMENU => emit(Event::Menu),
            _ => (),
        },
        WM_ENTERIDLE if w == MSGF_MENU as usize && l != 0 => {
            if MENU.with_borrow(|items| !items.is_empty()) && !contrast() {
                menu_frame::attach(l as HWND);
            }
        }
        WM_DRAWITEM if l != 0 => {
            let info = unsafe { &*(l as *const DRAWITEMSTRUCT) };
            if info.CtlType == ODT_MENU {
                let id = info.itemID as u16;
                let label = MENU
                    .with_borrow(|m| {
                        m.iter().find(|(key, _)| *key == id).map(|(_, s)| s.clone())
                    })
                    .unwrap_or_default();
                let dc = info.hDC;
                let r = info.rcItem;
                let enabled = info.itemState & ODS_DISABLED == 0;
                let selected = enabled && info.itemState & ODS_SELECTED != 0;
                fill(dc, r, CANVAS);
                if id == SEPARATOR_A || id == SEPARATOR_B {
                    fill(
                        dc,
                        rect(
                            r.left + px(hwnd, 8),
                            (r.top + r.bottom) / 2,
                            r.right - r.left - px(hwnd, 16),
                            1,
                        ),
                        BORDER,
                    );
                    return 1;
                }
                if selected {
                    let row = inset(r, px(hwnd, 2));
                    rounded(dc, row, px(hwnd, 5), RAISED, None);
                }
                let left = px(hwnd, 36);
                let size = px(hwnd, 16);
                let symbol = match id {
                    OPEN => Glyph::Open,
                    SETTINGS => Glyph::Settings,
                    CONNECT if label != "Connect" => Glyph::Stop,
                    CONNECT => Glyph::Connect,
                    UPDATE => Glyph::Download,
                    _ => Glyph::Exit,
                };
                glyph(
                    dc,
                    symbol,
                    rect(
                        r.left + (left - size) / 2,
                        (r.top + r.bottom - size) / 2,
                        size,
                        size,
                    ),
                    if selected { ACCENT } else { MUTED },
                );
                let mut label_rect = r;
                label_rect.left += left;
                write_text(
                    dc,
                    &mut label_rect,
                    &label,
                    if enabled { TEXT } else { MUTED },
                    font(hwnd, 10, false),
                    DT_SINGLELINE | DT_VCENTER,
                );
            } else if info.CtlID as u16 == UPDATE {
                button(info, false, Some(Glyph::Download), CANVAS);
            }
            return 1;
        }
        WM_MEASUREITEM if l != 0 => {
            let info = unsafe { &mut *(l as *mut MEASUREITEMSTRUCT) };
            if info.CtlType == ODT_MENU {
                let id = info.itemID as u16;
                info.itemHeight = px(
                    hwnd,
                    if id == SEPARATOR_A || id == SEPARATOR_B {
                        7
                    } else {
                        32
                    },
                ) as u32;
                let label = MENU.with_borrow(|m| {
                    m.iter()
                        .find(|(key, _)| *key == id)
                        .map(|(_, s)| s.clone())
                        .unwrap_or_default()
                });
                let dc = unsafe { GetDC(hwnd) };
                info.itemWidth = (measure(
                    dc,
                    px(hwnd, 1000),
                    &label,
                    font(hwnd, 10, false),
                    DT_SINGLELINE,
                )
                .0 + px(hwnd, 48)) as u32;
                unsafe {
                    ReleaseDC(hwnd, dc);
                }
                return 1;
            }
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT | WM_PRINTCLIENT => unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = if msg == WM_PAINT {
                BeginPaint(hwnd, &mut ps)
            } else {
                w as HDC
            };
            let mut r = RECT::default();
            GetClientRect(hwnd, &mut r);
            fill(dc, r, color(CANVAS, COLOR_WINDOW));
            if msg == WM_PAINT {
                EndPaint(hwnd, &ps);
            }
        },
        WM_NCDESTROY => unsafe {
            RemovePropW(hwnd, NOTICE.as_ptr());
            return DefWindowProcW(hwnd, msg, w, l);
        },
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    };
    0
}

pub struct Window {
    pub id: WindowId,
    pub child: bool,
    maximize_on_open: Cell<bool>,
    tray: Option<NOTIFYICONDATAW>,
    pub(super) frame: Option<Frame>,
    card: Option<recovery::Card>,
    update_button: HWND,
    tooltip: HWND,
    tip: Vec<u16>,
}
impl Window {
    pub fn new(parent: Option<WindowId>) -> io::Result<Self> {
        Self::create(parent, false)
    }
    pub fn notice() -> io::Result<Self> {
        Self::create(None, true)
    }
    fn create(parent: Option<WindowId>, notice: bool) -> io::Result<Self> {
        unsafe {
            let module = GetModuleHandleW(null());
            let name = if parent.is_none() && !notice {
                MAIN_CLASS
            } else {
                w!("Homelab.Desktop")
            };
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: module,
                lpszClassName: name.as_ptr(),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hIcon: LoadIconW(module, 1usize as _),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS
            {
                return Err(io::Error::last_os_error());
            }
            let style = if parent.is_some() {
                WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS
            } else {
                WS_THICKFRAME
                    | WS_SYSMENU
                    | WS_MINIMIZEBOX
                    | WS_MAXIMIZEBOX
                    | WS_CLIPCHILDREN
            };
            let size = (parent.is_none() && !notice).then(placement::load);
            let r = if notice {
                frame::initial_bounds(640, 400)
            } else if let Some(size) = &size {
                size.bounds()
            } else {
                frame::initial_bounds(1280, 820)
            };
            let width = r.right - r.left;
            let height = r.bottom - r.top;
            let hwnd = CreateWindowExW(
                if parent.is_some() {
                    0
                } else if notice {
                    WS_EX_TOOLWINDOW
                } else {
                    WS_EX_APPWINDOW
                },
                name.as_ptr(),
                w!("Homelab").as_ptr(),
                style,
                if parent.is_some() { 0 } else { r.left },
                if parent.is_some() { 0 } else { r.top },
                width,
                height,
                parent.map_or(null_mut(), |p| p.0),
                null_mut(),
                module,
                null(),
            );
            if hwnd.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut shell = Self {
                id: WindowId(hwnd),
                child: parent.is_some(),
                maximize_on_open: Cell::new(size.is_some_and(|s| s.maximized)),
                tray: None,
                frame: None,
                card: None,
                update_button: null_mut(),
                tooltip: null_mut(),
                tip: Vec::new(),
            };
            if notice {
                SetPropW(hwnd, NOTICE.as_ptr(), 1usize as HANDLE);
            }
            if !shell.child {
                let frame = Frame::attach(hwnd, !notice, !notice)?;
                if !notice {
                    // The dashboard shows the name and mark directly under the caption.
                    frame.bare();
                }
                shell.frame = Some(frame);
                if notice {
                    // WM_GETMINMAXINFO also runs before CreateWindowExW returns,
                    // before the notice-specific minimum is available.
                    SetWindowPos(
                        hwnd,
                        null_mut(),
                        0,
                        0,
                        width,
                        height,
                        SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE,
                    );
                }
                if !notice {
                    let b = CreateWindowExW(
                        0,
                        w!("BUTTON").as_ptr(),
                        null(),
                        WS_CHILD | WS_TABSTOP | BS_OWNERDRAW as u32,
                        0,
                        0,
                        1,
                        1,
                        hwnd,
                        UPDATE as usize as HMENU,
                        module,
                        null(),
                    );
                    if b.is_null() {
                        return Err(io::Error::last_os_error());
                    }
                    shell.update_button = b;
                    style_button(b);
                    shell.tooltip = CreateWindowExW(
                        WS_EX_TOPMOST,
                        w!("tooltips_class32").as_ptr(),
                        null(),
                        WS_POPUP | TTS_ALWAYSTIP,
                        0,
                        0,
                        0,
                        0,
                        hwnd,
                        null_mut(),
                        module,
                        null(),
                    );
                    if !shell.tooltip.is_null() {
                        shell.tip = wide("Download and install Homelab");
                        let tool = shell.tool();
                        SendMessageW(
                            shell.tooltip,
                            TTM_ADDTOOLW,
                            0,
                            (&raw const tool) as isize,
                        );
                    }
                    if WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) == 0
                    {
                        return Err(io::Error::last_os_error());
                    }
                }
            }
            shell.card = Some(recovery::Card::new(hwnd)?);
            Ok(shell)
        }
    }
    fn tool(&self) -> TTTOOLINFOW {
        TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_IDISHWND | TTF_SUBCLASS,
            hwnd: self.id.0,
            uId: self.update_button as usize,
            lpszText: self.tip.as_ptr().cast_mut(),
            ..Default::default()
        }
    }
    pub fn bind(&mut self, events: Events) {
        SENDER.with_borrow_mut(|s| *s = Some(events));
    }
    pub fn tray(&mut self) -> io::Result<()> {
        let mut t = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.id.0,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY,
            ..Default::default()
        };
        unsafe {
            t.hIcon = LoadIconW(GetModuleHandleW(null()), 1usize as _);
        };
        copy_tip(&mut t, "Homelab");
        if unsafe { Shell_NotifyIconW(NIM_ADD, &t) } == 0 {
            return Err(io::Error::last_os_error());
        }
        self.tray = Some(t);
        unsafe {
            SetTimer(self.id.0, TIMER_CHECK, 15 * 60 * 1000, None);
        }
        Ok(())
    }
    /// Add the notification icon again after Explorer restarted. Without it a hidden window
    /// could no longer be opened or closed.
    pub fn restore_tray(&self) {
        if let Some(t) = &self.tray {
            unsafe {
                Shell_NotifyIconW(NIM_ADD, t);
            }
        }
    }
    pub fn update(&mut self, state: &State) {
        if !self.update_button.is_null() {
            let show = state.available.is_some() && state.can_update();
            if let Some(ver) = &state.available {
                let label = wide(&format!("Download and install Homelab {ver}"));
                if self.tip != label {
                    self.tip = label;
                    unsafe {
                        SetWindowTextW(self.update_button, self.tip.as_ptr());
                        let tool = self.tool();
                        SendMessageW(
                            self.tooltip,
                            TTM_UPDATETIPTEXTW,
                            0,
                            (&raw const tool) as isize,
                        );
                    }
                }
            }
            visible(self.update_button, show);
            if let Some(frame) = &self.frame {
                frame.action(if show { self.update_button } else { null_mut() });
            }
        }
        if let Some(t) = &mut self.tray {
            let mut next = *t;
            copy_tip(&mut next, &format!("Homelab · {}", state.current_message()));
            if t.szTip != next.szTip {
                *t = next;
                unsafe {
                    Shell_NotifyIconW(NIM_MODIFY, t);
                }
            }
        }
        self.layout();
    }
    pub fn show_menu(&self, state: &State) -> u16 {
        let rows = [
            (OPEN, "Open Homelab".to_owned(), true),
            (SETTINGS, "Settings".into(), true),
            (SEPARATOR_A, String::new(), false),
            (
                CONNECT,
                state.connection_action().into(),
                if state.busy() {
                    state.can_stop()
                } else {
                    state.can_start()
                },
            ),
            (
                UPDATE,
                if state.updating() {
                    "View update".into()
                } else if let Some(v) = &state.available {
                    format!("Update to Homelab {v}")
                } else {
                    "Check for updates".into()
                },
                state.can_open_update(),
            ),
            (SEPARATOR_B, String::new(), false),
            (EXIT, "Exit Homelab".into(), state.can_exit()),
        ];
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return 0;
            }
            MENU.with_borrow_mut(|m| {
                *m = rows.iter().map(|(id, s, _)| (*id, s.clone())).collect()
            });
            let brush = if contrast() {
                null_mut()
            } else {
                CreateSolidBrush(CANVAS)
            };
            if !brush.is_null() {
                let info = MENUINFO {
                    cbSize: size_of::<MENUINFO>() as u32,
                    fMask: MIM_BACKGROUND,
                    hbrBack: brush,
                    ..Default::default()
                };
                SetMenuInfo(menu, &info);
            }
            for (id, label, enabled) in &rows {
                if matches!(*id, SEPARATOR_A | SEPARATOR_B) {
                    AppendMenuW(
                        menu,
                        if contrast() {
                            MF_SEPARATOR
                        } else {
                            MF_OWNERDRAW | MF_DISABLED
                        },
                        usize::from(*id),
                        null(),
                    );
                    continue;
                }
                // Preserve MSAA menu labels when we supply the themed painting.
                let name = wide(label);
                AppendMenuW(
                    menu,
                    MF_STRING | if *enabled { MF_ENABLED } else { MF_GRAYED },
                    usize::from(*id),
                    name.as_ptr(),
                );
                if !contrast() {
                    let info = MENUITEMINFOW {
                        cbSize: size_of::<MENUITEMINFOW>() as u32,
                        fMask: MIIM_FTYPE,
                        fType: MFT_OWNERDRAW,
                        ..Default::default()
                    };
                    SetMenuItemInfoW(menu, u32::from(*id), 0, &info);
                }
            }
            let mut p = POINT::default();
            GetCursorPos(&mut p);
            SetForegroundWindow(self.id.0);
            let watch = (!contrast()).then(menu_frame::watch);
            let selected = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                p.x,
                p.y,
                0,
                self.id.0,
                null(),
            ) as u16;
            drop(watch);
            PostMessageW(self.id.0, WM_NULL, 0, 0);
            DestroyMenu(menu);
            if !brush.is_null() {
                DeleteObject(brush);
            }
            MENU.with_borrow_mut(Vec::clear);
            selected
        }
    }
    pub fn restore(&self) {
        unsafe {
            ShowWindow(
                self.id.0,
                if self.maximize_on_open.take() {
                    SW_SHOWMAXIMIZED
                } else if IsIconic(self.id.0) != 0 {
                    SW_RESTORE
                } else {
                    SW_SHOW
                },
            );
            if !self.child {
                SetForegroundWindow(self.id.0);
                if let Some(card) = &self.card {
                    card.focus_dialog();
                }
            }
        }
    }
    pub fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.id.0) != 0 && IsIconic(self.id.0) == 0 }
    }
    fn content(&self) -> RECT {
        if let Some(frame) = &self.frame {
            return frame.content();
        }
        let mut r = RECT::default();
        unsafe {
            GetClientRect(self.id.0, &mut r);
        }
        r
    }
    pub fn bounds(&self) -> Bounds {
        let r = self.content();
        Bounds {
            left: r.left,
            right: r.right,
            top: r.top,
            bottom: r.bottom,
        }
    }
    pub fn recover(&mut self, title: &str, detail: &str, actions: &[(u16, &str)]) {
        let icon = match title {
            "Can’t reach Homelab" => Glyph::Offline,
            "Homelab couldn’t open" => Glyph::Info,
            _ => Glyph::Open,
        };
        self.present(title, detail, actions, icon);
    }
    pub fn recover_dialog(
        &mut self,
        title: &str,
        detail: &str,
        actions: &[(u16, &str)],
        notice: bool,
    ) {
        self.present(
            title,
            detail,
            actions,
            if notice { Glyph::Info } else { Glyph::Download },
        );
        if let Some(card) = &self.card {
            card.focus_dialog();
        }
    }
    fn present(
        &mut self,
        title: &str,
        detail: &str,
        actions: &[(u16, &str)],
        icon: Glyph,
    ) {
        if let Some(c) = &mut self.card {
            c.present(title, detail, actions, icon)
        }
        self.layout();
    }
    pub fn clear(&mut self) {
        if let Some(c) = &mut self.card {
            c.clear();
        }
        invalidate(self.id.0);
    }
    pub fn layout(&self) {
        if let Some(c) = &self.card {
            c.layout(self.content());
        }
    }
    pub fn resume_timer(&self, waiting: bool) {
        unsafe {
            if waiting {
                SetTimer(self.id.0, TIMER_RESUME, 1000, None);
            } else {
                KillTimer(self.id.0, TIMER_RESUME);
            }
        }
    }
    pub fn timer(&self, verification: bool) {
        unsafe {
            SetTimer(
                self.id.0,
                if verification {
                    TIMER_VERIFY
                } else {
                    TIMER_DIALOG
                },
                if verification { 150 } else { 10000 },
                None,
            );
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            placement::remember(self.id.0);
            if let Some(t) = self.tray.take() {
                Shell_NotifyIconW(NIM_DELETE, &t);
            }
            self.card.take();
            self.frame.take();
            if !self.tooltip.is_null() {
                DestroyWindow(self.tooltip);
            }
            WTSUnRegisterSessionNotification(self.id.0);
            DestroyWindow(self.id.0);
        }
        SENDER.with_borrow_mut(|s| {
            s.take();
        });
    }
}
fn copy_tip(icon: &mut NOTIFYICONDATAW, s: &str) {
    let mut buf = [0u16; 128];
    let mut used = 0;
    for ch in s.chars() {
        let mut units = [0; 2];
        let enc = ch.encode_utf16(&mut units);
        if used + enc.len() > 63 {
            break;
        }
        buf[used..used + enc.len()].copy_from_slice(enc);
        used += enc.len();
    }
    icon.szTip = buf;
}
pub fn open_url(uri: &str) {
    if super::protocol::external(uri) {
        unsafe {
            ShellExecuteW(
                null_mut(),
                w!("open").as_ptr(),
                wide(uri).as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            );
        }
    }
}
