//! Small previews of stored raster images for the file library, made on first request and
//! kept beside the stored files until the file is removed.

use super::{directory, io, media, open_plain, remove, verified_bytes};
use crate::Error;
use axum::http::StatusCode;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, codecs};
use sqlx::PgPool;
use std::{
    io::{Cursor, ErrorKind},
    path::{Path, PathBuf},
};
use tokio::{
    fs,
    io::{AsyncReadExt, AsyncWriteExt},
    sync::Semaphore,
};
use uuid::Uuid;

/// The longest edge of a thumbnail, in pixels.
const EDGE: u32 = 640;
const JPEG_QUALITY: u8 = 80;
/// Larger than any thumbnail of `EDGE` pixels; a bigger cached file is not one.
const CACHED: u64 = 4 * 1024 * 1024;
/// Decoding is memory- and CPU-heavy, so only this many images decode at once.
static DECODING: Semaphore = Semaphore::const_new(2);

fn unsupported() -> Error {
    Error(
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "This file has no thumbnail.".into(),
    )
}

/// Where the thumbnail of a stored file is kept, under the file store's root.
pub(crate) fn path(root: &Path, id: Uuid) -> PathBuf {
    root.join(".thumbnails").join(id.to_string())
}

/// Give the owner's thumbnail of a stored raster image, making it on the first request.
/// Files that are not raster images, or that do not decode within the limits, have none.
pub(crate) async fn read(
    pool: &PgPool,
    owner: &str,
    id: Uuid,
) -> Result<(&'static str, Vec<u8>), Error> {
    let (media_type, bytes, sha256): (String, i32, String) = sqlx::query_as("SELECT media_type,bytes,sha256 FROM mira_attachments WHERE owner=$1 AND id=$2 AND ready_at IS NOT NULL AND deleted_at IS NULL")
        .bind(owner).bind(id).fetch_optional(pool).await?.ok_or_else(|| Error::missing("File not found."))?;
    if !media_type.starts_with("image/") {
        return Err(unsupported());
    }
    let root = directory().await?;
    let target = path(&root, id);
    if let Some(cached) = cached(&target).await? {
        return served(cached);
    }
    let permit = DECODING
        .acquire()
        .await
        .map_err(|_| Error::precondition("Thumbnails are unavailable."))?;
    // Another request may have made it while this one waited.
    if let Some(cached) = cached(&target).await? {
        return served(cached);
    }
    let original = verified_bytes(id, bytes, &sha256).await?;
    // The decode keeps its permit even when the request is abandoned meanwhile.
    let made = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        render(&original)
    })
    .await
    .map_err(|_| Error::precondition("The thumbnail could not be made."))?;
    // An empty file records that the image cannot be decoded, so it is not tried again.
    let body = made.unwrap_or_default();
    store(&target, &body).await?;
    // A deletion removes the thumbnail after it commits. One that committed while this
    // thumbnail was written may have missed it, so this request removes it instead.
    let live: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM mira_attachments WHERE id=$1 AND owner=$2 AND deleted_at IS NULL)",
    )
    .bind(id)
    .bind(owner)
    .fetch_one(pool)
    .await?;
    if !live {
        remove(&target).await?;
        return Err(Error::missing("File not found."));
    }
    served(body)
}

fn served(body: Vec<u8>) -> Result<(&'static str, Vec<u8>), Error> {
    match media(&body) {
        Ok(kind @ ("image/jpeg" | "image/png")) => Ok((kind, body)),
        _ => Err(unsupported()),
    }
}

async fn cached(target: &Path) -> Result<Option<Vec<u8>>, Error> {
    let file = match open_plain(target).await {
        Ok(Some((file, metadata))) if metadata.len() <= CACHED => file,
        // Something other than a thumbnail is replaced by a new one.
        Ok(_) => return Ok(None),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io(e)),
    };
    let mut body = Vec::new();
    file.take(CACHED + 1)
        .read_to_end(&mut body)
        .await
        .map_err(io)?;
    Ok(Some(body))
}

/// Write the whole thumbnail under a temporary name, then move it into place, so a reader
/// never sees part of one.
async fn store(target: &Path, body: &[u8]) -> Result<(), Error> {
    let folder = target
        .parent()
        .ok_or_else(|| io(ErrorKind::NotFound.into()))?;
    let mut directories = fs::DirBuilder::new();
    directories.recursive(true);
    #[cfg(unix)]
    directories.mode(0o700);
    directories.create(folder).await.map_err(io)?;
    let temporary = folder.join(format!("{}.tmp", Uuid::now_v7()));
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    let written = async {
        let mut file = options.open(&temporary).await?;
        file.write_all(body).await?;
        file.flush().await?;
        drop(file);
        fs::rename(&temporary, target).await
    }
    .await;
    if written.is_err() {
        let _ = fs::remove_file(&temporary).await;
    }
    written.map_err(io)
}

/// Decode the first frame within fixed limits, shrink it to `EDGE` pixels on its longer side,
/// turn it upright and encode it: PNG when it has transparent pixels, otherwise JPEG.
fn render(original: &[u8]) -> Result<Vec<u8>, image::ImageError> {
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
    if picture.width().max(picture.height()) > EDGE {
        picture = picture.thumbnail(EDGE, EDGE);
    }
    // Rotating the small picture copies far less than rotating the decoded one.
    picture.apply_orientation(orientation);
    let mut body = Vec::new();
    let transparent = picture.color().has_alpha()
        && picture.to_rgba8().pixels().any(|pixel| pixel[3] < u8::MAX);
    if transparent {
        picture.write_with_encoder(codecs::png::PngEncoder::new(&mut body))?;
    } else {
        picture.write_with_encoder(codecs::jpeg::JpegEncoder::new_with_quality(
            &mut body,
            JPEG_QUALITY,
        ))?;
    }
    Ok(body)
}
