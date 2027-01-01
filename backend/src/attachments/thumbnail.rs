//! Small previews of stored images, SVG drawings and PDFs for the file library. A confined
//! helper child makes each on the first request; it is kept beside the stored file until
//! the file is removed.

use super::{
    LIMIT, directory, drawing, helper, io, media, open_plain, picture::DRAWING_LIMIT,
    remove, verified_bytes,
};
use crate::Error;
use axum::http::StatusCode;
use sqlx::PgPool;
use std::{
    collections::HashSet,
    io::ErrorKind,
    num::NonZeroU32,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};
use tokio::{
    fs,
    io::{AsyncReadExt, AsyncWriteExt},
    sync::Semaphore,
};
use uuid::Uuid;

/// Larger than any thumbnail; a bigger cached file is not one.
const CACHED: u64 = 4 * 1024 * 1024;
/// Decoding is memory- and CPU-heavy, so only this many helpers decode at once.
static DECODING: Semaphore = Semaphore::const_new(2);
/// The folder under the file store's root that holds the thumbnails.
const FOLDER: &str = ".thumbnails";
/// How often this process looks for thumbnails nothing uses any more.
const SWEEP_EVERY: Duration = Duration::from_secs(10 * 60);
/// A temporary file this old belongs to a write that will not finish.
const ABANDONED: Duration = Duration::from_secs(10 * 60);
static SWEPT: Mutex<Option<Instant>> = Mutex::new(None);

fn unsupported() -> Error {
    Error(
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "This file has no thumbnail.".into(),
    )
}

/// Where the thumbnail of a stored file is kept, under the file store's root.
pub(crate) fn path(root: &Path, id: Uuid) -> PathBuf {
    root.join(FOLDER).join(id.to_string())
}

/// Remove what an interrupted process can leave behind: temporary files of writes that
/// never finished, and thumbnails or markers of files that are deleted or gone. It lists
/// the folder and looks the ids up in batches, at most once per `SWEEP_EVERY`.
pub(super) async fn sweep(pool: &PgPool, root: &Path) -> Result<usize, Error> {
    {
        let mut last = SWEPT.lock().unwrap_or_else(PoisonError::into_inner);
        if last.is_some_and(|at| at.elapsed() < SWEEP_EVERY) {
            return Ok(0);
        }
        *last = Some(Instant::now());
    }
    let mut entries = match fs::read_dir(root.join(FOLDER)).await {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(io(e)),
    };
    let mut stale = Vec::new();
    let mut thumbnails = Vec::new();
    while let Some(entry) = entries.next_entry().await.map_err(io)? {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.ends_with(".tmp") {
            // A link's own age counts: the metadata of a folder entry does not follow it.
            let modified = entry.metadata().await.and_then(|m| m.modified());
            if modified.is_ok_and(|at| at.elapsed().is_ok_and(|age| age > ABANDONED)) {
                stale.push(entry.path());
            }
        } else if let Ok(id) = Uuid::parse_str(name) {
            thumbnails.push((id, entry.path()));
        }
    }
    for batch in thumbnails.chunks(1000) {
        let ids: Vec<Uuid> = batch.iter().map(|(id, _)| *id).collect();
        let live: HashSet<Uuid> = sqlx::query_scalar(
            "SELECT id FROM mira_attachments WHERE id=ANY($1) AND deleted_at IS NULL",
        )
        .bind(&ids)
        .fetch_all(pool)
        .await?
        .into_iter()
        .collect();
        stale.extend(
            batch
                .iter()
                .filter(|(id, _)| !live.contains(id))
                .map(|(_, path)| path.clone()),
        );
    }
    for path in &stale {
        remove(path).await?;
    }
    Ok(stale.len())
}

