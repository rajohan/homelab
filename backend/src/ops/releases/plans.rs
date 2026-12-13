use super::{
    config::{Deployment, Recipe},
    *,
};
use sqlx::PgConnection;

pub(super) struct Prepared {
    pub(super) plan: Option<Value>,
    pub(super) revision: Option<String>,
    publication: Option<Value>,
}
pub(super) async fn prepared(
    db: &mut PgConnection,
    recipe: &Recipe,
    configuration: &str,
) -> Result<Prepared, Error> {
    // Confirmation crosses worker and dashboard sessions. Canonicalize the timestamp
    // in UTC so a session's time zone or DateStyle cannot change the same plan's hash.
    let row:Option<(Value,String)>=sqlx::query_as("SELECT value,rtrim(rtrim(to_char(captured_at AT TIME ZONE 'UTC','YYYY-MM-DD HH24:MI:SS.US'),'0'),'.')||'+00' FROM operation_snapshots WHERE key=$1 AND captured_at>clock_timestamp()-interval '5 minutes' AND captured_at<=clock_timestamp()+interval '1 minute'").bind(format!("homelab.prepare.{}",recipe.id)).fetch_optional(db).await?;
    let mut result = Prepared {
        plan: None,
        revision: None,
        publication: None,
    };
    if let Some((v, time)) = row.filter(|(v, _)| v["configuration"] == configuration) {
        if evidence::plan(&v) && recipe.auth.is_some() == v.get("authExpected").is_some()
        {
            result.revision =
                Some(evidence::digest(&json!({"plan":v,"capturedAt":time})));
            result.plan = Some(v);
        } else if evidence::publication(&v) {
            result.publication = Some(v["publication"].clone());
        }
    }
    Ok(result)
}
pub(super) async fn repair(
    db: &mut PgConnection,
    target: &Recipe,
    plan: Option<&Value>,
) -> Result<Value, Error> {
    let Some(executor) = target.executor() else {
        return Ok(Value::Null);
    };
    if !plan.is_some_and(|p| p["expected"]["containers"][executor]["running"] == true) {
        return Ok(Value::Null);
    }
    let (fresh,busy):(bool,bool)=sqlx::query_as("SELECT EXISTS(SELECT 1 FROM mira_runtime_status WHERE heartbeat_at>clock_timestamp()-interval '45 seconds'),
        EXISTS(SELECT 1 FROM release_deployments WHERE finished_at IS NULL)
        OR EXISTS(SELECT 1 FROM mira_runs WHERE state='running' AND lease_expires_at>clock_timestamp())
        OR EXISTS(SELECT 1 FROM mira_chat_inputs WHERE state='sending')
        OR EXISTS(SELECT 1 FROM mira_code_jobs WHERE cleanup='pending' OR state='running' OR lease_expires_at>clock_timestamp())
        OR EXISTS(SELECT 1 FROM mira_integration_state WHERE lease_expires_at>clock_timestamp())
        OR EXISTS(SELECT 1 FROM mira_mail_drafts WHERE state='sending')
        OR EXISTS(SELECT 1 FROM mira_publications WHERE state='publishing')
        OR EXISTS(SELECT 1 FROM mira_social_drafts WHERE state IN ('publishing','verifying'))
        OR EXISTS(SELECT 1 FROM mira_code_publications WHERE state='publishing')
        OR EXISTS(SELECT 1 FROM mira_improvements WHERE lease_expires_at>clock_timestamp())
        OR EXISTS(SELECT 1 FROM mira_computer_commands WHERE state='claimed')
        OR EXISTS(SELECT 1 FROM mira_browser_processes WHERE state<>'removed')").fetch_one(db).await?;
    Ok(if fresh {
        Value::Null
    } else {
        json!({"canStop":!busy})
    })
}
pub(in crate::ops) async fn overview(
    pool: &PgPool,
    input: Value,
) -> Result<Value, Error> {
    empty(&input)?;
    let cfg = Deployment::load()?;
    let mut db = pool.acquire().await?;
    let mut targets = vec![];
    for target in &cfg.targets {
        let configuration = target.revision(&cfg.connections)?;
        let item = prepared(&mut db, target, &configuration).await?;
        let policy = policy::summary(&mut db, &target.id, &configuration).await?;
        let repair = repair(&mut db, target, item.plan.as_ref()).await?;
        targets.push(json!({"id":target.id,"label":target.label,"policy":policy,"revision":item.revision,"publication":item.publication,"version":item.plan.as_ref().map(|p|&p["release"]["version"]),"repair":repair}));
    }
    let history:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',id,'target',target,'version',plan->'release'->>'version','state',state,'phase',phase,'message',message,'active',finished_at IS NULL) FROM release_deployments ORDER BY id DESC LIMIT 10").fetch_all(&mut *db).await?;
    Ok(json!({"targets":targets,"history":history}))
}
