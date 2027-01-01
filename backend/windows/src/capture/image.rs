use super::Result;
use std::ptr::null;
use windows::{
    Win32::{
        Foundation::HGLOBAL,
        Graphics::Imaging::*,
        System::Com::{StructuredStorage::CreateStreamOnHGlobal, *},
    },
    core::{GUID, Interface},
};

pub(crate) fn encode(
    pixels: &[u8],
    w: u32,
    h: u32,
    jpeg: bool,
    budget: usize,
) -> Result<Option<Vec<u8>>> {
    Ok(encode_frame(pixels, w, h, jpeg, budget, false)?.map(|(bytes, _, _)| bytes))
}

/// Desktop callers own their scaling. A captured window can use WIC's
/// downscaler as long as the worker maps input against the encoded size.
pub(crate) fn encode_frame(
    pixels: &[u8],
    w: u32,
    h: u32,
    jpeg: bool,
    budget: usize,
    resize_jpeg: bool,
) -> Result<Option<(Vec<u8>, u32, u32)>> {
    let factory: IWICImagingFactory = unsafe {
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?
    };
    let src = unsafe {
        factory.CreateBitmapFromMemory(
            w,
            h,
            &GUID_WICPixelFormat32bppBGRA,
            w * 4,
            pixels,
        )?
    };
    let encode = |source: &IWICBitmapSource, width, height| -> Result<Option<Vec<u8>>> {
        unsafe {
            let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
            let container = if jpeg {
                &GUID_ContainerFormatJpeg
            } else {
                &GUID_ContainerFormatPng
            };
            let enc = factory.CreateEncoder(container, null())?;
            enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame = None;
            enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.ok_or("Missing image frame")?;
            frame.Initialize(None)?;
            frame.SetSize(width, height)?;
            let expected: GUID = if jpeg {
                GUID_WICPixelFormat24bppBGR
            } else {
                GUID_WICPixelFormat32bppBGRA
            };
            let mut format = expected;
            frame.SetPixelFormat(&mut format)?;
            if format != expected {
                return Err("Unexpected output pixel format".into());
            }
            if jpeg {
                let converter = factory.CreateFormatConverter()?;
                converter.Initialize(
                    source,
                    &format,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )?;
                frame.WriteSource(&converter, null())?;
            } else {
                frame.WriteSource(source, null())?;
            }
            frame.Commit()?;
            enc.Commit()?;
            let mut stat = STATSTG::default();
            stream.Stat(&mut stat, STATFLAG_NONAME)?;
            let len = usize::try_from(stat.cbSize)?;
            if len == 0 {
                return Err("Empty image".into());
            }
            if len > budget {
                return Ok(None);
            }
            stream.Seek(0, STREAM_SEEK_SET, None)?;
            let mut output = vec![0u8; len];
            let mut read = 0;
            stream
                .Read(output.as_mut_ptr().cast(), len as _, Some(&mut read))
                .ok()?;
            if read as usize != len {
                return Err("Incomplete image".into());
            }
            Ok(Some(output))
        }
    };
    let native = src.cast::<IWICBitmapSource>()?;
    let original = encode(&native, w, h)?;
    if jpeg && !resize_jpeg || original.is_some() {
        return Ok(original.map(|bytes| (bytes, w, h)));
    }
    for limit in [1600, 1024, 640] {
        let longest = w.max(h);
        if longest <= limit {
            continue;
        }
        let (sw, sh) = (w * limit / longest, h * limit / longest);
        if sw == 0 || sh == 0 {
            continue;
        }
        let scaler = unsafe { factory.CreateBitmapScaler()? };
        unsafe {
            scaler.Initialize(&native, sw, sh, WICBitmapInterpolationModeFant)?;
        }
        if let Some(output) = encode(&scaler.cast::<IWICBitmapSource>()?, sw, sh)? {
            return Ok(Some((output, sw, sh)));
        }
    }
    Ok(None)
}
