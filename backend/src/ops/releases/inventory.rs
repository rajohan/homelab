use super::*;
use chrono::{DateTime, Utc};
use sqlx::PgConnection;

pub(crate) struct Sample {
    pub repository: String,
    pub expires: DateTime<Utc>,
    pub value: Value,
    pub computer_prerelease: Option<Value>,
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
async fn sample(
    db: &mut PgConnection,
    repo: &str,
    preview: bool,
) -> Result<Option<Sample>, Error> {
    let key = if preview {
        "homelab.prerelease"
    } else {
        "homelab.release"
    };
    let row: Option<(DateTime<Utc>,String,Value,bool)> = sqlx::query_as(
        "SELECT expires, captured_at::text, value,
                expires > now() AND captured_at <= now()+interval '1 minute'
                AND coalesce((SELECT state FROM job_runs WHERE action='homelab.release'
                    AND (payload ? 'prerelease')=$3
                    AND state NOT IN ('queued','running') ORDER BY id DESC LIMIT 1),'succeeded')='succeeded'
         FROM (SELECT captured_at + interval '20 minutes' AS expires, captured_at, value
               FROM operation_snapshots WHERE key=$2 AND value->>'repository'=$1) sample")
        .bind(repo).bind(key).bind(preview).fetch_optional(db).await?;
    Ok(row
        .filter(|(_, _, value, _)| {
            value["version"]
                .as_str()
                .and_then(product::parse)
                .is_some_and(|v| (v.build != product::STABLE) == preview)
        })
        .map(|(expires, at, mut value, fresh)| Sample {
            computer_prerelease: value
                .as_object_mut()
                .and_then(|v| v.remove("computerPrerelease")),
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
    Ok(sample(db, &repo, false).await?.filter(|s| s.fresh))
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
    let observation = |s: Sample| json!({"value":s.value,"fresh":s.fresh,"capturedAt":s.at,"expiresAt":s.expires});
    let (release, prerelease, auth) = if let Some(repo) = &repo {
        (
            sample(&mut db, repo, false).await?.map(observation),
            sample(&mut db, repo, true).await?.map(observation),
            observations::auth(&mut db, repo, &cfg).await?,
        )
    } else {
        (None, None, vec![])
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
        json!({"configured":repo.is_some(),"dashboard":env!("CARGO_PKG_VERSION"),"workers":workers,"auth":auth,"mira":mira,"computersAvailable":personal,"computers":computers,"release":release,"prerelease":prerelease}),
    )
}
