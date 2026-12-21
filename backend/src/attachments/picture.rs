//! The `picture` helper: it reads a stored file on standard input and writes a picture of
//! it, either a thumbnail, a requested PDF page or the first frame of an image as a PNG.
//! It runs only as a confined child of the server.

use super::LIMIT;
use hayro::{
    hayro_interpret::InterpreterSettings, vello_cpu::color::palette::css::WHITE,
};
use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbaImage, codecs,
};
use resvg::{tiny_skia, usvg};
use std::{
    error::Error,
    io::{Cursor, Read, Write},
    num::NonZeroU32,
    sync::Arc,
};

/// The longest edge of a thumbnail, in pixels.
const EDGE: u32 = 640;
const JPEG_QUALITY: u8 = 80;
/// The longest edge of a still frame; larger pictures are reduced to it.
const STILL_EDGE: u32 = 2048;
/// The largest SVG drawing that gets a thumbnail.
pub(super) const DRAWING_LIMIT: usize = 5 * 1024 * 1024;
/// The most pixels a picture embedded in a drawing may have.
const EMBEDDED_PIXELS: u64 = 16_000_000;

/// Run the helper for `kind`: `raster`, `svg` or `pdf` for a thumbnail, a full-size PDF page preview or a still frame. A file it cannot read makes it fail.
pub(crate) fn helper(kind: &str) -> Result<(), Box<dyn Error>> {
    super::helper::confine()?;
    let mut input = std::io::stdin().lock();
    // Only page previews carry a header. The file size limit applies to the PDF itself.
    let number = if kind == "pdf-preview" {
        let mut header = [0; 4];
        input.read_exact(&mut header)?;
        NonZeroU32::new(u32::from_be_bytes(header)).ok_or("Invalid PDF page.")?
    } else {
        NonZeroU32::MIN
    };
    let mut original = Vec::new();
    input.take(LIMIT as u64 + 1).read_to_end(&mut original)?;
    if original.len() > LIMIT {
        return Err("The file is larger than any stored file.".into());
    }
    let body = match kind {
        "raster" => encode(raster(&original, EDGE)?)?,
        "svg" => encode(drawing(&original)?)?,
        "pdf" => encode(page(original, EDGE, number)?.0)?,
        "still" => {
            let mut body = Vec::new();
            raster(&original, STILL_EDGE)?
                .write_with_encoder(codecs::png::PngEncoder::new(&mut body))?;
            body
        }
        "pdf-preview" => {
            let (picture, pages) = page(original, 1600, number)?;
            let mut body = encode(picture)?;
            // Private helper protocol. The server strips and verifies this count.
            body.extend_from_slice(&pages.to_be_bytes());
            body
        }
        _ => return Err("Unknown picture kind.".into()),
    };
    let mut stdout = std::io::stdout().lock();
    stdout.write_all(&body)?;
    stdout.flush()?;
    Ok(())
}

/// Decode the first frame within fixed limits, reduce it to `edge` pixels on its longer side
/// and turn it upright.
fn raster(original: &[u8], edge: u32) -> Result<DynamicImage, image::ImageError> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(12_000);
    limits.max_image_height = Some(12_000);
    limits.max_alloc = Some(192 * 1024 * 1024);
    let mut reader = ImageReader::new(Cursor::new(original)).with_guessed_format()?;
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder()?;
    // The decoder checks the dimensions; the decoded size is reserved here, as `decode` would.
    limits.reserve(decoder.total_bytes())?;
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    if picture.width().max(picture.height()) > edge {
        picture = picture.thumbnail(edge, edge);
    }
    // Rotating the small picture copies far less than rotating the decoded one.
    picture.apply_orientation(orientation);
    Ok(picture)
}

