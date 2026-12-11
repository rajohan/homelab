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
    pub(super) fn observation(
        page: &Page,
        current: &impl Fn() -> bool,
    ) -> Result<(u32, u32, Value)> {
        let mut reader = Self::default();
        let deadline = Instant::now() + Duration::from_millis(1800);
        while current() && Instant::now() < deadline && super::pump() {
            if let Some(picture) = reader.read(page)? {
                let (width, height, bytes) = picture.jpeg(2 * 1024 * 1024)?;
                if width > 8192
                    || height > 8192
                    || u64::from(width) * u64::from(height) > 16_777_216
                    || !current()
                {
                    break;
                }
                return Ok((
                    width,
                    height,
                    json!({"content":[{"type":"image","mediaType":"image/jpeg","data":STANDARD.encode(bytes)}]}),
                ));
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        Err("The observed document changed or its preview was unavailable.".into())
    }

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
    pub(super) fn sized(&self, w: u32, h: u32) -> Result<Vec<u8>> {
        self.encode(w, h, 0.8, LIMIT)?
            .ok_or_else(|| "Preview exceeds image budget".into())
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
#[derive(Default)]
pub struct Preview {
    displayed: Option<(Uuid, Uuid, u32, u32)>,
    reader: Reader,
    previous: Option<(Uuid, Uuid, Vec<u8>, Uuid)>,
}
impl Preview {
    pub fn size(&self, page: &Page) -> Result<(u32, u32)> {
        self.displayed
            .filter(|(id, doc, ..)| *id == page.id && *doc == page.document.get())
            .map(|(_, _, w, h)| (w, h))
            .ok_or_else(|| "No matching preview".into())
    }
    pub fn poll(&mut self, page: &Page, args: &Value, prompt: bool) -> Result<Value> {
        let doc = page.document.get();
        let picture = self.reader.collect(page, Duration::from_millis(24))?;
        if page.document.get() != doc {
            return Ok(
                json!({"pending":true,"tabId":page.id,"documentId":page.document.get(),"securityPrompt":prompt}),
            );
        }
        let Some(picture) = picture else {
            return Ok(
                json!({"pending":true,"tabId":page.id,"documentId":doc,"securityPrompt":prompt}),
            );
        };
        let (w, h, bytes) = picture.jpeg(LIMIT)?;
        self.displayed = Some((page.id, doc, w, h));
        let digest = Sha256::digest(&bytes).to_vec();
        let id = match &self.previous {
            Some((tab, old, hash, key))
                if *tab == page.id && *old == doc && *hash == digest =>
            {
                *key
            }
            _ => Uuid::new_v4(),
        };
        self.previous = Some((page.id, doc, digest, id));
        if args["previousFrame"].as_str() == Some(&id.to_string()) {
            return Ok(
                json!({"unchanged":true,"frameId":id,"tabId":page.id,"documentId":doc,"securityPrompt":prompt}),
            );
        }
        let mut frame = json!({"data":STANDARD.encode(bytes),"mediaType":"image/jpeg","width":w,"height":h,"tabId":page.id,"documentId":doc});
        if args.get("previousFrame").is_some() {
            frame["frameId"] = id.to_string().into();
        }
        if prompt || args.get("previousFrame").is_some() {
            frame["securityPrompt"] = prompt.into();
        }
        Ok(frame)
    }
}
