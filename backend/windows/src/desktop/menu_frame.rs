//! The native popup owns its non-client border independently of its owner-drawn rows.
use crate::appearance::{BORDER, contrast};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::Threading::GetCurrentThreadId,
    UI::{Shell::*, WindowsAndMessaging::*},
};

/// The window class of every native popup menu.
const POPUP: [u16; 7] = [0x23, 0x33, 0x32, 0x37, 0x36, 0x38, 0];

pub(super) fn attach(hwnd: HWND) {
    unsafe {
        // The callback and ID identify one subclass across repeated menu idle messages.
        if SetWindowSubclass(hwnd, Some(menu_proc), 1, 0) != 0 {
            paint(hwnd, std::ptr::null_mut());
        }
    }
}

/// Frames this thread's popup menus from their creation until the guard is dropped.
/// The idle message arrives after the menu has drawn and animated its own border.
pub(super) struct Watch(HHOOK);

pub(super) fn watch() -> Watch {
    Watch(unsafe {
        SetWindowsHookExW(
            WH_CBT,
            Some(created),
            std::ptr::null_mut(),
            GetCurrentThreadId(),
        )
    })
}

impl Drop for Watch {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                UnhookWindowsHookEx(self.0);
            }
        }
    }
}

unsafe extern "system" fn created(code: i32, w: usize, l: isize) -> isize {
    unsafe {
        if code == HCBT_CREATEWND as i32 {
            let hwnd = w as HWND;
            let mut class = [0u16; 8];
            let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
            if len == 6 && class[..7] == POPUP {
                SetWindowSubclass(hwnd, Some(menu_proc), 1, 0);
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, w, l)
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
