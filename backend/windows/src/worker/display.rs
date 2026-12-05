use super::{
    identity::{self, Identity},
    layout::{Layout, Rect},
    protocol::{self, Result},
};
use crate::browser::{DesktopSession, ready_desktop};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    io,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
struct ScreenDc(HDC);
impl Drop for ScreenDc {
    fn drop(&mut self) {
        unsafe {
            ReleaseDC(null_mut(), self.0);
        }
    }
}
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
fn capture(layout: &Layout, limit: i32) -> Result<(Vec<u8>, (i32, i32))> {
    let frame = layout.frame(limit);
    let source = unsafe { GetDC(null_mut()) };
    if source.is_null() {
        return Err("No display context".into());
    }
    let source = ScreenDc(source);
    let mut info = BITMAPINFO::default();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
    info.bmiHeader.biWidth = frame.0;
    info.bmiHeader.biHeight = -frame.1;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    let n = frame.0 as usize * frame.1 as usize * 4;
    unsafe {
        let dc = CreateCompatibleDC(source.0);
        if dc.is_null() {
            return Err("No compatible context".into());
        }
        let bitmap = CreateCompatibleBitmap(source.0, frame.0, frame.1);
        if bitmap.is_null() {
            DeleteDC(dc);
            return Err("No frame bitmap".into());
        }
        let previous = SelectObject(dc, bitmap);
        if previous.is_null() || previous as isize == -1 {
            DeleteDC(dc);
            DeleteObject(bitmap);
            return Err("Could not select frame bitmap".into());
        }
        let _surface = Surface {
            dc,
            bitmap,
            previous,
        };
        // Every gap in the virtual layout is explicitly black.
        if PatBlt(dc, 0, 0, frame.0, frame.1, BLACKNESS) == 0
            || SetStretchBltMode(dc, HALFTONE) == 0
            || SetBrushOrgEx(dc, 0, 0, null_mut()) == 0
        {
            return Err("Could not scale display".into());
        }
        for &Rect { x, y, w, h } in &layout.monitors {
            let d = layout.project(Rect { x, y, w, h }, frame);
            if d.w <= 0
                || d.h <= 0
                || StretchBlt(
                    dc,
                    d.x,
                    d.y,
                    d.w,
                    d.h,
                    source.0,
                    x,
                    y,
                    w,
                    h,
                    SRCCOPY | CAPTUREBLT,
                ) == 0
            {
                return Err("Display frame unavailable".into());
            }
        }
        // GetDIBits requires an unselected bitmap. Copy its top-down rows into Rust-owned storage.
        if SelectObject(dc, previous) != bitmap || GdiFlush() == 0 {
            return Err("Display frame unavailable".into());
        }
        let mut pixels = vec![0u8; n];
        if GetDIBits(
            dc,
            bitmap,
            0,
            frame.1 as u32,
            pixels.as_mut_ptr().cast(),
            &mut info,
            DIB_RGB_COLORS,
        ) != frame.1
        {
            return Err("Incomplete display frame".into());
        }
        Ok((
            crate::capture::image::encode(
                &pixels,
                frame.0 as _,
                frame.1 as _,
                true,
                1_500_000,
            )?
            .unwrap_or_default(),
            frame,
        ))
    }
}
fn input_window(hwnd: HWND) -> Option<Identity> {
    let hwnd = unsafe { GetAncestor(hwnd, GA_ROOT) };
    identity::get(hwnd).ok().filter(|w| {
        w.exe
            .file_name()
            .is_some_and(|n| !n.eq_ignore_ascii_case("mira-computer-consent.exe"))
    })
}
struct Observation {
    when: Instant,
    frame: (i32, i32),
    foreground: Option<Identity>,
}
struct Driver {
    layout: Layout,
    session: DesktopSession,
    control: bool,
    observed: Option<Observation>,
}
impl Driver {
    fn open(grant: &Value) -> Result<Self> {
        protocol::keys(grant, &["mode", "scope", "delivery", "layout"])?;
        let session = ready_desktop()?;
        let layout = Layout::current()?;
        if !matches!(grant["mode"].as_str(), Some("view" | "control"))
            || grant["scope"] != "displays"
            || grant["delivery"] != "foreground"
            || grant["layout"] != layout.id
        {
            return Err("Invalid display grant".into());
        }
        Ok(Self {
            layout,
            session,
            control: grant["mode"] == "control",
            observed: None,
        })
    }
    fn check(&self) -> Result<()> {
        if ready_desktop()? != self.session || Layout::current()?.id != self.layout.id {
            return Err("Display access changed".into());
        }
        Ok(())
    }
    fn observe(&mut self, args: &Value) -> Result<Value> {
        protocol::keys(args, &[])?;
        let foreground = || {
            self.control
                .then(|| input_window(unsafe { GetForegroundWindow() }))
                .flatten()
        };
        let before = foreground();
        for limit in [3200, 1600, 1024] {
            let (jpg, frame) = capture(&self.layout, limit)?;
            if jpg.is_empty() {
                continue;
            }
            let foreground = foreground()
                .filter(|after| before.as_ref().is_some_and(|prior| prior.same(after)));
            self.observed = Some(Observation {
                when: Instant::now(),
                frame,
                foreground,
            });
            return Ok(
                json!({"snapshot":uuid::Uuid::new_v4(),"width":frame.0,"height":frame.1,"coordinateInput":self.control,
                "content":{"content":[{"type":"image","mediaType":"image/jpeg","data":STANDARD.encode(jpg)}]}}),
            );
        }
        Err("Display frame too large".into())
    }
    fn execute(&mut self, method: &str, args: &Value) -> Result<Value> {
        if method == "observe" {
            return self.observe(args);
        }
        let refused = json!({"effect":"refused"});
        let Some(fresh) = self
            .observed
            .take()
            .filter(|o| self.control && o.when.elapsed() <= Duration::from_secs(60))
        else {
            return Ok(refused);
        };
        if [1, 2, 4, 16, 17, 18, 91, 92]
            .into_iter()
            .any(|k| unsafe { GetAsyncKeyState(k) } < 0)
        {
            return Ok(refused);
        }
        let events: Vec<INPUT> = match method {
            "click" => {
                protocol::keys(args, &["x", "y"])?;
                let coord =
                    |key: &str| args[key].as_i64().and_then(|v| i32::try_from(v).ok());
                let Some(target) = coord("x")
                    .zip(coord("y"))
                    .and_then(|p| self.layout.map(p, fresh.frame))
                else {
                    return Ok(refused);
                };
                if input_window(unsafe {
                    WindowFromPoint(POINT {
                        x: target.x,
                        y: target.y,
                    })
                })
                .is_none()
                {
                    return Ok(refused);
                }
                let (x, y) = self.layout.absolute(target);
                [
                    (
                        x,
                        y,
                        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                    ),
                    (0, 0, MOUSEEVENTF_LEFTDOWN),
                    (0, 0, MOUSEEVENTF_LEFTUP),
                ]
                .into_iter()
                .map(|(dx, dy, dw_flags)| INPUT {
                    r#type: INPUT_MOUSE,
                    Anonymous: INPUT_0 {
                        mi: MOUSEINPUT {
                            dx,
                            dy,
                            dwFlags: dw_flags,
                            ..Default::default()
                        },
                    },
                })
                .collect()
            }
            "type" => {
                protocol::keys(args, &["text"])?;
                let Some(text) = args["text"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.encode_utf16().count() <= 4096)
                else {
                    return Ok(refused);
                };
                let Some(current) = input_window(unsafe { GetForegroundWindow() }) else {
                    return Ok(refused);
                };
                if !fresh.foreground.is_some_and(|w| w.same(&current)) {
                    return Ok(refused);
                }
                text.encode_utf16()
                    .flat_map(|c| {
                        [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP].map(
                            |flags| INPUT {
                                r#type: INPUT_KEYBOARD,
                                Anonymous: INPUT_0 {
                                    ki: KEYBDINPUT {
                                        wScan: c,
                                        dwFlags: flags,
                                        ..Default::default()
                                    },
                                },
                            },
                        )
                    })
                    .collect()
            }
            _ => return Ok(refused),
        };
        self.check()?;
        let sent = unsafe {
            SendInput(events.len() as _, events.as_ptr(), size_of::<INPUT>() as _)
        } as usize;
        Ok(
            json!({"effect": if sent==0{"refused"}else if sent<events.len(){"partial"}else{"unverified"}}),
        )
    }
}
pub(super) fn run() -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(300));
        std::process::exit(1)
    });
    let mut worker: Option<Driver> = None;
    let mut reader = io::stdin().lock();
    let mut previous = 0;
    while let Some(msg) = protocol::read(&mut reader, &mut previous, 32768)? {
        let result = match worker.as_mut() {
            Some(worker) => {
                worker.check()?;
                let v = worker.execute(&msg.method, &msg.params)?;
                worker.check()?;
                v
            }
            None if msg.method == "initialize" => {
                worker = Some(Driver::open(&msg.params)?);
                json!({"version":1,"driver":"windows-displays-v1"})
            }
            None => return Err("Initialize first".into()),
        };
        protocol::write(&json!({"id":msg.id,"result":result}))?;
    }
    Ok(())
}
