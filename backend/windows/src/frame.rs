//! Shared DPI-aware Win32 chrome for standalone desktop, browser and consent windows.
use crate::appearance::*;
use std::{
    cell::Cell,
    io,
    mem::size_of,
    ptr::{null, null_mut},
};
use windows::core::w;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

const PARTS: [u32; 3] = [HTCLOSE, HTMAXBUTTON, HTMINBUTTON];
const FRAME_ID: usize = 0x4d46;
struct Inner {
    hwnd: HWND,
    title: Cell<HWND>,
    buttons: [Cell<HWND>; 3],
    action: Cell<HWND>,
    bare: Cell<bool>,
    system: bool,
    native_top_grip: Option<Cell<i32>>,
    alive: Cell<bool>,
    hover: Cell<u32>,
    pressed: Cell<u32>,
    drag: std::cell::OnceCell<Box<dyn Fn()>>,
}
pub struct Frame(Box<Inner>);
fn set_border(hwnd: HWND) -> bool {
    let ink = if contrast() { u32::MAX } else { BORDER };
    unsafe {
        DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR as u32, (&raw const ink).cast(), 4)
            >= 0
    }
}
fn part(
    parent: HWND,
    class: *const u16,
    label: &str,
    style: u32,
    id: usize,
) -> io::Result<HWND> {
    let h = unsafe {
        CreateWindowExW(
            0,
            class,
            wide(label).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            0,
            0,
            1,
            1,
            parent,
            id as HMENU,
            GetModuleHandleW(null()),
            null(),
        )
    };
    if h.is_null() {
        return Err(io::Error::last_os_error());
    }
    if unsafe { SetWindowSubclass(h, Some(transparent), FRAME_ID, 0) } == 0 {
        unsafe {
            DestroyWindow(h);
        }
        return Err(io::Error::last_os_error());
    }
    Ok(h)
}
unsafe extern "system" fn transparent(
    h: HWND,
    msg: u32,
    w: usize,
    l: isize,
    _: usize,
    _: usize,
) -> isize {
    if msg == WM_NCHITTEST {
        return HTTRANSPARENT as isize;
    }
    unsafe { DefSubclassProc(h, msg, w, l) }
}
impl Frame {
    /// Leaves the caption empty for a window whose content already shows its name
    /// and mark. The window keeps its title for the taskbar and assistive tools.
    pub fn bare(&self) {
        self.0.bare.set(true);
        invalidate(self.0.title.get());
    }
    /// The owner must keep this object on the window's creating thread.
    #[allow(clippy::not_unsafe_ptr_arg_deref)]
    pub fn attach(hwnd: HWND, minimize: bool, maximize: bool) -> io::Result<Self> {
        // Maximizable windows keep the native resize borders outside the client area.
        // Smaller dialogs retain their custom inset and sizing rules.
        let system_resize_border = maximize;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            style &= !(WS_CAPTION | WS_POPUP | WS_MINIMIZEBOX | WS_MAXIMIZEBOX);
            style |= WS_THICKFRAME | WS_SYSMENU | WS_CLIPCHILDREN;
            if minimize {
                style |= WS_MINIMIZEBOX
            }
            if maximize {
                style |= WS_MAXIMIZEBOX
            }
            SetWindowLongPtrW(hwnd, GWL_STYLE, style as isize);
            let yes = 1u32;
            let round = 2u32;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&raw const yes).cast(),
                4,
            );
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const round).cast(),
                4,
            );
            let system = set_border(hwnd);
            if !system {
                let margins = MARGINS {
                    cxLeftWidth: 1,
                    cxRightWidth: 1,
                    cyTopHeight: 1,
                    cyBottomHeight: 1,
                };
                DwmExtendFrameIntoClientArea(hwnd, &margins);
            }
            let frame = Self(Box::new(Inner {
                hwnd,
                title: Cell::new(null_mut()),
                buttons: Default::default(),
                action: Cell::new(null_mut()),
                bare: Cell::new(false),
                system,
                native_top_grip: system_resize_border.then(Cell::default),
                alive: Cell::new(true),
                hover: Cell::new(0),
                pressed: Cell::new(0),
                drag: Default::default(),
            }));
            if SetWindowSubclass(
                hwnd,
                Some(dispatch),
                FRAME_ID,
                (&*frame.0 as *const Inner) as usize,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            frame
                .0
                .title
                .set(part(hwnd, w!("STATIC").as_ptr(), "", 13, 0x5100)?);
            for (i, (enabled, label)) in [
                (true, "Close"),
                (maximize, "Maximize"),
                (minimize, "Minimize"),
            ]
            .into_iter()
            .enumerate()
            {
                if enabled {
                    frame.0.buttons[i].set(part(
                        hwnd,
                        w!("BUTTON").as_ptr(),
                        label,
                        BS_OWNERDRAW as u32,
                        0x5101 + i,
                    )?);
                }
            }
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED
                    | SWP_NOACTIVATE
                    | SWP_NOMOVE
                    | SWP_NOSIZE
                    | SWP_NOZORDER,
            );
            frame.0.layout();
            Ok(frame)
        }
    }
    // DefWindowProc owns a nested message loop while the frame is dragged.
    // Keep the application's normal queue moving without re-entering an active tick.
    pub(crate) fn during_drag(&self, work: impl Fn() + 'static) {
        let _ = self.0.drag.set(Box::new(work));
    }
    pub fn content(&self) -> RECT {
        self.0.content()
    }
    pub(crate) fn action(&self, action: HWND) {
        if self.0.action.replace(action) != action {
            self.0.layout();
        }
    }
}
impl Drop for Frame {
    fn drop(&mut self) {
        if self.0.alive.replace(false) {
            unsafe {
                RemoveWindowSubclass(self.0.hwnd, Some(dispatch), FRAME_ID);
                for h in std::iter::once(&self.0.title).chain(&self.0.buttons) {
                    if !h.get().is_null() {
                        DestroyWindow(h.get());
                    }
                }
            }
        }
    }
}
impl Inner {
    fn area(&self) -> RECT {
        let mut r = RECT::default();
        unsafe {
            GetClientRect(self.hwnd, &mut r);
        }
        r
    }
    fn edge(&self) -> i32 {
        if unsafe { IsZoomed(self.hwnd) } != 0 {
            0
        } else if self.native_top_grip.is_some() {
            // Without a DWM outline, keep one client pixel clear of the WebView.
            i32::from(!self.system)
        } else {
            px(self.hwnd, 6)
        }
    }
    fn caption(&self) -> RECT {
        let r = self.area();
        let edge = self.edge();
        rect(
            edge,
            if edge != 0 && !self.system { 1 } else { 0 },
            r.right - 2 * edge,
            px(self.hwnd, 34),
        )
    }
    fn content(&self) -> RECT {
        let r = self.area();
        let cap = self.caption();
        RECT {
            left: cap.left,
            right: cap.right,
            top: cap.bottom,
            bottom: r.bottom - self.edge(),
        }
    }
    fn layout(&self) {
        let cap = self.caption();
        let w = px(self.hwnd, 44);
        let mut right = cap.right;
        for (i, button) in self.buttons.iter().enumerate() {
            let b = button.get();
            if b.is_null() {
                continue;
            }
            right -= w;
            place(b, rect(right, cap.top, w, cap.bottom - cap.top));
            if i == 1 {
                let text = if unsafe { IsZoomed(self.hwnd) } != 0 {
                    "Restore"
                } else {
                    "Maximize"
                };
                if title(b) != text {
                    unsafe {
                        SetWindowTextW(b, wide(text).as_ptr());
                    }
                }
            }
            invalidate(b);
        }
        let action = self.action.get();
        if !action.is_null() {
            let width = px(self.hwnd, 34);
            let margin = px(self.hwnd, 3);
            place(
                action,
                rect(
                    right - width - margin,
                    cap.top + margin,
                    width,
                    cap.bottom - cap.top - margin * 2,
                ),
            );
            right -= width + margin * 2;
        }
        if !self.title.get().is_null() {
            place(
                self.title.get(),
                rect(cap.left, cap.top, right - cap.left, cap.bottom - cap.top),
            );
            invalidate(self.title.get());
        }
        invalidate(self.hwnd);
    }
    fn hit(&self, p: POINT) -> u32 {
        let cap = self.caption();
        // The window paints its caption over the native top resize area.
        if let Some(grip) = self.native_top_grip.as_ref().map(Cell::get)
            && (0..grip).contains(&p.y)
        {
            return top_resize(p.x, cap.right, grip);
        }
        let mut right = cap.right;
        if p.y >= cap.top && p.y < cap.bottom && p.x >= cap.left && p.x < cap.right {
            for (i, b) in self.buttons.iter().enumerate() {
                if !b.get().is_null() {
                    right -= px(self.hwnd, 44);
                    if p.x >= right {
                        return PARTS[i];
                    }
                }
            }
            let margin = px(self.hwnd, 3);
            if !self.action.get().is_null()
                && p.x >= right - px(self.hwnd, 34) - margin
                && p.x < right - margin
                && p.y >= cap.top + margin
                && p.y < cap.bottom - margin
            {
                return HTCLIENT;
            }
        }
        let r = self.area();
        let e = self.edge();
        let left = p.x < e;
        let right = p.x >= r.right - e;
        if e > 0 {
            if p.y < e {
                return top_resize(p.x, r.right, e);
            }
            if p.y >= r.bottom - e {
                return if left {
                    HTBOTTOMLEFT
                } else if right {
                    HTBOTTOMRIGHT
                } else {
                    HTBOTTOM
                };
            }
            if left {
                return HTLEFT;
            }
            if right {
                return HTRIGHT;
            }
        }
        if p.y >= cap.top && p.y < cap.bottom {
            HTCAPTION
        } else {
            HTCLIENT
        }
    }
    fn hover(&self, hit: u32) {
        let prev = self.hover.replace(hit);
        if prev != hit {
            for (i, b) in self.buttons.iter().enumerate() {
                if !b.get().is_null() && (PARTS[i] == prev || PARTS[i] == hit) {
                    invalidate(b.get())
                }
            }
        }
    }
    fn execute(&self, hit: u32) {
        let command = match hit {
            HTCLOSE => SC_CLOSE,
            HTMINBUTTON => SC_MINIMIZE,
            HTMAXBUTTON if unsafe { IsZoomed(self.hwnd) } != 0 => SC_RESTORE,
            HTMAXBUTTON => SC_MAXIMIZE,
            _ => return,
        };
        unsafe {
            SendMessageW(self.hwnd, WM_SYSCOMMAND, command as usize, 0);
        }
    }
    fn chrome(&self, dc: HDC) {
        let r = self.area();
        let c = self.caption();
        let col = color(CANVAS, COLOR_WINDOW);
        for edge in [
            rect(0, 0, c.left, r.bottom),
            rect(c.right, 0, r.right - c.right, r.bottom),
            rect(0, r.bottom - self.edge(), r.right, self.edge()),
            rect(0, 0, r.right, c.bottom),
        ] {
            fill(dc, edge, col);
        }
        fill(
            dc,
            rect(c.left, c.bottom - 1, c.right - c.left, 1),
            color(BORDER, COLOR_WINDOWFRAME),
        );
        if !self.system && self.edge() > 0 {
            unsafe {
                let brush = CreateSolidBrush(color(BORDER, COLOR_WINDOWFRAME));
                FrameRect(dc, &r, brush);
                DeleteObject(brush);
            }
        }
    }
    fn draw(&self, item: &DRAWITEMSTRUCT) -> bool {
        let h = item.hwndItem;
        let dc = item.hDC;
        let r = item.rcItem;
        let hwnd = self.hwnd;
        let fg = color(TEXT, COLOR_WINDOWTEXT);
        let base = color(CANVAS, COLOR_WINDOW);
        let width = r.right - r.left;
        let height = r.bottom - r.top;
        if h == self.title.get() {
            fill(dc, r, base);
            if self.bare.get() {
                fill(
                    dc,
                    rect(0, height - 1, width, 1),
                    color(BORDER, COLOR_WINDOWFRAME),
                );
                return true;
            }
            let s = px(hwnd, 22);
            let x = px(hwnd, 8);
            unsafe {
                let icon = GetClassLongPtrW(hwnd, GCLP_HICON) as HICON;
                if !icon.is_null() {
                    DrawIconEx(
                        dc,
                        x,
                        (height - s) / 2,
                        icon,
                        s,
                        s,
                        0,
                        null_mut(),
                        DI_NORMAL,
                    );
                }
            }
            let left = x + s + px(hwnd, 10);
            write_text(
                dc,
                &mut rect(left, 0, width - left, height),
                &title(hwnd),
                fg,
                font(hwnd, 10, false),
                DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        } else if let Some(index) = self.buttons.iter().position(|b| b.get() == h) {
            let hit = PARTS[index];
            let focus =
                item.itemState & ODS_FOCUS != 0 && item.itemState & ODS_NOFOCUSRECT == 0;
            let bg = if self.hover.get() == hit || focus {
                color(
                    if hit == HTCLOSE {
                        rgb(185, 40, 53)
                    } else {
                        RAISED
                    },
                    COLOR_HIGHLIGHT,
                )
            } else {
                base
            };
            fill(dc, r, bg);
            let s = px(hwnd, 10);
            let x = (width - s) / 2;
            let y = (height - s) / 2;
            let p = px(hwnd, 1).max(1);
            unsafe {
                let pen = CreatePen(PS_SOLID, p, fg);
                let old = SelectObject(dc, pen);
                let brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
                let line = |a, b, c, d| {
                    MoveToEx(dc, a, b, null_mut());
                    LineTo(dc, c, d);
                    SetPixelV(dc, c, d, fg);
                };
                match hit {
                    HTMINBUTTON => line(x, y + s / 2, x + s, y + s / 2),
                    HTCLOSE => {
                        line(x, y, x + s, y + s);
                        line(x + s, y, x, y + s);
                    }
                    _ if IsZoomed(hwnd) != 0 => {
                        let o = px(hwnd, 3);
                        Rectangle(dc, x + o, y, x + s + 1, y + s - o + 1);
                        fill(dc, rect(x, y + o, s - o + 1, s - o + 1), bg);
                        Rectangle(dc, x, y + o, x + s - o + 1, y + s + 1);
                    }
                    _ => {
                        Rectangle(dc, x, y, x + s + 1, y + s + 1);
                    }
                }
                SelectObject(dc, brush);
                SelectObject(dc, old);
                DeleteObject(pen);
                if focus {
                    DrawFocusRect(dc, &inset(r, px(hwnd, 4)));
                }
            }
        } else {
            return false;
        }
        fill(
            dc,
            rect(0, height - 1, width, 1),
            color(BORDER, COLOR_WINDOWFRAME),
        );
        true
    }
}
fn point(l: isize) -> POINT {
    POINT {
        x: l as i16 as i32,
        y: (l >> 16) as i16 as i32,
    }
}
fn monitor(hwnd: HWND) -> Option<MONITORINFO> {
    unsafe {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        (GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info)
            != 0)
            .then_some(info)
    }
}
fn primary_work_area() -> Option<RECT> {
    let mut r = RECT::default();
    let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut r).cast(), 0) };
    (ok != 0 && r.right > r.left && r.bottom > r.top).then_some(r)
}

