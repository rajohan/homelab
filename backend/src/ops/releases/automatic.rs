use super::{
    admission::Admission,
    config::{Deployment, Recipe},
    transport::{Host, Transport, observe},
    *,
};
use crate::ops::runtime::claims::Claim;

fn eligible(mode: &str, target: &Recipe, plan: &Value) -> bool {
    let release = &plan["release"];
    let Some(next) = release["version"]
        .as_str()
        .and_then(product::parse)
        .filter(|v| v.build == product::STABLE)
    else {
        return false;
    };
    let Some(repo) = release["repository"].as_str() else {
        return false;
    };
    if !matches!(mode, "minor" | "patch")
        || release["dashboardSchema"].is_null()
        || target.auth.is_some()
            && (release["authSchema"].is_null() || !plan["authExpected"].is_object())
    {
        return false;
    }
    target
        .auth
        .as_deref()
        .map(|t| (t, &plan["authExpected"]))
        .into_iter()
        .chain([(target, &plan["expected"])])
        .all(|(t, obs)| {
            t.services.iter().all(|s| {
                let c = &obs["containers"][&s.name];
                let Some(before) = c["image"]
                    .as_str()
                    .and_then(|v| release_image_version(repo, &s.app, v))
                    .and_then(product::parse)
                    .filter(|v| v.build == product::STABLE)
                else {
                    return false;
                };
                let schema = if s.app == "auth" {
                    "authSchema"
                } else {
                    "dashboardSchema"
                };
                before < next
                    && before.core[0] == next.core[0]
                    && (mode != "patch" || before.core[1] == next.core[1])
                    && (s.app == "mira-browser-proxy" || c[schema] == release[schema])
            })
        })
}
async fn attempted(
    db: &mut sqlx::PgConnection,
    key: &str,
    target: &str,
    revision: &str,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM release_deployments WHERE request_key=$1 OR (target=$2 AND policy_version IS NOT NULL AND state<>'cancelled' AND plan->'release'->>'revision'=$3))")
        .bind(key).bind(target).bind(revision).fetch_one(db).await?)
}
pub(in crate::ops) async fn run(pool: &PgPool, claim: &Claim) -> Result<(), Error> {
    empty(&claim.payload)?;
    evaluate(pool, claim, &Host).await
}
async fn evaluate(
    pool: &PgPool,
    claim: &Claim,
    host: &impl Transport,
) -> Result<(), Error> {
    let cfg = Deployment::load()?;
    let mut published = None;
    for t in &cfg.targets {
        let config = t.revision(&cfg.connections)?;
        let mut db = pool.acquire().await?;
        let p = policy::summary(&mut db, &t.id, &config).await?;
        if p["mode"] == "manual"
            || p["paused"] != false
            || p["configurationChanged"] != false
        {
            continue;
        }
        let now = sqlx::query_scalar("SELECT clock_timestamp()")
            .fetch_one(&mut *db)
            .await?;
        let Some(end) = policy::window_end(&p, now) else {
            continue;
        };
        if sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM release_deployments WHERE finished_at IS NULL)",
        )
        .fetch_one(&mut *db)
        .await?
        {
            return Ok(());
        }
        drop(db);
        let published = match &published {
            Some(v) => v,
            None => published.insert(host.publication(None).await?),
        };
        if published["verified"] != true
            || published["dashboardSchema"].is_null()
            || t.auth.is_some() && published["authSchema"].is_null()
        {
            continue;
        }
        let Some(release) = preparation::manifest(t, published).ok().flatten() else {
            continue;
        };
        let revision = release["revision"]
            .as_str()
            .ok_or_else(|| Error::precondition("Unverified release."))?;
        let key = format!(
            "automatic-deployment:{}:{revision}:{}",
            t.id,
            end.timestamp_millis()
        );
        {
            let mut db = pool.acquire().await?;
            if attempted(&mut db, &key, &t.id, revision).await? {
                continue;
            }
        }
        let expected = observe(host, &cfg, t, &release, true, false).await?;
        let mut plan =
            json!({"configuration":config,"release":release,"expected":expected});
        if let Some(auth) = &t.auth {
            plan["authExpected"] =
                observe(host, &cfg, auth, &release, true, false).await?;
        }
        if !evidence::plan(&plan)
            || !eligible(p["mode"].as_str().unwrap_or_default(), t, &plan)
        {
            continue;
        }
        let version = p["version"]
            .as_i64()
            .and_then(|v| i32::try_from(v).ok())
            .ok_or_else(|| Error::precondition("Invalid deployment policy."))?;
        let mut tx = claim.queue_transaction(pool).await?;
        if tools::busy(&mut tx).await? {
            return Ok(());
        }
        if !policy::allowed(&mut tx, &t.id, &config, version, end).await?
            || attempted(&mut tx, &key, &t.id, revision).await?
        {
            continue;
        }
        if sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM release_deployments WHERE finished_at IS NULL)",
        )
        .fetch_one(&mut *tx)
        .await?
        {
            return Ok(());
        }
        let digest = evidence::digest(&plan);
        admission::store(
            &mut tx,
            &cfg,
            t,
            Admission {
                actor: "system:automatic-deployment",
                key: &key,
                revision: &digest,
                plan,
                policy: Some((version, end)),
            },
        )
        .await?;
        tx.commit().await?;
        return Ok(());
    }
    Ok(())
}
