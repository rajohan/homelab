use super::*;
use crate::mira::socket::{SocketFile, listen};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State, ws::WebSocketUpgrade},
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use homelab_workspace::{bridge::BROKER, commit_id, retained::DIRECTORY};
use serde::Deserialize;
use std::{io, path::Path};
use tokio::net::UnixListener;
type Queue = mpsc::Sender<Request>;

async fn request(queue: Queue, headers: HeaderMap, action: Action) -> ResultReply {
    let key = Key::read(&headers)?;
    let (reply, receiver) = oneshot::channel();
    queue
        .try_send(Request { key, action, reply })
        .map_err(|_| UNAVAILABLE)?;
    receiver.await.unwrap_or(Err(UNAVAILABLE))
}
impl IntoResponse for Reply {
    fn into_response(self) -> Response {
        match self {
            Self::Closed => StatusCode::NO_CONTENT.into_response(),
            Self::Json(status, bytes) => (
                status,
                [
                    (header::CONTENT_TYPE, "application/json"),
                    (header::CACHE_CONTROL, "no-store"),
                ],
                bytes,
            )
                .into_response(),
            Self::Channel(_) => UNAVAILABLE.into_response(),
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Capture {
    commit: String,
}
async fn snapshot(
    State(queue): State<Queue>,
    headers: HeaderMap,
    Json(body): Json<Capture>,
) -> ResultReply {
    if !commit_id(&body.commit) {
        return Err(StatusCode::BAD_REQUEST);
    }
    request(queue, headers, Action::Snapshot(body.commit)).await
}
/// One Mira workspace tool call. The guest reads the request and writes the result, so
/// a long command holds only this call, not the broker.
async fn tool(
    State(queue): State<Queue>,
    headers: HeaderMap,
    body: Bytes,
) -> ResultReply {
    use homelab_workspace::{engine::guest::stdout_to, tool};
    use tokio::io::AsyncWriteExt;
    // The request is one line, and the helper's input stays open while the call runs. The
    // helper ends the command, and everything it started, once its input closes.
    if body.contains(&b'\n') {
        return Err(StatusCode::BAD_REQUEST);
    }
    let Reply::Channel(channel) = request(queue, headers, Action::Tool).await? else {
        return Err(UNAVAILABLE);
    };
    let Channel {
        stream,
        mut stop,
        settle,
        _permit,
    } = channel;
    let (mut src, mut dst) = tokio::io::split(stream);
    let mut reply = Vec::new();
    let answered = async {
        dst.write_all(&body).await?;
        dst.write_all(b"\n").await?;
        stdout_to(&mut src, &mut reply, tool::REPLY_BYTES as u64).await
    };
    let outcome = tokio::select! {
        _ = stop.wait_for(|s| *s) => None,
        result = tokio::time::timeout(std::time::Duration::from_secs(tool::CALL_SECONDS), answered) => {
            Some(result.ok().and_then(Result::ok))
        }
    };
    let result = match outcome {
        Some(Some(())) => {
            if serde_json::from_slice::<serde_json::Value>(&reply)
                .is_ok_and(|v| v.is_object())
            {
                Ok(Reply::Json(StatusCode::OK, reply))
            } else {
                Err(UNAVAILABLE)
            }
        }
        // A call given up, or one that failed, ends in the guest: the helper sees its input
        // close, stops what the command started and exits.
        given_up => {
            let _ = dst.shutdown().await;
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(15),
                tokio::io::copy(&mut src, &mut tokio::io::sink()),
            )
            .await;
            Err(if given_up.is_none() {
                StatusCode::FORBIDDEN
            } else {
                UNAVAILABLE
            })
        }
    };
    // The call's slot is free again only once its helper has ended what the command
    // started, or the guest has ended everything a command could have left running.
    if let Some(settle) = settle {
        settle.run().await;
    }
    result
}
async fn exec(
    State(queue): State<Queue>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response, StatusCode> {
    let Reply::Channel(channel) = request(queue, headers, Action::Exec).await? else {
        return Err(UNAVAILABLE);
    };
    Ok(ws
        .max_message_size(relay::MAX)
        .max_frame_size(relay::MAX)
        .max_write_buffer_size(relay::MAX + 65536)
        .on_upgrade(move |socket| async move {
            let Channel {
                stream,
                stop,
                _permit,
                ..
            } = channel;
            relay::serve(socket, stream, stop).await;
            drop(_permit);
        }))
}
pub(in crate::mira::code_host) struct Broker {
    listener: UnixListener,
    _file: SocketFile,
    actor: HostState,
}
impl Broker {
    pub(in crate::mira::code_host) async fn bind(
        pool: PgPool,
        target: Arc<Target>,
        hash: String,
        engine: Engine,
        slot: Arc<Semaphore>,
    ) -> io::Result<Self> {
        let (listener, file) = listen(Path::new(BROKER)).await?;
        let store = Store::open(Path::new(DIRECTORY))?;
        store.sweep()?;
        engine.recover_workspace(target.host_id).await?;
        let ctx = Context {
            pool,
            target,
            hash,
            engine,
            store: Arc::new(store),
            slot,
        };
        Ok(Self {
            listener,
            _file: file,
            actor: HostState {
                ctx,
                live: None,
                last_close: None,
            },
        })
    }
    pub(in crate::mira::code_host) async fn serve(
        self,
        mut stop: watch::Receiver<bool>,
    ) -> io::Result<()> {
        let (tx, rx) = mpsc::channel(16);
        let app = Router::new()
            .route(
                "/prepare",
                post(|State(q): State<Queue>, h: HeaderMap| {
                    request(q, h, Action::Prepare)
                }),
            )
            .route(
                "/close",
                post(|State(q): State<Queue>, h: HeaderMap| request(q, h, Action::Close)),
            )
            .route("/snapshot", post(snapshot))
            .route("/exec", get(exec))
            .route(
                "/tool",
                post(tool).layer(DefaultBodyLimit::max(
                    homelab_workspace::tool::REQUEST_BYTES,
                )),
            )
            .layer(DefaultBodyLimit::max(256))
            .layer(axum::middleware::from_fn(crate::logging::request))
            .with_state(tx);
        let (cancel, stopped) = watch::channel(false);
        let actor = self.actor.run(rx, stopped);
        let http = axum::serve(self.listener, app).with_graceful_shutdown(async move {
            let _ = stop.wait_for(|v| *v).await;
            cancel.send_replace(true);
        });
        let (result, ()) = tokio::join!(http, actor);
        result
    }
}
