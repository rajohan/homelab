use super::{
    live::{self, QueryParams},
    *,
};
use axum::{
    Json,
    body::Body,
    extract::{Extension, Query, State, rejection::JsonRejection},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use http_body_util::BodyExt;
use std::io;
use tokio::time::{Duration, Instant, timeout_at};

#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Download {
    observation_id: Uuid,
    #[serde(rename = "ref")]
    #[schemars(regex(pattern = r"^p[0-9]{1,16}:[0-9]{1,6}$"))]
    reference: String,
    #[schemars(length(min=1),extend("x-maxUtf16Length"=2048))]
    origin: String,
    name: String,
}
const NAME_LIMIT: usize = 200;
pub(super) fn name_schema() -> Value {
    json!({"type":"string","minLength":1,"x-maxUtf16Length":NAME_LIMIT,"pattern":r"^[^\p{Cc}\p{Cs}/\\]*$"})
}
pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.encode_utf16().count() <= NAME_LIMIT
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
}
pub(crate) fn valid_reference(reference: &str) -> bool {
    numbered_reference(reference, 'p')
}
pub(crate) fn numbered_reference(reference: &str, prefix: char) -> bool {
    let Some((page, element)) = reference
        .strip_prefix(prefix)
        .and_then(|s| s.split_once(':'))
    else {
        return false;
    };
    (1..=16).contains(&page.len())
        && (1..=6).contains(&element.len())
        && [page, element]
            .iter()
            .all(|s| s.bytes().all(|b| b.is_ascii_digit()))
}
const LIMIT: usize = 25 * 1024 * 1024;
fn unavailable() -> Error {
    Error::conflict("Download unavailable.")
}
pub(super) async fn download(
    State(pool): State<PgPool>,
    Extension(caller): Extension<Caller>,
    Query(q): Query<QueryParams>,
    body: Result<Json<Download>, JsonRejection>,
) -> Response {
    let response = match deliver(&pool, caller, q, body).await {
        Ok(r) => r,
        Err(e) if e.0 == StatusCode::PRECONDITION_FAILED && e.1 == "STEP_UP_REQUIRED" => {
            (e.0, Json(json!({"code":"STEP_UP_REQUIRED"}))).into_response()
        }
        Err(_) => (
            StatusCode::CONFLICT,
            Json(json!({"code":"DOWNLOAD_UNAVAILABLE"})),
        )
            .into_response(),
    };
    viewer::private(response)
}
async fn deliver(
    pool: &PgPool,
    caller: Caller,
    q: QueryParams,
    body: Result<Json<Download>, JsonRejection>,
) -> Result<Response, Error> {
    let Caller::Browser(who) = caller else {
        return Err(unavailable());
    };
    let Json(mut d) = body.map_err(|_| unavailable())?;
    d.name = d.name.trim().to_owned();
    if d.origin.is_empty()
        || d.origin.encode_utf16().count() > 2048
        || !valid_name(&d.name)
        || !valid_reference(&d.reference)
    {
        return Err(unavailable());
    }
    let r = live::route(pool, &who.owner, &q).await?;
    if !r.control {
        return Err(unavailable());
    }
    who.revalidate(true).await?;
    let deadline = Instant::now() + Duration::from_secs(32);
    let response=timeout_at(deadline,host_http::post(r.host,"/device-download",json!({"owner":who.owner,"accessId":q.id,"epoch":q.epoch,"processId":r.process,"download":d}))).await.map_err(|_|unavailable())??;
    let size = response
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| *n > 0 && *n <= LIMIT)
        .ok_or_else(unavailable)?;
    who.revalidate(false).await?;
    if live::route(pool, &who.owner, &q).await? != r {
        return Err(unavailable());
    }
    let chunks = futures_util::stream::try_unfold(
        (response.into_body(), size),
        move |(mut body, left)| async move {
            loop {
                let next = timeout_at(deadline, body.frame()).await.map_err(|_| {
                    io::Error::new(io::ErrorKind::TimedOut, "Transfer expired")
                })?;
                let Some(frame) = next else {
                    return if left == 0 {
                        Ok(None)
                    } else {
                        Err(io::Error::new(
                            io::ErrorKind::UnexpectedEof,
                            "Incomplete transfer",
                        ))
                    };
                };
                if let Ok(bytes) = frame.map_err(io::Error::other)?.into_data() {
                    let remaining = left.checked_sub(bytes.len()).ok_or_else(|| {
                        io::Error::new(
                            io::ErrorKind::InvalidData,
                            "Unexpected transfer size",
                        )
                    })?;
                    return Ok(Some((bytes, (body, remaining))));
                }
            }
        },
    );
    Response::builder()
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, size)
        .header(
            header::CONTENT_DISPOSITION,
            format!(
                "attachment; filename*=UTF-8''{}",
                percent_encoding::utf8_percent_encode(
                    &d.name,
                    percent_encoding::NON_ALPHANUMERIC
                )
            ),
        )
        .body(Body::from_stream(chunks))
        .map_err(|_| unavailable())
}
