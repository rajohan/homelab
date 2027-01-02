pub mod fixture;
pub(crate) mod image;
use std::{
    fs::File,
    io::{self, Read, Write},
    mem::size_of,
    os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows::{
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::{HMODULE, HWND, RECT},
        Graphics::{
            Direct3D::*,
            Direct3D11::*,
            Dwm::*,
            Dxgi::{Common::DXGI_FORMAT_B8G8R8A8_UNORM, IDXGIDevice},
        },
        System::WinRT::{
            Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop, *,
        },
    },
    core::{Interface, factory},
};
use windows_sys::Win32::{
    Foundation::{FILETIME, STILL_ACTIVE},
    Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType},
    System::{Pipes::PeekNamedPipe, RemoteDesktop::ProcessIdToSessionId, Threading::*},
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

pub(crate) type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// Warm protocol, mirrored in backend/computer/src/driver/session/capture.rs:
//   request:  "MWQ1" (PNG) or "MWC1" (compact JPEG) + 16-byte nonce
//   response: "MWR1" + echoed nonce + little-endian u32 length + requested image
//   moving:   "MWB1" + echoed nonce + little-endian zero, no image
// All other failures terminate the helper.
const REQUEST_MAGIC: &[u8; 4] = b"MWQ1";
const COMPACT_MAGIC: &[u8; 4] = b"MWC1";
const RESPONSE_MAGIC: &[u8; 4] = b"MWR1";
const BUSY_MAGIC: &[u8; 4] = b"MWB1";
const REQUEST_BYTES: usize = 20;
// Longer than the parent's reuse limit, so the parent never races this exit.
const IDLE_LIMIT: Duration = Duration::from_secs(60);

struct Target {
    pid: u32,
    window: HWND,
    started: u64,
    process: OwnedHandle,
}
impl Target {
    fn open(pid: u32, window: HWND, started: u64) -> Result<Self> {
        let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if raw.is_null() {
            return Err("Target process unavailable".into());
        }
        let target = Self {
            pid,
            window,
            started,
            process: unsafe { OwnedHandle::from_raw_handle(raw) },
        };
        target.check()?;
        Ok(target)
    }

    fn check(&self) -> Result<()> {
        let hwnd = self.window.0;
        let mut actual = 0;
        let mut session = 0;
        let mut own = 0;
        let mut status = 0;
        let (mut created, mut exited, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        let process = self.process.as_raw_handle();
        let ok = unsafe {
            IsWindow(hwnd) != 0
                && IsWindowVisible(hwnd) != 0
                && IsIconic(hwnd) == 0
                && hwnd != GetDesktopWindow()
                && hwnd != GetShellWindow()
                && GetAncestor(hwnd, GA_ROOT) == hwnd
                && GetWindowThreadProcessId(hwnd, &mut actual) != 0
                && actual == self.pid
                && ProcessIdToSessionId(actual, &mut session) != 0
                && ProcessIdToSessionId(GetCurrentProcessId(), &mut own) != 0
                && session != 0
                && session == own
                && GetExitCodeProcess(process, &mut status) != 0
                && status == STILL_ACTIVE as u32
                && GetProcessTimes(
                    process,
                    &mut created,
                    &mut exited,
                    &mut kernel,
                    &mut user,
                ) != 0
        };
        if !ok
            || (u64::from(created.dwHighDateTime) << 32
                | u64::from(created.dwLowDateTime))
                != self.started
        {
            return Err("Window identity changed".into());
        }
        Ok(())
    }
    fn bounds(&self) -> Result<(RECT, RECT)> {
        let mut bounds = RECT::default();
        let mut outer = RECT::default();
        unsafe {
            DwmGetWindowAttribute(
                self.window,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&raw mut bounds).cast(),
                size_of::<RECT>() as _,
            )?;
            windows::Win32::UI::WindowsAndMessaging::GetWindowRect(
                self.window,
                &mut outer,
            )?;
        }
        Ok((bounds, outer))
    }
}
fn dimensions(r: &RECT) -> (i64, i64) {
    (
        i64::from(r.right) - i64::from(r.left),
        i64::from(r.bottom) - i64::from(r.top),
    )
}
fn checked_size(w: i32, h: i32) -> Result<()> {
    if w <= 0 || h <= 0 || w > 8192 || h > 8192 || w * h > 8 * 1024 * 1024 {
        return Err("Unsupported capture size".into());
    }
    Ok(())
}
pub(crate) fn device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        let (mut device, mut context) = (None, None);
        let result = unsafe {
            D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        };
        if let (Ok(()), Some(d), Some(c)) = (result, device, context) {
            return Ok((d, c));
        }
    }
    Err("Direct3D device unavailable".into())
}
struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    interop: IDirect3DDevice,
}
impl Gpu {
    fn new() -> Result<Self> {
        let (device, context) = device()?;
        let interop = unsafe {
            CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)?
        }
        .cast::<IDirect3DDevice>()?;
        Ok(Self {
            device,
            context,
            interop,
        })
    }
}
pub(crate) struct Frame {
    pub pixels: Vec<u8>,
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}

