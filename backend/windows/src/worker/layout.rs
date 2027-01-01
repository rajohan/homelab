use super::protocol::Result;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fmt::Write,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{HiDpi::*, WindowsAndMessaging::MONITORINFOF_PRIMARY},
};
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
pub(crate) fn visible_window(hwnd: HWND) -> Option<Rect> {
    if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }
        != hwnd
    {
        return None;
    }
    window_area(hwnd)
}

pub(crate) fn window_area(hwnd: HWND) -> Option<Rect> {
    use windows_sys::Win32::{Graphics::Dwm::*, UI::WindowsAndMessaging::*};
    let mut r = RECT::default();
    if unsafe {
        IsWindowVisible(hwnd) == 0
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

impl Rect {
    pub fn map_pixel(self, (x, y): (i32, i32), (w, h): (i32, i32)) -> Option<POINT> {
        if !(0..w).contains(&x) || !(0..h).contains(&y) {
            return None;
        }
        let scale = |value: i32, span: i32, out: i32| {
            ((f64::from(value) + 0.5) * f64::from(span) / f64::from(out)) as i32
        };
        Some(POINT {
            x: self.x.checked_add(scale(x, self.w, w))?,
            y: self.y.checked_add(scale(y, self.h, h))?,
        })
    }

    fn native(r: RECT) -> Option<Self> {
        let (w, h) = (r.right.checked_sub(r.left)?, r.bottom.checked_sub(r.top)?);
        (w > 0 && h > 0).then_some(Self {
            x: r.left,
            y: r.top,
            w,
            h,
        })
    }
}
pub(crate) struct Layout {
    pub bounds: Rect,
    pub primary: Rect,
    pub monitors: Vec<Rect>,
    pub id: String,
}
impl Layout {
    pub fn current() -> Result<Self> {
        let mut displays = BTreeMap::<Vec<u16>, (Rect, bool)>::new();
        unsafe extern "system" fn monitor(
            m: HMONITOR,
            _: HDC,
            _: *mut RECT,
            data: isize,
        ) -> i32 {
            let displays =
                unsafe { &mut *(data as *mut BTreeMap<Vec<u16>, (Rect, bool)>) };
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as _;
            if unsafe { GetMonitorInfoW(m, &mut info.monitorInfo) } == 0 {
                return 0;
            }
            let Some(rect) = Rect::native(info.monitorInfo.rcMonitor) else {
                return 0;
            };
            let primary = info.monitorInfo.dwFlags == MONITORINFOF_PRIMARY;
            let Some(end) = info.szDevice.iter().position(|c| *c == 0) else {
                return 0;
            };
            let mut key = info.szDevice[..end].to_vec();
            if primary {
                key.push(42)
            }
            i32::from(displays.insert(key, (rect, primary)).is_none())
        }
        if unsafe { GetAwarenessFromDpiAwarenessContext(GetThreadDpiAwarenessContext()) }
            != DPI_AWARENESS_PER_MONITOR_AWARE
            || unsafe {
                EnumDisplayMonitors(
                    null_mut(),
                    null(),
                    Some(monitor),
                    (&raw mut displays) as isize,
                )
            } == 0
        {
            return Err("Physical display layout unavailable".into());
        }
        let primary = displays
            .values()
            .find_map(|(r, p)| p.then_some(*r))
            .ok_or("No primary display")?;
        let monitors: Vec<_> = displays.values().map(|(r, _)| *r).collect();
        let mut combined = RECT {
            left: primary.x,
            top: primary.y,
            right: primary.x + primary.w,
            bottom: primary.y + primary.h,
        };
        let mut key = displays
            .keys()
            .map(|k| String::from_utf16(k))
            .collect::<std::result::Result<Vec<_>, _>>()?
            .join("|");
        for r in &monitors {
            combined.left = combined.left.min(r.x);
            combined.top = combined.top.min(r.y);
            combined.right = combined.right.max(r.x + r.w);
            combined.bottom = combined.bottom.max(r.y + r.h);
            write!(&mut key, "|{},{},{},{}", r.x, r.y, r.w, r.h)?;
        }
        let bounds = Rect::native(combined)
            .filter(|r| r.w <= 65536 && r.h <= 65536)
            .ok_or("Unsupported display layout")?;
        Ok(Self {
            bounds,
            primary,
            monitors,
            id: hex::encode(Sha256::digest(key.as_bytes())),
        })
    }
    pub fn frame(&self, limit: i32) -> (i32, i32) {
        let b = self.bounds;
        let scale = (f64::from(limit) / f64::from(b.w.max(b.h))).min(1.0);
        let scale = |v: i32| ((f64::from(v) * scale).round_ties_even() as i32).max(1);
        (scale(b.w), scale(b.h))
    }
    pub fn project(&self, r: Rect, frame: (i32, i32)) -> Rect {
        let b = self.bounds;
        let x = |x: i32| {
            (f64::from(x - b.x) * f64::from(frame.0) / f64::from(b.w)).round_ties_even()
                as i32
        };
        let y = |y: i32| {
            (f64::from(y - b.y) * f64::from(frame.1) / f64::from(b.h)).round_ties_even()
                as i32
        };
        Rect {
            x: x(r.x),
            y: y(r.y),
            w: x(r.x + r.w) - x(r.x),
            h: y(r.y + r.h) - y(r.y),
        }
    }
    pub fn map(&self, p: (i32, i32), frame: (i32, i32)) -> Option<POINT> {
        self.monitors.iter().find_map(|&m| {
            let a = self.project(m, frame);
            if p.0 < a.x || p.0 >= a.x + a.w || p.1 < a.y || p.1 >= a.y + a.h {
                return None;
            }
            let axis = |v: i32, off: i32, span: i32, out: i32| {
                ((f64::from(v - off) + 0.5) * f64::from(span) / f64::from(out)) as i32
            };
            Some(POINT {
                x: m.x + axis(p.0, a.x, m.w, a.w),
                y: m.y + axis(p.1, a.y, m.h, a.h),
            })
        })
    }
    pub fn contains(&self, p: POINT) -> bool {
        self.monitors
            .iter()
            .any(|m| (m.x..m.x + m.w).contains(&p.x) && (m.y..m.y + m.h).contains(&p.y))
    }
    pub fn absolute(&self, p: POINT) -> (i32, i32) {
        let axis = |pixel: i32, span: i32| {
            let (v, n) = (i64::from(pixel), i64::from(span));
            let first = (v * 65536 + n - 1) / n;
            let next = ((v + 1) * 65536 + n - 1) / n;
            ((first + next - 1) / 2) as i32
        };
        (
            axis(p.x - self.bounds.x, self.bounds.w),
            axis(p.y - self.bounds.y, self.bounds.h),
        )
    }
}
