//! Centered native fallback card. It stays available before a WebView exists.
use super::{ACCEPT, DISMISS, RETRY, RUNTIME};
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
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{DRAWITEMSTRUCT, SetScrollInfo},
        WindowsAndMessaging::*,
    },
};

const CLASS: windows::core::PCWSTR = w!("Homelab.Desktop.State");
const TEXT_FLAGS: u32 = DT_WORDBREAK | DT_EDITCONTROL;
thread_local! {static ACTIVE:Cell<HWND>=const{Cell::new(null_mut())};}
pub(super) fn dialog_key(msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN || !matches!(msg.wParam, 9 | 13 | 27) {
        return false;
    }
    ACTIVE.with(|active| unsafe {
        let card = active.get();
        if card.is_null() {
            return false;
        }
        let root = GetParent(card);
        if msg.hwnd != root && msg.hwnd != card && IsChild(card, msg.hwnd) == 0 {
            return false;
        }
        if msg.wParam == 27 {
            return dismiss(root);
        }
        IsDialogMessageW(root, msg) != 0
    })
}
pub(super) fn dismiss(root: HWND) -> bool {
    ACTIVE.with(|active| unsafe {
        let card = active.get();
        if card.is_null() || GetParent(card) != root {
            return false;
        }
        let b = GetDlgItem(card, i32::from(DISMISS));
        if IsWindowVisible(b) == 0 {
            return false;
        }
        SendMessageW(b, BM_CLICK, 0, 0);
        true
    })
}
struct Model {
    title: String,
    detail: String,
    actions: Vec<(u16, String)>,
}
struct Paint {
    icon: Cell<Glyph>,
    tile: Cell<RECT>,
    primary: Cell<u16>,
    detail: Cell<HWND>,
    height: Cell<i32>,
    offset: Cell<i32>,
}
pub(super) struct Card {
    hwnd: HWND,
    paint: Box<Paint>,
    heading: HWND,
    detail: HWND,
    buttons: Vec<(u16, HWND)>,
    model: Option<Model>,
}
unsafe extern "system" fn proc(hwnd: HWND, m: u32, w: usize, l: isize) -> isize {
    unsafe {
        if m == WM_NCCREATE {
            let p = (*(l as *const CREATESTRUCTW)).lpCreateParams;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, p as isize);
        }
        let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Paint;
        let Some(p) = p.as_ref() else {
            return DefWindowProcW(hwnd, m, w, l);
        };
        match m {
            WM_PAINT | WM_PRINTCLIENT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = if m == WM_PAINT {
                    BeginPaint(hwnd, &mut ps)
                } else {
                    w as HDC
                };
                let mut r = RECT::default();
                GetClientRect(hwnd, &mut r);
                fill(dc, r, color(CANVAS, COLOR_WINDOW));
                r.top = -p.offset.get();
                r.bottom = r.top + p.height.get();
                r.right -= 1;
                r.bottom -= 1;
                rounded(
                    dc,
                    r,
                    px(hwnd, 10),
                    color(SURFACE, COLOR_WINDOW),
                    Some(color(BORDER, COLOR_WINDOWFRAME)),
                );
                let mut tile = p.tile.get();
                tile.top -= p.offset.get();
                tile.bottom -= p.offset.get();
                let symbol = tile;
                tile.right -= 1;
                tile.bottom -= 1;
                rounded(dc, tile, px(hwnd, 9), color(RAISED, COLOR_BTNFACE), None);
                glyph(
                    dc,
                    p.icon.get(),
                    inset(symbol, px(hwnd, 8)),
                    color(ACCENT, COLOR_HIGHLIGHT),
                );
                if m == WM_PAINT {
                    EndPaint(hwnd, &ps);
                }
                return 0;
            }
            WM_ERASEBKGND => return 1,
            WM_VSCROLL | WM_MOUSEWHEEL => {
                let mut info = SCROLLINFO {
                    cbSize: size_of::<SCROLLINFO>() as u32,
                    fMask: SIF_ALL,
                    ..Default::default()
                };
                GetScrollInfo(hwnd, SB_VERT, &mut info);
                let line = px(hwnd, 18);
                let next = if m == WM_MOUSEWHEEL {
                    info.nPos - ((w >> 16) as i16 as i32) * line * 3 / 120
                } else {
                    match w as u16 as i32 {
                        SB_LINEUP => info.nPos - line,
                        SB_LINEDOWN => info.nPos + line,
                        SB_PAGEUP => info.nPos - info.nPage as i32,
                        SB_PAGEDOWN => info.nPos + info.nPage as i32,
                        SB_THUMBTRACK | SB_THUMBPOSITION => info.nTrackPos,
                        SB_TOP => 0,
                        SB_BOTTOM => info.nMax,
                        _ => info.nPos,
                    }
                };
                info.fMask = SIF_POS;
                info.nPos = next;
                let pos = SetScrollInfo(hwnd, SB_VERT, &info, 1);
                let prev = p.offset.replace(pos);
                if pos != prev {
                    ScrollWindowEx(
                        hwnd,
                        0,
                        prev - pos,
                        null(),
                        null(),
                        null_mut(),
                        null_mut(),
                        SW_SCROLLCHILDREN | SW_INVALIDATE,
                    );
                }
                return 0;
            }
            WM_CTLCOLORSTATIC => {
                let dc = w as HDC;
                let bg = color(SURFACE, COLOR_WINDOW);
                SetBkColor(dc, bg);
                SetTextColor(
                    dc,
                    color(
                        if l as HWND == p.detail.get() {
                            MUTED
                        } else {
                            TEXT
                        },
                        COLOR_WINDOWTEXT,
                    ),
                );
                SetDCBrushColor(dc, bg);
                return GetStockObject(DC_BRUSH) as isize;
            }
            WM_DRAWITEM if l != 0 => {
                let item = &*(l as *const DRAWITEMSTRUCT);
                button(item, item.CtlID as u16 == p.primary.get(), None, SURFACE);
                return 1;
            }
            WM_COMMAND => return SendMessageW(GetParent(hwnd), m, w, l),
            _ => {}
        }
        DefWindowProcW(hwnd, m, w, l)
    }
}
impl Card {
    pub fn new(parent: HWND) -> io::Result<Self> {
        unsafe {
            let module = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                lpszClassName: CLASS.as_ptr(),
                hInstance: module,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS
            {
                return Err(io::Error::last_os_error());
            }
            let paint = Box::new(Paint {
                icon: Cell::new(Glyph::Open),
                tile: Default::default(),
                primary: Cell::new(RETRY),
                detail: Default::default(),
                height: Cell::new(0),
                offset: Cell::new(0),
            });
            let hwnd = CreateWindowExW(
                WS_EX_CONTROLPARENT,
                CLASS.as_ptr(),
                null(),
                WS_CHILD | WS_CLIPCHILDREN,
                0,
                0,
                1,
                1,
                parent,
                null_mut(),
                module,
                (&*paint as *const Paint).cast(),
            );
            if hwnd.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut c = Self {
                hwnd,
                paint,
                heading: null_mut(),
                detail: null_mut(),
                buttons: Vec::new(),
                model: None,
            };
            let child = |class: *const u16, style: u32, id: u16| -> io::Result<HWND> {
                let h = CreateWindowExW(
                    0,
                    class,
                    null(),
                    WS_CHILD | style,
                    0,
                    0,
                    0,
                    0,
                    hwnd,
                    id as usize as HMENU,
                    module,
                    null(),
                );
                if h.is_null() {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(h)
                }
            };
            c.heading = child(w!("STATIC").as_ptr(), WS_VISIBLE | 0x80, 0)?; // SS_NOPREFIX
            c.detail = child(w!("STATIC").as_ptr(), WS_VISIBLE | 0x80, 0)?;
            c.paint.detail.set(c.detail);
            for id in [RUNTIME, RETRY, DISMISS, ACCEPT] {
                let h =
                    child(w!("BUTTON").as_ptr(), WS_TABSTOP | BS_OWNERDRAW as u32, id)?;
                style_button(h);
                c.buttons.push((id, h));
            }
            Ok(c)
        }
    }
    pub fn present(
        &mut self,
        title: &str,
        detail: &str,
        actions: &[(u16, &str)],
        icon: Glyph,
    ) {
        self.paint.icon.set(icon);
        self.paint
            .primary
            .set(if actions.iter().any(|(id, _)| *id == RETRY) {
                RETRY
            } else if actions.iter().any(|(id, _)| *id == ACCEPT) {
                ACCEPT
            } else {
                DISMISS
            });
        unsafe {
            SetWindowTextW(self.hwnd, wide(title).as_ptr());
            SetWindowTextW(self.heading, wide(title).as_ptr());
            SetWindowTextW(self.detail, wide(detail).as_ptr());
        }
        self.paint.offset.set(0);
        self.model = Some(Model {
            title: title.into(),
            detail: detail.into(),
            actions: actions
                .iter()
                .map(|(id, label)| (*id, (*label).into()))
                .collect(),
        });
        ACTIVE.with(|a| a.set(self.hwnd));
    }
    pub fn clear(&mut self) {
        ACTIVE.with(|a| {
            if a.get() == self.hwnd {
                a.set(null_mut())
            }
        });
        self.model = None;
        visible(self.hwnd, false);
    }
    pub fn focus_dialog(&self) {
        unsafe {
            let parent = GetParent(self.hwnd);
            let button = GetDlgItem(self.hwnd, i32::from(DISMISS));
            if GetForegroundWindow() == parent && IsWindowVisible(button) != 0 {
                windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(button);
            }
        }
    }
    pub fn layout(&self, area: RECT) {
        let Some(Model {
            title,
            detail,
            actions,
        }) = &self.model
        else {
            return;
        };
        let h = self.hwnd;
        let scale = |v| px(h, v);
        let width =
            (area.right - area.left - 2 * scale(16)).clamp(scale(150), scale(440));
        let pad = scale(25);
        let had_scroll =
            unsafe { GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_VSCROLL != 0 };
        let inner = (width
            - 2 * pad
            - if had_scroll {
                unsafe { GetSystemMetrics(SM_CXVSCROLL) }
            } else {
                0
            })
        .max(1);
        let tile = scale(36);
        let gap = scale(10);
        let title_w = (inner - tile - gap).max(1);
        let dc = unsafe { GetDC(h) };
        if dc.is_null() {
            return;
        }
        let regular = font(h, 10, false);
        let bold = font(h, 18, true);
        // WinForms' TextRenderer reserved overhang for the first and last glyph.
        let heading_inset = scale(4);
        let text_inset = scale(2);
        let header = measure(dc, title_w - heading_inset * 2, title, bold, TEXT_FLAGS).1;
        let header_h = tile.max(header);
        let previous = self.paint.offset.get();
        let mut y = pad - previous;
        self.paint
            .tile
            .set(rect(pad, y + previous + (header_h - tile) / 2, tile, tile));
        unsafe {
            SendMessageW(self.heading, WM_SETFONT, bold as usize, 0);
            SendMessageW(self.detail, WM_SETFONT, regular as usize, 0);
        }
        place(
            self.heading,
            rect(
                pad + tile + gap + heading_inset,
                y + (header_h - header) / 2,
                title_w - heading_inset * 2,
                header,
            ),
        );
        y += header_h;
        if !detail.is_empty() {
            y += scale(12);
            let height =
                measure(dc, inner - text_inset * 2, detail, regular, TEXT_FLAGS).1;
            place(
                self.detail,
                rect(pad + text_inset, y, inner - text_inset * 2, height),
            );
            y += height;
        }
        visible(self.detail, !detail.is_empty());
        for (id, button) in &self.buttons {
            if !actions.iter().any(|(a, _)| a == id) {
                visible(*button, false);
            }
        }
        if !actions.is_empty() {
            y += scale(18);
            let bh = scale(36);
            let mut buttons = Vec::with_capacity(actions.len());
            for (id, label) in actions {
                let Some((_, b)) = self.buttons.iter().find(|(key, _)| key == id) else {
                    continue;
                };
                let bw = (measure(dc, inner, label, regular, DT_SINGLELINE).0
                    + 2 * scale(12)
                    + scale(15))
                .max(scale(84))
                .min(inner);
                unsafe {
                    SetWindowTextW(*b, wide(label).as_ptr());
                    SendMessageW(*b, WM_SETFONT, regular as usize, 0);
                }
                buttons.push((*b, bw));
            }
            y = place_actions(h, rect(pad, y, inner, bh), &buttons) + scale(4);
        }
        unsafe {
            ReleaseDC(h, dc);
        }
        let height = y + previous + pad;
        self.paint.height.set(height);
        let viewport = height.min((area.bottom - area.top - 2 * scale(16)).max(1));
        let x = area.left + (area.right - area.left - width) / 2;
        let y = area.top + scale(16).max((area.bottom - area.top - viewport) / 2);
        place(h, rect(x, y, width, viewport));
        let info = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_RANGE | SIF_POS | SIF_PAGE,
            nMin: 0,
            nMax: height - 1,
            nPage: viewport as u32,
            nPos: previous,
            ..Default::default()
        };
        let pos = unsafe { SetScrollInfo(h, SB_VERT, &info, 1) };
        self.paint.offset.set(pos);
        let scroll = unsafe { GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_VSCROLL != 0 };
        if scroll != had_scroll || pos != previous {
            self.layout(area);
            return;
        }
        visible(h, true);
        invalidate(h);
    }
}
impl Drop for Card {
    fn drop(&mut self) {
        ACTIVE.with(|a| {
            if a.get() == self.hwnd {
                a.set(null_mut())
            }
        });
        unsafe {
            if IsWindow(self.hwnd) != 0 {
                DestroyWindow(self.hwnd);
            }
        }
    }
}
