use super::{
    access,
    contracts::{self, ControlMessage, Revoked, Subscription},
    cursor, database, invalid, page,
};
use crate::{Caller, Error, access::Machine};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use chrono::{DateTime, Utc};
use jose_rs::{
    algorithm::{JweAlgorithm, JweEncryption},
    jwe::compact::{self, JweDecryptOptions},
};
use rmcp::{ErrorData, model::ErrorCode};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use standardwebhooks::Webhook;
use std::{collections::HashSet, env, sync::OnceLock, time::Duration};
use url::Url;
use uuid::Uuid;

struct Config {
    callbacks: HashSet<String>,
    key: [u8; 32],
}

static CONFIG: OnceLock<Result<Option<Config>, &'static str>> = OnceLock::new();

fn read_config() -> Result<Option<Config>, &'static str> {
    let urls = env::var_os("HOMELAB_EVENT_WEBHOOK_URLS");
    let key = env::var_os("HOMELAB_EVENT_WEBHOOK_KEY");
    if urls.is_none() && key.is_none() {
        return Ok(None);
    }
    let invalid_urls = "Set HOMELAB_EVENT_WEBHOOK_URLS to a nonempty JSON list of exact HTTPS callback URLs.";
    let list: Vec<String> = serde_json::from_str(
        urls.as_deref()
            .and_then(|v| v.to_str())
            .ok_or(invalid_urls)?,
    )
    .map_err(|_| invalid_urls)?;
    if list.is_empty() {
        return Err(invalid_urls);
    }
    for value in &list {
        let url = Url::parse(value).map_err(|_| invalid_urls)?;
        if url.scheme() != "https"
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || url.as_str() != value
            || value.len() > 2048
        {
            return Err(invalid_urls);
        }
    }
    let invalid_key =
        "Set HOMELAB_EVENT_WEBHOOK_KEY to a Base64-encoded 32-byte encryption key.";
    let key = STANDARD
        .decode(key.as_deref().and_then(|v| v.to_str()).ok_or(invalid_key)?)
        .map_err(|_| invalid_key)?
        .try_into()
        .map_err(|_| invalid_key)?;
    Ok(Some(Config {
        callbacks: list.into_iter().collect(),
        key,
    }))
}

pub(crate) fn check_configuration() -> Result<(), &'static str> {
    CONFIG
        .get_or_init(read_config)
        .as_ref()
        .map(|_| ())
        .map_err(|reason| *reason)
}

