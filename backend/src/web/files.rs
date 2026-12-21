use super::{Failure, Identity, principal};
use crate::{App, attachments};
use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Query, Request, State, rejection::JsonRejection},
    http::{HeaderMap, Method, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use http_body_util::BodyExt;
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use serde::Deserialize;
use std::{
    num::NonZeroU32,
    sync::{Arc, Mutex, PoisonError},
};
use tokio::time::{Duration, Instant, timeout_at};
use uuid::Uuid;

type Web = (Arc<App>, Arc<Identity>);
const COLLECTION: &str = "/api/mira/files";
const ITEM: &str = "/api/mira/files/{id}";
const MAIL: &str = "/api/mira/mail/attachment";
const FILE_ID: &str = "x-file-id";
const FILE_NAME: &str = "x-file-name";
const TEXT_PREVIEW: &str = "text";
const INLINE_PREVIEW: &str = "1";
const PDF_PAGES: &str = "x-homelab-pages";
const THUMBNAIL_PREVIEW: &str = "thumbnail";
/// Thumbnails never change: a file's id names the same content for its whole life.
const THUMBNAIL_CACHE: &str = "private, max-age=31536000, immutable";

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MailFile {
    inbox_id: String,
    message_id: String,
    attachment_id: String,
    preview: Option<String>,
    /// One-based PDF page for an inline preview.
    page: Option<NonZeroU32>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct FileId {
    id: Uuid,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Selection {
    /// The files to delete together: all of them, or none when one cannot be deleted.
    #[schemars(length(min = 1, max = attachments::DELETE_LIMIT))]
    ids: Vec<Uuid>,
}

pub(crate) fn transports() -> Vec<serde_json::Value> {
    use crate::mcp::serialized_schema;
    use serde_json::json;
    let item = schemars::schema_for!(FileId);
    vec![
        json!({"name":"attachmentUpload", "transport":"http", "method":Method::POST.as_str(), "path":COLLECTION,
            "requestMediaType":"application/octet-stream", "maxBytes":attachments::LIMIT,
            "maxPerMessage": attachments::MAX_PER_MESSAGE,
            "maxPerEmail": crate::mail::MAX_ATTACHMENTS, "maxEmailBytes": crate::mail::ATTACHMENT_BYTES, "idHeader":FILE_ID, "nameHeader":FILE_NAME,
            "responseStatus":StatusCode::CREATED.as_u16(), "outputSchema":serialized_schema::<attachments::Metadata>()}),
        json!({"name":"mailAttachment", "transport":"http", "method":Method::GET.as_str(), "path":MAIL,
            "querySchema":schemars::schema_for!(MailFile), "maxBytes":attachments::LIMIT,
            "inlinePreview":INLINE_PREVIEW, "textPreview":TEXT_PREVIEW, "pagesHeader":PDF_PAGES, "responseBody":"bytes"}),
        json!({"name":"attachmentDownload", "transport":"http", "method":Method::GET.as_str(), "path":ITEM,
            "paramsSchema":item, "querySchema":schemars::schema_for!(Options), "inlinePreview":INLINE_PREVIEW, "pagesHeader":PDF_PAGES, "responseBody":"bytes"}),
        json!({"name":"attachmentText", "transport":"http", "method":Method::GET.as_str(), "path":ITEM, "paramsSchema":item,
            "preview":TEXT_PREVIEW,"outputSchema":serialized_schema::<attachments::preview::Content>()}),
        json!({"name":"attachmentThumbnail", "transport":"http", "method":Method::GET.as_str(), "path":ITEM,
            "paramsSchema":item, "preview":THUMBNAIL_PREVIEW, "responseBody":"bytes"}),
        json!({"name":"attachmentDelete", "transport":"http", "method":Method::DELETE.as_str(), "path":ITEM,
            "paramsSchema":item,"responseStatus":StatusCode::NO_CONTENT.as_u16()}),
        json!({"name":"attachmentDeleteMany", "transport":"http", "method":Method::DELETE.as_str(), "path":COLLECTION,
            "requestMediaType":"application/json", "inputSchema":schemars::schema_for!(Selection),
            "maxItems":attachments::DELETE_LIMIT, "responseStatus":StatusCode::NO_CONTENT.as_u16()}),
    ]
}
impl IntoResponse for crate::Error {
    fn into_response(self) -> Response {
        let code = match self.0 {
            StatusCode::BAD_REQUEST => "BAD_REQUEST",
            StatusCode::UNAUTHORIZED => "UNAUTHORIZED",
            StatusCode::FORBIDDEN => "FORBIDDEN",
            StatusCode::NOT_FOUND => "NOT_FOUND",
            StatusCode::CONFLICT => "CONFLICT",
            StatusCode::PRECONDITION_FAILED => "PRECONDITION_FAILED",
            StatusCode::PAYLOAD_TOO_LARGE => "PAYLOAD_TOO_LARGE",
            StatusCode::UNSUPPORTED_MEDIA_TYPE => "UNSUPPORTED_MEDIA_TYPE",
            _ => "UNAVAILABLE",
        };
        (
            self.0,
            Json(serde_json::json!({"code":code,"message":self.1})),
        )
            .into_response()
    }
}

fn accessible(method: &Method, headers: &HeaderMap, identity: &Identity) -> bool {
    let origin = headers.get(header::ORIGIN);
    let site = headers.get("sec-fetch-site");
    if headers.contains_key(header::AUTHORIZATION)
        || site.is_some_and(|s| s != "same-origin")
        || origin.is_some() && !super::same_origin(headers, identity)
    {
        return false;
    }
    super::same_origin(headers, identity)
        || (method == Method::GET && site.is_some_and(|s| s == "same-origin"))
}
async fn authorize(
    State((_, identity)): State<Web>,
    mut request: Request,
    next: middleware::Next,
) -> Result<Response, Failure> {
    if !accessible(request.method(), request.headers(), &identity) {
        return Err(Failure::forbidden());
    }
    let session = identity.session(request.headers())?;
    let activity = request.method() != Method::GET
        || request
            .headers()
            .get("x-homelab-passive")
            .is_none_or(|v| v != "1");
    let mail = request.uri().path() == MAIL;
    let owner = principal(identity.endpoint(), &session.token, mail, activity).await?;
    request.extensions_mut().insert(Owner(owner.clone()));
    let mut response = next.run(request).await;
    if mail
        && response.status().is_success()
        && principal(identity.endpoint(), &session.token, true, false).await? != owner
    {
        return Err(Failure::forbidden());
    }
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        header::HeaderValue::from_static(
            "default-src 'none'; sandbox; frame-ancestors 'self'",
        ),
    );
    if !headers.contains_key(header::CACHE_CONTROL) {
        headers.insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("private, no-store"),
        );
    }
    Ok(response)
}
#[derive(Clone)]
struct Owner(String);

// Preview requests never compete with incoming bodies. The document helper
// separately limits parsing once complete files are available.
fn preview_slot() -> Result<tokio::sync::SemaphorePermit<'static>, crate::Error> {
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    SLOTS.try_acquire().map_err(|_| {
        crate::Error(
            StatusCode::TOO_MANY_REQUESTS,
            "File processing is busy. Try again shortly.".into(),
        )
    })
}

