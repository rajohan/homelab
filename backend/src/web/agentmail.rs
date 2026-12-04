use crate::mail;
use axum::{
    Router,
    body::to_bytes,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    routing::post,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgPool;
use standardwebhooks::Webhook;
use std::{env, sync::Arc, time::Duration};
use tokio::sync::Semaphore;

struct Receiver {
    pool: PgPool,
    owner: String,
    inbox: String,
    signer: Webhook,
    slots: Semaphore,
}

pub(super) fn router(pool: PgPool) -> Result<Router, &'static str> {
    let owner = env::var("HOMELAB_MIRA_AGENTMAIL_OWNER").unwrap_or_default();
    let inbox = env::var("HOMELAB_MIRA_AGENTMAIL_INBOX").unwrap_or_default();
    let secret = env::var("HOMELAB_MIRA_AGENTMAIL_WEBHOOK_SECRET").unwrap_or_default();
    if !(owner.is_empty() && inbox.is_empty() && secret.is_empty())
        && (!mail::valid_id(&owner) || !mail::valid_id(&inbox))
    {
        return Err("AgentMail requires a configured owner and inbox.");
    }
    let mut routes = Router::new();
    if !secret.is_empty() {
        if !secret.starts_with("whsec_") || !(26..=208).contains(&secret.len()) {
            return Err("Invalid AgentMail receiver credential.");
        }
        let signer = Webhook::new(&secret)
            .map_err(|_| "Invalid AgentMail receiver credential.")?;
        routes = Router::new()
            .route("/api/mira/hooks/agentmail", post(receive))
            .with_state(Arc::new(Receiver {
                owner,
                inbox,
                pool,
                signer,
                slots: Semaphore::new(4),
            }));
    }
    Ok(routes)
}

#[derive(Deserialize)]
struct Envelope {
    event_id: String,
    event_type: String,
    message: Option<Value>,
}
#[derive(Deserialize)]
struct Message {
    inbox_id: String,
    message_id: String,
    created_at: DateTime<Utc>,
    #[serde(default = "received_labels")]
    labels: Vec<String>,
    agent_armor: Option<mail::Armor>,
}
fn received_labels() -> Vec<String> {
    vec!["received".into()]
}

async fn receive(
    State(service): State<Arc<Receiver>>,
    request: Request,
) -> Result<StatusCode, StatusCode> {
    let headers = request.headers();
    if headers
        .get(header::CONTENT_TYPE)
        .and_then(|s| s.to_str().ok())
        .and_then(|s| s.split(';').next())
        .map(str::trim)
        != Some("application/json")
    {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    let mut signature = HeaderMap::new();
    for (incoming, standard) in [
        ("svix-id", "webhook-id"),
        ("svix-timestamp", "webhook-timestamp"),
        ("svix-signature", "webhook-signature"),
    ] {
        let mut values = headers.get_all(incoming).iter();
        let value = values
            .next()
            .filter(|v| !v.is_empty() && v.len() <= 4096)
            .ok_or(StatusCode::BAD_REQUEST)?;
        if values.next().is_some() {
            return Err(StatusCode::BAD_REQUEST);
        }
        signature.insert(standard, value.clone());
    }
    let _slot = service
        .slots
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let raw = tokio::time::timeout(
        Duration::from_secs(10),
        to_bytes(request.into_body(), 262_144),
    )
    .await
    .map_err(|_| StatusCode::BAD_REQUEST)?
    .map_err(|_| StatusCode::BAD_REQUEST)?;
    service
        .signer
        .verify(&raw, &signature)
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    let envelope: Envelope =
        serde_json::from_slice(&raw).map_err(|_| StatusCode::BAD_REQUEST)?;
    if !mail::valid_id(&envelope.event_id) {
        return Err(StatusCode::BAD_REQUEST);
    }
    if envelope.event_type == "message.received" {
        let message: Message =
            serde_json::from_value(envelope.message.ok_or(StatusCode::BAD_REQUEST)?)
                .map_err(|_| StatusCode::BAD_REQUEST)?;
        if !mail::valid_id(&message.message_id)
            || !mail::valid_id(&message.inbox_id)
            || message.labels.len() > 100
            || message
                .labels
                .iter()
                .any(|s| s.encode_utf16().count() > 100)
        {
            return Err(StatusCode::BAD_REQUEST);
        }
        if message.inbox_id == service.inbox
            && mail::eligible(&message.labels, message.agent_armor.as_ref())
        {
            let available = message
                .agent_armor
                .as_ref()
                .and_then(mail::Armor::released_at)
                .unwrap_or(message.created_at);
            let mut tx = service
                .pool
                .begin()
                .await
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            mail::record(
                &mut tx,
                &service.owner,
                &service.inbox,
                &message.message_id,
                message.created_at,
                available,
            )
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            tx.commit()
                .await
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        }
    }
    Ok(StatusCode::NO_CONTENT)
}
