use super::{audit, empty, lock_queue};
use crate::Error;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

// Preserve field order when materializing new jobs. The existing queue fingerprints this descriptor.
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Definition {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
    pub resource_class: String,
    pub capability: String,
    pub resource_keys: Vec<String>,
    pub timeout_ms: i32,
    pub attempt_limit: i32,
    pub retry_safe: bool,
    pub interval_seconds: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub admission: Option<String>,
}

impl Definition {
    pub fn register(self, entries: &mut super::runtime::Registry) -> Result<(), Error> {
        let raw = serde_json::to_string(&self)?;
        entries.insert(self.key.clone(), (self, raw));
        Ok(())
    }
}

pub(super) async fn definition(
    tx: &mut Transaction<'_, Postgres>,
    action: &str,
) -> Result<(Definition, String), Error> {
    let source:String=sqlx::query_scalar(with_worker_catalog!("SELECT value->>$1 FROM catalogs WHERE value ? $1 ORDER BY started_at DESC,id DESC LIMIT 1"))
        .bind(action).fetch_optional(&mut **tx).await?.ok_or_else(||Error::missing("This job is not registered."))?;
    let job: Definition = serde_json::from_str(&source)?;
    if job.key != action {
        return Err(Error::missing("This job is not registered."));
    }
    Ok((job, source))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct UpdateCheck {
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    purpose: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<String>,
}

fn encode_payload(job: &Definition, payload: Value) -> Result<String, Error> {
    if job.key == "homelab.release" || job.key.starts_with("homelab.prepare.") {
        super::releases::published::selection(&payload)?;
        return Ok(serde_json::to_string(&payload)?);
    }
    if job.key == "updates.releases" {
        let parsed: UpdateCheck = serde_json::from_value(payload)?;
        if parsed
            .source
            .as_ref()
            .is_some_and(|s| s.is_empty() || s.encode_utf16().count() > 100)
            || parsed.purpose.as_deref().is_some_and(|p| p != "prepare")
            || parsed.target.as_ref().is_some_and(|id| {
                id.is_empty()
                    || id.encode_utf16().count() > 64
                    || parsed.purpose.as_deref() != Some("prepare")
                    || parsed.source.is_none()
            })
        {
            return Err(Error::bad("The job input is invalid."));
        }
        return Ok(serde_json::to_string(&parsed)?);
    }
    empty(&payload).map_err(|_| Error::bad("The job input is invalid."))?;
    Ok("{}".into())
}

/// Enqueue a validated ordinary job under the caller-held queue lock.
pub(super) async fn enqueue(
    tx: &mut Transaction<'_, Postgres>,
    job: &Definition,
    raw: &str,
    actor: &str,
    key: &str,
    payload: Value,
) -> Result<Uuid, Error> {
    let payload = encode_payload(job, payload)?;
    persist(tx, job, raw, actor, key, &payload, &job.label).await
}

/// Callers construct and validate integration payloads in the domain that owns them.
/// The ordinary jobs endpoint can never reach this path with arbitrary action data.
pub(super) async fn enqueue_integration(
    tx: &mut Transaction<'_, Postgres>,
    job: &Definition,
    raw: &str,
    actor: &str,
    key: &str,
    data: &impl Serialize,
    label: &str,
) -> Result<Uuid, Error> {
    if job.admission.as_deref() != Some("integration") {
        return Err(Error::precondition(
            "An integration-only action is required.",
        ));
    }
    let payload = serde_json::to_string(data)?;
    persist(tx, job, raw, actor, key, &payload, label).await
}

async fn persist(
    tx: &mut Transaction<'_, Postgres>,
    job: &Definition,
    raw: &str,
    actor: &str,
    key: &str,
    payload: &str,
    label: &str,
) -> Result<Uuid, Error> {
    let fingerprinted = format!("{{\"definition\":{raw},\"payload\":{payload}}}");
    let fingerprint = super::sha256(fingerprinted.as_bytes());
    if let Some((id, earlier)) = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT id,fingerprint FROM job_runs WHERE idempotency_key=$1",
    )
    .bind(key)
    .fetch_optional(&mut **tx)
    .await?
    {
        if earlier != fingerprint {
            return Err(Error::conflict(
                "The request ID was already used for a different job.",
            ));
        }
        return Ok(id);
    }
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM job_runs WHERE state IN ('queued','running')",
    )
    .fetch_one(&mut **tx)
    .await?;
    if count >= 1000 {
        return Err(Error(
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            "The job queue is full. Try again later.".into(),
        ));
    }
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO job_runs(id,action,label,resource_class,state,payload,fingerprint,idempotency_key,requested_by,attempt_limit,retry_safe,timeout_ms,resource_keys) VALUES($1,$2,$3,$4,'queued',$5::text::jsonb,$6,$7,$8,$9,$10,$11,$12)")
        .bind(id).bind(&job.key).bind(label).bind(&job.resource_class).bind(payload).bind(&fingerprint).bind(key).bind(actor).bind(job.attempt_limit).bind(job.retry_safe).bind(job.timeout_ms).bind(&job.resource_keys).execute(&mut **tx).await?;
    audit(tx, actor, "jobs.enqueue", &id.to_string()).await?;
    Ok(id)
}

pub(super) async fn run(
    pool: &PgPool,
    actor: &str,
    input: Value,
) -> Result<Value, Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields, rename_all = "camelCase")]
    struct Request {
        action: String,
        request_id: Uuid,
        #[serde(default = "empty_payload")]
        payload: Value,
    }
    fn empty_payload() -> Value {
        json!({})
    }
    let req: Request = serde_json::from_value(input)?;
    if req.action.is_empty() || req.action.encode_utf16().count() > 80 {
        return Err(Error::bad("Invalid job action."));
    }
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    let (job, raw) = definition(&mut tx, &req.action).await?;
    if job.admission.is_some() {
        return Err(Error::forbidden(
            "This action requires confirmation through its application controls.",
        ));
    }
    if !crate::has_grant(&job.capability) {
        return Err(Error::forbidden(
            "This account does not have permission for this action.",
        ));
    }
    if job.key == super::security::STATUS
        && let Some(hint) = super::security::setup_hint(&mut tx).await?
    {
        return Err(Error::precondition(hint));
    }
    let id = enqueue(
        &mut tx,
        &job,
        &raw,
        actor,
        &format!("{actor}:{}", req.request_id),
        req.payload,
    )
    .await?;
    tx.commit().await?;
    Ok(crate::ops::responses::id(id))
}