// Allow two tabs to upload together, leaving room for another owner. Keep
// each slot through validation and storage, even before quota reservation.
static UPLOADS: Mutex<[Option<String>; 3]> = Mutex::new([None, None, None]);
struct UploadSlot(usize);

impl UploadSlot {
    fn acquire(owner: &str) -> Result<Self, crate::Error> {
        let mut slots = UPLOADS.lock().unwrap_or_else(PoisonError::into_inner);
        let busy = || {
            crate::Error(
                StatusCode::TOO_MANY_REQUESTS,
                "Uploads are busy. Try again shortly.".into(),
            )
        };
        if slots.iter().flatten().filter(|id| *id == owner).count() >= 2 {
            return Err(busy());
        }
        let index = slots.iter().position(Option::is_none).ok_or_else(busy)?;
        slots[index] = Some(owner.to_owned());
        Ok(Self(index))
    }
}

impl Drop for UploadSlot {
    fn drop(&mut self) {
        UPLOADS.lock().unwrap_or_else(PoisonError::into_inner)[self.0] = None;
    }
}

async fn read_upload(mut body: Body) -> Result<Vec<u8>, crate::Error> {
    const WINDOW: Duration = Duration::from_secs(10);
    const PROGRESS: usize = 256 * 1024;
    let timeout =
        || crate::Error(StatusCode::REQUEST_TIMEOUT, "File upload timed out.".into());
    let start = Instant::now();
    let end = start + Duration::from_secs(120);
    let mut deadline = start + WINDOW;
    let mut bytes = Vec::new();
    let mut checkpoint = 0;
    loop {
        let frame = timeout_at(deadline, body.frame())
            .await
            .map_err(|_| timeout())?;
        if Instant::now() >= deadline {
            return Err(timeout());
        }
        let Some(frame) = frame else { return Ok(bytes) };
        let frame =
            frame.map_err(|_| crate::Error::bad("File upload was interrupted."))?;
        let Ok(part) = frame.into_data() else {
            continue;
        };
        if part.len() > attachments::LIMIT - bytes.len() {
            return Err(crate::Error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "Files must be 25 MiB or smaller.".into(),
            ));
        }
        bytes.extend_from_slice(&part);
        // A single byte or an empty frame must not reset the progress window.
        if bytes.len() - checkpoint >= PROGRESS {
            checkpoint = bytes.len();
            deadline = end.min(Instant::now() + WINDOW);
        }
    }
}