pub(crate) fn work_area(hwnd: HWND) -> Option<RECT> {
    monitor(hwnd)
        .map(|info| info.rcWork)
        .or_else(primary_work_area)
}

pub(crate) fn minimum_size(hwnd: HWND, width: i32, height: i32) -> POINT {
    let mut size = POINT {
        x: px(hwnd, width),
        y: px(hwnd, height),
    };
    if let Some(work) = work_area(hwnd) {
        size.x = size.x.min(work.right - work.left);
        size.y = size.y.min(work.bottom - work.top);
    }
    size
}

fn centered(work: RECT, width: i32, height: i32) -> RECT {
    let w = width.min(work.right - work.left);
    let h = height.min(work.bottom - work.top);
    rect(
        work.left + (work.right - work.left - w) / 2,
        work.top + (work.bottom - work.top - h) / 2,
        w,
        h,
    )
}

/// Center a standalone window on the primary display without covering the taskbar.
pub(crate) fn initial_bounds(width: i32, height: i32) -> RECT {
    let dpi = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForSystem() }.max(96) as i32;
    let scale = |v: i32| (v * dpi + 48) / 96;
    let work = primary_work_area().unwrap_or_else(|| unsafe {
        rect(
            0,
            0,
            GetSystemMetrics(SM_CXSCREEN),
            GetSystemMetrics(SM_CYSCREEN),
        )
    });
    centered(work, scale(width), scale(height))
}

