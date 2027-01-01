//! A private, short-lived visual aid. Its only operations are drawing and dismissal.
mod paint;
use super::request::State;
use crate::{appearance::wide, worker::layout::Rect};
use serde::Deserialize;
use serde_json::Value;
use std::{
    mem::MaybeUninit,
    ptr::{NonNull, null, null_mut},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT, SIZE},
    Graphics::{Dwm::*, Gdi::*},
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Mark {
    x: u16,
    y: u16,
    width: Option<u16>,
    height: Option<u16>,
    frame_width: u16,
    frame_height: u16,
}

fn visible_window(hwnd: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    if unsafe {
        GetForegroundWindow() != hwnd
            || IsIconic(hwnd) != 0
            || DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS as _,
                (&raw mut r).cast(),
                size_of::<RECT>() as u32,
            ) < 0
    } {
        return None;
    }
    // Windows Graphics Capture includes the visible DWM frame minus one pixel on each side.
    let w = r.right.checked_sub(r.left)?.checked_sub(2)?;
    let h = r.bottom.checked_sub(r.top)?.checked_sub(2)?;
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) {
        return None;
    }
    Some(Rect {
        x: r.left + 1,
        y: r.top + 1,
        w,
        h,
    })
}

impl Mark {
    fn place(
        &self,
        state: &State,
        outline: bool,
    ) -> Option<(Rect, Option<(usize, Rect)>)> {
        let frame = (i32::from(self.frame_width), i32::from(self.frame_height));
        if !(1..=8192).contains(&frame.0) || !(1..=8192).contains(&frame.1) {
            return None;
        }
        let (w, h) = match (outline, self.width, self.height) {
            (true, Some(w), Some(h)) if w > 0 && h > 0 => (i32::from(w), i32::from(h)),
            (false, None, None) => (1, 1),
            _ => return None,
        };
        let (x, y) = (i32::from(self.x), i32::from(self.y));
        if x + w > frame.0 || y + h > frame.1 {
            return None;
        }
        let selected = if let Some(i) = state.selected {
            let hwnd = state.windows.get(i)?.hwnd;
            Some((hwnd, visible_window(hwnd as HWND)?))
        } else {
            None
        };
        let project = |x, y| {
            if state.displays && selected.is_none() {
                return state.layout.map((x, y), frame);
            }
            let bounds = selected.map(|(_, r)| r).unwrap_or(state.layout.primary);
            let scale = |value: i32, span: i32, out: i32| {
                ((f64::from(value) + 0.5) * f64::from(span) / f64::from(out)) as i32
            };
            let p = POINT {
                x: bounds.x + scale(x, bounds.w, frame.0),
                y: bounds.y + scale(y, bounds.h, frame.1),
            };
            if let Some((hwnd, _)) = selected
                && unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT) as usize } != hwnd
            {
                return None;
            }
            Some(p)
        };
        let a = project(x, y)?;
        let b = project(x + w - 1, y + h - 1)?;
        let area = Rect {
            x: a.x,
            y: a.y,
            w: b.x - a.x + 1,
            h: b.y - a.y + 1,
        };
        if !state
            .layout
            .monitors
            .iter()
            .any(|r| a.x >= r.x && a.y >= r.y && b.x < r.x + r.w && b.y < r.y + r.h)
        {
            return None;
        }
        Some((area, selected))
    }
}

