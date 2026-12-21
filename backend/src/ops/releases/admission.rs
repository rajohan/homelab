use super::{
    config::{Deployment, Recipe},
    *,
};
use sqlx::PgConnection;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Confirmation {
    pub target: String,
    pub revision: String,
    pub request_id: Uuid,
    pub prerelease: Option<String>,
    #[serde(default)]
    pub include_tools: bool,
}
impl Confirmation {
    /// An operator checking stable cannot accidentally confirm another session's preview.
    pub(super) fn matches(&self, plan: &Value) -> bool {
        let selected = plan["release"]["version"]
            .as_str()
            .filter(|v| published::is_prerelease(v));
        selected == self.prerelease.as_deref()
            && self.include_tools == plan.get("tools").is_some()
    }
    pub fn parse(input: Value) -> Result<Self, Error> {
        let req: Self = serde_json::from_value(input)?;
        if !config::identifier(&req.target)
            || !evidence::hash(&json!(req.revision), 64)
            || req
                .prerelease
                .as_deref()
                .is_some_and(|v| !published::is_prerelease(v))
        {
            return Err(Error::bad("Choose a target and its prepared release."));
        }
        Ok(req)
    }
}

pub(super) fn schema() -> Value {
    object(
        json!({
            "target":{"type":"string","pattern":"^[a-z][a-z0-9-]{0,49}$"},
            "revision":{"type":"string","pattern":"^[a-f0-9]{64}$"},
            "prerelease":{"type":"string","minLength":7,"maxLength":32},
            "includeTools":{"type":"boolean"},
            "requestId":{"type":"string","format":"uuid"}
        }),
        &["target", "revision", "requestId"],
    )
}

async fn inventory_at_admission(
    db: &mut PgConnection,
    cfg: &Deployment,
    target: &Recipe,
    plan: &Value,
) -> Result<Vec<Value>, Error> {
    let mut result = Vec::new();
    let hosts = target
        .auth
        .as_deref()
        .map(|r| (r, "authExpected"))
        .into_iter()
        .chain(std::iter::once((target, "expected")));
    for (host, key) in hosts {
        let source = &cfg.connection(host)?.source;
        let names: Vec<&str> = plan[key]["containers"]
            .as_object()
            .into_iter()
            .flat_map(|c| c.values())
            .filter_map(|c| c["name"].as_str())
            .collect();
        if names.is_empty() {
            continue;
        }
        let keys = [
            format!("updates:{source}"),
            format!("updates.resolved:{source}"),
        ];
        let rows = sqlx::query_scalar::<_, Value>(
            "SELECT jsonb_build_object('snapshot',key,'capturedAt',value->>'capturedAt',
                        'name',item->>'name','id',item->>'id','installed',item->>'installed')
             FROM operation_snapshots
             CROSS JOIN LATERAL jsonb_array_elements(value->'items') AS items(item)
             WHERE key=ANY($1) AND item->>'kind'='container' AND item->>'name'=ANY($2)",
        )
        .bind(&keys[..])
        .bind(names)
        .fetch_all(&mut *db)
        .await?;
        result.extend(rows);
    }
    Ok(result)
}

