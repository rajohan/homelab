use super::device;
use axum::{
    Json, Router,
    body::to_bytes,
    extract::{Path, Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{env, net::Ipv4Addr, sync::Arc, time::Duration};
use tokio::{sync::Semaphore, task::JoinHandle};

#[derive(Clone)]
struct Receiver {
    pool: PgPool,
    requests: Arc<Semaphore>,
    polls: Arc<Semaphore>,
    computer_polls: Arc<Semaphore>,
}

fn response(status: StatusCode, data: Value) -> Response {
    (
        status,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Json(data),
    )
        .into_response()
}
fn reject(code: StatusCode) -> Response {
    response(code, json!({"error":"Computer request was refused."}))
}
pub(crate) async fn serve_if_configured(
    pool: PgPool,
) -> Result<Option<JoinHandle<()>>, Box<dyn std::error::Error>> {
    let host = env::var("HOMELAB_MIRA_COMPUTER_HOST").ok();
    let port = env::var("HOMELAB_MIRA_COMPUTER_PORT").ok();
    if host.is_none() && port.is_none() {
        return Ok(None);
    }
    let host: Ipv4Addr = host
        .ok_or("Set a private computer receiver address.")?
        .parse()?;
    let raw = port.ok_or("Set a computer receiver port.")?;
    let port: u16 = raw.parse()?;
    let [a, b, _, _] = host.octets();
    if port == 0
        || raw != port.to_string()
        || !(host.is_loopback()
            || host.is_private()
            || (a == 100 && (64..=127).contains(&b)))
    {
        return Err(
            "The computer receiver requires an exact private IPv4 address and port."
                .into(),
        );
    }
    let listener = tokio::net::TcpListener::bind((host, port)).await?;
    let state = Receiver {
        pool,
        requests: Arc::new(Semaphore::new(8)),
        polls: Arc::new(Semaphore::new(32)),
        computer_polls: Arc::new(Semaphore::new(32)),
    };
    let api = Router::new()
        .route("/api/mira/computers/{*op}", post(handle))
        .layer(axum::middleware::from_fn(crate::logging::request))
        .with_state(state);
    Ok(Some(tokio::spawn(async move {
        if let Err(error) = axum::serve(listener, api)
            .with_graceful_shutdown(crate::worker::shutdown())
            .await
        {
            tracing::error!(error = ?error.kind(), "Private computer receiver stopped");
        }
    })))
}

async fn handle(
    State(s): State<Receiver>,
    Path(op): Path<String>,
    request: Request,
) -> Response {
    if !matches!(
        op.as_str(),
        "enroll"
            | "connect"
            | "heartbeat"
            | "editor-sync"
            | "ssh-hosts"
            | "update"
            | "access/pending"
            | "access/accept"
            | "access/stop"
            | "access/permit"
            | "commands/claim"
            | "browser/poll"
            | "browser/navigation"
            | "commands/finish"
    ) || request.uri().query().is_some()
    {
        return reject(StatusCode::NOT_FOUND);
    }
    let headers = request.headers();
    let release_status = headers
        .get("prefer")
        .is_some_and(|v| v == "homelab-release-status");
    let poll_id = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| uuid::Uuid::parse_str(s).ok());
    if headers.contains_key(header::COOKIE)
        || headers.contains_key(header::ORIGIN)
        || headers.get_all(header::AUTHORIZATION).iter().count() != 1
    {
        return reject(StatusCode::FORBIDDEN);
    }
    if headers
        .get(header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .and_then(|v| v.split(';').next())
        .map(str::trim)
        != Some("application/json")
    {
        return reject(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    let Some(token) = headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|s| s.len() <= 96)
        .map(str::to_owned)
    else {
        return reject(StatusCode::FORBIDDEN);
    };
    let wait = matches!(op.as_str(), "commands/claim" | "access/pending")
        && headers.get("prefer").is_some_and(|v| v == "wait=2");
    let slots = if wait {
        &s.computer_polls
    } else if op == "browser/poll" {
        &s.polls
    } else {
        &s.requests
    };
    let Ok(_slot) = slots.try_acquire() else {
        return reject(StatusCode::TOO_MANY_REQUESTS);
    };
    let maximum = if matches!(op.as_str(), "commands/finish" | "browser/poll") {
        3 * 1024 * 1024
    } else if op == "editor-sync" {
        homelab_versions::editor::PROFILE_LIMIT + 512
    } else if op == "browser/navigation" {
        8192
    } else {
        2048
    };
    let Ok(Ok(body)) = tokio::time::timeout(
        Duration::from_secs(5),
        to_bytes(request.into_body(), maximum),
    )
    .await
    else {
        return reject(StatusCode::BAD_REQUEST);
    };
    let Ok(input) = serde_json::from_slice(&body) else {
        return reject(StatusCode::BAD_REQUEST);
    };
    let result = match op.as_str() {
        "enroll" => device::enroll(&s.pool, &token, input).await,
        "ssh-hosts" => super::workstation::ssh_hosts(&s.pool, &token, input).await,
        "editor-sync" => super::editor::receive(&s.pool, &token, input).await,
        "connect" => device::connect(&s.pool, &token, input).await,
        "update" => check_update(&s.pool, &token, input, release_status).await,
        "commands/claim" | "access/pending" => {
            poll(&s.pool, &token, &op, input, wait).await
        }
        "browser/poll" => super::browser::poll(&s.pool, &token, input, poll_id).await,
        "browser/navigation" => super::browser::navigate(&s.pool, &token, input).await,
        "commands/finish" => super::commands::finish(&s.pool, &token, input).await,
        "access/accept" | "access/stop" | "access/permit" => {
            super::consent::call(&s.pool, &token, &op, input).await
        }
        "heartbeat" => device::heartbeat(&s.pool, &token, input).await,
        _ => return reject(StatusCode::NOT_FOUND),
    };
    match result {
        Ok(data) => response(StatusCode::OK, data),
        Err(e) if e.0.is_client_error() => reject(e.0),
        Err(_) => reject(StatusCode::SERVICE_UNAVAILABLE),
    }
}

/// Never hold a transaction or an owner lock while waiting. Every claim
/// validates the credential, connection and live grant again after wakeup.
async fn poll(
    pool: &PgPool,
    token: &str,
    op: &str,
    input: Value,
    wait: bool,
) -> Result<Value, crate::Error> {
    let (binding, field) = if op == "commands/claim" {
        ("accessId", "command")
    } else {
        ("connectionId", "request")
    };
    let read = async || {
        if op == "commands/claim" {
            super::commands::claim(pool, token, input.clone()).await
        } else {
            super::consent::call(pool, token, op, input.clone()).await
        }
    };
    if !wait {
        return read().await;
    }
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    let mut wake = super::wake::Wake::listen(pool).await;
    let first = read().await?;
    if !first[field].is_null() {
        return Ok(first);
    }
    let key = serde_json::from_value(input[binding].clone())?;
    wake.wait(key, deadline).await;
    read().await
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct UpdateRequest {
    #[serde(default)]
    include_prereleases: bool,
}

async fn check_update(
    pool: &PgPool,
    token: &str,
    input: Value,
    status: bool,
) -> Result<Value, crate::Error> {
    let request: UpdateRequest = serde_json::from_value(input)?;
    let mut tx = pool.begin().await?;
    device::require(&mut tx, token, None).await?;
    let result =
        super::update::receipt(&mut tx, status, request.include_prereleases).await?;
    tx.commit().await?;
    Ok(result)
}