/// What the `picture` helper makes a thumbnail from: a stored image, an SVG drawing small
/// enough to draw, or a PDF. Other files have no thumbnail.
fn source(media_type: &str, name: &str, bytes: i32) -> Option<&'static str> {
    match media_type {
        "image/png" | "image/jpeg" | "image/gif" | "image/webp" => Some("raster"),
        "application/pdf" => Some("pdf"),
        _ if drawing(media_type, name) => usize::try_from(bytes)
            .is_ok_and(|bytes| bytes <= DRAWING_LIMIT)
            .then_some("svg"),
        _ => None,
    }
}

/// Give the owner's thumbnail of a stored image, SVG drawing or PDF, making it on the first
/// request. Other files, and files the helper cannot read within its limits, have none.
pub(crate) async fn read(
    pool: &PgPool,
    owner: &str,
    id: Uuid,
) -> Result<(&'static str, Vec<u8>), Error> {
    let (media_type, name, bytes, sha256): (String, String, i32, String) = sqlx::query_as("SELECT media_type,name,bytes,sha256 FROM mira_attachments WHERE owner=$1 AND id=$2 AND ready_at IS NOT NULL AND deleted_at IS NULL")
        .bind(owner).bind(id).fetch_optional(pool).await?.ok_or_else(|| Error::missing("File not found."))?;
    let kind = source(&media_type, &name, bytes).ok_or_else(unsupported)?;
    let root = directory().await?;
    let target = path(&root, id);
    if let Some(cached) = cached(&target).await? {
        return served(cached);
    }
    let _permit = DECODING
        .acquire()
        .await
        .map_err(|_| Error::precondition("Thumbnails are unavailable."))?;
    // Another request may have made it while this one waited.
    if let Some(cached) = cached(&target).await? {
        return served(cached);
    }
    let original = verified_bytes(id, bytes, &sha256).await?;
    // An empty file records that the helper failed, crashed, hit a limit or timed out, so
    // the file is not tried again. A helper that cannot start leaves no record.
    let body = helper::run(&["picture", kind], &[&original], CACHED as usize)
        .await?
        .filter(|body| matches!(media(body), Ok("image/jpeg" | "image/png")))
        .unwrap_or_default();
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

/// Make one in-memory preview from a validated screenshot without opening the file store.
pub(crate) async fn transient(bytes: &[u8]) -> Option<Vec<u8>> {
    let _permit = DECODING.acquire().await.ok()?;
    helper::run(&["picture", "raster"], &[bytes], 2 << 20)
        .await
        .ok()
        .flatten()
        .filter(|body| matches!(media(body), Ok("image/jpeg" | "image/png")))
}

/// The first frame of a stored image as a PNG, reduced to at most 2048 pixels on a side, for
/// a model that cannot read the image itself. `None` when the helper cannot make it.
pub(crate) async fn still(original: &[u8]) -> Option<Vec<u8>> {
    let _permit = DECODING.acquire().await.ok()?;
    helper::run(&["picture", "still"], &[original], LIMIT)
        .await
        .ok()
        .flatten()
        .filter(|body| media(body).is_ok_and(|kind| kind == "image/png"))
}

/// Render a single PDF page without caching it. Keep the thumbnail limits.
pub(crate) async fn pdf_preview(
    original: &[u8],
    number: NonZeroU32,
) -> Result<(u32, Vec<u8>), Error> {
    let _permit = DECODING
        .try_acquire()
        .map_err(|_| Error::precondition("The preview service is busy. Try again."))?;
    // The request starts with the page number, the reply ends with the page count.
    let mut image = helper::run(
        &["picture", "pdf-preview"],
        &[&number.get().to_be_bytes(), original],
        CACHED as usize + 4,
    )
    .await?
    .ok_or_else(unsupported)?;
    let footer = image.last_chunk::<4>().ok_or_else(unsupported)?;
    let pages = u32::from_be_bytes(*footer);
    image.truncate(image.len() - 4);
    if pages < number.get() || !matches!(media(&image), Ok("image/jpeg")) {
        return Err(unsupported());
    }
    Ok((pages, image))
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