/// Draw an SVG document at `EDGE` pixels on its longer side. Only pictures embedded as data
/// URLs are drawn; file paths, URLs and nested drawings are ignored. Fonts come from the
/// system, loaded only when the drawing has text.
fn drawing(original: &[u8]) -> Result<DynamicImage, Box<dyn Error>> {
    if original.len() > DRAWING_LIMIT {
        return Err("The drawing is too large.".into());
    }
    let options = usvg::Options {
        max_depth: 128,
        ..usvg::Options::default()
    };
    let fonts = usvg::FontdbResolver::new(|| {
        let mut fonts = usvg::fontdb::Database::new();
        fonts.load_system_fonts();
        // Debian images carry DejaVu rather than the Windows families fontdb assumes.
        if fonts
            .faces()
            .any(|face| face.families.iter().any(|(name, _)| name == "DejaVu Sans"))
        {
            fonts.set_serif_family("DejaVu Serif");
            fonts.set_sans_serif_family("DejaVu Sans");
            fonts.set_monospace_family("DejaVu Sans Mono");
        }
        fonts
    });
    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, data, _, _| embedded(data)),
            resolve_string: Box::new(|_, _, _| None),
        },
        font: &fonts,
    };
    let tree = usvg::Tree::from_data(original, &options, &resolvers)?;
    let size = tree.size();
    let scale = EDGE as f32 / size.width().max(size.height());
    let (width, height) = (size.width() * scale, size.height() * scale);
    // A side under a pixel is a line, not a picture.
    if !(width >= 1.0 && height >= 1.0) {
        return Err("The drawing has no usable size.".into());
    }
    let (width, height) = (width.round() as u32, height.round() as u32);
    let mut pixmap =
        tiny_skia::Pixmap::new(width, height).ok_or("The drawing has no usable size.")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let pixels = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect();
    let picture = RgbaImage::from_raw(width, height, pixels)
        .ok_or("The drawing has no usable size.")?;
    Ok(DynamicImage::ImageRgba8(picture))
}

/// A picture embedded in a drawing, when it is a raster image of a size worth decoding.
fn embedded(data: Arc<Vec<u8>>) -> Option<usvg::ImageKind> {
    let (format, width, height) = {
        let reader = ImageReader::new(Cursor::new(data.as_slice()))
            .with_guessed_format()
            .ok()?;
        let format = reader.format()?;
        let (width, height) = reader.into_dimensions().ok()?;
        (format, width, height)
    };
    if u64::from(width) * u64::from(height) > EMBEDDED_PIXELS {
        return None;
    }
    match format {
        ImageFormat::Png => Some(usvg::ImageKind::PNG(data)),
        ImageFormat::Jpeg => Some(usvg::ImageKind::JPEG(data)),
        ImageFormat::Gif => Some(usvg::ImageKind::GIF(data)),
        ImageFormat::WebP => Some(usvg::ImageKind::WEBP(data)),
        _ => None,
    }
}

/// Draw one page on white and report the page count from the same document.
fn page(
    original: Vec<u8>,
    edge: u32,
    number: NonZeroU32,
) -> Result<(DynamicImage, u32), Box<dyn Error>> {
    let document = hayro::hayro_syntax::Pdf::new(original)
        .map_err(|_| "The document could not be read.")?;
    let pages = document.pages();
    let count = u32::try_from(pages.len())?;
    let page = pages
        .get((number.get() - 1) as usize)
        .ok_or("No such page.")?;
    let (width, height) = page.render_dimensions();
    let scale = edge as f32 / width.max(height);
    if !(scale.is_finite() && width * scale >= 1.0 && height * scale >= 1.0) {
        return Err("The page has no usable size.".into());
    }
    let pixmap = hayro::render(
        page,
        &hayro::RenderCache::new(),
        &InterpreterSettings::default(),
        &hayro::RenderSettings::default(),
        &hayro::PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
        },
    );
    let picture = RgbaImage::from_raw(
        u32::from(pixmap.width()),
        u32::from(pixmap.height()),
        pixmap.data_as_u8_slice().to_vec(),
    )
    .ok_or("The page has no usable size.")?;
    // The white background leaves no transparent pixel.
    Ok((
        DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(picture).into_rgb8()),
        count,
    ))
}

/// Encode a thumbnail: PNG when it has transparent pixels, otherwise JPEG.
fn encode(picture: DynamicImage) -> Result<Vec<u8>, image::ImageError> {
    let mut body = Vec::new();
    let transparent = picture.color().has_alpha()
        && picture.to_rgba8().pixels().any(|pixel| pixel[3] < u8::MAX);
    if transparent {
        picture.write_with_encoder(codecs::png::PngEncoder::new(&mut body))?;
    } else {
        // JPEG takes 8-bit RGB or grey only, so an opaque picture with an alpha channel
        // or 16-bit samples, such as a drawing that fills its canvas, is converted first.
        DynamicImage::ImageRgb8(picture.into_rgb8()).write_with_encoder(
            codecs::jpeg::JpegEncoder::new_with_quality(&mut body, JPEG_QUALITY),
        )?;
    }
    Ok(body)
}
