use crate::Error;
use axum::http::StatusCode;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};
use std::sync::LazyLock;
use uuid::Uuid;

pub(super) fn refused() -> Error {
    Error::forbidden("Computer request was refused.")
}
pub(super) fn digest(token: &str) -> String {
    let hash = Sha256::digest(token.as_bytes());
    hash.iter().map(|b| format!("{b:02x}")).collect()
}
pub(super) fn issue(purpose: &str, id: Uuid) -> Result<String, Error> {
    let mut random = [0u8; 32];
    getrandom::fill(&mut random).map_err(|_| {
        Error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Credential generation unavailable.".into(),
        )
    })?;
    Ok(format!(
        "mira_{purpose}_{id}.{}",
        URL_SAFE_NO_PAD.encode(random)
    ))
}
fn selector(token: &str, purpose: &str) -> Result<Uuid, Error> {
    let (id, secret) = token
        .strip_prefix("mira_")
        .and_then(|s| s.strip_prefix(purpose))
        .and_then(|s| s.strip_prefix('_'))
        .and_then(|s| s.split_once('.'))
        .ok_or_else(refused)?;
    let uuid = Uuid::parse_str(id).map_err(|_| refused())?;
    if uuid.to_string() != id
        || secret.len() != 43
        || !secret
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
    {
        return Err(refused());
    }
    Ok(uuid)
}
pub(super) async fn lock_owner(db: &mut PgConnection, owner: &str) -> Result<(), Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("mira:controls:{owner}"))
        .execute(db)
        .await?;
    Ok(())
}
pub(super) async fn require(
    db: &mut PgConnection,
    token: &str,
    connection: Option<Uuid>,
) -> Result<(Uuid, String), Error> {
    let id = selector(token, "device")?;
    let verifier = digest(token);
    let owner: String = sqlx::query_scalar(
        "SELECT owner FROM mira_computers WHERE id=$1 AND credential_digest=$2",
    )
    .bind(id)
    .bind(&verifier)
    .fetch_optional(&mut *db)
    .await?
    .ok_or_else(refused)?;
    lock_owner(db, &owner).await?;
    sqlx::query("SELECT id FROM mira_computers WHERE id=$1 AND credential_digest=$2 AND owner=$3 AND state='paired'
        AND expires_at>clock_timestamp() AND ($4::uuid IS NULL OR (connection_id=$4 AND connection_expires_at>clock_timestamp())) FOR UPDATE")
        .bind(id).bind(verifier).bind(&owner).bind(connection).fetch_optional(db).await?.ok_or_else(refused)?;
    Ok((id, owner))
}
pub(super) async fn retire(
    db: &mut PgConnection,
    owner: &str,
    id: Uuid,
) -> Result<(), Error> {
    sqlx::query("WITH retired AS (
        UPDATE mira_computer_commands c SET state=CASE WHEN c.state='queued' THEN 'refused' ELSE 'unknown' END,
          payload=NULL,result=NULL,finished_at=clock_timestamp() FROM mira_computer_access a
        WHERE a.id=c.access_id AND a.owner=$1 AND a.computer_id=$2 AND c.owner=$1
          AND c.state IN ('queued','claimed','completed') RETURNING c.access_id)
        UPDATE mira_computer_access SET state='stopped',stopped_at=clock_timestamp()
        WHERE owner=$1 AND id IN (SELECT access_id FROM retired) AND state<>'stopped'")
        .bind(owner).bind(id).execute(db).await?;
    Ok(())
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Enrollment {
    installation_id: Uuid,
    platform: String,
    version: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Connect {
    version: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Heartbeat {
    connection_id: Uuid,
    sequence: i32,
}
static VERSION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,4}(?:-[a-zA-Z0-9.-]{1,40})?\z")
        .expect("static version syntax")
});

pub(super) async fn enroll(
    db: &PgPool,
    token: &str,
    input: Value,
) -> Result<Value, Error> {
    let info: Enrollment = serde_json::from_value(input)?;
    if !matches!(info.platform.as_str(), "win32" | "linux" | "darwin")
        || !VERSION.is_match(&info.version)
    {
        return Err(Error::bad("Invalid device metadata."));
    }
    let id = selector(token, "pair")?;
    let device = issue("device", id)?;
    let mut tx = db.begin().await?;
    let (owner,expires):(String,DateTime<Utc>)=sqlx::query_as("UPDATE mira_computers SET state='paired',pair_digest=NULL,credential_digest=$3,
        installation_id=$4,platform=$5,companion_version=$6,version=version+1,paired_at=clock_timestamp(),expires_at=clock_timestamp()+interval '30 days'
        WHERE id=$1 AND state='pending' AND pair_digest=$2 AND expires_at>clock_timestamp() RETURNING owner,expires_at")
        .bind(id).bind(digest(token)).bind(digest(&device)).bind(info.installation_id).bind(info.platform).bind(info.version)
        .fetch_optional(&mut *tx).await?.ok_or_else(refused)?;
    crate::event_as(
        &mut tx,
        &owner,
        &format!("computer:{id}"),
        "computer.enrolled",
        &id.to_string(),
    )
    .await?;
    tx.commit().await?;
    Ok(json!({"id":id,"credential":device,"expiresAt":expires,"controlAllowed":false}))
}
pub(super) async fn connect(
    db: &PgPool,
    token: &str,
    input: Value,
) -> Result<Value, Error> {
    let info: Connect = serde_json::from_value(input)?;
    if info.version.as_ref().is_some_and(|v| !VERSION.is_match(v)) {
        return Err(Error::bad("Invalid companion version."));
    }
    let generation = Uuid::now_v7();
    let mut tx = db.begin().await?;
    let (id, owner) = require(&mut tx, token, None).await?;
    sqlx::query("UPDATE mira_computers SET companion_version=$2,connection_id=$3,sequence=0,last_seen_at=now(),
        expires_at=now()+interval '30 days',connection_expires_at=clock_timestamp()+interval '45 seconds' WHERE id=$1")
        .bind(id).bind(info.version).bind(generation).execute(&mut *tx).await?;
    retire(&mut tx, &owner, id).await?;
    tx.commit().await?;
    Ok(
        json!({"connectionId":generation,"heartbeatSeconds":15,"leaseSeconds":45,"controlAllowed":false}),
    )
}
pub(super) async fn heartbeat(
    db: &PgPool,
    token: &str,
    input: Value,
) -> Result<Value, Error> {
    let info: Heartbeat = serde_json::from_value(input)?;
    if info.sequence < 1 {
        return Err(Error::bad("Invalid heartbeat sequence."));
    }
    let id = selector(token, "device")?;
    let updated=sqlx::query("UPDATE mira_computers SET sequence=$4,last_seen_at=now(),expires_at=now()+interval '30 days',
        connection_expires_at=clock_timestamp()+interval '45 seconds' WHERE id=$1 AND state='paired' AND credential_digest=$2
        AND expires_at>clock_timestamp() AND connection_id=$3 AND sequence<$4 AND connection_expires_at>clock_timestamp()")
        .bind(id).bind(digest(token)).bind(info.connection_id).bind(info.sequence).execute(db).await?;
    if updated.rows_affected() != 1 {
        return Err(refused());
    }
    Ok(json!({"leaseSeconds":45,"controlAllowed":false}))
}