fn top_resize(x: i32, width: i32, grip: i32) -> u32 {
    if x < grip {
        HTTOPLEFT
    } else if x >= width - grip {
        HTTOPRIGHT
    } else {
        HTTOP
    }
}
unsafe extern "system" fn dispatch(
    hwnd: HWND,
    m: u32,
    w: usize,
    l: isize,
    _: usize,
    data: usize,
) -> isize {
    let f = unsafe { &*(data as *const Inner) };
    unsafe {
        match m {
            WM_NCDESTROY => {
                f.alive.set(false);
                RemoveWindowSubclass(hwnd, Some(dispatch), FRAME_ID);
            }
            WM_NCCALCSIZE if l != 0 => {
                let r = &mut *(l as *mut RECT);
                if IsZoomed(hwnd) != 0 {
                    if let Some(mon) = monitor(hwnd) {
                        r.left = r.left.max(mon.rcWork.left);
                        r.top = r.top.max(mon.rcWork.top);
                        r.right = r.right.min(mon.rcWork.right);
                        r.bottom = r.bottom.min(mon.rcWork.bottom);
                    }
                    if let Some(grip) = &f.native_top_grip {
                        grip.set(0);
                    }
                } else if let Some(grip) = &f.native_top_grip {
                    // DWM clips the side and bottom resize borders, but leaves the top visible.
                    let top = r.top + i32::from(f.system);
                    DefSubclassProc(hwnd, m, w, l);
                    let r = &mut *(l as *mut RECT);
                    grip.set((r.top - top).max(0));
                    r.top = top.min(r.bottom);
                } else if f.system && r.right - r.left > 2 && r.bottom - r.top > 2 {
                    *r = inset(*r, 1);
                }
                return 0;
            }
            WM_GETMINMAXINFO if l != 0 => {
                let result = DefSubclassProc(hwnd, m, w, l);
                if let Some(mon) = monitor(hwnd) {
                    let mm = &mut *(l as *mut MINMAXINFO);
                    mm.ptMaxPosition = POINT {
                        x: mon.rcWork.left - mon.rcMonitor.left,
                        y: mon.rcWork.top - mon.rcMonitor.top,
                    };
                    mm.ptMaxSize = POINT {
                        x: mon.rcWork.right - mon.rcWork.left,
                        y: mon.rcWork.bottom - mon.rcWork.top,
                    };
                }
                return result;
            }
            WM_NCPAINT => return 0,
            WM_NCACTIVATE => return 1,
            WM_NCHITTEST => {
                let mut p = point(l);
                ScreenToClient(hwnd, &mut p);
                if f.native_top_grip.is_some() && PtInRect(&f.area(), p) == 0 {
                    return DefSubclassProc(hwnd, m, w, l);
                }
                return f.hit(p) as isize;
            }
            WM_NCMOUSEMOVE => {
                let mut p = point(l);
                ScreenToClient(hwnd, &mut p);
                f.hover(f.hit(p));
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_NONCLIENT | TME_LEAVE,
                    hwndTrack: hwnd,
                    ..Default::default()
                };
                TrackMouseEvent(&mut track);
            }
            WM_NCMOUSELEAVE | WM_MOUSEMOVE if f.pressed.get() == 0 => f.hover(0),
            WM_NCLBUTTONDOWN if PARTS.contains(&(w as u32)) => {
                f.pressed.set(w as u32);
                SetCapture(hwnd);
                return 0;
            }
            WM_LBUTTONUP if f.pressed.get() != 0 => {
                let pressed = f.pressed.replace(0);
                ReleaseCapture();
                f.hover(0);
                if f.hit(point(l)) == pressed {
                    f.execute(pressed);
                }
                return 0;
            }
            WM_CAPTURECHANGED => {
                f.pressed.set(0);
                f.hover(0);
            }
            WM_COMMAND if l != 0 && w >> 16 == BN_CLICKED as usize => {
                if let Some(i) = f.buttons.iter().position(|b| b.get() == l as HWND) {
                    f.execute(PARTS[i]);
                    return 0;
                }
            }
            WM_DRAWITEM if l != 0 => {
                if f.draw(&*(l as *const DRAWITEMSTRUCT)) {
                    return 1;
                }
            }
            WM_ENTERSIZEMOVE if f.drag.get().is_some() => {
                SetTimer(hwnd, FRAME_ID, 16, None);
            }
            WM_TIMER if w == FRAME_ID => {
                if let Some(work) = f.drag.get() {
                    work();
                }
                return 0;
            }
            WM_EXITSIZEMOVE => {
                KillTimer(hwnd, FRAME_ID);
            }
            WM_SIZE | WM_DPICHANGED => {
                let v = DefSubclassProc(hwnd, m, w, l);
                f.layout();
                return v;
            }
            WM_SETTEXT => {
                let v = DefSubclassProc(hwnd, m, w, l);
                invalidate(f.title.get());
                return v;
            }
            WM_SYSCOLORCHANGE | WM_SETTINGCHANGE => {
                set_border(hwnd);
                f.layout();
            }
            WM_PAINT => {
                let v = DefSubclassProc(hwnd, m, w, l);
                let dc = GetDC(hwnd);
                if !dc.is_null() {
                    f.chrome(dc);
                    ReleaseDC(hwnd, dc);
                }
                return v;
            }
            WM_PRINTCLIENT => {
                let v = DefSubclassProc(hwnd, m, w, l);
                f.chrome(w as HDC);
                return v;
            }
            _ => {}
        }
        DefSubclassProc(hwnd, m, w, l)
    }
}