pub(crate) struct WindowCapture {
    target: Target,
    gpu: Gpu,
}
impl WindowCapture {
    pub fn open(pid: u32, hwnd: usize, started: u64) -> Result<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self {
            target: Target::open(pid, HWND(hwnd as *mut _), started)?,
            gpu: Gpu::new()?,
        })
    }
    pub fn read(&self) -> Result<Option<Frame>> {
        read_frame(&self.target, &self.gpu, || Ok(()))
    }
}

// Only the device outlives a call. A new capture session always delivers an initial
// frame, even for static content, and cannot return one queued before the request.
fn read_frame(
    target: &Target,
    gpu: &Gpu,
    connected: impl Fn() -> Result<()>,
) -> Result<Option<Frame>> {
    target.check()?;
    if !GraphicsCaptureSession::IsSupported()? {
        return Err("Window capture unavailable".into());
    }
    let factory: IGraphicsCaptureItemInterop = factory::<GraphicsCaptureItem, _>()?;
    let item: GraphicsCaptureItem = unsafe { factory.CreateForWindow(target.window)? };
    let size = item.Size()?;
    checked_size(size.Width, size.Height)?;
    let (bounds, outer) = target.bounds()?;
    let size_pair = (i64::from(size.Width), i64::from(size.Height));
    let (w, h) = dimensions(&bounds);
    let whole = dimensions(&outer) == size_pair;
    let visible = (w, h) == size_pair;
    // DWM and Windows Graphics Capture can observe different steps
    // of a resize, even when both caller-side bounds checks agree.
    if !(whole || visible) {
        return Ok(None);
    }
    if whole && visible && (bounds.left, bounds.top) != (outer.left, outer.top) {
        return Err("Unknown window capture origin".into());
    }
    let origin = if whole { outer } else { bounds };
    let x = i64::from(bounds.left) - i64::from(origin.left) + 1;
    let y = i64::from(bounds.top) - i64::from(origin.top) + 1;
    if w <= 2
        || h <= 2
        || x < 0
        || y < 0
        || x + w - 2 > size_pair.0
        || y + h - 2 > size_pair.1
    {
        return Err("Frame exceeds capture surface".into());
    }
    let (width, height) = ((w - 2) as u32, (h - 2) as u32);
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
        &gpu.interop,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        1,
        size,
    )?;
    let session = pool.CreateCaptureSession(&item)?;
    session.SetIsCursorCaptureEnabled(false)?;
    session.StartCapture()?;
    let deadline = Instant::now() + Duration::from_secs(3);
    let frame = loop {
        match pool.TryGetNextFrame() {
            Ok(frame) => break frame,
            Err(e) if e.code() == windows::core::Error::empty().code() => {}
            Err(e) => return Err(e.into()),
        }
        target.check()?;
        connected()?;
        if Instant::now() >= deadline {
            // A slow compositor can miss a single frame. Release this
            // request without returning old pixels or extending its deadline.
            session.Close()?;
            pool.Close()?;
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    if frame.ContentSize()? != size {
        frame.Close()?;
        session.Close()?;
        pool.Close()?;
        return Ok(None);
    }
    let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
    let texture: ID3D11Texture2D = unsafe { access.GetInterface()? };
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    unsafe { texture.GetDesc(&mut desc) };
    checked_size(desc.Width.try_into()?, desc.Height.try_into()?)?;
    if desc.Width < size.Width as u32
        || desc.Height < size.Height as u32
        || desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM
        || desc.ArraySize != 1
        || desc.MipLevels != 1
    {
        return Err("Unexpected capture surface".into());
    }
    desc.Usage = D3D11_USAGE_STAGING;
    desc.BindFlags = 0;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as _;
    desc.MiscFlags = 0;
    let mut staging = None;
    unsafe {
        gpu.device
            .CreateTexture2D(&desc, None, Some(&mut staging))?
    }
    let staging = staging.ok_or("Missing capture texture")?;
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    let stride = width as usize * 4;
    let mut pixels = vec![0; stride * height as usize];
    unsafe {
        gpu.context.CopyResource(&staging, &texture);
        gpu.context
            .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        let valid = !mapped.pData.is_null() && mapped.RowPitch >= size.Width as u32 * 4;
        if valid {
            for (row, dest) in pixels.chunks_exact_mut(stride).enumerate() {
                let offset =
                    (row + y as usize) * mapped.RowPitch as usize + x as usize * 4;
                std::ptr::copy_nonoverlapping(
                    mapped.pData.cast::<u8>().add(offset),
                    dest.as_mut_ptr(),
                    stride,
                );
            }
        }
        gpu.context.Unmap(&staging, 0);
        if !valid {
            return Err("Invalid capture pitch".into());
        }
    }
    frame.Close()?;
    session.Close()?;
    pool.Close()?;
    target.check()?;
    if item.Size()? != size || target.bounds()? != (bounds, outer) {
        return Ok(None);
    }
    Ok(Some(Frame {
        pixels,
        width,
        height,
        left: bounds.left + 1,
        top: bounds.top + 1,
    }))
}
fn capture(
    target: &Target,
    gpu: &Gpu,
    compact: bool,
    connected: impl Fn() -> Result<()>,
) -> Result<Option<Vec<u8>>> {
    let Some(frame) = read_frame(target, gpu, connected)? else {
        return Ok(None);
    };
    image::encode_frame(
        &frame.pixels,
        frame.width,
        frame.height,
        compact,
        1792 * 1024,
        if compact {
            image::Size::Compact
        } else {
            image::Size::Original
        },
    )?
    .map(|(data, _, _)| Some(data))
    .ok_or_else(|| "Image exceeds capture budget".into())
}
fn pending(input: &File) -> Result<usize> {
    let mut available = 0;
    let ok = unsafe {
        PeekNamedPipe(
            input.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            &mut available,
            null_mut(),
        )
    };
    if ok == 0 {
        return Err("Capture request pipe closed".into());
    }
    Ok(available as usize)
}
// Polls instead of blocking in a read: a pending synchronous read would defeat the
// idle limit and can deadlock graphics DLLs that query stdin while loading.
fn next_request(input: &mut File) -> Result<Option<([u8; 16], bool)>> {
    let deadline = Instant::now() + IDLE_LIMIT;
    loop {
        match pending(input) {
            Err(_) => return Ok(None),
            Ok(REQUEST_BYTES) => break,
            Ok(n) if n > REQUEST_BYTES => return Err("Invalid capture request".into()),
            Ok(_) => {}
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut request = [0; REQUEST_BYTES];
    input.read_exact(&mut request)?;
    let (magic, nonce) = request.split_at(REQUEST_MAGIC.len());
    if magic != REQUEST_MAGIC && magic != COMPACT_MAGIC {
        return Err("Invalid capture request".into());
    }
    Ok(Some((nonce.try_into()?, magic == COMPACT_MAGIC)))
}
fn serve(target: &Target, mut gpu: Gpu) -> Result<()> {
    // Unbuffered handles keep PeekNamedPipe authoritative for unread input.
    let mut input = File::from(io::stdin().as_handle().try_clone_to_owned()?);
    let mut output = File::from(io::stdout().as_handle().try_clone_to_owned()?);
    while let Some((nonce, compact)) = next_request(&mut input)? {
        target.check()?;
        if unsafe { gpu.device.GetDeviceRemovedReason() }.is_err() {
            gpu = Gpu::new()?;
        }
        let bytes = capture(target, &gpu, compact, || match pending(&input)? {
            0 => Ok(()),
            _ => Err("Overlapping capture request".into()),
        })?;
        // Complete deferred destruction so no frame texture lingers while idle.
        unsafe { gpu.context.Flush() };
        target.check()?;
        let mut header = Vec::with_capacity(24);
        let (magic, bytes) = match bytes {
            Some(bytes) => (RESPONSE_MAGIC, bytes),
            None => (BUSY_MAGIC, Vec::new()),
        };
        header.extend_from_slice(magic);
        header.extend_from_slice(&nonce);
        header.extend_from_slice(&u32::try_from(bytes.len())?.to_le_bytes());
        output.write_all(&header)?;
        output.write_all(&bytes)?;
    }
    Ok(())
}
/// Runs the private window capture helper for one exact PID, HWND and process birth.
///
/// `<pid> <hwnd> <started>` writes a single PNG to stdout and exits. An additional
/// `warm` argument serves framed requests for that same window over stdin and stdout
/// until EOF, the idle limit or the first failure.
pub fn run() -> Result<()> {
    if unsafe { GetFileType(io::stdout().as_raw_handle()) } != FILE_TYPE_PIPE {
        return Err("Private pipe required".into());
    }
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let (pid, hwnd, started, warm) = match args.as_slice() {
        [pid, hwnd, started] => (pid, hwnd, started, false),
        [pid, hwnd, started, mode] if mode == "warm" => (pid, hwnd, started, true),
        _ => return Err("Invalid capture identity".into()),
    };
    if warm && unsafe { GetFileType(io::stdin().as_raw_handle()) } != FILE_TYPE_PIPE {
        return Err("Private pipe required".into());
    }
    let number = |s: &str| -> Result<u64> {
        if s.is_empty()
            || s.len() > 20
            || s.starts_with('0')
            || !s.bytes().all(|b| b.is_ascii_digit())
        {
            return Err("Invalid identity".into());
        }
        Ok(s.parse()?)
    };
    let pid: u32 = number(pid)?.try_into()?;
    let window = HWND(usize::try_from(number(hwnd)?)? as *mut _);
    let started = number(started)?;
    unsafe {
        if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) == 0
            && AreDpiAwarenessContextsEqual(
                GetThreadDpiAwarenessContext(),
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            ) == 0
        {
            return Err("Physical coordinates unavailable".into());
        }
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let target = Target::open(pid, window, started)?;
    let gpu = Gpu::new()?;
    if warm {
        return serve(&target, gpu);
    }
    let bytes =
        capture(&target, &gpu, false, || Ok(()))?.ok_or("Window frame unavailable")?;
    target.check()?;
    io::stdout().lock().write_all(&bytes)?;
    Ok(())
}
