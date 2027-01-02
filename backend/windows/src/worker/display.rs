mod input;
#[path = "../../../computer/src/sequence.rs"]
mod sequence;
mod tiles;
mod window;
use super::{
    layout::{Layout, Rect},
    protocol::{self, Result},
};
use crate::browser::{DesktopSession, ready_desktop};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    io,
    os::windows::io::AsRawHandle,
    ptr::null_mut,
    time::{Duration, Instant},
};
use tiles::Tiles;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Pipes::PeekNamedPipe;

/// During dispatch there is exactly one outstanding request. The supervisor
/// closes stdin on Stop or cancellation. Never wait for another frame here.
fn connected() -> bool {
    let mut queued = 0;
    let ok = unsafe {
        PeekNamedPipe(
            io::stdin().as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            &mut queued,
            null_mut(),
        )
    };
    ok != 0 && queued == 0
}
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
fn capture<T>(
    layout: &Layout,
    frame: (i32, i32),
    area: Option<Rect>,
    inspect: impl FnOnce(&[u8]) -> Result<T>,
) -> Result<T> {
    let source = unsafe { GetDC(null_mut()) };
    if source.is_null() {
        return Err("No display context".into());
    }
    let source = ScreenDc(source);
    // SAFETY: The RAII guard holds the source DC for this call.
    unsafe { render(source.0, layout, frame, area, inspect) }
}
/// Scale the virtual layout directly into a temporary top-down BGRA buffer.
///
/// # Safety
/// `source` must be a live DC for the duration of this call.
unsafe fn render<T>(
    source: HDC,
    layout: &Layout,
    frame: (i32, i32),
    area: Option<Rect>,
    inspect: impl FnOnce(&[u8]) -> Result<T>,
) -> Result<T> {
    let area = area.unwrap_or(Rect {
        x: 0,
        y: 0,
        w: frame.0,
        h: frame.1,
    });
    let len = area
        .w
        .checked_mul(4)
        .and_then(|row| row.checked_mul(area.h))
        .filter(|_| area.w > 0 && area.h > 0)
        .ok_or("Unsupported display frame")? as usize;
    let mut info = BITMAPINFO::default();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
    info.bmiHeader.biWidth = area.w;
    info.bmiHeader.biHeight = -area.h;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    unsafe {
        let dc = CreateCompatibleDC(source);
        if dc.is_null() {
            return Err("No compatible context".into());
        }
        let mut bits = null_mut();
        let bitmap =
            CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() || bits.is_null() {
            DeleteObject(bitmap);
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
        if PatBlt(dc, 0, 0, area.w, area.h, BLACKNESS) == 0
            || SetStretchBltMode(dc, HALFTONE) == 0
            || SetBrushOrgEx(dc, 0, 0, null_mut()) == 0
        {
            return Err("Could not scale display".into());
        }
        for &Rect { x, y, w, h } in &layout.monitors {
            let d = layout.project(Rect { x, y, w, h }, frame);
            // Translate the original scale and let the DIB clip it. Scaling
            // a smaller source rectangle would round the target differently.
            if d.x >= area.x + area.w
                || d.y >= area.y + area.h
                || d.x + d.w <= area.x
                || d.y + d.h <= area.y
            {
                continue;
            }
            if d.w <= 0
                || d.h <= 0
                || StretchBlt(
                    dc,
                    d.x - area.x,
                    d.y - area.y,
                    d.w,
                    d.h,
                    source,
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
        if GdiFlush() == 0 {
            return Err("Display frame unavailable".into());
        }
        // SAFETY: The section holds `len` initialized bytes, lives until `_surface` drops, and
        // nothing draws to it after the flush. The callback cannot retain this borrow.
        let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), len);
        inspect(pixels)
    }
}
struct Observation {
    when: Instant,
    frame: (i32, i32),
    control: Option<(input::Stamp, Tiles)>,
}
struct Driver {
    deadline: Instant,
    layout: Layout,
    session: DesktopSession,
    control: bool,
    observed: Option<Observation>,
    window: Option<window::Window>,
}
impl Driver {
    fn open(grant: &Value, scoped: bool, deadline: Instant) -> Result<Self> {
        let session = ready_desktop()?;
        let layout = Layout::current()?;
        let window = if scoped {
            Some(window::Window::open(grant)?)
        } else {
            protocol::keys(grant, &["mode", "scope", "delivery", "layout"])?;
            if !matches!(grant["mode"].as_str(), Some("view" | "control"))
                || grant["scope"] != "displays"
                || grant["delivery"] != "foreground"
                || grant["layout"] != layout.id
            {
                return Err("Invalid display grant".into());
            }
            None
        };
        Ok(Self {
            deadline,
            window,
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
    fn observed(&mut self, observation: Observation, jpg: Vec<u8>) -> Value {
        let (width, height) = observation.frame;
        let input = observation.control.is_some() && self.control;
        self.observed = Some(observation);
        json!({"snapshot":uuid::Uuid::new_v4(),"width":width,"height":height,"coordinateInput":input,
            "content":{"content":[{"type":"image","mediaType":"image/jpeg","data":STANDARD.encode(jpg)}]}})
    }
    fn observe(&mut self, args: &Value) -> Result<Value> {
        self.observed = None;
        if let Some(window) = &self.window {
            let compact = args == &json!({"compact":true});
            if !compact {
                protocol::keys(args, &[])?;
            }
            let Some((observation, jpg)) = window.observe(compact)? else {
                return Ok(json!({"unavailable":"window"}));
            };
            return Ok(self.observed(observation, jpg));
        }
        // A compact overview or verification image starts at the second size.
        // The default keeps the full resolution for text and fine positioning.
        const LIMITS: [i32; 3] = [3200, 1600, 1024];
        let start = if args == &json!({"compact":true}) {
            1
        } else {
            protocol::keys(args, &[])?;
            0
        };
        let before = self.control.then(input::Stamp::read).flatten();
        for &limit in &LIMITS[start..] {
            let frame = self.layout.frame(limit);
            let (jpg, tiles) = capture(&self.layout, frame, None, |pixels| {
                let encode = || {
                    crate::capture::image::encode(
                        pixels,
                        frame.0 as _,
                        frame.1 as _,
                        true,
                        1_500_000,
                    )
                };
                if before.is_none() {
                    return Ok((encode()?.unwrap_or_default(), None));
                }
                let (image, tiles) =
                    Tiles::with_encoding(pixels, frame.0 as usize, encode)?;
                Ok((image.unwrap_or_default(), Some(tiles)))
            })?;
            if jpg.is_empty() {
                continue;
            }
            // Input is allowed only if nothing changed while the frame was being captured.
            return Ok(self.observed(
                Observation {
                    when: Instant::now(),
                    frame,
                    control: before.filter(input::Stamp::current).zip(tiles),
                },
                jpg,
            ));
        }
        Err("Display frame too large".into())
    }
    fn execute(&mut self, method: &str, args: &Value) -> Result<Value> {
        if method == "observe" {
            return self.observe(args);
        }
        let Some(((mut stamp, tiles), frame, when)) = self
            .observed
            .take()
            .filter(|o| self.control && o.when.elapsed() <= Duration::from_secs(60))
            .and_then(|o| Some((o.control?, o.frame, o.when)))
        else {
            if method == "sequence" {
                return Ok(json!({"effect":"refused","sentSteps":0}));
            }
            return Ok(json!({"effect":"refused"}));
        };
        let authorize = |stamp: &input::Stamp, targets: &[(i32, i32)]| -> Result<bool> {
            self.check()?;
            if let Some(window) = &self.window {
                let same = window.unchanged(stamp, &tiles, targets);
                // Capturing this window can take time. Recheck the desktop
                // session and monitor mapping before dispatch, too.
                if same && !targets.is_empty() {
                    self.check()?;
                }
                return Ok(same && connected());
            }
            // A list can reorder while the window itself stays still.
            for &target in targets {
                let Some(area) = tiles::region(target, frame) else {
                    return Ok(false);
                };
                let same = capture(&self.layout, frame, Some(area), |pixels| {
                    Ok(tiles.matches(pixels, area))
                });
                if !matches!(same, Ok(true)) {
                    return Ok(false);
                }
            }
            if !targets.is_empty() {
                self.check()?;
            }
            Ok(true)
        };
        let (effect, sent) = if method == "sequence" {
            protocol::keys(args, &["steps"])?;
            let steps: Vec<sequence::Step> =
                serde_json::from_value(args["steps"].clone())?;
            if self.window.is_none()
                || stamp.bounds().is_none()
                || self.deadline.saturating_duration_since(Instant::now())
                    < Duration::from_secs(3)
                || !sequence::valid(&steps, frame.0 as usize, frame.1 as usize)
            {
                return Ok(json!({"effect":"refused","sentSteps":0}));
            }
            let until = (Instant::now() + Duration::from_millis(2500))
                .min(when + Duration::from_secs(60));
            let (effect, n) = input::playback::play(
                &steps,
                &mut stamp,
                &self.layout,
                frame,
                authorize,
                || Instant::now() < until && connected(),
            );
            (effect, Some(n))
        } else {
            (
                input::perform(method, args, &stamp, &self.layout, frame, |targets| {
                    authorize(&stamp, targets)
                })?,
                None,
            )
        };
        if matches!(effect, input::Effect::Partial { released: false }) {
            // A button or key may still be down, so this grant must not inject again.
            self.control = false;
        }
        let mut response =
            json!({"effect":if self.control {effect.name()}else{"unknown"}});
        if let Some(n) = sent {
            response["sentSteps"] = json!(n);
        }
        Ok(response)
    }
}
pub(super) fn run(scoped: bool) -> Result<i32> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? }
    let deadline = Instant::now() + Duration::from_secs(295);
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
                if scoped && !connected() {
                    return Ok(if worker.control { 0 } else { 2 });
                }
                worker.check()?;
                v
            }
            None if msg.method == "initialize" => {
                worker = Some(Driver::open(&msg.params, scoped, deadline)?);
                json!({"version":1,"driver":if scoped {"windows-window-v1"} else {"windows-displays-v1"}})
            }
            None => return Err("Initialize first".into()),
        };
        let unknown = result["effect"] == "unknown";
        // Move the frame into its envelope without re-serializing the image.
        let mut reply = json!({"id":msg.id});
        reply["result"] = result;
        let written = protocol::write(&reply);
        if unknown {
            return Ok(2);
        }
        if written.is_err() && scoped && !connected() {
            // A normal Stop can close the reply pipe during a large frame.
            return Ok(0);
        }
        written?;
    }
    Ok(0)
}
