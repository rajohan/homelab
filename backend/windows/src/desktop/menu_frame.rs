//! The native popup owns its non-client border independently of its owner-drawn rows.
use crate::appearance::{BORDER, contrast};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{Shell::*, WindowsAndMessaging::*},
};

pub(super) fn attach(hwnd: HWND) {
    let mut data = 0;
    unsafe {
        if GetWindowSubclass(hwnd, Some(menu_proc), 1, &mut data) == 0
            && SetWindowSubclass(hwnd, Some(menu_proc), 1, 0) != 0
        {
            paint(hwnd, std::ptr::null_mut());
        }
    }
}

unsafe extern "system" fn menu_proc(
    hwnd: HWND,
    msg: u32,
    w: usize,
    l: isize,
    id: usize,
    _: usize,
) -> isize {
    unsafe {
        if msg == WM_NCDESTROY {
            RemoveWindowSubclass(hwnd, Some(menu_proc), id);
        }
        let result = DefSubclassProc(hwnd, msg, w, l);
        if !contrast() {
            match msg {
                WM_NCPAINT | WM_PAINT => paint(hwnd, std::ptr::null_mut()),
                WM_PRINT if l as i32 & PRF_NONCLIENT != 0 => paint(hwnd, w as HDC),
                _ => (),
            }
        }
        result
    }
}

fn paint(hwnd: HWND, supplied: HDC) {
    unsafe {
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return;
        }
        rect.right -= rect.left;
        rect.bottom -= rect.top;
        rect.left = 0;
        rect.top = 0;
        let dc = if supplied.is_null() {
            GetWindowDC(hwnd)
        } else {
            supplied
        };
        let brush = CreateSolidBrush(BORDER);
        FrameRect(dc, &rect, brush);
        DeleteObject(brush);
        if supplied.is_null() {
            ReleaseDC(hwnd, dc);
        }
    }
}