fn config() -> Option<&'static Config> {
    CONFIG.get_or_init(read_config).as_ref().ok()?.as_ref()
}
pub(super) fn configured() -> bool {
    config().is_some()
}
fn forbidden() -> ErrorData {
    ErrorData::new(
        ErrorCode(-32024),
        "Webhook delivery is not permitted.",
        None,
    )
}
fn internal() -> ErrorData {
    ErrorData::internal_error("Webhook delivery is unavailable.", None)
}
fn machine(caller: &Caller) -> Result<&Machine, ErrorData> {
    match caller {
        Caller::Automation(machine) => Ok(machine),
        _ => Err(forbidden()),
    }
}
fn subscription_id(machine: &Machine, name: &str, url: &str) -> String {
    let key = json!([machine.id, url, name, {}]).to_string();
    format!(
        "sub_{}",
        URL_SAFE_NO_PAD.encode(Sha256::digest(key.as_bytes()))
    )
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Callback {
    #[schemars(schema_with = "contracts::webhook_mode")]
    mode: String,
    url: String,
    secret: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Subscribe {
    #[schemars(schema_with = "contracts::stream_name")]
    name: String,
    #[serde(default)]
    #[schemars(schema_with = "contracts::arguments")]
    arguments: serde_json::Map<String, Value>,
    delivery: Callback,
    cursor: Option<String>,
    #[schemars(default, schema_with = "contracts::nonnegative")]
    max_age_ms: Option<u64>,
    #[schemars(default, schema_with = "contracts::positive_ttl")]
    ttl_ms: Option<u64>,
    #[serde(rename = "_meta")]
    _meta: Option<Value>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Destination {
    url: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Unsubscribe {
    name: String,
    #[serde(default)]
    #[schemars(schema_with = "contracts::arguments")]
    arguments: serde_json::Map<String, Value>,
    delivery: Destination,
    #[serde(rename = "_meta")]
    _meta: Option<Value>,
}

pub(super) async fn subscribe(
    pool: &PgPool,
    caller: &Caller,
    input: Value,
) -> Result<Value, ErrorData> {
    let p: Subscribe = serde_json::from_value(input).map_err(|_| invalid())?;
    let principal = machine(caller)?;
    let (name, owner) = access(caller, &p.name)?;
    let config = config().ok_or_else(forbidden)?;
    if !config.callbacks.contains(&p.delivery.url) {
        return Err(forbidden());
    }
    if p.delivery.mode != "webhook" || !p.arguments.is_empty() || p.ttl_ms == Some(0) {
        return Err(invalid());
    }
    let secret = p
        .delivery
        .secret
        .strip_prefix("whsec_")
        .filter(|s| s.len() <= 88)
        .and_then(|s| STANDARD.decode(s).ok())
        .filter(|s| (24..=64).contains(&s.len()))
        .ok_or_else(invalid)?;
    let id = subscription_id(principal, name, &p.delivery.url);
    let from = page(pool, name, &owner, p.cursor.as_deref(), 1, p.max_age_ms).await?;
    let sealed = compact::encrypt(
        &config.key,
        &secret,
        JweAlgorithm::Dir,
        JweEncryption::A256GCM,
    )
    .map_err(|_| internal())?;
    let ttl = p.ttl_ms.unwrap_or(86_400_000).min(86_400_000) as i64;
    // A refresh with a stale or absent cursor must never skip in-flight events.
    let (position,expiry):(i64,DateTime<Utc>)=sqlx::query_as(
        "INSERT INTO homelab_event_webhooks AS w (id,account_id,credential_id,owner,stream,url,sealed_secret,position,expires_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,now()+$9::bigint*interval '1 millisecond')
         ON CONFLICT(id) DO UPDATE SET credential_id=excluded.credential_id,owner=excluded.owner,sealed_secret=excluded.sealed_secret,
           position=CASE WHEN w.expires_at<=now() OR w.owner<>excluded.owner THEN excluded.position
                         WHEN $10 THEN greatest(w.position,excluded.position) ELSE w.position END,
           expires_at=excluded.expires_at,next_attempt=now(),failures=0,lease=NULL
         RETURNING position,expires_at")
        .bind(&id).bind(principal.id).bind(principal.credential).bind(&owner).bind(name).bind(&p.delivery.url)
        .bind(sealed).bind(from.start).bind(ttl).bind(p.cursor.is_some())
        .fetch_one(pool).await.map_err(database)?;
    Ok(json!(Subscription {
        id,
        refresh_before: expiry,
        cursor: cursor(name, &owner, position),
        truncated: from.truncated
    }))
}

pub(super) async fn unsubscribe(
    pool: &PgPool,
    caller: &Caller,
    input: Value,
) -> Result<Value, ErrorData> {
    let p: Unsubscribe = serde_json::from_value(input).map_err(|_| invalid())?;
    let principal = machine(caller)?;
    if !p.arguments.is_empty() {
        return Err(invalid());
    }
    let id = subscription_id(principal, &p.name, &p.delivery.url);
    let deleted =
        sqlx::query("DELETE FROM homelab_event_webhooks WHERE id=$1 AND account_id=$2")
            .bind(id)
            .bind(principal.id)
            .execute(pool)
            .await
            .map_err(database)?;
    if deleted.rows_affected() == 0 {
        return Err(ErrorData::new(
            ErrorCode(-32023),
            "Unknown subscription.",
            Some(json!({"kind":"subscription"})),
        ));
    }
    Ok(json!({}))
}

struct Pending {
    id: String,
    account: Uuid,
    credential: Uuid,
    owner: String,
    name: String,
    url: String,
    secret: String,
    position: i64,
    lease: Uuid,
}

async fn post(
    config: &Config,
    job: &Pending,
    message: &str,
    body: &impl Serialize,
) -> Result<bool, Error> {
    let policy =
        JweDecryptOptions::new(vec![JweAlgorithm::Dir], vec![JweEncryption::A256GCM])
            .with_max_plaintext(64);
    let decrypted = compact::decrypt_with_options(&config.key, &job.secret, &policy)
        .map_err(|_| Error::precondition("Event signing key is unavailable."))?;
    let signing = Webhook::new(&format!("whsec_{}", STANDARD.encode(decrypted)))
        .map_err(|_| Error::precondition("Event signing key is invalid."))?;
    let timestamp = Utc::now().timestamp();
    let bytes = serde_json::to_vec(body)?;
    let signature = signing
        .sign(message, timestamp, &bytes)
        .map_err(|_| Error::precondition("Event signature failed."))?;
    let response = crate::ops::http::client()?
        .post(&job.url)
        .timeout(Duration::from_secs(5))
        .header("content-type", "application/json")
        .header("webhook-id", message)
        .header("webhook-timestamp", timestamp.to_string())
        .header("webhook-signature", signature)
        .header("x-mcp-subscription-id", &job.id)
        .body(bytes)
        .send()
        .await;
    Ok(response.is_ok_and(|r| r.status().is_success()))
}

async fn discard(pool: &PgPool, job: &Pending) -> Result<(), Error> {
    sqlx::query("DELETE FROM homelab_event_webhooks WHERE id=$1 AND lease=$2")
        .bind(&job.id)
        .bind(job.lease)
        .execute(pool)
        .await?;
    Ok(())
}

async fn deliver_one(pool: &PgPool, config: &Config, job: Pending) -> Result<(), Error> {
    if !config.callbacks.contains(&job.url) {
        return discard(pool, &job).await;
    }
    let principal = crate::access::current(pool, job.account, job.credential)
        .await?
        .map(Caller::Automation);
    let permitted = principal
        .as_ref()
        .and_then(|caller| access(caller, &job.name).ok())
        .is_some_and(|(_, owner)| owner == job.owner);
    if !permitted {
        let control = ControlMessage::Terminated {
            error: Revoked {
                code: -32024,
                message: "Event access was revoked.",
            },
        };
        let _ = post(
            config,
            &job,
            &format!("msg_terminated_{}", job.lease),
            &control,
        )
        .await;
        return discard(pool, &job).await;
    }
    let previous = cursor(&job.name, &job.owner, job.position);
    let result = page(pool, &job.name, &job.owner, Some(&previous), 1, None)
        .await
        .map_err(|_| Error::precondition("Event history is unavailable."))?;
    let (position, sent, backlog) = if result.truncated {
        let body = ControlMessage::Gap {
            cursor: cursor(&job.name, &job.owner, result.start),
        };
        let id = format!("msg_gap_{}_{}", job.id, result.start);
        (result.start, post(config, &job, &id, &body).await?, true)
    } else if let Some(event) = result.events.first() {
        let event_id = event.event_id.to_string();
        (
            result.next,
            post(config, &job, &event_id, event).await?,
            result.more,
        )
    } else {
        (result.next, true, false)
    };
    // A newer owner of the lease, including a refreshed or unsubscribed receiver,
    // always wins. A retry delivers the same event ID and obtains a new signature.
    sqlx::query("UPDATE homelab_event_webhooks SET lease=NULL, position=CASE WHEN $3 THEN $4 ELSE position END,
        failures=CASE WHEN $3 THEN 0 ELSE least(failures+1,12) END,
        next_attempt=now()+CASE WHEN NOT $3 THEN least(300,5*(1<<least(failures,6))) WHEN $5 THEN 0 ELSE 5 END * interval '1 second'
        WHERE id=$1 AND lease=$2")
        .bind(job.id).bind(job.lease).bind(sent).bind(position).bind(backlog).execute(pool).await?;
    Ok(())
}

pub(crate) async fn deliver(pool: &PgPool) -> Result<(), Error> {
    let Some(config) = config() else {
        return Ok(());
    };
    sqlx::query(
        "DELETE FROM homelab_event_webhooks WHERE id IN (
            SELECT id FROM homelab_event_webhooks WHERE expires_at<=now()
            ORDER BY expires_at,id LIMIT 100 FOR UPDATE SKIP LOCKED)",
    )
    .execute(pool)
    .await?;
    let lease = Uuid::now_v7();
    let rows=sqlx::query("WITH due AS (SELECT id FROM homelab_event_webhooks WHERE next_attempt<=now() AND expires_at>now()
        ORDER BY next_attempt,id LIMIT 8 FOR UPDATE SKIP LOCKED)
        UPDATE homelab_event_webhooks w SET lease=$1,next_attempt=now()+interval '30 seconds' FROM due
        WHERE w.id=due.id RETURNING w.*").bind(lease).fetch_all(pool).await?;
    let pending = rows.into_iter().map(|row| Pending {
        id: row.get("id"),
        account: row.get("account_id"),
        credential: row.get("credential_id"),
        owner: row.get("owner"),
        name: row.get("stream"),
        url: row.get("url"),
        secret: row.get("sealed_secret"),
        position: row.get("position"),
        lease,
    });
    let results =
        futures_util::future::join_all(pending.map(|job| deliver_one(pool, config, job)))
            .await;
    results.into_iter().collect()
}
