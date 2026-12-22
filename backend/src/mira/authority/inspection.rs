//! Human-only inspection. An observation is never a credential, a grant
//! or a way to reconstruct a principal for invoking tools.
use super::{Machine, RunPrincipal, can_propose_restart, passes_delegation};
use crate::{
    Error,
    mira::{dashboard, operations},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::mira) struct Selection {
    run_id: Option<Uuid>,
    #[serde(default)]
    #[schemars(length(max = 3))]
    path: Vec<Uuid>,
    #[serde(default)]
    investigation: bool,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Step {
    name: String,
    changes: bool,
    code: bool,
    inherited: bool,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::mira) struct Access {
    path: Vec<Step>,
    mode: String,
    dashboard: bool,
    work: bool,
    calendar: bool,
    reports: bool,
    code: bool,
    delegation: bool,
    browser: bool,
    web_search: bool,
    memory: Option<bool>,
    knowledge: Option<bool>,
    history: Option<bool>,
    infrastructure: bool,
    jobs: bool,
    updates: bool,
    backups: bool,
    incidents: bool,
    submit_update: bool,
    request_backup: bool,
    request_restart: bool,
}

// Only the executor has the service token. Record its authenticated binding
// with the running worker, not a copy of its grants or any token material.
pub(in crate::mira) async fn connection(pool: &PgPool) -> Option<Value> {
    let owner = std::env::var("HOMELAB_MIRA_DASHBOARD_OWNER").ok()?;
    let (_, machine) = super::dashboard_access(pool, &owner).await?;
    Some(
        json!({"key":"dashboard","owner":owner,"account":machine.id,"credential":machine.credential,"subject":machine.subject}),
    )
}

pub(in crate::mira) async fn observed(
    pool: &PgPool,
    owner: &str,
    worker: Option<Uuid>,
) -> Result<Option<Machine>, Error> {
    let link=sqlx::query_as::<_,(Uuid,Uuid,String)>(concat!(
        "SELECT (j->>'account')::uuid,(j->>'credential')::uuid,j->>'subject' FROM mira_runtime_status r
        CROSS JOIN LATERAL jsonb_array_elements(r.integrations) j WHERE r.id=1 AND ",
        fresh_heartbeat!("r.heartbeat_at"),
        " AND ($2::uuid IS NULL OR r.worker_id=$2) AND j->>'key'='dashboard' AND j->>'owner'=$1"
    )).bind(owner).bind(worker).fetch_optional(pool).await?;
    let Some((account, token, subject)) = link else {
        return Ok(None);
    };
    Ok(crate::access::current(pool, account, token)
        .await?
        .filter(|m| m.subject == subject))
}

async fn preview(pool: &PgPool, owner: &str, path: &[Uuid]) -> Result<Vec<Step>, Error> {
    let mut result = Vec::new();
    for (name,changes,code) in sqlx::query_as::<_,(String,bool,bool)>(
        "SELECT name,may_change,may_edit_code FROM unnest($2::uuid[]) WITH ORDINALITY p(id,n)
        JOIN mira_agents g ON g.id=p.id AND g.owner=$1 ORDER BY p.n"
    ).bind(owner).bind(path).fetch_all(pool).await?{
        result.push(Step{name,changes,code,inherited:false});
    }
    if path.len() != result.len() {
        return Err(Error::missing(
            "One of the selected specialists is no longer available.",
        ));
    }
    Ok(result)
}

async fn active(
    pool: &PgPool,
    owner: &str,
    id: Uuid,
) -> Result<(RunPrincipal, Vec<Step>), Error> {
    let (lease,worker)=sqlx::query_as::<_,(Uuid,Uuid)>(
        "SELECT lease_token,worker_id FROM mira_runs WHERE owner=$1 AND id=$2 AND state='running' AND NOT cancel_requested
        AND lease_expires_at>clock_timestamp() AND worker_id IS NOT NULL AND lease_token IS NOT NULL"
    ).bind(owner).bind(id).fetch_optional(pool).await?.ok_or_else(||Error::missing("This run is no longer active."))?;
    let mut principal = RunPrincipal::current(pool, id, lease, false).await?;
    if principal.owner() != owner {
        return Err(Error::forbidden("This run is unavailable."));
    }
    if principal.manual || principal.report {
        principal.dashboard = observed(pool, owner, Some(worker)).await?;
    }
    let mut path = Vec::new();
    let rows=sqlx::query_as::<_,(String,bool,bool,bool)>(concat!(
        authority_limits!(),
        "SELECT coalesce(g.name,'Helper'),coalesce(g.may_change,false),coalesce(g.may_edit_code,false),a.inherited
         FROM (SELECT owner,settings,level,parent_run_id,false AS inherited FROM chain
           UNION ALL SELECT owner,settings,level,parent_run_id,true FROM ceiling) a
         LEFT JOIN mira_agents g ON g.owner=a.owner AND g.id::text=a.settings->>'agent'
         WHERE a.owner=$2 AND a.parent_run_id IS NOT NULL ORDER BY a.inherited DESC,a.level DESC"
    )).bind(id).bind(owner).fetch_all(pool).await?;
    for (name, changes, code, inherited) in rows {
        path.push(Step {
            name,
            changes,
            code,
            inherited,
        });
    }
    Ok((principal, path))
}

fn describe(
    path: Vec<Step>,
    run: Option<&RunPrincipal>,
    account: Option<&Machine>,
    investigation: bool,
) -> Access {
    let change = path.iter().all(|s| s.changes);
    let edit = path.iter().all(|s| s.code);
    let delegated = !path.is_empty();
    let manual = run.map_or(!investigation, |p| p.manual);
    let mode = match run {
        Some(p) if p.bounded => "Continuation",
        Some(p) if !p.manual && p.delegated => "Automatic assignment",
        Some(p) if !p.manual => "Automation",
        Some(p) if p.delegated => "Assignment",
        Some(_) => "Direct work",
        None if investigation => "Investigation preview",
        None if delegated => "Assignment preview",
        None => "Chat preview",
    };
    let has = |op: &str| {
        if let Some(p) = run {
            return p.allows(op);
        }
        if delegated && !passes_delegation(op, manual && change, manual && edit, false) {
            return false;
        }
        match op {
            operations::backup::BACKUP => {
                manual && account.is_some_and(operations::backup::permitted)
            }
            operations::PROPOSE => manual && account.is_some_and(can_propose_restart),
            "mira_reports_create" => true,
            "browser_request"
            | "tasks.update"
            | "calendar.update"
            | "mira_agents_delegate" => manual,
            _ => account.is_some_and(|m| dashboard::allows(m, op, manual)),
        }
    };
    Access {
        mode: mode.into(),
        dashboard: account.is_some(),
        work: has("tasks.update"),
        calendar: has("calendar.update"),
        reports: has("mira_reports_create"),
        code: manual && run.map_or(edit, RunPrincipal::may_edit_code),
        delegation: path.iter().filter(|s| !s.inherited).count() < 3
            && has("mira_agents_delegate"),
        browser: has("browser_request"),
        web_search: run.is_none_or(RunPrincipal::web_search),
        memory: run.map(|p| p.allows("mira_memory_search")),
        knowledge: run.map(|p| p.allows("mira_knowledge_search")),
        history: run.map(|p| p.allows("mira_history_search")),
        infrastructure: has("ops_infrastructure_inventory"),
        jobs: has("ops_jobs_activity"),
        updates: has("ops_updates_inventory"),
        backups: has("ops_backups_inventory"),
        incidents: has("ops_alerts_list"),
        submit_update: has("ops_updates_request"),
        request_backup: has(operations::backup::BACKUP),
        request_restart: has(operations::PROPOSE),
        path,
    }
}

pub(in crate::mira) async fn read(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let q: Selection = serde_json::from_value(input)?;
    if q.path.len() > 3
        || q.path
            .iter()
            .enumerate()
            .any(|(i, id)| q.path[..i].contains(id))
        || q.run_id.is_some() && (!q.path.is_empty() || q.investigation)
    {
        return Err(Error::bad(
            "Choose an active run or up to three different specialists.",
        ));
    }
    if let Some(id) = q.run_id {
        let (run, path) = active(pool, owner, id).await?;
        return Ok(json!(describe(
            path,
            Some(&run),
            run.dashboard.as_ref(),
            false
        )));
    }
    let path = preview(pool, owner, &q.path).await?;
    let dashboard = observed(pool, owner, None).await?;
    Ok(json!(describe(
        path,
        None,
        dashboard.as_ref(),
        q.investigation
    )))
}