async fn upload(
    State((app, _)): State<Web>,
    axum::Extension(Owner(owner)): axum::Extension<Owner>,
    req: Request,
) -> Result<Response, crate::Error> {
    let id = req
        .headers()
        .get(FILE_ID)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| Uuid::parse_str(v).ok())
        .ok_or_else(|| crate::Error::bad("Invalid attachment ID."))?;
    let encoded = req
        .headers()
        .get(FILE_NAME)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| crate::Error::bad("Invalid filename."))?;
    let mut escaped = encoded.as_bytes().iter();
    while let Some(b) = escaped.next() {
        if *b == b'%'
            && !(escaped.next().is_some_and(u8::is_ascii_hexdigit)
                && escaped.next().is_some_and(u8::is_ascii_hexdigit))
        {
            return Err(crate::Error::bad("Invalid filename."));
        }
    }
    let name = percent_decode_str(encoded)
        .decode_utf8()
        .map_err(|_| crate::Error::bad("Invalid filename."))?
        .into_owned();
    let _slot = UploadSlot::acquire(&owner)?;
    let bytes = read_upload(req.into_body()).await?;
    let file = attachments::save(
        &app.pool,
        &owner,
        &format!("human:{owner}"),
        id,
        name,
        &bytes,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(file)).into_response())
}
#[derive(Deserialize, schemars::JsonSchema)]
struct Options {
    preview: Option<String>,
    /// Render this PDF page instead of embedding the original document.
    page: Option<NonZeroU32>,
}

fn check_page(
    preview: Option<&str>,
    page: Option<NonZeroU32>,
) -> Result<(), crate::Error> {
    if page.is_some() && preview != Some(INLINE_PREVIEW) {
        return Err(crate::Error::bad(
            "Choose the document view to read a PDF page.",
        ));
    }
    Ok(())
}

