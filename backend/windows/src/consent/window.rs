use super::request::State;
use crate::worker::protocol::Result;
use crate::{
    appearance::{self as ui, wide},
    frame::{self, Frame, work_area},
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, RemoteDesktop::*},
    UI::{
        Accessibility::*,
        Controls::{DRAWITEMSTRUCT, SetScrollInfo, SetWindowTheme},
        HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
        Input::KeyboardAndMouse::{
            EnableWindow, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey,
            UnregisterHotKey, VK_PAUSE,
        },
        Shell::{
            NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
            Shell_NotifyIconW,
        },
        WindowsAndMessaging::*,
    },
};
pub(super) enum Event {
    Stop,
    Display,
    Destroyed(usize),
    Command(u16, HWND),
    Resize,
}
thread_local! {static COMPACT:Cell<bool>=const{Cell::new(false)};static EVENTS:RefCell<VecDeque<Event>>=const{RefCell::new(VecDeque::new())};}
pub(super) fn events() -> Vec<Event> {
    EVENTS.with_borrow_mut(|q| q.drain(..).collect())
}
fn event(v: Event) {
    EVENTS.with_borrow_mut(|q| q.push_back(v))
}
fn paint_canvas(hwnd: HWND, msg: u32, w: usize) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = if msg == WM_PAINT {
            BeginPaint(hwnd, &mut ps)
        } else {
            w as HDC
        };
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r);
        ui::fill(dc, r, ui::color(ui::CANVAS, COLOR_WINDOW));
        if msg == WM_PAINT {
            EndPaint(hwnd, &ps);
        }
    }
}
const STOP_ICON: u32 = WM_APP + 17;
thread_local! { static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) }; }
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        _ if msg >= 0xc000 && TASKBAR_CREATED.get() == msg => event(Event::Stop),
        STOP_ICON if matches!(l as u32, WM_LBUTTONUP | WM_RBUTTONUP) => {
            event(Event::Stop)
        }
        WM_HOTKEY if w == usize::from(STOP) => event(Event::Stop),
        WM_CLOSE | WM_ENDSESSION | WM_WTSSESSION_CHANGE => event(Event::Stop),
        WM_QUERYENDSESSION => {
            event(Event::Stop);
            return 1;
        }
        WM_POWERBROADCAST
            if [
                PBT_APMSUSPEND,
                PBT_APMRESUMECRITICAL,
                PBT_APMRESUMESUSPEND,
                PBT_APMRESUMEAUTOMATIC,
            ]
            .contains(&(w as u32)) =>
        {
            event(Event::Stop)
        }
        WM_DISPLAYCHANGE => event(Event::Display),
        WM_SIZE => event(Event::Resize),
        WM_GETMINMAXINFO if l != 0 => unsafe {
            let mm = &mut *(l as *mut MINMAXINFO);
            let native = !GetDlgItem(hwnd, i32::from(BODY)).is_null();
            mm.ptMinTrackSize = if COMPACT.get() {
                frame::minimum_size(hwnd, 340, 118)
            } else {
                frame::minimum_size(hwnd, 380, if native { 120 } else { 360 })
            };
        },
        WM_DPICHANGED if l != 0 => unsafe {
            ui::place(hwnd, *(l as *const RECT));
            event(Event::Resize);
        },
        WM_ERASEBKGND => return 1,
        WM_PAINT | WM_PRINTCLIENT => paint_canvas(hwnd, msg, w),
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLORLISTBOX => unsafe {
            let dc = w as HDC;
            let muted = matches!(GetDlgCtrlID(l as HWND), 106 | 107);
            let bg = ui::color(
                if msg == WM_CTLCOLORLISTBOX {
                    ui::SURFACE
                } else {
                    ui::CANVAS
                },
                COLOR_WINDOW,
            );
            SetTextColor(
                dc,
                ui::color(if muted { ui::MUTED } else { ui::TEXT }, COLOR_WINDOWTEXT),
            );
            SetBkColor(dc, bg);
            SetDCBrushColor(dc, bg);
            return GetStockObject(DC_BRUSH) as isize;
        },
        WM_DRAWITEM if l != 0 => {
            let item = unsafe { &*(l as *const DRAWITEMSTRUCT) };
            if matches!(item.CtlID as u16, STOP | ALLOW) {
                ui::button(item, item.CtlID as u16 == ALLOW, None, ui::CANVAS);
                return 1;
            }
        }

        WM_COMMAND => event(Event::Command((w & 0xffff) as u16, l as HWND)),
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
    0
}
unsafe extern "system" fn destroyed(
    _: HWINEVENTHOOK,
    _: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if object == 0 && child == 0 {
        event(Event::Destroyed(hwnd as usize))
    }
}
pub(super) struct Window {
    pub hwnd: HWND,
    hook: HWINEVENTHOOK,
    frame: Option<Frame>,
    stop_icon: Option<NOTIFYICONDATAW>,
}
impl Window {
    pub fn new(state: &State) -> Result<Self> {
        unsafe {
            let module = GetModuleHandleW(null());
            let name = wide("HomelabMiraComputerConsent");
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: module,
                lpszClassName: name.as_ptr(),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hIcon: LoadIconW(module, std::ptr::without_provenance(1)),

                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS
            {
                return Err("Could not create consent window class".into());
            }
            let (w, h) = if state.whole { (680, 470) } else { (720, 590) };
            let r = frame::initial_bounds(w, h);
            let hwnd = CreateWindowExW(
                0,
                name.as_ptr(),
                wide(&state.title()).as_ptr(),
                WS_OVERLAPPEDWINDOW & !WS_MAXIMIZEBOX,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                null_mut(),
                null_mut(),
                module,
                null(),
            );
            if hwnd.is_null() {
                return Err("Could not create consent window".into());
            }
            let mut window = Self {
                hwnd,
                hook: null_mut(),
                frame: None,
                stop_icon: None,
            };
            if WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) == 0 {
                return Err("Session monitoring unavailable".into());
            }
            if !state.whole || state.chat_computer.is_some() {
                window.hook = SetWinEventHook(
                    EVENT_OBJECT_DESTROY,
                    EVENT_OBJECT_DESTROY,
                    null_mut(),
                    Some(destroyed),
                    0,
                    0,
                    WINEVENT_SKIPOWNPROCESS,
                );
                if window.hook.is_null() {
                    return Err("Window lifetime monitoring unavailable".into());
                }
            }
            if state.chat_computer.is_some() {
                // Keep the session and desktop notifications without placing a
                // dialog over the application Mira needs to interact with.
                let restart = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
                if restart == 0 {
                    return Err("Taskbar session monitoring unavailable.".into());
                }
                // Restarting Explorer discards the icon. End control instead
                // of letting it continue without a local stop.
                TASKBAR_CREATED.set(restart);
                let mut tray = NOTIFYICONDATAW {
                    cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: hwnd,
                    uID: 1,
                    uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                    uCallbackMessage: STOP_ICON,
                    hIcon: class.hIcon,
                    ..Default::default()
                };
                let hotkey = RegisterHotKey(
                    hwnd,
                    i32::from(STOP),
                    MOD_ALT | MOD_CONTROL | MOD_NOREPEAT,
                    u32::from(VK_PAUSE),
                ) != 0;
                let tip = wide(if hotkey {
                    "Mira is using this PC. Click or press Ctrl+Alt+Pause to stop."
                } else {
                    "Mira is using this PC. Click to stop."
                });
                tray.szTip[..tip.len()].copy_from_slice(&tip);
                if tray.hIcon.is_null() || Shell_NotifyIconW(NIM_ADD, &tray) == 0 {
                    return Err("Computer use needs a local stop control.".into());
                }
                window.stop_icon = Some(tray);
                return Ok(window);
            }
            window.frame = Some(Frame::attach(hwnd, true, false)?);
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);
            Ok(window)
        }
    }
    pub fn bounds(&self) -> Result<windows::Win32::Foundation::RECT> {
        let r = self
            .frame
            .as_ref()
            .ok_or("Consent frame unavailable")?
            .content();
        Ok(windows::Win32::Foundation::RECT {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        })
    }
    /// Leave a movable Stop control on screen, but put the keyboard back
    /// where it was. Never steal focus if the operator has already moved on.
    pub fn share(&self, state: &State, previous: HWND, compact: bool) -> Result<()> {
        if compact && let Some(work) = work_area(self.hwnd) {
            COMPACT.set(true);
            let size = frame::minimum_size(self.hwnd, 414, 118);
            let margin = ui::px(self.hwnd, 16);
            let x = (work.right - margin - size.x).max(work.left);
            let y = (work.top + margin).min(work.bottom - size.y);
            if unsafe {
                SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    size.x,
                    size.y,
                    SWP_NOACTIVATE,
                )
            } == 0
            {
                return Err("Cannot place the local sharing controls".into());
            }
        }
        let focus = state
            .selected
            .filter(|_| state.control && !state.background)
            .map_or(previous, |i| state.windows[i].hwnd as HWND);
        if !focus.is_null()
            && unsafe { GetForegroundWindow() == self.hwnd && IsWindow(focus) != 0 }
        {
            unsafe {
                SetForegroundWindow(focus);
            }
        }
        Ok(())
    }
    pub fn title(&self, state: &State) {
        unsafe {
            SetWindowTextW(self.hwnd, wide(&state.title()).as_ptr());
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            if let Some(tray) = self.stop_icon.take() {
                Shell_NotifyIconW(NIM_DELETE, &tray);
                UnregisterHotKey(self.hwnd, i32::from(STOP));
            }
            if !self.hook.is_null() {
                UnhookWinEvent(self.hook);
            }
            self.frame.take();
            WTSUnRegisterSessionNotification(self.hwnd);
            DestroyWindow(self.hwnd);
        }
    }
}
const STOP: u16 = 101;
const ALLOW: u16 = 102;
const PICK: u16 = 103;
const CHECK: u16 = 104;
const BODY: u16 = 108;
const SS_NOPREFIX: u32 = 0x80;
fn scroll_info(h: HWND) -> SCROLLINFO {
    let mut info = SCROLLINFO {
        cbSize: size_of::<SCROLLINFO>() as u32,
        fMask: SIF_ALL,
        ..Default::default()
    };
    unsafe {
        GetScrollInfo(h, SB_VERT, &mut info);
    }
    info
}
fn scroll_to(h: HWND, previous: i32, next: i32) {
    let info = SCROLLINFO {
        cbSize: size_of::<SCROLLINFO>() as u32,
        fMask: SIF_POS,
        nPos: next,
        ..Default::default()
    };
    unsafe {
        let current = SetScrollInfo(h, SB_VERT, &info, 1);
        if current != previous {
            ScrollWindowEx(
                h,
                0,
                previous - current,
                null(),
                null(),
                null_mut(),
                null_mut(),
                SW_SCROLLCHILDREN | SW_INVALIDATE,
            );
        }
    }
}
unsafe extern "system" fn body_proc(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe {
        match msg {
            WM_ERASEBKGND => 1,
            WM_PAINT | WM_PRINTCLIENT => {
                paint_canvas(h, msg, w);
                0
            }
            WM_VSCROLL | WM_MOUSEWHEEL => {
                let si = scroll_info(h);
                let line = ui::px(h, 19);
                let next = if msg == WM_MOUSEWHEEL {
                    si.nPos - ((w >> 16) as i16 as i32) * 3 * line / 120
                } else {
                    match w as u16 as i32 {
                        SB_LINEUP => si.nPos - line,
                        SB_LINEDOWN => si.nPos + line,
                        SB_PAGEUP => si.nPos - si.nPage as i32,
                        SB_PAGEDOWN => si.nPos + si.nPage as i32,
                        SB_THUMBPOSITION | SB_THUMBTRACK => si.nTrackPos,
                        SB_TOP => 0,
                        SB_BOTTOM => si.nMax,
                        _ => si.nPos,
                    }
                };
                scroll_to(h, si.nPos, next);
                0
            }
            WM_COMMAND => {
                // Keep the real selection and permission controls visible while tabbing.
                if l != 0 && matches!((w >> 16) as u32, CBN_SETFOCUS | BN_SETFOCUS) {
                    let mut child = RECT::default();
                    let mut page = RECT::default();
                    GetWindowRect(l as HWND, &mut child);
                    MapWindowPoints(null_mut(), h, (&raw mut child).cast(), 2);
                    GetClientRect(h, &mut page);
                    let offset = scroll_info(h).nPos;
                    if child.top < 0 {
                        scroll_to(h, offset, offset + child.top)
                    } else if child.bottom > page.bottom {
                        scroll_to(h, offset, offset + child.bottom - page.bottom)
                    }
                }
                SendMessageW(GetParent(h), msg, w, l)
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLORLISTBOX => {
                SendMessageW(GetParent(h), msg, w, l)
            }
            _ => DefWindowProcW(h, msg, w, l),
        }
    }
}
fn body_window(parent: HWND) -> Result<HWND> {
    unsafe {
        let name = wide("Homelab.Consent.Recovery.Body");
        let module = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(body_proc),
            hInstance: module,
            lpszClassName: name.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err("Could not register the native consent view".into());
        }
        let h = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            name.as_ptr(),
            null(),
            WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
            0,
            0,
            1,
            1,
            parent,
            BODY as usize as HMENU,
            module,
            null(),
        );
        if h.is_null() {
            return Err("Could not create native consent view".into());
        }
        Ok(h)
    }
}
fn outer_bounds(h: HWND) -> Result<RECT> {
    let mut r = RECT::default();
    if unsafe { GetWindowRect(h, &mut r) } == 0 {
        return Err("Could not measure consent window".into());
    }
    Ok(r)
}
fn fit_window(
    h: HWND,
    outer: RECT,
    work: Option<RECT>,
    client_height: i32,
    center: bool,
) -> Result<()> {
    let mut client = RECT::default();
    unsafe {
        GetClientRect(h, &mut client);
    }
    let mut width = outer.right - outer.left;
    let old_height = outer.bottom - outer.top;
    let mut height = client_height + old_height - client.bottom;
    if let Some(area) = work {
        width = width.min(area.right - area.left);
        height = height.min(area.bottom - area.top);
    }
    let mut x = outer.left;
    let mut y = outer.top + if center { (old_height - height) / 2 } else { 0 };
    if let Some(area) = work {
        x = x.clamp(area.left, area.right - width);
        y = y.clamp(area.top, area.bottom - height);
    }
    if (x, y, width, height)
        != (outer.left, outer.top, outer.right - outer.left, old_height)
        && unsafe {
            SetWindowPos(
                h,
                null_mut(),
                x,
                y,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            )
        } == 0
    {
        return Err("Could not resize native consent window".into());
    }
    Ok(())
}
pub(super) struct Recovery {
    body: HWND,
    first_layout: Cell<bool>,
    heading: HWND,
    detail: HWND,
    status: HWND,
    pick: HWND,
    check: HWND,
    allow: HWND,
    stop: HWND,
}
impl Recovery {
    pub fn new(window: &Window, state: &State) -> Result<Self> {
        let body = body_window(window.hwnd)?;
        let control = |class: &str, text: &str, id: u16, style: u32| -> Result<HWND> {
            let h = unsafe {
                CreateWindowExW(
                    0,
                    wide(class).as_ptr(),
                    wide(text).as_ptr(),
                    WS_CHILD | WS_VISIBLE | style,
                    0,
                    0,
                    0,
                    0,
                    if matches!(id, STOP | ALLOW) {
                        window.hwnd
                    } else {
                        body
                    },
                    id as usize as _,
                    GetModuleHandleW(null()),
                    null(),
                )
            };
            if h.is_null() {
                return Err("Could not create native consent controls".into());
            }
            unsafe {
                SendMessageW(h, WM_SETFONT, ui::font(h, 10, id == 105) as usize, 0);
            }
            Ok(h)
        };
        let page = Self {
            body,
            first_layout: Cell::new(true),
            heading: control("STATIC", "", 105, SS_NOPREFIX as _)?,
            detail: control("STATIC", "", 106, SS_NOPREFIX as _)?,
            status: control("STATIC", "", 107, SS_NOPREFIX as _)?,
            pick: control(
                "COMBOBOX",
                "Window to share",
                PICK,
                WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
            )?,
            check: control(
                "BUTTON",
                "",
                CHECK,
                WS_TABSTOP | (BS_AUTOCHECKBOX | BS_MULTILINE | BS_NOTIFY) as u32,
            )?,
            stop: control("BUTTON", "Decline", STOP, WS_TABSTOP | BS_OWNERDRAW as u32)?,
            allow: control(
                "BUTTON",
                if state.control {
                    "Allow control"
                } else {
                    "Allow viewing"
                },
                ALLOW,
                WS_TABSTOP | BS_OWNERDRAW as u32,
            )?,
        };
        unsafe {
            for h in [page.stop, page.allow] {
                ui::style_button(h);
            }
            if !ui::contrast() {
                SetWindowTheme(page.check, wide("").as_ptr(), wide("").as_ptr());
            }
            for w in &state.windows {
                SendMessageW(
                    page.pick,
                    CB_ADDSTRING,
                    0,
                    wide(&w.label()).as_ptr() as isize,
                );
            }
        }
        Ok(page)
    }
    fn index(&self) -> Option<usize> {
        usize::try_from(unsafe { SendMessageW(self.pick, CB_GETCURSEL, 0, 0) }).ok()
    }
    fn checked(&self) -> bool {
        unsafe { SendMessageW(self.check, BM_GETCHECK, 0, 0) == 1 }
    }
    fn enabled(&self, state: &State) -> bool {
        !state.active
            && (state.whole
                || self
                    .index()
                    .and_then(|i| state.windows.get(i))
                    .is_some_and(|w| !state.destroyed.contains(&w.hwnd)))
            && (!state.control || !state.whole || state.displays || self.checked())
    }
    pub fn action(&self, id: u16, from: HWND, state: &State) -> Option<String> {
        if id == STOP && from == self.stop {
            return Some("stop".into());
        }
        if id == ALLOW && from == self.allow && self.enabled(state) {
            return Some(format!(
                "allow:{}:{}",
                if state.whole {
                    "screen".into()
                } else {
                    self.index()?.to_string()
                },
                if self.checked() {
                    "yes"
                } else if state.control && !state.whole {
                    "background"
                } else {
                    "no"
                }
            ));
        }
        None
    }
    pub fn present(
        &self,
        window: &Window,
        state: &State,
        v: &serde_json::Value,
    ) -> Result<()> {
        let h = window.hwnd;
        if unsafe { IsIconic(h) } != 0 {
            return Ok(());
        }
        let outer = outer_bounds(h)?;
        let work = work_area(h);
        let bounds = window.bounds()?;
        let pad = ui::px(h, 20);
        let mut client = RECT::default();
        unsafe {
            GetClientRect(h, &mut client);
        }
        let nonclient_y = outer.bottom - outer.top - client.bottom;
        let cap = work.map_or(i32::MAX, |r| r.bottom - r.top - nonclient_y);
        let trim = work.map_or(0, |r| {
            (outer.right - outer.left - (r.right - r.left)).max(0)
        });
        let x = bounds.left + pad;
        let top = bounds.top + pad;
        let width = (bounds.right - x - pad - trim).max(1);
        let text = |key: &str| v[key].as_str().unwrap_or("");
        let mut description = format!("{}\r\n{}", state.origin, text("detail"));
        if !text("selected").is_empty() {
            description.push_str("\r\n");
            description.push_str(text("selected"));
        }
        let regular = ui::font(h, 10, false);
        let bold = ui::font(h, 10, true);
        let fields = [
            (self.heading, text("title"), bold, true),
            (self.detail, description.as_str(), regular, true),
            (self.pick, "", regular, !state.active && !state.whole),
            (
                self.check,
                text("foregroundLabel"),
                regular,
                !state.active && !text("foregroundLabel").is_empty(),
            ),
            (self.status, text("status"), regular, true),
        ];
        let dc = unsafe { GetDC(h) };
        if dc.is_null() {
            return Err("Consent layout unavailable".into());
        }
        for &(child, label, font, shown) in &fields {
            unsafe {
                SendMessageW(child, WM_SETFONT, font as usize, 0);
                if child != self.pick {
                    SetWindowTextW(child, wide(label).as_ptr());
                }
            }
            ui::visible(child, shown);
        }
        let measure = |width: i32| {
            let mut y = 0;
            let mut positions = Vec::with_capacity(fields.len());
            for &(child, label, font, shown) in &fields {
                if !shown {
                    continue;
                }
                if child == self.pick {
                    positions.push((child, ui::rect(0, y, width, ui::px(h, 220))));
                    y += ui::px(h, 30);
                } else {
                    y += ui::px(h, 4);
                    let text_width = if child == self.check {
                        width - ui::px(h, 20)
                    } else {
                        width
                    };
                    let height = ui::measure(
                        dc,
                        text_width.max(1),
                        label,
                        font,
                        DT_WORDBREAK | DT_EDITCONTROL,
                    )
                    .1
                    .max(ui::px(h, 19));
                    positions.push((child, ui::rect(0, y, width, height)));
                    y += height + ui::px(h, 8);
                }
            }
            (positions, y)
        };
        let stop = if state.active {
            "Stop access"
        } else {
            "Decline"
        };
        unsafe {
            SetWindowTextW(self.stop, wide(stop).as_ptr());
        }
        let mut buttons = Vec::with_capacity(2);
        for child in [self.stop, self.allow] {
            if child == self.allow && state.active {
                ui::visible(child, false);
                continue;
            }
            unsafe {
                SendMessageW(child, WM_SETFONT, regular as usize, 0);
            }
            let size =
                (ui::measure(dc, width, &ui::title(child), regular, DT_SINGLELINE).0
                    + ui::px(h, 24))
                .max(ui::px(h, 75));
            buttons.push((child, size));
        }
        let (mut positions, mut total) = measure(width);
        let row = ui::rect(x, top + total, width, ui::px(h, 30));
        let footer_height = ui::action_height(h, row, &buttons);
        // Include the custom frame gutter in the visible 20 DIP below the controls.
        let desired = row.top + footer_height + pad;
        let footer_top = (cap - pad - footer_height).min(row.top).max(bounds.top);
        let viewport = (footer_top - top).max(1);
        if desired > cap {
            let scrollbar = unsafe {
                GetSystemMetricsForDpi(SM_CXVSCROLL, GetDpiForWindow(h).max(96))
            };
            (positions, total) = measure((width - scrollbar).max(1));
        }
        unsafe {
            ReleaseDC(h, dc);
        }
        fit_window(h, outer, work, desired, self.first_layout.replace(false))?;
        ui::place_actions(h, ui::rect(x, footer_top, width, ui::px(h, 30)), &buttons);
        ui::place(self.body, ui::rect(x, top, width, viewport));
        let info = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_RANGE | SIF_POS | SIF_PAGE,
            nMin: 0,
            nMax: total - 1,
            nPage: viewport as u32,
            nPos: scroll_info(self.body).nPos,
            ..Default::default()
        };
        let offset = unsafe { SetScrollInfo(self.body, SB_VERT, &info, 1) };
        for (child, mut r) in positions {
            r.top -= offset;
            r.bottom -= offset;
            ui::place(child, r);
        }
        unsafe {
            EnableWindow(self.allow, i32::from(self.enabled(state)));
        }
        Ok(())
    }
}
