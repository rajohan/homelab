//! Native counterpart of the desktop palette, Segoe typography, action styles and glyphs.
use std::{
    cell::RefCell,
    collections::BTreeMap,
    mem::size_of,
    ptr::{null, null_mut},
    sync::OnceLock,
};
use windows::core::w;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Gdi::*, GdiPlus as gp},
    UI::{
        Accessibility::HIGHCONTRASTW,
        Controls::*,
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::*,
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

pub const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}
pub const TEXT: u32 = rgb(231, 233, 238);
pub const MUTED: u32 = rgb(162, 173, 189);
pub const CANVAS: u32 = rgb(11, 14, 19);
pub const SURFACE: u32 = rgb(20, 25, 33);
pub const RAISED: u32 = rgb(32, 39, 49);
pub const BORDER: u32 = rgb(49, 58, 70);
pub const ACCENT: u32 = rgb(162, 200, 255);
pub fn contrast() -> bool {
    let mut hc = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    unsafe {
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, (&raw mut hc).cast(), 0)
            != 0
            && hc.dwFlags & 1 != 0
    }
}
pub fn color(normal: u32, system: SYS_COLOR_INDEX) -> u32 {
    if contrast() {
        unsafe { GetSysColor(system) }
    } else {
        normal
    }
}
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn title(h: HWND) -> String {
    unsafe {
        let mut buf = vec![0; (GetWindowTextLengthW(h).max(0) + 1) as usize];
        let len = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..len.max(0) as usize])
    }
}
pub fn px(h: HWND, n: i32) -> i32 {
    ((n as f64) * unsafe { GetDpiForWindow(h) }.max(96) as f64 / 96.).round_ties_even()
        as i32
}
pub fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
pub fn inset(mut r: RECT, d: i32) -> RECT {
    r.left += d;
    r.right -= d;
    r.top += d;
    r.bottom -= d;
    r
}
pub fn fill(dc: HDC, r: RECT, ink: u32) {
    unsafe {
        let old = SetDCBrushColor(dc, ink);
        FillRect(dc, &r, GetStockObject(DC_BRUSH));
        SetDCBrushColor(dc, old);
    }
}
struct Font(HFONT);
impl Drop for Font {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.0);
        }
    }
}
thread_local! {static FONTS:RefCell<BTreeMap<(u32,u16,bool),Font>>=const{RefCell::new(BTreeMap::new())};}
pub fn font(h: HWND, pt: u16, bold: bool) -> HFONT {
    let dpi = unsafe { GetDpiForWindow(h) }.max(96);
    FONTS.with_borrow_mut(|fonts| {
        fonts
            .entry((dpi, pt, bold))
            .or_insert_with(|| {
                Font(unsafe {
                    CreateFontW(
                        -((u32::from(pt) * dpi).div_ceil(72) as i32),
                        0,
                        0,
                        0,
                        if bold { FW_BOLD } else { FW_NORMAL } as i32,
                        0,
                        0,
                        0,
                        DEFAULT_CHARSET as u32,
                        OUT_DEFAULT_PRECIS as u32,
                        CLIP_DEFAULT_PRECIS as u32,
                        CLEARTYPE_QUALITY as u32,
                        DEFAULT_PITCH as u32,
                        w!("Segoe UI").as_ptr(),
                    )
                })
            })
            .0
    })
}
pub fn write_text(
    dc: HDC,
    r: &mut RECT,
    s: &str,
    ink: u32,
    font: HFONT,
    flags: u32,
) -> i32 {
    let s = wide(s);
    unsafe {
        let old = SelectObject(dc, font);
        let bg = SetBkMode(dc, TRANSPARENT as i32);
        let fg = SetTextColor(dc, ink);
        let height =
            DrawTextW(dc, s.as_ptr(), (s.len() - 1) as i32, r, flags | DT_NOPREFIX);
        SetTextColor(dc, fg);
        SetBkMode(dc, bg);
        SelectObject(dc, old);
        height
    }
}
pub fn measure(dc: HDC, width: i32, s: &str, font: HFONT, flags: u32) -> (i32, i32) {
    let mut r = rect(0, 0, width, 0);
    write_text(dc, &mut r, s, TEXT, font, flags | DT_CALCRECT);
    (r.right, r.bottom)
}
pub fn place(h: HWND, r: RECT) {
    unsafe {
        SetWindowPos(
            h,
            null_mut(),
            r.left,
            r.top,
            (r.right - r.left).max(0),
            (r.bottom - r.top).max(0),
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
}
fn action_spacing(
    parent: HWND,
    available: i32,
    buttons: &[(HWND, i32)],
) -> (i32, i32, bool) {
    let gap = px(parent, 6);
    let required = buttons.iter().map(|(_, width)| width).sum::<i32>()
        + buttons.len().saturating_sub(1) as i32 * gap;
    // The dashboard's ActionGroup stacks below 20rem of available action space.
    let stacked = available < px(parent, 320) || required > available;
    (required, gap, stacked)
}
pub fn action_height(parent: HWND, row: RECT, buttons: &[(HWND, i32)]) -> i32 {
    let height = row.bottom - row.top;
    let (_, gap, stacked) = action_spacing(parent, row.right - row.left, buttons);
    if buttons.is_empty() {
        0
    } else if stacked {
        height * buttons.len() as i32 + gap * (buttons.len() as i32 - 1)
    } else {
        height
    }
}
/// Place fallback dialog actions in reading order, with the primary action last.
/// Return the bottom of the final row so the surrounding card can size to fit.
pub fn place_actions(parent: HWND, row: RECT, buttons: &[(HWND, i32)]) -> i32 {
    let available = row.right - row.left;
    let height = row.bottom - row.top;
    let (required, gap, stacked) = action_spacing(parent, available, buttons);
    let mut x = if stacked {
        row.left
    } else {
        row.right - required
    };
    let mut y = row.top;
    let mut bottom = y;
    for &(button, width) in buttons {
        place(
            button,
            rect(x, y, if stacked { available } else { width }, height),
        );
        visible(button, true);
        bottom = y + height;
        if stacked {
            y = bottom + gap;
        } else {
            x += width + gap;
        }
    }
    bottom
}
pub fn visible(h: HWND, on: bool) {
    unsafe {
        ShowWindow(h, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
}
pub fn invalidate(h: HWND) {
    unsafe {
        InvalidateRect(h, null(), 0);
    }
}
fn argb(ink: u32) -> u32 {
    0xff000000 | ((ink & 255) << 16) | (ink & 0xff00) | ((ink >> 16) & 255)
}
struct Graphics(*mut gp::GpGraphics);
impl Graphics {
    fn new(dc: HDC) -> Option<Self> {
        static ENGINE: OnceLock<usize> = OnceLock::new();
        let startup = ENGINE.get_or_init(|| unsafe {
            let mut token = 0;
            let input = gp::GdiplusStartupInput {
                GdiplusVersion: 1,
                ..Default::default()
            };
            gp::GdiplusStartup(&mut token, &input, null_mut());
            token
        });
        if *startup == 0 {
            return None;
        }
        unsafe {
            let mut g = null_mut();
            if gp::GdipCreateFromHDC(dc, &mut g) != 0 {
                return None;
            }
            gp::GdipSetSmoothingMode(g, gp::SmoothingModeAntiAlias);
            Some(Self(g))
        }
    }
}
impl Drop for Graphics {
    fn drop(&mut self) {
        unsafe {
            gp::GdipDeleteGraphics(self.0);
        }
    }
}
pub fn rounded(dc: HDC, r: RECT, radius: i32, bg: u32, outline: Option<u32>) {
    let width = r.right - r.left;
    let height = r.bottom - r.top;
    if width < 1 || height < 1 {
        return;
    }
    let Some(g) = Graphics::new(dc) else {
        fill(dc, r, bg);
        return;
    };
    unsafe {
        let mut path = null_mut();
        if gp::GdipCreatePath(gp::FillModeAlternate, &mut path) != 0 {
            return;
        }
        let d = (radius * 2).max(1).min(width).min(height);
        for (x, y, a) in [
            (r.left, r.top, 180.),
            (r.right - d, r.top, 270.),
            (r.right - d, r.bottom - d, 0.),
            (r.left, r.bottom - d, 90.),
        ] {
            gp::GdipAddPathArcI(path, x, y, d, d, a, 90.);
        }
        gp::GdipClosePathFigure(path);
        let mut brush = null_mut();
        if gp::GdipCreateSolidFill(argb(bg), &mut brush) == 0 {
            gp::GdipFillPath(g.0, brush.cast(), path);
            gp::GdipDeleteBrush(brush.cast());
        }
        if let Some(ink) = outline {
            let mut p = null_mut();
            if gp::GdipCreatePen1(argb(ink), 1., gp::UnitPixel, &mut p) == 0 {
                gp::GdipDrawPath(g.0, p, path);
                gp::GdipDeletePen(p);
            }
        }
        gp::GdipDeletePath(path);
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Open,
    Settings,
    Download,
    Connect,
    Stop,
    Exit,
    Offline,
    Info,
}
pub fn glyph(dc: HDC, icon: Glyph, r: RECT, ink: u32) {
    let Some(g) = Graphics::new(dc) else { return };
    let s = (r.right - r.left) as f32 / 24.;
    if s <= 0. {
        return;
    }
    let x = |v: f32| r.left as f32 + v * s;
    let y = |v: f32| r.top as f32 + v * s;
    unsafe {
        let mut p = null_mut();
        if gp::GdipCreatePen1(argb(ink), 1.8 * s, gp::UnitPixel, &mut p) != 0 {
            return;
        }
        gp::GdipSetPenLineCap197819(
            p,
            gp::LineCapRound,
            gp::LineCapRound,
            gp::DashCapRound,
        );
        gp::GdipSetPenLineJoin(p, gp::LineJoinRound);
        let line = |a: f32, b: f32, c: f32, d: f32| {
            gp::GdipDrawLine(g.0, p, x(a), y(b), x(c), y(d));
        };
        let ellipse = |a: f32, b: f32, w: f32, h: f32| {
            gp::GdipDrawEllipse(g.0, p, x(a), y(b), w * s, h * s);
        };
        let box_ = |a: f32, b: f32, w: f32, h: f32| {
            gp::GdipDrawRectangle(g.0, p, x(a), y(b), w * s, h * s);
        };
        let arc = |a: f32, b: f32, w: f32, h: f32, from: f32, to: f32| {
            gp::GdipDrawArc(g.0, p, x(a), y(b), w * s, h * s, from, to);
        };
        match icon {
            Glyph::Open => {
                box_(3., 4., 18., 13.);
                line(12., 17., 12., 20.);
                line(8., 20., 16., 20.);
            }
            Glyph::Settings => {
                line(4., 7., 7., 7.);
                ellipse(7., 4., 6., 6.);
                line(13., 7., 20., 7.);
                line(4., 17., 12., 17.);
                ellipse(12., 14., 6., 6.);
                line(18., 17., 20., 17.);
            }
            Glyph::Download => {
                line(12., 3., 12., 15.);
                line(7., 10., 12., 15.);
                line(12., 15., 17., 10.);
                line(4., 16., 4., 20.);
                line(4., 20., 20., 20.);
                line(20., 20., 20., 16.);
            }
            Glyph::Connect => {
                line(8., 3., 8., 8.);
                line(16., 3., 16., 8.);
                line(5., 8., 19., 8.);
                arc(6., 6., 12., 11., 0., 180.);
                line(6., 8., 6., 12.);
                line(18., 8., 18., 12.);
                line(12., 17., 12., 21.);
            }
            Glyph::Stop => box_(5., 5., 14., 14.),
            Glyph::Exit => {
                arc(4., 4., 16., 16., -53., 286.);
                line(12., 2., 12., 12.);
            }
            Glyph::Offline => {
                line(3., 3., 21., 21.);
                arc(-2., 4., 28., 28., 244., 67.);
                arc(0., 4., 24., 24., 220., 15.);
                arc(4., 9., 16., 16., 221., 36.);
                arc(7., 14., 10., 10., 225., 75.);
                line(12., 20., 12., 20.5);
            }
            Glyph::Info => {
                ellipse(3., 3., 18., 18.);
                line(12., 11., 12., 16.);
                line(12., 7., 12., 7.3);
            }
        }
        gp::GdipDeletePen(p);
    }
}
const HOVER: &windows::core::PCWSTR = &w!("Homelab.Button.Hovered");
unsafe extern "system" fn button_proc(
    h: HWND,
    m: u32,
    w: usize,
    l: isize,
    _: usize,
    _: usize,
) -> isize {
    unsafe {
        match m {
            WM_MOUSEMOVE if GetPropW(h, HOVER.as_ptr()).is_null() => {
                SetPropW(h, HOVER.as_ptr(), 1usize as HANDLE);
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: h,
                    ..Default::default()
                };
                TrackMouseEvent(&mut track);
                invalidate(h);
            }
            WM_MOUSELEAVE | WM_NCDESTROY => {
                RemovePropW(h, HOVER.as_ptr());
                if m != WM_NCDESTROY {
                    invalidate(h);
                }
            }
            WM_SETCURSOR => {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                return 1;
            }
            _ => {}
        }
        DefSubclassProc(h, m, w, l)
    }
}
pub fn style_button(h: HWND) {
    unsafe {
        SetWindowSubclass(h, Some(button_proc), 1, 0);
    }
}
fn half(ink: u32, bg: u32) -> u32 {
    let c = |shift: u32| (((ink >> shift) & 255) + ((bg >> shift) & 255)).div_ceil(2);
    rgb(c(0), c(8), c(16))
}
pub fn button(item: &DRAWITEMSTRUCT, primary: bool, icon: Option<Glyph>, surround: u32) {
    let h = item.hwndItem;
    let r = item.rcItem;
    let dc = item.hDC;
    let enabled = item.itemState & ODS_DISABLED == 0;
    let pressed = enabled && item.itemState & ODS_SELECTED != 0;
    let hovered = enabled && unsafe { !GetPropW(h, HOVER.as_ptr()).is_null() };
    let focus = enabled
        && item.itemState & ODS_FOCUS != 0
        && item.itemState & ODS_NOFOCUSRECT == 0;
    let (background, foreground) = if icon.is_some() {
        (
            if pressed {
                rgb(74, 80, 90)
            } else if hovered {
                BORDER
            } else {
                surround
            },
            if hovered { TEXT } else { rgb(167, 173, 184) },
        )
    } else if primary {
        (
            if pressed {
                rgb(28, 48, 72)
            } else if hovered {
                rgb(41, 63, 89)
            } else {
                rgb(52, 86, 127)
            },
            0xffffff,
        )
    } else {
        (
            if pressed {
                RAISED
            } else if hovered {
                rgb(74, 80, 90)
            } else {
                BORDER
            },
            TEXT,
        )
    };
    let bg = color(
        if enabled {
            background
        } else {
            half(background, surround)
        },
        if hovered || primary {
            COLOR_HIGHLIGHT
        } else {
            COLOR_BTNFACE
        },
    );
    let fg = color(
        if enabled {
            foreground
        } else {
            half(foreground, surround)
        },
        if !enabled {
            COLOR_GRAYTEXT
        } else if hovered || primary {
            COLOR_HIGHLIGHTTEXT
        } else {
            COLOR_BTNTEXT
        },
    );
    fill(dc, r, color(surround, COLOR_WINDOW));
    let mut shape = inset(r, 1);
    shape.right -= 1;
    shape.bottom -= 1;
    let ring = px(h, 2);
    let mut radius = px(h, 6).max(3);
    if focus {
        for ink in [color(ACCENT, COLOR_HIGHLIGHT), color(SURFACE, COLOR_WINDOW)] {
            rounded(dc, shape, radius, ink, None);
            shape = inset(shape, ring);
            radius = (radius - ring).max(1);
        }
    }
    rounded(dc, shape, radius, bg, None);
    if let Some(icon) = icon {
        let sz = px(h, 18).min(r.bottom - r.top - 4);
        glyph(
            dc,
            icon,
            rect((r.right - sz) / 2, (r.bottom - sz) / 2, sz, sz),
            fg,
        );
    } else {
        write_text(
            dc,
            &mut r.clone(),
            &title(h),
            fg,
            font(h, 10, false),
            DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_END_ELLIPSIS,
        );
    }
}
