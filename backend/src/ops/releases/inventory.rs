use super::*;
use chrono::{DateTime, Utc};
use sqlx::PgConnection;

pub(crate) struct Sample {
    pub repository: String,
    pub expires: DateTime<Utc>,
    pub value: Value,
    at: String,
    pub fresh: bool,
}
/// Status shown when a required release artifact is missing.
pub(crate) fn missing_artifact_status(release: &Value) -> &'static str {
    if release["verified"] == true {
        return "unverified";
    }
    match release["tests"].as_str() {
        Some(
            "not_started" | "queued" | "in_progress" | "waiting" | "pending"
            | "requested",
        ) => "publishing",
        Some(
            "failure" | "cancelled" | "timed_out" | "action_required" | "startup_failure",
        ) => "failed",
        _ => "unverified",
    }
}
pub(in crate::ops) fn repository() -> Result<Option<String>, Error> {
    match std::env::var("HOMELAB_DASHBOARD_RELEASE_REPOSITORY") {
        Ok(v) if evidence::repository(&v) => Ok(Some(v)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        _ => Err(Error::precondition(
            "Check the configured release repository.",
        )),
    }
}
pub(crate) async fn sample(
    db: &mut PgConnection,
    repo: &str,
) -> Result<Option<Sample>, Error> {
    let row: Option<(DateTime<Utc>,String,Value,bool)> = sqlx::query_as(
        "SELECT expires, captured_at::text, value,
                expires > now() AND captured_at <= now()+interval '1 minute'
                AND coalesce((SELECT state FROM job_runs WHERE action='homelab.release'
                    AND state NOT IN ('queued','running') ORDER BY id DESC LIMIT 1),'succeeded')='succeeded'
         FROM (SELECT captured_at + interval '20 minutes' AS expires, captured_at, value
               FROM operation_snapshots WHERE key='homelab.release' AND value->>'repository'=$1) sample")
        .bind(repo).fetch_optional(db).await?;
    Ok(row.map(|(expires, at, value, fresh)| Sample {
        repository: repo.into(),
        expires,
        at,
        value,
        fresh,
    }))
}
pub(crate) async fn current(db: &mut PgConnection) -> Result<Option<Sample>, Error> {
    let Some(repo) = repository()? else {
        return Ok(None);
    };
    Ok(sample(db, &repo).await?.filter(|s| s.fresh))
}
pub(in crate::ops) async fn overview(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    empty(&input)?;
    let repo = repository()?;
    let cfg = config::Deployment::load()?;
    let mut db = pool.acquire().await?;
    let (release, auth) = if let Some(repo) = &repo {
        (
            sample(&mut db, repo)
                .await?
                .map(|s| json!({"value":s.value,"fresh":s.fresh,"capturedAt":s.at,"expiresAt":s.expires})),
            observations::auth(&mut db, repo, &cfg).await?,
        )
    } else {
        (None, vec![])
    };
    let workers:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('version',version,'online',heartbeat_at>now()-interval '30 seconds' AND NOT draining,'heartbeatAt',heartbeat_at::text) FROM workers WHERE heartbeat_at>now()-interval '5 minutes' ORDER BY heartbeat_at DESC LIMIT 20").fetch_all(&mut *db).await?;
    let mira:Option<Value>=sqlx::query_scalar("SELECT jsonb_build_object('version',version,'ready',ready,'online',heartbeat_at>now()-interval '30 seconds') FROM mira_runtime_status WHERE id=1").fetch_optional(&mut *db).await?;
    let personal = crate::CALLER.with(|c| matches!(c, crate::Caller::Browser(_)));
    let computers = if personal {
        crate::companion::computers(&mut db, owner, true).await?
    } else {
        vec![]
    };
    Ok(
        json!({"configured":repo.is_some(),"dashboard":env!("CARGO_PKG_VERSION"),"workers":workers,"auth":auth,"mira":mira,"computersAvailable":personal,"computers":computers,"release":release}),
    )
}
