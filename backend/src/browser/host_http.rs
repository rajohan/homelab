use super::*;
use axum::body::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use std::time::Duration;
pub(crate) fn unavailable() -> Error {
    Error(
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
        "Private browser host unavailable.".into(),
    )
}
/// No proxy, redirects, DNS, or page-supplied host address participate in the private host protocol.
pub(super) async fn post(
    host: Uuid,
    path: &'static str,
    body: Value,
) -> Result<hyper::Response<hyper::body::Incoming>, Error> {
    let stream = live::connect(&live::root()?, host, true)
        .await
        .map_err(|_| unavailable())?;
    let (mut sender, conn) = http1::handshake(TokioIo::new(stream))
        .await
        .map_err(|_| unavailable())?;
    tokio::spawn(async move {
        let _ = conn.await;
    });
    let req = hyper::Request::post(path)
        .header("host", "localhost")
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(serde_json::to_vec(&body)?)))
        .map_err(|_| unavailable())?;
    let response = sender.send_request(req).await.map_err(|_| unavailable())?;
    if !response.status().is_success() {
        if path == "/viewer" && response.status().is_client_error() {
            return Err(Error::conflict(
                "The selected browser page or its control changed.",
            ));
        }
        return Err(unavailable());
    }
    Ok(response)
}
pub(super) async fn request(
    host: Uuid,
    path: &'static str,
    body: Value,
    limit: usize,
    timeout: Duration,
) -> Result<(axum::http::HeaderMap, Bytes), Error> {
    tokio::time::timeout(timeout, async {
        let response = post(host, path, body).await?;
        let (parts, bytes) = response.into_parts();
        if parts
            .headers
            .get("content-length")
            .and_then(|h| h.to_str().ok())
            .and_then(|h| h.parse::<usize>().ok())
            .is_some_and(|n| n > limit)
        {
            return Err(unavailable());
        }
        let bytes = Limited::new(bytes, limit)
            .collect()
            .await
            .map_err(|_| unavailable())?
            .to_bytes();
        Ok((parts.headers, bytes))
    })
    .await
    .map_err(|_| unavailable())?
}
pub(crate) async fn json_request(
    host: Uuid,
    path: &'static str,
    body: Value,
    limit: usize,
    timeout: Duration,
) -> Result<Value, Error> {
    let (_, bytes) = request(host, path, body, limit, timeout).await?;
    serde_json::from_slice(&bytes).map_err(|_| unavailable())
}
pub(crate) async fn find() -> Result<Option<Uuid>, Error> {
    let Ok(root) = live::root() else {
        return Ok(None);
    };
    let mut dir = match tokio::fs::read_dir(root.join(".browser-live")).await {
        Ok(d) => d,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(unavailable()),
    };
    let mut host = None;
    while let Some(entry) = dir.next_entry().await.map_err(|_| unavailable())? {
        let file = entry.file_type().await.map_err(|_| unavailable())?;
        #[cfg(unix)]
        let socket = {
            use std::os::unix::fs::FileTypeExt;
            file.is_socket()
        };
        #[cfg(windows)]
        let socket = file.is_file(); // Marker for the host's private named pipe.
        if !socket {
            continue;
        }
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(|s| s.strip_suffix(".pc")) else {
            continue;
        };
        let Ok(uuid) = Uuid::parse_str(id) else {
            continue;
        };
        if uuid.to_string() != id {
            continue;
        }
        if host.replace(uuid).is_some() {
            return Ok(None);
        }
    }
    Ok(host)
}