pub(super) struct Guide {
    hwnd: HWND,
    dc: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
    pixels: Option<NonNull<[u32]>>,
    start: Instant,
    last: u32,
    lifetime: u32,
    scale: f32,
    size: SIZE,
    origin: POINT,
    outline: bool,
    target: Option<(usize, Rect)>,
}
impl Drop for Guide {
    fn drop(&mut self) {
        unsafe {
            if !self.old.is_null() {
                SelectObject(self.dc, self.old);
            }
            if !self.dib.is_null() {
                DeleteObject(self.dib);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
            DestroyWindow(self.hwnd);
        }
    }
}
impl Guide {
    pub fn show(state: &State, method: &str, params: Value) -> Option<Self> {
        let outline = method == "highlight";
        let (area, target) = serde_json::from_value::<Mark>(params)
            .ok()?
            .place(state, outline)?;
        // The overlay cannot take focus, receive a click, or become part of the next observation.
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST,
                wide("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                area.x,
                area.y,
                1,
                1,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            let scale = GetDpiForWindow(hwnd).clamp(96, 384) as f32 / 96.;
            let pad = if outline {
                0
            } else {
                (24. * scale).round() as i32
            };
            let side = (60. * scale).round() as i32;
            let size = if outline {
                SIZE {
                    cx: area.w,
                    cy: area.h,
                }
            } else {
                SIZE { cx: side, cy: side }
            };
            let mut guide = Self {
                hwnd,
                dc: CreateCompatibleDC(null_mut()),
                dib: null_mut(),
                old: null_mut(),
                pixels: None,
                start: Instant::now(),
                last: 0,
                lifetime: if method == "feedback" { 430 } else { 2600 },
                scale,
                size,
                origin: POINT {
                    x: area.x - pad,
                    y: area.y - pad,
                },
                outline,
                target,
            };
            if guide.dc.is_null()
                || SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) == 0
            {
                return None;
            }
            guide.allocate()?;
            if !guide.render(0) {
                return None;
            }
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            Some(guide)
        }
    }
    fn allocate(&mut self) -> Option<()> {
        if !self.dib.is_null() || self.size.cx <= 0 || self.size.cy <= 0 {
            return None;
        }
        let count = self.size.cx.checked_mul(self.size.cy)? as usize;
        if count > 8 * 1024 * 1024 {
            return None;
        }
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = self.size.cx;
        info.bmiHeader.biHeight = -self.size.cy;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        // A successful CreateDIBSection initializes both the handle and its out
        // parameter. Each top-down 32-bit scanline has exactly cx DWORDs.
        let mut out = MaybeUninit::uninit();
        unsafe {
            self.dib = CreateDIBSection(
                self.dc,
                &info,
                DIB_RGB_COLORS,
                out.as_mut_ptr(),
                null_mut(),
                0,
            );
            if self.dib.is_null() {
                return None;
            }
            let bits = NonNull::new(out.assume_init().cast::<MaybeUninit<u32>>())?;
            if !bits.is_aligned() {
                return None;
            }
            let old = SelectObject(self.dc, self.dib);
            if old.is_null() || old as isize == -1 {
                return None;
            }
            self.old = old;
            if GdiFlush() == 0 {
                return None;
            }
            let buffer = std::slice::from_raw_parts_mut(bits.as_ptr(), count);
            buffer.fill(MaybeUninit::new(0));
            self.pixels = Some(NonNull::slice_from_raw_parts(bits.cast(), count));
        }
        Some(())
    }
    fn render(&mut self, ms: u32) -> bool {
        let size = self.size;
        // The selected top-down DIB remains live and exclusive to this UI thread.
        if unsafe { GdiFlush() } == 0 {
            return false;
        }
        let Some(pixels) = &mut self.pixels else {
            return false;
        };
        let pixels = unsafe { pixels.as_mut() };
        if self.outline {
            if ms == 0 {
                paint::outline(pixels, size, self.scale)
            }
        } else {
            paint::cursor(pixels, size, self.scale, ms as f32 / 1000.);
        }
        let alpha = (self.lifetime - ms).min(200) * 255 / 200;
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: alpha as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        self.last = ms;
        unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                null_mut(),
                &self.origin,
                &size,
                self.dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            ) != 0
        }
    }
    pub fn tick(&mut self) -> bool {
        let ms = self.start.elapsed().as_millis().min(u32::MAX as _) as u32;
        if ms >= self.lifetime {
            return false;
        }
        if ms - self.last < 24 {
            return true;
        }
        if let Some((hwnd, bounds)) = self.target
            && visible_window(hwnd as HWND) != Some(bounds)
        {
            return false;
        }
        self.outline && ms + 200 < self.lifetime || self.render(ms)
    }
}