pub(super) async fn request(
    pool: &PgPool,
    actor: &str,
    input: Value,
) -> Result<Value, Error> {
    let req = Confirmation::parse(input)?;
    let cfg = Deployment::load()?;
    let target = cfg.target(&req.target)?;
    let repo = inventory::repository()?
        .ok_or_else(|| Error::missing("Deployment is not configured."))?;
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    let key = format!("{actor}:deployment:{}", req.request_id);
    let existing:Option<(Uuid,String,String)>=sqlx::query_as("SELECT id,target,confirmation_revision FROM release_deployments WHERE request_key=$1")
        .bind(&key).fetch_optional(&mut *tx).await?;
    if let Some((id, prior_target, revision)) = existing {
        if req.target != prior_target || req.revision != revision {
            return Err(Error::conflict(
                "This request ID belongs to another deployment.",
            ));
        }
        tx.commit().await?;
        return Ok(crate::ops::responses::id(id));
    }
    let configuration = target.revision(&cfg.connections)?;
    let prepared = plans::prepared(&mut tx, target, &configuration).await?;
    let plan = prepared
        .plan
        .filter(|p| {
            p["release"]["repository"] == repo
                && req.matches(p)
                && prepared.revision.as_deref() == Some(&req.revision)
        })
        .ok_or_else(|| {
            Error::conflict("Prepare and confirm the current release again.")
        })?;
    let id = store(
        &mut tx,
        &cfg,
        target,
        Admission {
            actor,
            key: &key,
            revision: &req.revision,
            plan,
            policy: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(crate::ops::responses::id(id))
}

pub(super) struct Admission<'a> {
    pub actor: &'a str,
    pub key: &'a str,
    pub revision: &'a str,
    pub plan: Value,
    pub policy: Option<(i32, chrono::DateTime<chrono::Utc>)>,
}

/// Both approval paths hold the same queue lock and freeze inventory in this transaction.
pub(super) async fn store(
    tx: &mut Transaction<'_, Postgres>,
    cfg: &Deployment,
    target: &Recipe,
    input: Admission<'_>,
) -> Result<Uuid, Error> {
    if sqlx::query_scalar::<_,bool>("SELECT EXISTS (SELECT 1 FROM release_deployments WHERE finished_at IS NULL) OR EXISTS (SELECT 1 FROM operation_snapshots WHERE key='maintenance.proxmox.active')")
        .fetch_one(&mut **tx).await? {
        return Err(Error::conflict("A deployment already requires completion or recovery."));
    }
    if tools::busy(tx).await? {
        return Err(Error::conflict(
            "Wait for the confirmed pre-release tools job to finish.",
        ));
    }
    let capable:Option<bool>=sqlx::query_scalar("SELECT bool_and(deployment_protocol=1) FROM workers WHERE heartbeat_at>clock_timestamp()-interval '30 seconds' AND NOT draining")
        .fetch_one(&mut **tx).await?;
    if capable != Some(true) {
        return Err(Error::precondition(
            "A current deployment-capable worker must be running.",
        ));
    }
    let mut plan = input.plan;
    if input.policy.is_some()
        && plan["release"]["version"]
            .as_str()
            .is_some_and(published::is_prerelease)
    {
        return Err(Error::precondition(
            "Pre-releases require manual confirmation.",
        ));
    }
    tools::confirm(cfg, &plan)?;
    if plan.get("tools").is_some() && !input.actor.starts_with("human:") {
        return Err(Error::forbidden(
            "An operator must confirm pre-release tools.",
        ));
    }
    let configuration = target.revision(&cfg.connections)?;
    if plan["configuration"] != configuration {
        return Err(Error::conflict("Deployment configuration changed."));
    }
    plan["inventory"] =
        Value::Array(inventory_at_admission(tx, cfg, target, &plan).await?);
    if !evidence::plan(&plan) {
        return Err(Error::precondition(
            "Refresh the deployment's software inventory before confirming the release.",
        ));
    }
    let id = Uuid::now_v7();
    let (version, end) = input.policy.unzip();
    sqlx::query("INSERT INTO release_deployments(id,target,requested_by,request_key,confirmation_revision,configuration,plan,state,phase,message,policy_version,window_ends_at)
        VALUES($1,$2,$3,$4,$5,$6,$7,'waiting','draining','Waiting for active work to finish.',$8,$9)")
        .bind(id).bind(&target.id).bind(input.actor).bind(input.key).bind(input.revision).bind(configuration).bind(plan).bind(version).bind(end).execute(&mut **tx).await?;
    sqlx::query("DELETE FROM operation_snapshots WHERE key LIKE 'homelab.prepare.%'")
        .execute(&mut **tx)
        .await?;
    audit(tx, input.actor, "releases.requested", &id.to_string()).await?;
    Ok(id)
}
