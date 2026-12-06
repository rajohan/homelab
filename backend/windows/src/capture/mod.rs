pub mod fixture;
pub(crate) mod image;
use std::{
    io::{self, Write},
    mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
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
    System::{RemoteDesktop::ProcessIdToSessionId, Threading::*},
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

pub(crate) type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Target {
    pid: u32,
    window: HWND,
    started: u64,
    process: OwnedHandle,
}
impl Target {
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
fn capture(target: &Target) -> Result<Vec<u8>> {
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
    if !(whole || visible)
        || whole && visible && (bounds.left, bounds.top) != (outer.left, outer.top)
    {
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
    let (device, context) = device()?;
    let interop =
        unsafe { CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)? }
            .cast::<IDirect3DDevice>()?;
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
        &interop,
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
        if Instant::now() >= deadline {
            return Err("Window capture timed out".into());
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    if frame.ContentSize()? != size {
        return Err("Window resized".into());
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
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut staging))? }
    let staging = staging.ok_or("Missing capture texture")?;
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    let stride = width as usize * 4;
    let mut pixels = vec![0; stride * height as usize];
    unsafe {
        context.CopyResource(&staging, &texture);
        context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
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
        context.Unmap(&staging, 0);
        if !valid {
            return Err("Invalid capture pitch".into());
        }
    }
    frame.Close()?;
    session.Close()?;
    pool.Close()?;
    target.check()?;
    if item.Size()? != size || target.bounds()? != (bounds, outer) {
        return Err("Window geometry changed".into());
    }
    image::encode(&pixels, width, height, false, 1792 * 1024)?
        .ok_or_else(|| "PNG exceeds capture budget".into())
}
pub fn run() -> Result<()> {
    if unsafe { GetFileType(io::stdout().as_raw_handle()) } != FILE_TYPE_PIPE {
        return Err("Private pipe required".into());
    }
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [pid, hwnd, started] = args.as_slice() else {
        return Err("Invalid capture identity".into());
    };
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
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return Err("Target process unavailable".into());
    }
    let target = Target {
        pid,
        window,
        started,
        process: unsafe { OwnedHandle::from_raw_handle(raw) },
    };
    let bytes = capture(&target)?;
    target.check()?;
    io::stdout().lock().write_all(&bytes)?;
    Ok(())
}
