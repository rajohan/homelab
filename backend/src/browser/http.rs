use super::{
    live::{self, QueryParams},
    *,
};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{
        DefaultBodyLimit, Extension, Query, State, WebSocketUpgrade,
        rejection::JsonRejection,
        ws::{Message, WebSocket},
    },
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub(crate) fn router(pool: PgPool) -> Router {
    Router::new()
        .route("/api/mira/browser/display", get(display))
        .route("/api/mira/browser/viewer", post(viewer::viewer))
        .route(
            "/api/mira/browser/download",
            post(download::download).layer(DefaultBodyLimit::max(4096)),
        )
        .route("/api/mira/browser/clipboard", post(clipboard))
        .layer(DefaultBodyLimit::max(64 * 1024))
        .with_state(pool)
}
fn fail(e: Error) -> Response {
    (
        e.0,
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(json!({"error":e.1})),
    )
        .into_response()
}
async fn display(
    State(pool): State<PgPool>,
    Extension(caller): Extension<Caller>,
    Query(q): Query<QueryParams>,
    ws: WebSocketUpgrade,
) -> Response {
    let Caller::Browser(who) = caller else {
        return fail(Error::forbidden("Sign in to view this browser."));
    };
    let route = match live::route(&pool, &who.owner, &q).await {
        Ok(r) => r,
        Err(e) => return fail(e),
    };
    if route.desktop.is_some() {
        return fail(Error::precondition(
            "Use the Windows browser viewer for this session.",
        ));
    }
    let stream = match route.display().await {
        Ok(s) => s,
        Err(e) => return fail(e),
    };
    ws.max_message_size(64 * 1024)
        .max_frame_size(64 * 1024)
        .max_write_buffer_size(4 * 1024 * 1024)
        .protocols(["binary"])
        .on_upgrade(move |ws| async move {
            // Revoke promptly even if either transport is continuously busy or blocked by backpressure.
            let renewal = async {
                loop {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    let ok = tokio::time::timeout(Duration::from_secs(3), async {
                        who.revalidate(false).await?;
                        live::route(&pool, &who.owner, &q).await
                    })
                    .await;
                    if !matches!(ok,Ok(Ok(ref next)) if next==&route) {
                        break;
                    }
                }
            };
            tokio::select! {_=rfb(ws,stream)=>{},_=renewal=>{}}
        })
}

async fn rfb(mut ws: WebSocket, mut stream: live::Stream) {
    let mut buffer = vec![0; 64 * 1024];
    loop {
        tokio::select! {
            chunk=stream.read(&mut buffer)=>match chunk{
                Ok(n) if n>0=>{if ws.send(Message::Binary(Bytes::copy_from_slice(&buffer[..n]))).await.is_err(){return;}},
                _=>return
            },
            msg=ws.recv()=>match msg{Some(Ok(Message::Binary(data)))=>{if stream.write_all(&data).await.is_err(){return;}},
                Some(Ok(Message::Ping(_) | Message::Pong(_)))=>{},_=>return}
        }
    }
}

#[derive(Deserialize, serde::Serialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub(crate) enum Clipboard {
    Copy,
    Read,
    Paste { text: String },
}
impl Clipboard {
    pub(crate) fn validate(&self) -> Result<(), Error> {
        if matches!(self, Self::Paste{text} if text.encode_utf16().count()>8192) {
            return Err(Error::bad("Clipboard text is too long."));
        }
        Ok(())
    }
}
async fn clipboard(
    State(pool): State<PgPool>,
    Extension(caller): Extension<Caller>,
    Query(q): Query<QueryParams>,
    body: Result<Json<Clipboard>, JsonRejection>,
) -> Response {
    let Caller::Browser(who) = caller else {
        return fail(Error::forbidden("Sign in to use the clipboard."));
    };
    let result = async {
        let Json(cmd) = body.map_err(|_| Error::bad("Invalid clipboard request."))?;
        cmd.validate()?;
        let r = live::route(&pool, &who.owner, &q).await?;
        if !r.control {
            return Err(Error::forbidden("Take control to use the clipboard."));
        }
        let value = r
            .request("clipboard", json!(cmd), 64 * 1024, Duration::from_secs(15))
            .await?;
        who.revalidate(false).await?;
        if live::route(&pool, &who.owner, &q).await? != r {
            return Err(Error::conflict("Browser control changed."));
        }
        if value["ok"] == true
            && let Some(s) = value["text"]
                .as_str()
                .filter(|s| s.encode_utf16().count() <= 8192)
        {
            return Ok(json!({"ok":true,"text":s}));
        }
        Ok(json!({"ok":false}))
    }
    .await;
    match result {
        Ok(data) => (
            StatusCode::OK,
            [
                (header::CACHE_CONTROL, "private, no-store"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            Json(data),
        )
            .into_response(),
        Err(e) => fail(e),
    }
}
