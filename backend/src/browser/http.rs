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
        .route(transports::DISPLAY, get(display))
        .route(transports::VIEWER, post(viewer::viewer))
        .route(
            transports::DOWNLOAD,
            post(download::download).layer(DefaultBodyLimit::max(4096)),
        )
        .route(transports::CLIPBOARD, post(clipboard))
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
            tokio::select! {_=relay(ws,stream)=>{},_=renewal=>{}}
        })
}

async fn relay(mut ws: WebSocket, mut stream: live::Stream) {
    let mut buffer = vec![0; 64 * 1024];
    // A still page and an input-only channel may send no application data
    // for minutes. Keep both WebSockets alive through idle reverse proxies.
    let mut heartbeat = tokio::time::interval(Duration::from_secs(20));
    heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _=heartbeat.tick()=>if ws.send(Message::Ping(Bytes::new())).await.is_err(){return},
            chunk=stream.read(&mut buffer)=>match chunk{
                Ok(n) if n>0=>{if ws.send(Message::Binary(Bytes::copy_from_slice(&buffer[..n]))).await.is_err(){return;}},
                _=>return
            },
            msg=ws.recv()=>match msg{Some(Ok(Message::Binary(data)))=>{if stream.write_all(&data).await.is_err(){return;}},
                Some(Ok(Message::Ping(_) | Message::Pong(_)))=>{},_=>return}
        }
    }
}

pub(crate) use homelab_browser::wire::viewer::Clipboard;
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
        if !cmd.valid() {
            return Err(Error::bad("Clipboard text is too long."));
        }
        let r = live::route(&pool, &who.owner, &q).await?;
        if !r.input {
            return Err(Error::forbidden(
                "The clipboard needs a browser session you can control.",
            ));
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
            return viewer::checked::<homelab_browser::wire::viewer::ClipboardReply>(
                json!({"ok":true,"text":s}),
            );
        }
        viewer::checked::<homelab_browser::wire::viewer::ClipboardReply>(
            json!({"ok":false}),
        )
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
