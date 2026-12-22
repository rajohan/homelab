//! Dashboard side: authenticate the browser and relay one terminal view to the host.
use super::socket;
use super::wire::{
    self, Catalog, ClientMessage, CloseReason, EndRequest, ErrorCode, HostReply,
    HostRequest, MAX_FRAME, Record, ServerMessage, frame,
};
use crate::{Caller, Error};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{
        DefaultBodyLimit, Extension, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use futures_util::{SinkExt, StreamExt, stream::SplitSink};
use std::{
    io,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncWrite, BufReader, ReadHalf, WriteHalf},
    sync::{Mutex, mpsc},
    time::timeout,
};

trait Socket: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Socket for T {}
type Stream = Box<dyn Socket>;
type HostWriter = Arc<Mutex<WriteHalf<Stream>>>;
/// When the browser last sent anything, including a pong.
type Seen = Arc<std::sync::Mutex<Instant>>;

const HEARTBEAT: Duration = Duration::from_secs(20);
/// A browser that answers no ping and sends nothing for this long has gone away, for
/// example after sleep or a dropped network path without a TCP close.
const SILENCE: Duration = Duration::from_secs(45);

/// How often the dashboard collects audit records for shells without a view.
const COLLECT: Duration = Duration::from_secs(15);

pub(crate) fn router(pool: sqlx::PgPool) -> Router {
    if socket().is_some() {
        let pool = pool.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(COLLECT);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                collect(&pool).await;
            }
        });
    }
    // Browser routes require Origin, which browsers send on POST and WebSocket upgrades.
    Router::new()
        .route(super::TARGETS, post(catalog))
        .route(
            super::SSH_ACCESS,
            post(super::access::manage).layer(DefaultBodyLimit::max(2048)),
        )
        .route(super::END, post(end))
        .route(super::SESSION, get(session))
        .layer(Extension(pool))
}

/// The terminal host's journal position that the operations audit already holds.
static COLLECTED: Mutex<(Option<uuid::Uuid>, u64)> = Mutex::const_new((None, 0));

/// Keep who opened, resumed, locked, ended or lost a shell in the operations audit, which
/// outlives container logs. The terminal host records these events, including those of
/// shells without a view, and the dashboard stores them here. A record carries the
/// operator, the target, the time and the reason, and never input or output. The shell
/// already runs when this is written, so a failed write is logged and tried again.
async fn collect(pool: &sqlx::PgPool) {
    let mut collected = COLLECTED.lock().await;
    let request = HostRequest::Journal {
        epoch: collected.0,
        after: collected.1,
    };
    let Ok((_, _, HostReply::Journal { epoch, records })) = exchange(&request).await
    else {
        return;
    };
    let after = if collected.0 == Some(epoch) {
        collected.1
    } else {
        0
    };
    let Some(last) = records.last() else {
        *collected = (Some(epoch), after);
        return;
    };
    if !matches!(
        timeout(Duration::from_secs(5), store(pool, &records)).await,
        Ok(Ok(_))
    ) {
        tracing::error!(
            count = records.len(),
            "Terminal audit could not be recorded"
        );
        return;
    }
    // After a dashboard restart earlier records may already be in the audit.
    if after > 0 && last.sequence.saturating_sub(after) > records.len() as u64 {
        tracing::warn!(
            after,
            through = last.sequence,
            "Terminal journal rolled over between collections"
        );
    }
    *collected = (Some(epoch), last.sequence);
}

