//! Capture only the selected renderer's composited image; discard frames across document changes.
use super::page::{Page, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
use uuid::Uuid;
use webview2_com::{
    CapturePreviewCompletedHandler,
    Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG,
};
use webview2_windows::Win32::{
    Foundation::HGLOBAL,
    Graphics::Imaging::*,
    System::Com::{StructuredStorage::CreateStreamOnHGlobal, *},
};
struct Capture {
    tab: Uuid,
    doc: Uuid,
    started: Instant,
    done: mpsc::Receiver<webview2_windows::core::Result<IStream>>,
}
#[derive(Default)]
pub struct Reader {
    pending: Option<Capture>,
}

impl Reader {
    pub(super) fn collect(
        &mut self,
        page: &Page,
        budget: Duration,
    ) -> Result<Option<Picture>> {
        let doc = page.document.get();
        // Collect a quick asynchronous capture in this same round trip. WebView2
        // delivers its callback on this STA, so keep dispatching window messages.
        let deadline = Instant::now() + budget;
        let mut picture = self.read(page)?;
        while picture.is_none() && page.loaded.get() && page.document.get() == doc {
            use windows::Win32::UI::WindowsAndMessaging::*;
            let remaining = deadline
                .saturating_duration_since(Instant::now())
                .as_millis();
            if remaining == 0 {
                break;
            }
            unsafe {
                MsgWaitForMultipleObjectsEx(
                    None,
                    remaining as u32,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                );
            }
            if !super::pump() {
                unsafe { PostQuitMessage(0) };
                return Err("Browser closed during capture".into());
            }
            if page.document.get() != doc {
                break;
            }
            picture = self.read(page)?;
        }
        if page.document.get() != doc {
            self.pending = None;
            return Ok(None);
        }
        Ok(picture)
    }

    /// Read the current renderer for an operator observation without arming input coordinates.
    pub fn read(&mut self, page: &Page) -> Result<Option<Picture>> {
        let doc = page.document.get();
        if !page.loaded.get() {
            self.pending = None;
            return Ok(None);
        }
        if self.pending.as_ref().is_some_and(|p| {
            p.doc != doc
                || p.tab != page.id
                || p.started.elapsed() > Duration::from_secs(5)
        }) {
            self.pending = None;
        }
        if self.pending.is_none() {
            let (tx, done) = mpsc::channel();
            unsafe {
                // Page.captureScreenshot temporarily changes an emulated viewport.
                // Read the compositor instead, including while a Direct view is scaled.
                let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
                let captured = stream.clone();
                page.view.core.CapturePreview(
                    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG,
                    &stream,
                    &CapturePreviewCompletedHandler::create(Box::new(move |status| {
                        let _ = tx.send(status.map(|()| captured.clone()));
                        Ok(())
                    })),
                )
            }?;
            self.pending = Some(Capture {
                tab: page.id,
                doc,
                done,
                started: Instant::now(),
            });
        }
        let capture = self.pending.as_ref().ok_or("No pending frame")?;
        let stream = match capture.done.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        self.pending = None;
        Ok(Some(Picture::decode(stream?)?))
    }
}

pub struct Picture {
    factory: IWICImagingFactory,
    frame: IWICBitmapFrameDecode,
    stream: IStream,
    len: usize,
    width: u32,
    height: u32,
}
// The 3 MiB companion poll includes a base64 frame, its receipt and the RPC envelope.
const LIMIT: usize = (3 * 1024 * 1024 - 4096) / 4 * 3;
impl Picture {
    pub(super) fn bgra(&self, w: u32, h: u32, pixels: &mut [u8]) -> Result<()> {
        unsafe {
            self.source(w, h, &GUID_WICPixelFormat32bppBGRA)?
                .CopyPixels(std::ptr::null(), w * 4, pixels)?;
        }
        Ok(())
    }

    fn decode(stream: IStream) -> Result<Self> {
        unsafe {
            let mut stat = STATSTG::default();
            stream.Stat(&mut stat, STATFLAG_NONAME)?;
            let len = usize::try_from(stat.cbSize)?;
            if !(1..=32 * 1024 * 1024).contains(&len) {
                return Err("Image size unavailable".into());
            }
            stream.Seek(0, STREAM_SEEK_SET, None)?;
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let decoder = factory.CreateDecoderFromStream(
                &stream,
                std::ptr::null(),
                WICDecodeMetadataCacheOnDemand,
            )?;
            let frame = decoder.GetFrame(0)?;
            let (mut width, mut height) = (0, 0);
            frame.GetSize(&mut width, &mut height)?;
            if width == 0
                || height == 0
                || u64::from(width) * u64::from(height) > 40_000_000
            {
                return Err("Invalid frame dimensions".into());
            }
            Ok(Self {
                factory,
                frame,
                stream,
                len,
                width,
                height,
            })
        }
    }
    fn source(
        &self,
        w: u32,
        h: u32,
        format: &webview2_windows::core::GUID,
    ) -> Result<IWICFormatConverter> {
        use webview2_windows::core::Interface;
        unsafe {
            let src = if (w, h) == (self.width, self.height) {
                self.frame.cast::<IWICBitmapSource>()?
            } else {
                let scaler = self.factory.CreateBitmapScaler()?;
                scaler.Initialize(&self.frame, w, h, WICBitmapInterpolationModeFant)?;
                scaler.cast()?
            };
            let converter = self.factory.CreateFormatConverter()?;
            converter.Initialize(
                &src,
                format,
                WICBitmapDitherTypeNone,
                None,
                0.,
                WICBitmapPaletteTypeCustom,
            )?;
            Ok(converter)
        }
    }
    fn encode(
        &self,
        w: u32,
        h: u32,
        quality: f32,
        limit: usize,
    ) -> Result<Option<Vec<u8>>> {
        use webview2_windows::{
            Win32::System::{Com::StructuredStorage::PROPBAG2, Variant::VARIANT},
            core::{PWSTR, w},
        };
        unsafe {
            let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
            let encoder = self
                .factory
                .CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let (mut output, mut options) = (None, None);
            encoder.CreateNewFrame(&mut output, &mut options)?;
            let frame = output.ok_or("Missing JPEG frame")?;
            let options = options.ok_or("Missing JPEG options")?;
            let key = PROPBAG2 {
                pstrName: PWSTR(w!("ImageQuality").as_ptr().cast_mut()),
                ..Default::default()
            };
            options.Write(1, &key, &VARIANT::from(quality))?;
            frame.Initialize(&options)?;
            frame.SetSize(w, h)?;
            let mut format = GUID_WICPixelFormat24bppBGR;
            frame.SetPixelFormat(&mut format)?;
            frame.WriteSource(&self.source(w, h, &format)?, std::ptr::null())?;
            frame.Commit()?;
            encoder.Commit()?;
            let mut stat = STATSTG::default();
            stream.Stat(&mut stat, STATFLAG_NONAME)?;
            let len = usize::try_from(stat.cbSize)?;
            if len > limit {
                return Ok(None);
            }
            Ok(Some(read_bytes(&stream, len)?))
        }
    }
    /// The picture at a given size, for a model that points in the page's own units.
    /// It stays at that size, so the points Mira names keep their meaning: a picture
    /// beyond what a model image may weigh is encoded with less detail instead.
    pub(super) fn sized(&self, w: u32, h: u32) -> Result<Vec<u8>> {
        for quality in [0.8, 0.55, 0.35, 0.2] {
            if let Some(data) = self.encode(w, h, quality, 2 << 20)? {
                return Ok(data);
            }
        }
        Err("Preview exceeds image budget".into())
    }
    pub(super) fn pixels(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    fn jpeg(self, limit: usize) -> Result<(u32, u32, Vec<u8>)> {
        if self.len <= limit {
            return Ok((self.width, self.height, read_bytes(&self.stream, self.len)?));
        }
        if let Some(data) = self.encode(self.width, self.height, 0.55, limit)? {
            return Ok((self.width, self.height, data));
        }
        let ratio = (limit as f64 / self.len as f64).sqrt() * 0.9;
        let w = (f64::from(self.width) * ratio).max(1.) as u32;
        let h = (f64::from(self.height) * ratio).max(1.) as u32;
        Ok((
            w,
            h,
            self.encode(w, h, 0.75, limit)?
                .ok_or("Preview exceeds image budget")?,
        ))
    }
}
fn read_bytes(stream: &IStream, len: usize) -> Result<Vec<u8>> {
    if len == 0 || len > LIMIT {
        return Err("Invalid preview size".into());
    }
    unsafe {
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut bytes = vec![0; len];
        let mut count = 0;
        stream
            .Read(bytes.as_mut_ptr().cast(), len as u32, Some(&mut count))
            .ok()?;
        if count as usize != len {
            return Err("Incomplete preview".into());
        }
        Ok(bytes)
    }
}
struct Frame {
    tab: Uuid,
    document: Uuid,
    size: (u32, u32),
    digest: [u8; 32],
    id: Uuid,
}

#[derive(Default)]
pub struct Preview {
    displayed: Option<Frame>,
    reader: Reader,
}
impl Preview {
    fn current(&self, page: &Page) -> Option<&Frame> {
        self.displayed
            .as_ref()
            .filter(|f| f.tab == page.id && f.document == page.document.get())
    }
    pub fn size(&self, page: &Page) -> Result<(u32, u32)> {
        self.current(page)
            .map(|f| f.size)
            .ok_or_else(|| "No matching preview".into())
    }
    pub fn poll(&mut self, page: &Page, args: &Value, prompt: bool) -> Result<Value> {
        let doc = page.document.get();
        let picture = self.reader.collect(page, Duration::from_millis(24))?;
        let Some(picture) = picture.filter(|_| page.document.get() == doc) else {
            return Ok(
                json!({"pending":true,"tabId":page.id,"documentId":page.document.get(),"securityPrompt":prompt}),
            );
        };
        let (w, h, bytes) = picture.jpeg(LIMIT)?;
        let digest = Sha256::digest(&bytes).into();
        let id = self
            .current(page)
            .filter(|f| f.digest == digest)
            .map_or_else(Uuid::new_v4, |f| f.id);
        self.displayed = Some(Frame {
            tab: page.id,
            document: doc,
            size: (w, h),
            digest,
            id,
        });
        let mut frame = json!({"frameId":id,"tabId":page.id,"documentId":doc,"securityPrompt":prompt});
        if args["previousFrame"] == frame["frameId"] {
            frame["unchanged"] = true.into();
        } else {
            frame["data"] = STANDARD.encode(bytes).into();
            frame["mediaType"] = "image/jpeg".into();
            frame["width"] = w.into();
            frame["height"] = h.into();
        }
        Ok(frame)
    }
}
