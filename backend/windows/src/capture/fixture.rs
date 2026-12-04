use super::Result;
use crate::worker::protocol;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    io::{self, Cursor},
    ptr::{null, null_mut},
    sync::mpsc,
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::WindowsAndMessaging::*,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
thread_local! {static DENSE:RefCell<Vec<u32>>=const{RefCell::new(Vec::new())};}
fn paint(dc: HDC, r: RECT, color: u32) {
    unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(dc, &r, brush);
        DeleteObject(brush);
    }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    if msg != WM_PAINT {
        return unsafe { DefWindowProcW(hwnd, msg, w, l) };
    }
    let mut ps = PAINTSTRUCT::default();
    let mut r = RECT::default();
    unsafe {
        let dc = BeginPaint(hwnd, &mut ps);
        if !dc.is_null() && GetClientRect(hwnd, &mut r) != 0 {
            if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 {
                paint(dc, r, 0xff00ff)
            } else {
                DENSE.with_borrow(|pixels| {
                    if pixels.is_empty() {
                        paint(dc, r, 0xffff00)
                    } else {
                        let mut info = BITMAPINFO::default();
                        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
                        info.bmiHeader.biPlanes = 1;
                        info.bmiHeader.biBitCount = 32;
                        info.bmiHeader.biWidth = 1600;
                        info.bmiHeader.biHeight = -900;
                        info.bmiHeader.biCompression = BI_RGB;
                        StretchDIBits(
                            dc,
                            0,
                            0,
                            r.right,
                            r.bottom,
                            0,
                            0,
                            1600,
                            900,
                            pixels.as_ptr().cast(),
                            &info,
                            DIB_RGB_COLORS,
                            SRCCOPY,
                        );
                    }
                });
                for (x, y, color) in [
                    (12, 12, 0x0000ff),
                    (r.right - 15, r.bottom - 15, 0x00ff00),
                    (12, r.bottom - 15, 0xff0000),
                ] {
                    paint(
                        dc,
                        RECT {
                            left: x,
                            top: y,
                            right: x + 3,
                            bottom: y + 3,
                        },
                        color,
                    );
                }
            }
        }
        EndPaint(hwnd, &ps);
    }
    0
}
struct Fixture {
    target: HWND,
    cover: HWND,
    style: u32,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.cover);
            if !self.target.is_null() {
                DestroyWindow(self.target);
            }
        }
    }
}
impl Fixture {
    fn new(resizable: bool) -> Result<Self> {
        DENSE.with_borrow_mut(Vec::clear);
        unsafe {
            let name = wide("HomelabCaptureFixture");
            let module = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                lpszClassName: name.as_ptr(),
                hInstance: module,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS
            {
                return Err("Could not create fixture class".into());
            }
            let style = if resizable {
                WS_OVERLAPPEDWINDOW
            } else {
                WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX
            };
            let mut r = RECT {
                left: 0,
                top: 0,
                right: 400,
                bottom: 240,
            };
            if AdjustWindowRectEx(&mut r, style, 0, 0) == 0 {
                return Err("No fixture bounds".into());
            }
            let target = CreateWindowExW(
                0,
                name.as_ptr(),
                wide("Mira window capture target").as_ptr(),
                style,
                100,
                100,
                r.right - r.left,
                r.bottom - r.top,
                null_mut(),
                null_mut(),
                module,
                null(),
            );
            let fixture = Self {
                target,
                cover: CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                    name.as_ptr(),
                    wide("Mira independent overlay").as_ptr(),
                    WS_POPUP,
                    0,
                    0,
                    400,
                    240,
                    null_mut(),
                    null_mut(),
                    module,
                    null(),
                ),
                style,
            };
            if target.is_null() || fixture.cover.is_null() {
                return Err("Could not create test windows".into());
            }
            ShowWindow(target, SW_SHOW);
            UpdateWindow(target);
            Ok(fixture)
        }
    }
    fn bounds(&self) -> Result<RECT> {
        let mut r = RECT::default();
        if unsafe { GetWindowRect(self.target, &mut r) } == 0 {
            return Err("Missing target bounds".into());
        }
        Ok(r)
    }
    fn place_cover(&self) -> Result<()> {
        let r = self.bounds()?;
        if unsafe {
            SetWindowPos(
                self.cover,
                HWND_TOPMOST,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE,
            )
        } == 0
        {
            return Err("Could not place overlay".into());
        }
        Ok(())
    }
    fn image(&self, v: &Value) -> Result<Value> {
        let encoded = v["png"]
            .as_str()
            .filter(|s| s.len() <= 6000)
            .ok_or("Invalid fixture PNG")?;
        let data = STANDARD.decode(encoded)?;
        self.inspect(&data)
    }
    fn inspect(&self, data: &[u8]) -> Result<Value> {
        let mut decoder = png::Decoder::new(Cursor::new(data));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut decoder = decoder.read_info()?;
        let mut bounds = RECT::default();
        if unsafe {
            DwmGetWindowAttribute(
                self.target,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&raw mut bounds).cast(),
                size_of::<RECT>() as _,
            )
        } < 0
        {
            return Err("Missing visible frame".into());
        }
        let (w, h) = (
            bounds.right - bounds.left - 2,
            bounds.bottom - bounds.top - 2,
        );
        if w <= 0
            || h <= 0
            || w > 8192
            || h > 8192
            || i64::from(w) * i64::from(h) > 8 * 1024 * 1024
            || (decoder.info().width, decoder.info().height) != (w as u32, h as u32)
        {
            return Err("Mismatching captured bounds".into());
        }
        let mut pixels =
            vec![0; decoder.output_buffer_size().ok_or("Invalid image size")?];
        let output = decoder.next_frame(&mut pixels)?;
        let channels = output.color_type.samples();
        if !matches!(channels, 3 | 4) {
            return Err("Unsupported capture pixels".into());
        }
        let rgb = |x: i32, y: i32| -> Result<&[u8]> {
            if x < 0 || x >= w || y < 0 || y >= h {
                return Err("Fixture marker out of bounds".into());
            }
            let i = (y as usize * w as usize + x as usize) * channels;
            Ok(&pixels[i..i + 3])
        };
        let mut r = RECT::default();
        if unsafe { GetClientRect(self.target, &mut r) } == 0 {
            return Err("Missing client bounds".into());
        }
        for (x, y, expected) in [
            (13, 13, [255, 0, 0]),
            (r.right - 14, r.bottom - 14, [0, 255, 0]),
            (13, r.bottom - 14, [0, 0, 255]),
        ] {
            let mut p = POINT { x, y };
            if unsafe { ClientToScreen(self.target, &mut p) } == 0
                || rgb(p.x - bounds.left - 1, p.y - bounds.top - 1)? != expected
            {
                return Err("Cropped target markers moved".into());
            }
        }
        for x in [w / 3, w / 2, 2 * w / 3] {
            for y in [h / 3, h / 2, 2 * h / 3] {
                let p = rgb(x, y)?;
                if p[0] > 5 || p[1] < 250 || p[2] < 250 {
                    return Err(format!(
                        "Synthetic cyan sample at {x},{y} was {p:?} ({w}x{h})"
                    )
                    .into());
                }
            }
        }
        Ok(json!({"targetPixels":true}))
    }
    fn execute(&mut self, method: &str, v: &Value) -> Result<Value> {
        protocol::keys(v, if method == "image" { &["png"] } else { &[] })?;
        unsafe {
            match method {
                "alive" => Ok(json!({"pid":std::process::id()})),
                "state" if !self.target.is_null() => {
                    let (mut c, mut e, mut k, mut u) = (
                        FILETIME::default(),
                        FILETIME::default(),
                        FILETIME::default(),
                        FILETIME::default(),
                    );
                    if GetProcessTimes(
                        GetCurrentProcess(),
                        &mut c,
                        &mut e,
                        &mut k,
                        &mut u,
                    ) == 0
                    {
                        return Err("No fixture process identity".into());
                    }
                    Ok(
                        json!({"pid":std::process::id(),"windowId":(self.target as usize).to_string(),"started":(u64::from(c.dwHighDateTime)<<32|u64::from(c.dwLowDateTime)).to_string()}),
                    )
                }
                "cover" => {
                    self.place_cover()?;
                    ShowWindow(self.cover, SW_SHOW);
                    UpdateWindow(self.cover);
                    let r = self.bounds()?;
                    if DwmFlush() < 0
                        || WindowFromPoint(POINT {
                            x: (r.left + r.right) / 2,
                            y: (r.top + r.bottom) / 2,
                        }) != self.cover
                    {
                        return Err("Overlay did not cover target".into());
                    }
                    Ok(json!({"covered":true}))
                }
                "minimize" => {
                    ShowWindow(self.cover, SW_HIDE);
                    ShowWindow(self.target, SW_MINIMIZE);
                    Ok(json!({"minimized":true}))
                }
                "dense" => {
                    DENSE.with_borrow_mut(|pixels| {
                        let mut n = 42u32;
                        pixels.clear();
                        pixels.extend((0..1600 * 900).map(|_| {
                            n ^= n << 13;
                            n ^= n >> 17;
                            n ^= n << 5;
                            n | 0xff000000
                        }));
                    });
                    let mut r = RECT {
                        left: 0,
                        top: 0,
                        right: 1600,
                        bottom: 900,
                    };
                    if AdjustWindowRectEx(&mut r, self.style, 0, 0) == 0
                        || SetWindowPos(
                            self.target,
                            null_mut(),
                            0,
                            0,
                            r.right - r.left,
                            r.bottom - r.top,
                            SWP_NOMOVE | SWP_NOZORDER,
                        ) == 0
                    {
                        return Err("Could not resize test window".into());
                    }
                    self.place_cover()?;
                    InvalidateRect(self.target, null(), 1);
                    UpdateWindow(self.target);
                    UpdateWindow(self.cover);
                    if DwmFlush() < 0 {
                        return Err("Fixture display unavailable".into());
                    }
                    Ok(json!({"dense":true}))
                }
                "close" if !self.target.is_null() => {
                    let hwnd = self.target;
                    if DestroyWindow(hwnd) == 0 || IsWindow(hwnd) != 0 {
                        return Err("Fixture target still alive".into());
                    }
                    self.target = null_mut();
                    Ok(json!({"closed":true}))
                }
                "image" => self.image(v),
                _ => Err("Unsupported fixture request".into()),
            }
        }
    }
}
pub fn run() -> Result<i32> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.as_slice() == ["--self-test"] {
        return self_test().map(|()| 0);
    }
    let resizable = match args.as_slice() {
        [] => false,
        [v] if v == "--resizable" => true,
        _ => return Ok(2),
    };
    if std::env::var("GITHUB_ACTIONS").as_deref() != Ok("true")
        || std::env::var("RUNNER_ENVIRONMENT").as_deref() != Ok("github-hosted")
        || !protocol::piped()
    {
        return Ok(2);
    }
    thread::spawn(|| {
        thread::sleep(Duration::from_secs(60));
        std::process::exit(1)
    });
    let mut fixture = Fixture::new(resizable)?;
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut stdin = io::stdin().lock();
        let mut id = 0;
        loop {
            match protocol::read(&mut stdin, &mut id, 8192) {
                Ok(Some(msg)) => {
                    if tx.send(Ok(msg)).is_err() {
                        break;
                    }
                }
                Ok(None) => break,
                Err(_) => {
                    let _ = tx.send(Err("Invalid request"));
                    break;
                }
            }
        }
    });
    loop {
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        match rx.recv_timeout(Duration::from_millis(8)) {
            Ok(message) => {
                let message = message?;
                let result = fixture.execute(&message.method, &message.params)?;
                protocol::write(&json!({"id":message.id,"result":result}))?;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(0),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

// The local qualification mode captures only synthetic windows created by this process.
// It has no caller-selected target or input channel. The separately piped fixture stays CI-only.
fn self_test() -> Result<()> {
    use std::process::{Command, Stdio};
    let capture = crate::installation::package_file("mira-window-capture.exe")?;
    let watchdog = thread::spawn(|| {
        thread::sleep(Duration::from_secs(60));
        std::process::exit(1)
    });
    drop(watchdog);
    for resizable in [false, true] {
        let mut f = Fixture::new(resizable)?;
        let state = f.execute("state", &json!({}))?;
        let pid = std::process::id().to_string();
        let hwnd = state["windowId"].as_str().ok_or("Invalid fixture HWND")?;
        let started = state["started"].as_str().ok_or("Invalid fixture start")?;
        let capture = |pid: &str, started: &str, accept: bool| -> Result<Vec<u8>> {
            let result = Command::new(&capture)
                .args([pid, hwnd, started])
                .stdin(Stdio::null())
                .output()?;
            if accept != result.status.success() || (!accept && !result.stdout.is_empty())
            {
                return Err("Window identity or visibility qualification failed".into());
            }
            Ok(result.stdout)
        };
        f.execute("cover", &json!({}))?;
        f.inspect(&capture(&pid, started, true)?)
            .map_err(|e| format!("Resizable={resizable}: {e}"))?;
        capture(&pid, &(started.parse::<u64>()? + 1).to_string(), false)?;
        capture(&u32::MAX.to_string(), started, false)?;
        f.execute("dense", &json!({}))?;
        let dense = capture(&pid, started, true)?;
        if dense.is_empty() || dense.len() > 1792 * 1024 {
            return Err("Dense frame exceeded transport budget".into());
        }
        f.execute("minimize", &json!({}))?;
        capture(&pid, started, false)?;
        f.execute("close", &json!({}))?;
        capture(&pid, started, false)?;
    }
    println!(
        "Window capture passed covered, resizable, dense, stale, minimized and closed target checks."
    );
    Ok(())
}