/// Commit a journal page atomically. The original event IDs make retries and
/// dashboard restarts safe even if the previous write timed out after commit.
async fn store(
    pool: &sqlx::PgPool,
    records: &[Record],
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    sqlx::query(
        "INSERT INTO operation_audit(id, actor, action, target, message, created_at)
         SELECT id, owner, action, target, left('Session ' || session::text || '. ' || reason, 500), to_timestamp(at)
         FROM jsonb_to_recordset($1) AS r(id uuid, owner text, action text, target text,
                                           session uuid, reason text, at double precision)
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(sqlx::types::Json(records))
    .execute(pool)
    .await
}

async fn connect(path: &std::path::Path) -> io::Result<Stream> {
    #[cfg(unix)]
    {
        Ok(Box::new(tokio::net::UnixStream::connect(path).await?))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Err(io::ErrorKind::Unsupported.into())
    }
}

fn unavailable() -> (ErrorCode, String) {
    (
        ErrorCode::Unavailable,
        "The terminal host is unavailable.".into(),
    )
}

async fn exchange(
    request: &HostRequest,
) -> Result<
    (BufReader<ReadHalf<Stream>>, WriteHalf<Stream>, HostReply),
    (ErrorCode, String),
> {
    let path = socket().ok_or_else(|| {
        (
            ErrorCode::Unavailable,
            "The terminal is not configured.".to_owned(),
        )
    })?;
    let stream = timeout(Duration::from_secs(5), connect(&path))
        .await
        .map_err(|_| unavailable())?
        .map_err(|_| unavailable())?;
    let (read, mut write) = tokio::io::split(stream);
    timeout(
        Duration::from_secs(5),
        wire::write_line(&mut write, request),
    )
    .await
    .map_err(|_| unavailable())?
    .map_err(|_| unavailable())?;
    let mut read = BufReader::new(read);
    // Opening checks the operator with Auth before the shell starts.
    let reply = timeout(
        Duration::from_secs(30),
        wire::read_line(&mut read, 256 * 1024),
    )
    .await
    .map_err(|_| unavailable())?
    .map_err(|_| unavailable())?;
    Ok((read, write, reply))
}

pub(super) async fn ssh_access(
    request: &HostRequest,
) -> Result<super::access::Report, Error> {
    match exchange(request).await {
        Ok((_, _, HostReply::SshAccess { report })) => Ok(report),
        Ok((
            _,
            _,
            HostReply::Error {
                code: ErrorCode::StepUpRequired,
                ..
            },
        )) => Err(Error::precondition("STEP_UP_REQUIRED")),
        Ok((_, _, HostReply::Error { code, message })) => {
            Err(Error(status(code), message))
        }
        _ => Err(Error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Could not confirm SSH access. Check the hosts again before retrying.".into(),
        )),
    }
}

