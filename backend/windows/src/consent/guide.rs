//! Private, click-through guidance for the current session. Never moves the system cursor.
mod paint;
use super::request::State;
use crate::{
    appearance::wide,
    worker::layout::{Rect, visible_window, window_area},
};
use serde::Deserialize;
use serde_json::Value;
use std::{
    mem::MaybeUninit,
    ptr::{NonNull, null, null_mut},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, SIZE},
    Graphics::Gdi::*,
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

fn bounds_for(hwnd: HWND, background: bool) -> Option<Rect> {
    if background {
        window_area(hwnd)
    } else {
        visible_window(hwnd)
    }
}
fn over_window(hwnd: usize, p: POINT) -> bool {
    unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT) as usize == hwnd }
}

impl Mark {
    /// Positions from local accessibility controls are for feedback only.
    fn control(state: &State, [x, y]: [i32; 2]) -> Option<Self> {
        let hwnd = state.windows.get(state.selected?)?.hwnd;
        let bounds = bounds_for(hwnd as HWND, state.background)?;
        Some(Self {
            x: x.checked_sub(bounds.x)?.try_into().ok()?,
            y: y.checked_sub(bounds.y)?.try_into().ok()?,
            width: None,
            height: None,
            frame_width: bounds.w.try_into().ok()?,
            frame_height: bounds.h.try_into().ok()?,
        })
    }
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
            Some((
                hwnd,
                bounds_for(hwnd as HWND, state.background && !outline)?,
            ))
        } else {
            None
        };
        let project = |x, y| {
            if state.displays && selected.is_none() {
                return state.layout.map((x, y), frame);
            }
            let bounds = selected.map(|(_, r)| r).unwrap_or(state.layout.primary);
            let p = bounds.map_pixel((x, y), frame)?;
            if let Some((hwnd, _)) = selected
                && !over_window(hwnd, p)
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
    tip: POINT,
    from: POINT,
    pad: i32,
    outline: bool,
    target: Option<(usize, Rect)>,
    background: bool,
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
    pub fn show(
        state: &State,
        method: &str,
        params: Value,
        previous: Option<&Self>,
    ) -> Option<Self> {
        let outline = method == "highlight";
        let mark = if method == "feedback"
            && let Some(control) = params.get("control")
        {
            crate::worker::protocol::keys(&params, &["control"]).ok()?;
            Mark::control(state, Deserialize::deserialize(control).ok()?)?
        } else {
            serde_json::from_value::<Mark>(params).ok()?
        };
        let (area, target) = mark.place(state, outline)?;
        let tip = POINT {
            x: area.x,
            y: area.y,
        };
        let from = previous
            .filter(|p| !outline && !p.outline && p.target == target)
            .map_or(tip, |p| p.position(p.last));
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
                // The session owns the pointer. Only presentation marks fade on a timer.
                lifetime: if state.control && !outline {
                    u32::MAX
                } else {
                    2600
                },
                scale,
                size,
                tip,
                from,
                pad,
                outline,
                target,
                background: state.background && !outline,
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
    fn position(&self, ms: u32) -> POINT {
        let t = (1. - (ms as f64 / 140.).min(1.)).powi(3);
        let axis = |from: i32, to: i32| {
            (to as f64 + (from as f64 - to as f64) * t).round() as i32
        };
        POINT {
            x: axis(self.from.x, self.tip.x),
            y: axis(self.from.y, self.tip.y),
        }
    }

    fn render(&mut self, ms: u32) -> bool {
        let mut p = self.position(ms);
        if let Some((hwnd, _)) = self.target
            && !over_window(hwnd, p)
        {
            // Never animate across another app covering the selected window.
            self.from = self.tip;
            p = self.tip;
            if !over_window(hwnd, p) {
                return false;
            }
        }
        let origin = POINT {
            x: p.x - self.pad,
            y: p.y - self.pad,
        };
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
                &origin,
                &size,
                self.dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            ) != 0
        }
    }
    pub fn animating(&self) -> bool {
        !self.outline && self.last < 500
    }
    pub fn tick(&mut self) -> bool {
        let ms = self.start.elapsed().as_millis().min(u32::MAX as _) as u32;
        if ms >= self.lifetime {
            return false;
        }
        if ms - self.last < 16 {
            return true;
        }
        if let Some((hwnd, bounds)) = self.target
            && (bounds_for(hwnd as HWND, self.background) != Some(bounds)
                || !over_window(hwnd, self.tip))
        {
            return false;
        }
        !self.animating() && self.lifetime - ms > 200 || self.render(ms)
    }
}
