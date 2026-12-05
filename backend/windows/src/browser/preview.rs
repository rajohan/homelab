//! Capture only the selected renderer's composited image; discard frames across document changes.
use super::page::{Page, Result};
use crate::view::wide;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
use uuid::Uuid;
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, CapturePreviewCompletedHandler,
    Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG,
};
use webview2_windows::Win32::{
    Foundation::{E_FAIL, HGLOBAL},
    Graphics::Imaging::*,
    System::Com::{StructuredStorage::CreateStreamOnHGlobal, *},
    UI::Shell::SHCreateMemStream,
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
                if page.presentation.get().0 < 1. {
                    // The local controller fits its window. Capture the composited page
                    // at its requested viewport resolution for the remote operator.
                    page.view.core.CallDevToolsProtocolMethod(
                        &wide("Page.captureScreenshot"),
                        &wide(r#"{"format":"jpeg","quality":80,"captureBeyondViewport":false}"#),
                        &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, data| {
                            let _ = tx.send(status.and_then(|()| viewport_jpeg(&data)));
                            Ok(())
                        })),
                    )
                } else {
                    let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
                    let captured = stream.clone();
                    page.view.core.CapturePreview(
                        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG,
                        &stream,
                        &CapturePreviewCompletedHandler::create(Box::new(
                            move |status| {
                                let _ = tx.send(status.map(|()| captured.clone()));
                                Ok(())
                            },
                        )),
                    )
                }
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

fn viewport_jpeg(data: &str) -> webview2_windows::core::Result<IStream> {
    #[derive(serde::Deserialize)]
    struct Screenshot<'a> {
        data: &'a str,
    }
    let image: Screenshot<'_> = serde_json::from_str(data).map_err(|_| E_FAIL)?;
    if image.data.len() > 32 * 1024 * 1024 * 4 / 3 {
        return Err(E_FAIL.into());
    }
    let bytes = STANDARD.decode(image.data).map_err(|_| E_FAIL)?;
    unsafe { SHCreateMemStream(Some(&bytes)) }.ok_or(E_FAIL.into())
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
        let Some(picture) = self.reader.read(page)? else {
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
