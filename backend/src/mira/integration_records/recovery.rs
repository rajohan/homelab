use super::*;
use chrono::{SecondsFormat, Utc};
use indexmap::IndexMap;

pub(in crate::mira) const OPS: &[Operation] = &[
    Operation::new::<Record>(
        "mira_daytona_recovery",
        "Read the original sandbox identity and outstanding cleanup conditions.",
        "mira:code:read",
    ),
    Operation::operator::<Resolution>(
        "mira_daytona_resolveCleanup",
        "Record your inspection of an unresolved cloud sandbox and close local cleanup.",
    ),
];
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Resolution {
    id: Uuid,
    identity_hash: String,
    sandbox_name: String,
    reason: String,
    account_inspected: bool,
}

// Postgres returns JSONB in database key order; preserve that order for previous review fingerprints.
#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum BindingField {
    Text(String),
    Image(IndexMap<String, String>),
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Recovery {
    id: Uuid,
    identity_hash: String,
    organization_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_id: Option<String>,
    snapshot_id: String,
    target: String,
    sandbox_id: Option<String>,
    sandbox_name: String,
    eligible_at: Option<String>,
    blocked_reason: Option<&'static str>,
    resolution: Option<Value>,
}
async fn read(
    db: &mut sqlx::PgConnection,
    owner: &str,
    id: Uuid,
) -> Result<Recovery, Error> {
    let row=sqlx::query("SELECT binding::text AS original,binding_hash,sandbox_id,state,phase,cleanup,(deadline+interval '5 minutes')::text AS eligible_at,
        coalesce(deadline+interval '5 minutes'<=clock_timestamp(),false) AS expired,coalesce(lease_expires_at>clock_timestamp(),false) AS leased,
        EXISTS(SELECT FROM mira_switches WHERE owner=$1 AND key='integration:daytona' AND NOT enabled AND until IS NULL) AS paused,cleanup_resolution
        FROM mira_daytona_jobs WHERE owner=$1 AND id=$2 AND execution_target='daytona'")
        .bind(owner).bind(id).fetch_optional(db).await?.ok_or_else(||Error::missing("Daytona job not found."))?;
    let raw: String = row.try_get("original")?;
    let name = integrations::recorded_name(
        &raw,
        owner,
        id,
        &row.try_get::<String, _>("binding_hash")?,
    )?;
    let binding: IndexMap<String, BindingField> = serde_json::from_str(&raw)?;
    let field = |key: &str| match binding.get(key) {
        Some(BindingField::Text(s)) => Some(s.clone()),
        _ => None,
    };
    let required = |key| {
        field(key)
            .ok_or_else(|| Error::precondition("Incomplete original Daytona identity."))
    };
    let sandbox_id = row.try_get::<Option<String>, _>("sandbox_id")?;
    let eligible_at = row.try_get::<Option<String>, _>("eligible_at")?;
    let identity_hash =
        turns::fingerprint(&(id, &binding, &name, &sandbox_id, &eligible_at))?;
    let blocked_reason = if row.try_get::<String, _>("cleanup")? != "pending"
        || row.try_get::<String, _>("phase")? != "cleaning"
        || row.try_get::<String, _>("state")? != "needs_attention"
    {
        Some("Only unresolved sandbox cleanup can be resolved manually.")
    } else if !row.try_get::<bool, _>("paused")? {
        Some("Pause Daytona without an automatic resume before resolving cleanup.")
    } else if !row.try_get::<bool, _>("expired")? {
        Some(
            "Wait until the last activity window and the five-minute recovery delay have passed.",
        )
    } else if row.try_get::<bool, _>("leased")? {
        Some("A cleanup check is running. Wait for it to finish.")
    } else {
        None
    };
    Ok(Recovery {
        id,
        identity_hash,
        organization_id: required("organizationId")?,
        project_id: field("projectId"),
        snapshot_id: required("snapshotId")?,
        target: required("target")?,
        sandbox_id,
        sandbox_name: name,
        eligible_at,
        blocked_reason,
        resolution: row.try_get("cleanup_resolution")?,
    })
}
pub(in crate::mira) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    if op == "mira_daytona_recovery" {
        let q: Record = serde_json::from_value(input)?;
        let result = read(&mut tx, owner, q.id).await?;
        tx.commit().await?;
        return Ok(json!(result));
    }
    let q: Resolution = serde_json::from_value(input)?;
    let reason = bounded(&q.reason, 10, 2000)?;
    if !q.account_inspected
        || !proposals::valid_hash(&q.identity_hash)
        || !(1..=100).contains(&q.sandbox_name.encode_utf16().count())
    {
        return Err(Error::bad(
            "Inspect the original account and confirm the named sandbox.",
        ));
    }
    automations::controls(&mut tx, owner).await?;
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('mira:daytona:admission',0))",
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query("SELECT id FROM mira_daytona_jobs WHERE owner=$1 AND id=$2 FOR UPDATE")
        .bind(owner)
        .bind(q.id)
        .execute(&mut *tx)
        .await?;
    let reviewed = read(&mut tx, owner, q.id).await?;
    if reviewed.identity_hash != q.identity_hash
        || reviewed.sandbox_name != q.sandbox_name
    {
        return Err(Error::conflict(
            "The sandbox identity changed. Close and review it again.",
        ));
    }
    if let Some(reason) = reviewed.blocked_reason {
        return Err(Error::precondition(reason));
    }
    let resolution = json!({"actor":crate::actor(owner),"reason":reason,"at":Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true)});
    sqlx::query("UPDATE mira_daytona_jobs SET cleanup='operator_confirmed',cleanup_resolution=$3,phase='closed',state=CASE WHEN cancel_requested THEN 'cancelled' ELSE 'needs_attention' END,
      lease_token=NULL,lease_expires_at=NULL,retry_at=NULL,version=version+1,updated_at=now(),message='The operator confirmed external cleanup. Automatic cleanup checks have stopped; execution results remain unchanged.' WHERE id=$1 AND owner=$2")
        .bind(q.id).bind(owner).bind(resolution).execute(&mut *tx).await?;
    crate::event(
        &mut tx,
        owner,
        "daytona.cleanup_resolved",
        &q.id.to_string(),
    )
    .await?;
    let result = Collection::for_tool("mira_daytona_read")
        .expect("code jobs")
        .one(&mut *tx, owner, q.id)
        .await?;
    tx.commit().await?;
    Ok(result)
}