fn status(code: ErrorCode) -> StatusCode {
    match code {
        ErrorCode::StepUpRequired => StatusCode::PRECONDITION_FAILED,
        ErrorCode::Unauthorized => StatusCode::UNAUTHORIZED,
        ErrorCode::Forbidden => StatusCode::FORBIDDEN,
        ErrorCode::NotFound => StatusCode::NOT_FOUND,
        ErrorCode::BadRequest => StatusCode::BAD_REQUEST,
        ErrorCode::Busy => StatusCode::TOO_MANY_REQUESTS,
        ErrorCode::InUse => StatusCode::CONFLICT,
        ErrorCode::Locked => StatusCode::LOCKED,
        ErrorCode::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

/// Map an existing dashboard check to the terminal protocol.
fn code(error: &Error) -> ErrorCode {
    match error.0 {
        StatusCode::PRECONDITION_FAILED if error.1 == "STEP_UP_REQUIRED" => {
            ErrorCode::StepUpRequired
        }
        StatusCode::UNAUTHORIZED => ErrorCode::Unauthorized,
        StatusCode::FORBIDDEN => ErrorCode::Forbidden,
        _ => ErrorCode::Unavailable,
    }
}

pub(super) fn reply<T: serde::Serialize>(status: StatusCode, body: &T) -> Response {
    (
        status,
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(body),
    )
        .into_response()
}

async fn catalog(Extension(caller): Extension<Caller>) -> Response {
    let Caller::Browser(who) = caller else {
        return reply(
            StatusCode::FORBIDDEN,
            &serde_json::json!({"error":"Sign in to use the terminal."}),
        );
    };
    if socket().is_none() {
        return reply(
            StatusCode::OK,
            &Catalog {
                configured: false,
                granted: false,
                targets: Vec::new(),
                sessions: Vec::new(),
                idle_seconds: None,
            },
        );
    }
    let request = HostRequest::Catalog {
        token: who.token().to_owned(),
        login: who.login_id(),
    };
    match exchange(&request).await {
        Ok((
            _,
            _,
            HostReply::Catalog {
                granted,
                targets,
                sessions,
                idle_seconds,
            },
        )) => reply(
            StatusCode::OK,
            &Catalog {
                configured: true,
                granted,
                targets,
                sessions,
                idle_seconds: Some(idle_seconds),
            },
        ),
        Ok((_, _, HostReply::Error { code, message })) => {
            reply(status(code), &serde_json::json!({"error":message}))
        }
        Ok(_) | Err(_) => reply(
            StatusCode::SERVICE_UNAVAILABLE,
            &serde_json::json!({"error":unavailable().1}),
        ),
    }
}

/// End a shell whose tab is not attached, such as one in the background.
async fn end(
    Extension(caller): Extension<Caller>,
    Extension(pool): Extension<sqlx::PgPool>,
    body: Result<Json<EndRequest>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Caller::Browser(who) = caller else {
        return reply(
            StatusCode::FORBIDDEN,
            &serde_json::json!({"error":"Sign in to use the terminal."}),
        );
    };
    let Ok(Json(EndRequest { session })) = body else {
        return reply(
            StatusCode::BAD_REQUEST,
            &serde_json::json!({"error":"Invalid terminal request."}),
        );
    };
    let request = HostRequest::End {
        token: who.token().to_owned(),
        login: who.login_id(),
        session,
    };
    let ended = exchange(&request).await;
    tokio::spawn(async move { collect(&pool).await });
    match ended {
        Ok((_, _, HostReply::Ended)) => StatusCode::NO_CONTENT.into_response(),
        Ok((_, _, HostReply::Error { code, message })) => {
            reply(status(code), &serde_json::json!({"error":message}))
        }
        Ok(_) => reply(
            StatusCode::SERVICE_UNAVAILABLE,
            &serde_json::json!({"error":unavailable().1}),
        ),
        Err((code, message)) => {
            reply(status(code), &serde_json::json!({"error":message}))
        }
    }
}

async fn session(
    Extension(caller): Extension<Caller>,
    Extension(pool): Extension<sqlx::PgPool>,
    ws: WebSocketUpgrade,
) -> Response {
    let Caller::Browser(who) = caller else {
        return reply(
            StatusCode::FORBIDDEN,
            &serde_json::json!({"error":"Sign in to use the terminal."}),
        );
    };
    ws.protocols([wire::PROTOCOL])
        .max_message_size(MAX_FRAME)
        .max_frame_size(MAX_FRAME)
        .max_write_buffer_size(4 * 1024 * 1024)
        .on_upgrade(move |ws| relay(ws, who, pool))
}

type Sink = SplitSink<WebSocket, Message>;

/// Send a control message. Like output, it gives up on a browser that stops reading.
async fn send(sink: &mut Sink, message: &ServerMessage) -> bool {
    let Ok(text) = serde_json::to_string(message) else {
        return false;
    };
    matches!(
        timeout(SILENCE, sink.send(Message::Text(text.into()))).await,
        Ok(Ok(()))
    )
}

async fn refuse(sink: &mut Sink, code: ErrorCode, message: String) {
    if send(sink, &ServerMessage::Error { code, message }).await {
        let _ = timeout(SILENCE, sink.close()).await;
    }
}

/// How the browser side of a view ended.
enum Input {
    /// The browser disconnected. The host keeps the shell for the reconnection window.
    Detached,
    Invalid,
}

async fn relay(ws: WebSocket, who: crate::web::Browser, pool: sqlx::PgPool) {
    let (mut sink, mut stream) = ws.split();
    let first = match timeout(Duration::from_secs(10), stream.next()).await {
        Ok(Some(Ok(Message::Text(text)))) => {
            serde_json::from_str::<ClientMessage>(text.as_str()).ok()
        }
        _ => None,
    };
    let token = who.token().to_owned();
    let login = who.login_id();
    let request = match first {
        Some(ClientMessage::Open {
            target,
            cols,
            rows,
            view,
            attempt,
        }) if wire::size_ok(cols, rows) => HostRequest::Open {
            token,
            login,
            target,
            cols,
            rows,
            view,
            attempt,
        },
        Some(ClientMessage::Attach {
            session,
            offset,
            cols,
            rows,
            take,
            view,
            attempt,
        }) if wire::size_ok(cols, rows) => HostRequest::Attach {
            token,
            login,
            session,
            offset,
            cols,
            rows,
            take,
            view,
            attempt,
        },
        _ => {
            return refuse(
                &mut sink,
                ErrorCode::BadRequest,
                "Open or resume a terminal first.".into(),
            )
            .await;
        }
    };
    // Opening, switching host and resuming all use the dashboard's recent-MFA check.
    if let Err(error) = who.revalidate(true).await {
        return refuse(&mut sink, code(&error), error.1).await;
    }
    let (from_host, to_host, ready) = match exchange(&request).await {
        Ok(exchange) => exchange,
        Err((code, message)) => return refuse(&mut sink, code, message).await,
    };
    // The terminal host has recorded the opening or the resume, or why it refused. The
    // view does not wait for the audit: a backlog or a slow database must not keep a
    // shell on "Connecting".
    tokio::spawn({
        let pool = pool.clone();
        async move { collect(&pool).await }
    });
    let ready = match ready {
        HostReply::Ready {
            session,
            target,
            label,
            offset,
            reset,
        } => ServerMessage::Ready {
            session,
            target,
            label,
            offset,
            reset,
        },
        HostReply::Error { code, message } => {
            return refuse(&mut sink, code, message).await;
        }
        HostReply::Catalog { .. }
        | HostReply::Ended
        | HostReply::Journal { .. }
        | HostReply::SshAccess { .. } => {
            let (code, message) = unavailable();
            return refuse(&mut sink, code, message).await;
        }
    };
    if !send(&mut sink, &ready).await {
        return;
    }
    let to_host: HostWriter = Arc::new(Mutex::new(to_host));
    let seen: Seen = Arc::new(std::sync::Mutex::new(Instant::now()));
    // Keep both directions independent: a shell that is not reading input must
    // never stop its output from reaching the browser.
    let mut input = tokio::spawn(forward_input(stream, to_host.clone(), seen.clone()));
    let (frames, mut output) = mpsc::channel(4);
    let reader = tokio::spawn(read_frames(from_host, frames));
    let mut heartbeat = tokio::time::interval(HEARTBEAT);
    heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut renewal = tokio::time::interval(Duration::from_secs(2));
    renewal.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut forwarding = true;
    // The browser stopped reading or answering, so it gets no close handshake either.
    let mut stalled = false;
    loop {
        tokio::select! {
            _ = heartbeat.tick() => {
                // Detaching lets the host start the reconnection window.
                let silent = seen.lock().expect("terminal heartbeat").elapsed() > SILENCE;
                if silent
                    || !matches!(
                        timeout(SILENCE, sink.send(Message::Ping(Bytes::new()))).await,
                        Ok(Ok(()))
                    )
                {
                    stalled = true;
                    break;
                }
            }
            _ = renewal.tick() => {
                match timeout(Duration::from_secs(5), who.revalidate(false)).await {
                    Ok(Ok(())) => {}
                    Ok(Err(error))
                        if matches!(error.0, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) =>
                    {
                        // Logout or revocation ends the shell, not only this view.
                        let _ = timeout(Duration::from_secs(2), async {
                            let mut host = to_host.lock().await;
                            wire::write_frame(&mut *host, frame::REVOKE, &[]).await
                        })
                        .await;
                        let closed = ServerMessage::Closed {
                            reason: CloseReason::SignedOut,
                            view: None,
                        };
                        stalled = !send(&mut sink, &closed).await;
                        break;
                    }
                    _ => {
                        // Auth is unreachable. Detach and let the browser resume later.
                        let (code, _) = unavailable();
                        stalled = !send(&mut sink, &ServerMessage::Error {
                            code,
                            message: "The dashboard sign-in could not be confirmed.".into(),
                        })
                        .await;
                        break;
                    }
                }
            }
            ended = &mut input, if forwarding => {
                forwarding = false;
                if matches!(ended, Ok(Input::Invalid)) {
                    stalled = !send(&mut sink, &ServerMessage::Error {
                        code: ErrorCode::BadRequest,
                        message: "The terminal message was not understood.".into(),
                    })
                    .await;
                }
                break;
            }
            next = output.recv() => match next {
                Some((frame::OUTPUT, data)) => {
                    // A browser that stops reading must not hold the view open forever.
                    if !matches!(
                        timeout(SILENCE, sink.send(Message::Binary(data.into()))).await,
                        Ok(Ok(()))
                    ) {
                        stalled = true;
                        break;
                    }
                }
                Some((frame::EVENT, data)) => {
                    if let Ok(event @ (ServerMessage::Exit { .. }
                        | ServerMessage::Closed { .. }
                        | ServerMessage::Error { .. })) = serde_json::from_slice(&data)
                    {
                        stalled = !send(&mut sink, &event).await;
                    }
                    break;
                }
                _ => {
                    let (code, message) = unavailable();
                    let error = ServerMessage::Error { code, message };
                    stalled = !send(&mut sink, &error).await;
                    break;
                }
            },
        }
    }
    // Read what the browser still sends until it answers the close. Closing a socket
    // with unread input resets the connection, which would drop the final message. A
    // browser that stopped reading gets neither, so the host connection drops at once
    // and the reconnection window starts.
    if !stalled {
        let _ = timeout(SILENCE, sink.close()).await;
        if forwarding {
            let _ = timeout(Duration::from_secs(2), &mut input).await;
        }
    }
    input.abort();
    reader.abort();
    // Store how the view ended: a lock, an exit, a revocation or a closed shell.
    collect(&pool).await;
}

async fn read_frames(
    mut from_host: BufReader<ReadHalf<Stream>>,
    frames: mpsc::Sender<(u8, Vec<u8>)>,
) {
    while let Ok(next) = wire::read_frame(&mut from_host).await {
        if frames.send(next).await.is_err() {
            return;
        }
    }
}

async fn forward_input(
    mut stream: futures_util::stream::SplitStream<WebSocket>,
    to_host: HostWriter,
    seen: Seen,
) -> Input {
    while let Some(Ok(message)) = stream.next().await {
        *seen.lock().expect("terminal heartbeat") = Instant::now();
        let (kind, payload) = match message {
            Message::Binary(data) => (frame::INPUT, data),
            Message::Text(text) => match serde_json::from_str(text.as_str()) {
                Ok(ClientMessage::Resize { cols, rows }) if wire::size_ok(cols, rows) => {
                    (
                        frame::RESIZE,
                        Bytes::copy_from_slice(&wire::encode_size(cols, rows)),
                    )
                }
                // Only this says the operator is present. It is not `seen`, which
                // also counts pongs.
                Ok(ClientMessage::Activity) => (frame::ACTIVITY, Bytes::new()),
                _ => return Input::Invalid,
            },
            Message::Ping(_) | Message::Pong(_) => continue,
            Message::Close(_) => break,
        };
        let mut host = to_host.lock().await;
        if wire::write_frame(&mut *host, kind, &payload).await.is_err() {
            drop(host);
            // The host ended this view, and its final event is on the way. Discard
            // further input until the browser closes; see the end of `relay`.
            while let Some(Ok(_)) = stream.next().await {}
            break;
        }
    }
    Input::Detached
}
