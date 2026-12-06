use std::cell::Cell;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{
            DC_BRUSH, FillRect, GetMonitorInfoW, GetStockObject, HBRUSH, HDC,
            MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO,
            MonitorFromRect, MonitorFromWindow, SetDCBrushColor,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
                SetProcessDpiAwarenessContext,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, Result, w},
};
thread_local! {
    static CLOSE_REQUESTED:Cell<bool>=const{Cell::new(false)};
    static CLAIM_REQUESTED:Cell<bool>=const{Cell::new(false)};
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE => {
            CLOSE_REQUESTED.set(true);
            LRESULT(0)
        }
        WM_GETMINMAXINFO if l.0 != 0 => {
            let info = unsafe { &mut *(l.0 as *mut MINMAXINFO) };
            let scale = unsafe { GetDpiForWindow(hwnd) }.max(96) as i32;
            info.ptMinTrackSize.x = 340 * scale / 96;
            info.ptMinTrackSize.y = 220 * scale / 96;
            LRESULT(0)
        }
        WM_ENTERSIZEMOVE | WM_ACTIVATE
            if msg == WM_ENTERSIZEMOVE || w.0 & 0xffff != WA_INACTIVE as usize =>
        {
            CLAIM_REQUESTED.set(true);
            unsafe { DefWindowProcW(hwnd, msg, w, l) }
        }
        WM_DPICHANGED if l.0 != 0 => {
            let r = unsafe { *(l.0 as *const RECT) };
            let _ = unsafe {
                SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}
unsafe extern "system" fn canvas_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    if let Some(result) = super::composition::dispatch(hwnd, msg, w, l) {
        return result;
    }
    if msg == WM_ERASEBKGND {
        if let Ok(area) = bounds(hwnd) {
            unsafe {
                let dc = HDC(w.0 as _);
                SetDCBrushColor(dc, windows::Win32::Foundation::COLORREF(0x00130e0b));
                FillRect(dc, &area, HBRUSH(GetStockObject(DC_BRUSH).0));
            }
        }
        LRESULT(1)
    } else {
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    }
}
pub struct Window {
    pub host: HWND,
    pub pages: HWND,
    pub controls: HWND,
    pub sites: HWND,
    pub stage: Option<super::composition::Stage>,
    pub(super) frame: crate::frame::Frame,
    placement: Cell<Option<(RECT, i32, bool)>>,
    site_size: Cell<Option<(i32, i32)>>,
    previous: Cell<Option<(RECT, bool)>>,
    visible: Cell<bool>,
    title: std::cell::RefCell<String>,
}
impl Window {
    pub fn new() -> super::page::Result<Self> {
        unsafe {
            let _ =
                SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let instance = GetModuleHandleW(None)?;
            let class = w!("Homelab.IsolatedBrowser");
            let wc = WNDCLASSW {
                hInstance: instance.into(),
                lpfnWndProc: Some(proc),
                lpszClassName: class,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hIcon: LoadIconW(Some(instance.into()), PCWSTR(1usize as _))?,
                ..Default::default()
            };
            if RegisterClassW(&wc) == 0 {
                return Err(windows::core::Error::from_thread().into());
            }
            let canvas = w!("Homelab.BrowserCanvas");
            let pane = WNDCLASSW {
                hInstance: instance.into(),
                style: CS_DBLCLKS,
                lpfnWndProc: Some(canvas_proc),
                lpszClassName: canvas,
                hCursor: wc.hCursor,
                ..Default::default()
            };
            if RegisterClassW(&pane) == 0 {
                return Err(windows::core::Error::from_thread().into());
            }
            let host = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class,
                w!("Homelab browser"),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                1280,
                800,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            let child = |parent: HWND| {
                CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    canvas,
                    PCWSTR::null(),
                    WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                    0,
                    0,
                    1,
                    1,
                    Some(parent),
                    None,
                    Some(instance.into()),
                    None,
                )
            };
            let assembled = (|| -> super::page::Result<Self> {
                let frame = crate::frame::Frame::attach(host.0, true, true)?;
                let pages = child(host)?;
                let sites = child(pages)?;
                let controls = child(host)?;
                Ok(Self {
                    host,
                    pages,
                    sites,
                    stage: super::composition::Stage::new(sites).ok(),
                    controls,
                    frame,
                    previous: Default::default(),
                    visible: Default::default(),
                    title: Default::default(),
                    placement: Default::default(),
                    site_size: Default::default(),
                })
            })();
            if assembled.is_err() {
                let _ = DestroyWindow(host);
            }
            assembled
        }
    }
    pub fn layout(&self, detached: bool, toolbar: i32, embedded: bool) -> Result<RECT> {
        let area = if detached {
            let r = self.frame.content();
            RECT {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            }
        } else {
            bounds(self.host)?
        };
        let width = (area.right - area.left).max(1);
        let height = (area.bottom - area.top).max(1);
        let top = toolbar.clamp(0, height);
        let state = (area, top, embedded);
        if self.placement.get() != Some(state) {
            unsafe {
                let _ =
                    ShowWindow(self.controls, if top > 0 { SW_SHOWNA } else { SW_HIDE });
            }
            if top > 0 {
                place(self.controls, area.left, area.top, width, top)?;
            }
            if !embedded {
                place(self.pages, area.left, area.top + top, width, height - top)?;
            }
            self.placement.set(Some(state));
        }
        let r = bounds(self.pages)?;
        let size = (r.right, r.bottom);
        if self.site_size.get() != Some(size) {
            place(self.sites, 0, 0, r.right, r.bottom)?;
            self.site_size.set(Some(size));
        }
        Ok(r)
    }
    pub fn set_title(&self, url: &str) -> Result<()> {
        let title = if super::runtime::website(url) {
            format!(
                "Homelab browser  ·  {}",
                url::Url::parse(url)
                    .map(|u| u.origin().ascii_serialization())
                    .unwrap_or_default()
            )
        } else {
            "Homelab browser".to_string()
        };
        if *self.title.borrow() != title {
            unsafe { SetWindowTextW(self.host, &windows::core::HSTRING::from(&title)) }?;
            *self.title.borrow_mut() = title;
        }
        Ok(())
    }
    pub fn visible_page(&self) -> bool {
        unsafe {
            let root = GetAncestor(self.pages, GA_ROOT);
            !root.0.is_null()
                && IsWindowVisible(self.pages).as_bool()
                && !IsIconic(root).as_bool()
                && GetForegroundWindow() == root
        }
    }
    pub fn take_claim(&self) -> bool {
        CLAIM_REQUESTED.replace(false)
    }
    fn taskbar(&self, visible: bool) {
        unsafe {
            let old = GetWindowLongPtrW(self.host, GWL_EXSTYLE);
            let style = (old & !((WS_EX_APPWINDOW.0 | WS_EX_TOOLWINDOW.0) as isize))
                | (if visible {
                    WS_EX_APPWINDOW
                } else {
                    WS_EX_TOOLWINDOW
                })
                .0 as isize;
            if style != old {
                SetWindowLongPtrW(self.host, GWL_EXSTYLE, style);
            }
        }
    }
    pub fn foreground(&self, opener: HWND) -> Result<bool> {
        unsafe {
            if !self.visible.get() {
                let prior = self.previous.get();
                let mut r = prior.map(|p| p.0).unwrap_or(RECT {
                    left: 0,
                    top: 0,
                    right: 1280,
                    bottom: 800,
                });
                let mut mon = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                let monitor = if prior.is_some() || opener.0.is_null() {
                    MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST)
                } else {
                    MonitorFromWindow(opener, MONITOR_DEFAULTTONEAREST)
                };
                if !GetMonitorInfoW(monitor, &mut mon).as_bool() {
                    return Err(windows::core::Error::from_thread());
                }
                let area = mon.rcWork;
                let width = (r.right - r.left)
                    .max(1)
                    .min((area.right - area.left).max(1));
                let height = (r.bottom - r.top)
                    .max(1)
                    .min((area.bottom - area.top).max(1));
                r.left = if prior.is_none() {
                    (area.left + area.right - width) / 2
                } else {
                    r.left.clamp(area.left, area.right - width)
                };
                r.top = if prior.is_none() {
                    (area.top + area.bottom - height) / 2
                } else {
                    r.top.clamp(area.top, area.bottom - height)
                };
                SetWindowPos(
                    self.host,
                    None,
                    r.left,
                    r.top,
                    width,
                    height,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )?;
                if MonitorFromWindow(self.host, MONITOR_DEFAULTTONULL) != monitor {
                    return Err(windows::Win32::Foundation::E_FAIL.into());
                }
                self.visible.set(true);
                self.taskbar(true);
                let _ = ShowWindow(
                    self.host,
                    if prior.is_some_and(|p| p.1) {
                        SW_SHOWMAXIMIZED
                    } else {
                        SW_SHOW
                    },
                );
            } else if IsIconic(self.host).as_bool() {
                let _ = ShowWindow(self.host, SW_RESTORE);
            }
            // An explicit Open on PC also raises an existing background window.
            let _ = SetWindowPos(
                self.host,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            let _ = SetForegroundWindow(self.host);
            if GetForegroundWindow() == self.host {
                return Ok(true);
            }
            let info = FLASHWINFO {
                cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
                hwnd: self.host,
                dwFlags: FLASHW_ALL,
                uCount: 5,
                dwTimeout: 0,
            };
            let _ = FlashWindowEx(&info);
            Ok(false)
        }
    }
    pub fn hide(&self) {
        unsafe {
            if self.visible.replace(false) {
                let mut pos = WINDOWPLACEMENT {
                    length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                if GetWindowPlacement(self.host, &mut pos).is_ok() {
                    let mut r = RECT::default();
                    let max = IsZoomed(self.host).as_bool();
                    if max
                        || IsIconic(self.host).as_bool()
                        || GetWindowRect(self.host, &mut r).is_err()
                    {
                        r = pos.rcNormalPosition;
                    }
                    self.previous.set(Some((r, max)));
                }
            }
            let _ = ShowWindow(self.host, SW_HIDE);
            self.taskbar(false);
            let _ = SetWindowPos(
                self.host,
                None,
                0,
                0,
                1280,
                800,
                SWP_NOZORDER | SWP_NOMOVE | SWP_NOACTIVATE,
            );
            use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
            let focus = GetFocus();
            if focus == self.host || IsChild(self.host, focus).as_bool() {
                let _ = SetFocus(None);
            }
        }
    }
    pub fn close_requested(&self) -> bool {
        CLOSE_REQUESTED.replace(false)
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.host);
        }
    }
}
pub fn bounds(hwnd: HWND) -> Result<RECT> {
    let mut r = RECT::default();
    unsafe { GetClientRect(hwnd, &mut r) }?;
    Ok(r)
}
pub fn place(hwnd: HWND, x: i32, y: i32, w: i32, h: i32) -> Result<()> {
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            x,
            y,
            w.max(1),
            h.max(1),
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
    }
}