async fn pdf_page(
    media: &str,
    bytes: &[u8],
    number: NonZeroU32,
) -> Result<Response, crate::Error> {
    if media != "application/pdf" {
        return Err(crate::Error::bad("Page selection requires a PDF file."));
    }
    let (pages, body) = attachments::thumbnail::pdf_preview(bytes, number).await?;
    let mut response = (
        [
            (header::CONTENT_TYPE, "image/jpeg"),
            (header::HeaderName::from_static("x-homelab-preview"), "pdf"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        body,
    )
        .into_response();
    response.headers_mut().insert(PDF_PAGES, pages.into());
    Ok(response)
}
async fn read(
    State((app, _)): State<Web>,
    axum::Extension(Owner(owner)): axum::Extension<Owner>,
    Path(FileId { id }): Path<FileId>,
    Query(opts): Query<Options>,
) -> Result<Response, crate::Error> {
    check_page(opts.preview.as_deref(), opts.page)?;
    if opts.preview.as_deref() == Some(THUMBNAIL_PREVIEW) {
        let (media_type, body) =
            attachments::thumbnail::read(&app.pool, &owner, id).await?;
        return Ok((
            [
                (header::CONTENT_TYPE, media_type),
                (header::CONTENT_DISPOSITION, "inline"),
                (header::CACHE_CONTROL, THUMBNAIL_CACHE),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            body,
        )
            .into_response());
    }
    let _slot = (opts.preview.as_deref() == Some(TEXT_PREVIEW))
        .then(preview_slot)
        .transpose()?;
    let (file, bytes) = attachments::read(&app.pool, &owner, id).await?;
    if let Some(number) = opts.page {
        return pdf_page(&file.media_type, &bytes, number).await;
    }
    serve(file.name, file.media_type, bytes, opts.preview.as_deref()).await
}

async fn read_mail(
    State((app, _)): State<Web>,
    axum::Extension(Owner(owner)): axum::Extension<Owner>,
    Query(q): Query<MailFile>,
) -> Result<Response, crate::Error> {
    let preview = q.preview.as_deref();
    check_page(preview, q.page)?;
    if !matches!(preview, None | Some(TEXT_PREVIEW | INLINE_PREVIEW)) {
        return Err(crate::Error::bad("Unknown mail preview."));
    }
    let _slot = (preview.is_some() && q.page.is_none())
        .then(preview_slot)
        .transpose()?;
    let (name, bytes) = crate::mira::mail_attachment(
        &app.pool,
        &owner,
        &q.inbox_id,
        &q.message_id,
        &q.attachment_id,
    )
    .await?;
    // The sender controls the declared MIME type. Only verified bytes can be
    // previewed. Unknown formats can only be explicitly downloaded as binary.
    if preview.is_some() && q.page.is_none() && attachments::office::candidate(&bytes) {
        return Ok(Json(attachments::office::read(&bytes).await?).into_response());
    }
    let media = match attachments::media(&bytes) {
        Ok(media) => media,
        Err(_) if preview.is_none() => "application/octet-stream",
        Err(e) => return Err(e),
    };
    // Detect the representation once, without requiring a second provider
    // download or relying on the sender's MIME declaration.
    if preview == Some(INLINE_PREVIEW) && (media == "application/pdf" || q.page.is_some())
    {
        return pdf_page(media, &bytes, q.page.unwrap_or(NonZeroU32::MIN)).await;
    }
    if preview == Some(INLINE_PREVIEW)
        && media.starts_with("text/plain")
        && !attachments::drawing(media, &name)
    {
        return serve(name, media.to_owned(), bytes, Some(TEXT_PREVIEW)).await;
    }
    serve(name, media.to_owned(), bytes, preview).await
}

async fn serve(
    name: String,
    media: String,
    bytes: Vec<u8>,
    representation: Option<&str>,
) -> Result<Response, crate::Error> {
    if representation == Some(TEXT_PREVIEW) {
        return Ok(
            Json(attachments::preview::content(&name, &media, &bytes).await?)
                .into_response(),
        );
    }
    let preview = representation == Some(INLINE_PREVIEW);
    let drawing = attachments::drawing(&media, &name);
    let inline = preview
        && (matches!(
            media.as_str(),
            "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "application/pdf"
        ) || media.starts_with("text/plain") && !drawing);
    let disposition = format!(
        "{}; filename*=UTF-8''{}",
        if inline { "inline" } else { "attachment" },
        utf8_percent_encode(&name, NON_ALPHANUMERIC)
    );
    // The viewer shows a drawing in an image element, where it runs no script and loads
    // nothing. Opened on its own it stays a download, and the sandbox applies either way.
    let media_type = if preview && drawing {
        "image/svg+xml".to_owned()
    } else {
        media
    };
    Ok((
        [
            (header::CONTENT_TYPE, media_type),
            (header::CONTENT_DISPOSITION, disposition),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
        ],
        bytes,
    )
        .into_response())
}
async fn delete(
    State((app, _)): State<Web>,
    axum::Extension(Owner(owner)): axum::Extension<Owner>,
    Path(FileId { id }): Path<FileId>,
) -> Result<StatusCode, crate::Error> {
    attachments::delete(&app.pool, &owner, &format!("human:{owner}"), &[id]).await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn delete_many(
    State((app, _)): State<Web>,
    axum::Extension(Owner(owner)): axum::Extension<Owner>,
    selection: Result<Json<Selection>, JsonRejection>,
) -> Result<StatusCode, crate::Error> {
    let Json(Selection { ids }) = selection
        .map_err(|_| crate::Error::bad("Name between 1 and 100 files to delete."))?;
    attachments::delete(&app.pool, &owner, &format!("human:{owner}"), &ids).await?;
    Ok(StatusCode::NO_CONTENT)
}
pub(super) fn router(app: Arc<App>, identity: Arc<Identity>) -> Router {
    let state = (app, identity);
    Router::new()
        .route(COLLECTION, post(upload).delete(delete_many))
        .route(ITEM, get(read).delete(delete))
        .route(MAIL, get(read_mail))
        .route_layer(middleware::from_fn_with_state(state.clone(), authorize))
        .with_state(state)
}
