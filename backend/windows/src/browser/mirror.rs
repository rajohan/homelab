//! A local oversized, stream-owned viewport is shown as a scaled image until the user clicks it.
use super::{
    page::{Page, Result},
    preview::Reader,
};
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use uuid::Uuid;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

struct Display {
    pixels: RefCell<Option<(u32, u32, Vec<u8>)>>,
    claimed: Cell<bool>,
}
const SUBCLASS: usize = 0x4d50;
unsafe extern "system" fn proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    let item = unsafe { &*(data as *const Display) };
    unsafe {
        match msg {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                item.claimed.set(true);
                return 0;
            }
            WM_NCHITTEST => return HTCLIENT as isize,
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                if !dc.is_null() {
                    let mut area = RECT::default();
                    GetClientRect(hwnd, &mut area);
                    SetDCBrushColor(dc, 0x00130e0b);
                    FillRect(dc, &area, GetStockObject(DC_BRUSH));
                    if let Some((width, height, bytes)) = item.pixels.borrow().as_ref() {
                        let (w, h) = (*width as i32, *height as i32);
                        let scale = (area.right as f64 / w as f64)
                            .min(area.bottom as f64 / h as f64);
                        let (dw, dh) = (
                            (w as f64 * scale).round() as i32,
                            (h as f64 * scale).round() as i32,
                        );
                        let bmp = BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: w,
                                biHeight: -h,
                                biPlanes: 1,
                                biBitCount: 32,
                                biCompression: BI_RGB,
                                ..Default::default()
                            },
                            ..Default::default()
                        };
                        SetStretchBltMode(dc, HALFTONE);
                        SetBrushOrgEx(dc, 0, 0, null_mut());
                        StretchDIBits(
                            dc,
                            (area.right - dw) / 2,
                            (area.bottom - dh) / 2,
                            dw,
                            dh,
                            0,
                            0,
                            w,
                            h,
                            bytes.as_ptr().cast(),
                            &bmp,
                            DIB_RGB_COLORS,
                            SRCCOPY,
                        );
                    }
                }
                EndPaint(hwnd, &ps);
                return 0;
            }
            WM_NCDESTROY => {
                RemoveWindowSubclass(hwnd, Some(proc), SUBCLASS);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}
pub struct Mirror {
    hwnd: HWND,
    display: Box<Display>,
    reader: Reader,
    canvas: Option<(i32, i32, Uuid, Uuid)>,
    refreshed: Option<Instant>,
}
impl Mirror {
    pub fn new(parent: windows::Win32::Foundation::HWND) -> Result<Self> {
        let display = Box::new(Display {
            pixels: Default::default(),
            claimed: Default::default(),
        });
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                windows::core::w!("STATIC").as_ptr(),
                null(),
                WS_CHILD | WS_CLIPSIBLINGS,
                0,
                0,
                1,
                1,
                parent.0,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        if hwnd.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        if unsafe {
            SetWindowSubclass(
                hwnd,
                Some(proc),
                SUBCLASS,
                (&*display as *const Display) as usize,
            )
        } == 0
        {
            let err = std::io::Error::last_os_error();
            unsafe {
                DestroyWindow(hwnd);
            }
            return Err(err.into());
        }
        Ok(Self {
            hwnd,
            display,
            reader: Default::default(),
            canvas: None,
            refreshed: None,
        })
    }
    pub fn claim(&self) -> bool {
        self.display.claimed.replace(false)
    }
    pub fn hide(&mut self) {
        if self.canvas.take().is_some() {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
            self.display.pixels.borrow_mut().take();
            self.display.claimed.set(false);
            self.reader = Reader::default();
            self.refreshed = None;
        }
    }
    pub fn refresh(&mut self, page: &Page, width: i32, height: i32) -> Result<()> {
        let identity = (width, height, page.id, page.document.get());
        if self.canvas != Some(identity) {
            self.display.pixels.borrow_mut().take();
            self.reader = Reader::default();
            self.refreshed = None;
            unsafe {
                if SetWindowPos(
                    self.hwnd,
                    HWND_TOP,
                    0,
                    0,
                    width,
                    height,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                ) == 0
                {
                    return Err(std::io::Error::last_os_error().into());
                }
                InvalidateRect(self.hwnd, null(), 0);
            }
            self.canvas = Some(identity);
        }
        if self
            .refreshed
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(500))
            && let Some(picture) = self.reader.read(page)?
        {
            let pixels = picture.pixels(width as u32, height as u32)?;
            *self.display.pixels.borrow_mut() = Some(pixels);
            self.refreshed = Some(Instant::now());
            unsafe {
                InvalidateRect(self.hwnd, null(), 0);
            }
        }
        Ok(())
    }
}
impl Drop for Mirror {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}
