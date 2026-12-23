use super::{turns::Tx, *};
pub(super) mod automatic;
pub(super) mod coordinator;

use homelab_workspace::check::{CHECK_MEMORY_GIB, CHECK_TMP_GIB, SANDBOX_CPUS};
use serde::Serialize;
use sqlx::PgConnection;
use std::sync::LazyLock;

// Serialization order is part of the fingerprint of existing operator grants.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::mira) struct Policy {
    version: i32,
    scope: String,
    maximum_files: usize,
    pub(in crate::mira) maximum_file_bytes: usize,
    maximum_plan_bytes: usize,
    attempts_per_day: usize,
    minutes_per_check: usize,
}
pub(in crate::mira) static POLICY: LazyLock<Policy> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../packages/contracts/src/miraImprovementPolicy.json"
    ))
    .expect("bundled improvement policy")
});

/// A scheduled improvement may publish only the check and PR captured by its current grant.
pub(super) async fn code_action_allowed(
    db: &mut PgConnection,
    owner: &str,
    id: Uuid,
    publishing: bool,
) -> Result<bool, Error> {
    permission(db, owner, id, true, publishing).await
}

async fn permission(
    db: &mut PgConnection,
    owner: &str,
    id: Uuid,
    require_check: bool,
    publishing: bool,
) -> Result<bool, Error> {
    let version = i64::from(POLICY.version);
    let allowed:bool = sqlx::query_scalar(concat!("SELECT ($5 AND NOT EXISTS(SELECT FROM mira_improvements WHERE id=$1)) OR EXISTS(
      SELECT FROM mira_improvements i
      JOIN mira_improvement_grants g ON g.automation_id=i.automation_id AND g.owner=i.owner
      JOIN mira_automations a ON a.id=i.automation_id AND a.owner=i.owner
      JOIN mira_switches s ON s.owner=i.owner AND s.key='automation:'||a.id::text
      LEFT JOIN mira_switches u ON u.owner=i.owner AND u.key='autonomy'
      JOIN mira_runs r ON r.id=i.run_id AND r.owner=i.owner AND r.automation_id=i.automation_id AND r.conversation_id=i.conversation_id AND r.automation_kind='improvement'
      JOIN mira_messages m ON m.id=r.user_message_id AND m.conversation_id=r.conversation_id
      JOIN mira_conversations c ON c.id=i.conversation_id AND c.owner=i.owner
      LEFT JOIN mira_code_jobs j ON j.id=i.id AND j.owner=i.owner AND j.content_hash=i.check_hash
      LEFT JOIN mira_code_publications p ON p.id=i.id AND p.owner=i.owner AND p.content_hash=i.publication_hash
      WHERE i.id=$1 AND i.owner=$2 AND (NOT $5 OR j.id IS NOT NULL) AND (NOT $4 OR p.id IS NOT NULL) AND i.policy_version=$3 AND i.state IN ('queued','checking','publishing') AND ", recent_db_time!("i.created_at", "1 hour"), "
      AND g.enabled AND g.version=i.grant_version AND g.binding_hash=i.binding_hash AND a.kind='improvement' AND a.version=g.automation_version AND a.deleted_at IS NULL
      AND a.flow IS NOT DISTINCT FROM m.work_context->'investigation'
      AND (a.flow IS NULL OR EXISTS(
        SELECT FROM mira_flow_runs f JOIN mira_flows v ON v.owner=f.owner AND v.id=f.flow_id AND v.version=f.version
        WHERE f.parent_run_id=r.id AND f.owner=i.owner AND f.direct AND f.state='completed'
          AND a.flow=jsonb_build_object('id',v.id,'version',v.version)
          AND (NOT $4 OR NOT v.steps @> '[{\"kind\":\"review\"}]'::jsonb
               OR (f.requires_review AND f.edits_sha256=j.content#>>'{inputs,0,sha256}'))))
      AND (a.schedule->>'event' IS DISTINCT FROM 'cloudflare_changed' OR EXISTS(
        SELECT FROM mira_event_deliveries d JOIN mira_events e ON d.event_id=e.id AND e.owner=i.owner AND e.kind='cloudflare_changed'
        JOIN operation_snapshots snapshot ON snapshot.key='homelab.cloudflare' AND snapshot.value->>'episode'=e.source_key
        WHERE d.run_id=i.run_id AND ", recent_db_time!("snapshot.captured_at", "24 hours"), "
          AND NOT EXISTS(SELECT FROM job_runs run WHERE run.action=snapshot.key AND run.state IN ('failed','timed_out') AND run.finished_at>snapshot.captured_at)))
      AND s.enabled AND s.version=i.automation_control AND coalesce(u.enabled,true) AND coalesce(u.version,1)=i.autonomy_control
      AND NOT r.cancel_requested AND r.state IN ('running','completed','failed','interrupted','needs_attention') AND c.deleted_at IS NULL
      AND EXISTS(SELECT FROM mira_switches d JOIN mira_integration_receivers h ON h.key=d.key AND h.binding_hash=d.binding_hash AND ", fresh_heartbeat!("h.heartbeat_at"), " WHERE d.owner=i.owner AND d.key='code:main' AND d.enabled AND d.version=i.code_control AND (NOT $5 OR d.binding_hash=j.binding_hash))
      AND EXISTS(SELECT FROM mira_switches h WHERE h.owner=i.owner AND h.key='integration:github' AND h.enabled AND h.version=i.github_control))"))
       .bind(id).bind(owner).bind(version).bind(publishing).bind(require_check).fetch_one(&mut *db).await?;
    if !allowed {
        return Ok(false);
    }
    let scope=sqlx::query_as::<_,(Option<Uuid>,String,String)>(
        "SELECT d.event_id,i.content->>'commit',i.content_hash FROM mira_improvements i
         JOIN mira_automations a ON a.id=i.automation_id AND a.owner=i.owner
         LEFT JOIN mira_event_deliveries d ON d.run_id=i.run_id AND d.automation_id=i.automation_id
         WHERE i.id=$1 AND i.owner=$2 AND a.schedule->>'event'='documentation_approved'")
        .bind(id).bind(owner).fetch_optional(&mut *db).await?;
    let Some((event, commit, hash)) = scope else {
        return Ok(true);
    };
    let Some(event) = event else { return Ok(false) };
    let Some(edit) = knowledge::publication::current(db, owner, event).await? else {
        return Ok(false);
    };
    Ok(automatic::Submission::documentation(commit, edit).hash()? == hash)
}

pub(super) const OPS: &[Operation] = &[
    Operation::operator::<Empty>(
        "mira_improvement_status",
        "Read this scheduled improvement's coding permission, limits and existing attempt.",
    ),
    Operation::operator::<automatic::Request>(
        "mira_improvement_submit",
        "For documentation_approved submit only commit. Otherwise supply title, body and one plan of complete text replacements against current main with a scoped PR title. Use a null beforeSha256 for a new file and null content for a deletion. The service checks source, competing Mira pull requests and the fixed Main job before publishing a draft PR. Changes to workflows or local actions require operator review in Jobs. Return the queued status until Jobs records an outcome.",
    ),
    Operation::operator::<Record>(
        "mira_improvements_grant",
        "Read the permission for one scheduled repository improvement.",
    ),
    Operation::operator::<Grant>(
        "mira_improvements_allow",
        "Set the reviewed policy and version for one improvement automation.",
    ),
    Operation::operator::<Resolve>(
        "mira_improvements_resolve",
        "Close a blocked improvement after checking the original attempt.",
    ),
];

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Grant {
    automation_id: Uuid,
    automation_version: i32,
    version: i32,
    enabled: bool,
    policy_version: i32,
    /// Resume only the exact paused schedule reviewed by the operator.
    resume: Option<Resume>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Resume {
    #[schemars(range(min = 1))]
    version: i32,
    /// An ordinary resume must never replace a missing or stale permission.
    require_current: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Resolve {
    id: Uuid,
    reviewed: bool,
    reason: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Block {
    id: Uuid,
    can_close: bool,
    reason: &'static str,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Permission {
    automation_id: Uuid,
    version: i32,
    enabled: bool,
    current: bool,
    available: bool,
    blocked: Option<Block>,
    cpus: u8,
    memory_gib: u8,
    temporary_gib: u8,
}

struct Binding {
    main: Option<String>,
    github: Option<&'static str>,
    hash: Option<String>,
}
impl Binding {
    fn load(owner: &str) -> Result<Self, Error> {
        let main = automations::controls::main_binding::hash(owner)?;
        let github = integrations::owner_hash(owner, "github")?;
        let hash = main
            .as_deref()
            .zip(github)
            .map(|(m, g)| turns::fingerprint(&(&*POLICY, m, g)))
            .transpose()?;
        Ok(Self { main, github, hash })
    }
}

async fn block(
    db: &mut PgConnection,
    owner: &str,
    id: Uuid,
) -> Result<Option<Block>, Error> {
    let row=sqlx::query_as::<_,(Uuid,bool,bool,bool)>(concat!("SELECT i.id,coalesce(j.cleanup='pending' OR j.state IN ('queued','running'),false),
        coalesce(p.state IN ('queued','publishing'),false),
        coalesce(p.id IS NULL OR p.state<>'needs_attention' OR ", recent_db_time!("p.observed_at", "15 minutes"), ",false)
        FROM mira_improvements i LEFT JOIN mira_code_jobs j ON j.id=i.id AND j.owner=i.owner
        LEFT JOIN mira_code_publications p ON p.id=i.id AND p.owner=i.owner
        WHERE i.owner=$1 AND i.automation_id=$2 AND i.state='needs_attention' ORDER BY i.id LIMIT 1"))
        .bind(owner).bind(id).fetch_optional(db).await?;
    Ok(row.map(|(id,cleanup_pending,publishing,inspected)|Block{id,can_close:!cleanup_pending&&!publishing&&inspected,
        reason:if cleanup_pending {"Sandbox cleanup must be confirmed or resolved in Code jobs first."} else if publishing {
            "Publication is still running. Wait for its recorded outcome."
        } else if !inspected {
            "Use Inspect GitHub on the existing code proposal first; the observation must be less than 15 minutes old."
        } else { "Review the existing attempt in Jobs before closing this block. No provider write will be retried." }}))
}

/// Avoid spending a model turn on a repository proposal while its existing
/// Main or GitHub permission is unavailable. Submission checks again.
pub(super) async fn ready(
    db: &mut PgConnection,
    owner: &str,
    id: Uuid,
) -> Result<bool, Error> {
    let binding = Binding::load(owner)?;
    let permission = read(db, owner, id, &binding).await?;
    Ok(permission.enabled
        && permission.current
        && permission.available
        && permission.blocked.is_none())
}

async fn read(
    db: &mut PgConnection,
    owner: &str,
    id: Uuid,
    b: &Binding,
) -> Result<Permission, Error> {
    let (version,enabled,current,available)=sqlx::query_as::<_,(i32,bool,bool,bool)>(
        concat!("SELECT coalesce(g.version,0),coalesce(g.enabled,false),
        coalesce(g.binding_hash=$3 AND g.automation_version=a.version,false),
        EXISTS (SELECT FROM mira_switches s JOIN mira_integration_receivers h ON h.key=s.key AND h.binding_hash=s.binding_hash
            WHERE s.owner=$1 AND s.key='code:main' AND s.enabled AND s.binding_hash=$4 AND ", fresh_heartbeat!("h.heartbeat_at"), ")
        AND EXISTS (SELECT FROM mira_switches s JOIN mira_integration_receivers h ON h.key='github' AND h.binding_hash=s.binding_hash
            JOIN mira_runtime_status r ON r.id=1 AND ", fresh_heartbeat!("r.heartbeat_at"), "
            WHERE s.owner=$1 AND s.key='integration:github' AND s.enabled AND s.binding_hash=$5 AND ", fresh_heartbeat!("h.heartbeat_at"), "
            AND r.integrations @> jsonb_build_array(jsonb_build_object('owner',$1::text,'key','github','bindingHash',$5::text,'sendConfigured',true)))
        FROM mira_automations a LEFT JOIN mira_improvement_grants g ON g.automation_id=a.id AND g.owner=a.owner
        WHERE a.id=$2 AND a.owner=$1 AND a.kind='improvement' AND a.deleted_at IS NULL")
    ).bind(owner).bind(id).bind(&b.hash).bind(&b.main).bind(b.github).fetch_optional(&mut *db).await?
        .ok_or_else(||Error::missing("Improvement automation not found."))?;
    Ok(Permission {
        automation_id: id,
        version,
        enabled,
        current,
        available,
        blocked: block(db, owner, id).await?,
        cpus: SANDBOX_CPUS,
        memory_gib: CHECK_MEMORY_GIB,
        temporary_gib: CHECK_TMP_GIB,
    })
}

async fn save(tx: &mut Tx<'_>, owner: &str, q: Grant) -> Result<Value, Error> {
    if q.automation_version < 1 || q.version < 0 || POLICY.version != q.policy_version {
        return Err(Error::bad("Review the current improvement policy."));
    }
    sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_automations WHERE owner=$1 AND id=$2 AND version=$3 AND kind='improvement' AND deleted_at IS NULL FOR UPDATE")
        .bind(owner).bind(q.automation_id).bind(q.automation_version).fetch_optional(&mut **tx).await?
        .ok_or_else(||Error::conflict("The automation changed. Refresh and review its instructions again."))?;
    let binding = Binding::load(owner)?;
    let current = read(tx, owner, q.automation_id, &binding).await?;
    if current.version != q.version {
        return Err(Error::conflict(
            "The coding permission changed. Refresh before saving.",
        ));
    }
    if q.enabled && !current.available {
        return Err(Error::precondition(
            "Automatic code changes require Main and GitHub to be qualified and enabled.",
        ));
    }
    if q.resume.is_some() && (!q.enabled || current.blocked.is_some()) {
        return Err(Error::precondition(
            "Review the code change before enabling this schedule.",
        ));
    }
    if let Some(ref resume) = q.resume {
        if resume.require_current && !(current.enabled && current.current) {
            return Err(Error::conflict("Review the changed coding permission."));
        }
        automations::controls::enable_schedule(
            tx,
            owner,
            q.automation_id,
            resume.version,
        )
        .await?;
        if resume.require_current {
            return Ok(json!(current));
        }
    }
    sqlx::query("INSERT INTO mira_improvement_grants(automation_id,owner,enabled,version,automation_version,binding_hash,approved_by)
        VALUES($1,$2,$3,1,$4,$5,$6) ON CONFLICT(automation_id) DO UPDATE SET enabled=excluded.enabled,version=mira_improvement_grants.version+1,
        automation_version=excluded.automation_version,binding_hash=excluded.binding_hash,approved_by=excluded.approved_by,updated_at=clock_timestamp()")
        .bind(q.automation_id).bind(owner).bind(q.enabled).bind(q.automation_version).bind(&binding.hash).bind(crate::actor(owner)).execute(&mut **tx).await?;
    let event = if q.enabled {
        "improvement.allowed"
    } else {
        "improvement.revoked"
    };
    crate::event(tx, owner, event, &q.automation_id.to_string()).await?;
    Ok(json!(read(tx, owner, q.automation_id, &binding).await?))
}

async fn resolve(tx: &mut Tx<'_>, owner: &str, q: Resolve) -> Result<Value, Error> {
    let reason = bounded(&q.reason, 10, 2000)?;
    if !q.reviewed {
        return Err(Error::bad("Review the existing attempt before closing it."));
    }
    let id=sqlx::query_scalar::<_,Uuid>("SELECT automation_id FROM mira_improvements WHERE id=$1 AND owner=$2 AND state='needs_attention' FOR UPDATE")
        .bind(q.id).bind(owner).fetch_optional(&mut **tx).await?.ok_or_else(||Error::conflict("This attempt is no longer blocked."))?;
    let b = block(tx, owner, id)
        .await?
        .ok_or_else(|| Error::precondition("Inspect the existing attempt first."))?;
    if !b.can_close || b.id != q.id {
        return Err(Error::precondition(b.reason));
    }
    sqlx::query("UPDATE mira_improvements SET state='cancelled',message=$2,updated_at=clock_timestamp() WHERE id=$1")
        .bind(q.id).bind(format!("Closed after operator review: {reason}")).execute(&mut **tx).await?;
    crate::event(tx, owner, "improvement.reviewed", &q.id.to_string()).await?;
    Ok(Value::Null)
}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    if op == "mira_improvements_grant" {
        let q: Record = serde_json::from_value(input)?;
        let mut db = pool.acquire().await?;
        return Ok(json!(
            read(&mut db, owner, q.id, &Binding::load(owner)?).await?
        ));
    }
    let mut tx = pool.begin().await?;
    automations::controls(&mut tx, owner).await?;
    let result = match op {
        "mira_improvements_allow" => {
            save(&mut tx, owner, serde_json::from_value(input)?).await?
        }
        "mira_improvements_resolve" => {
            resolve(&mut tx, owner, serde_json::from_value(input)?).await?
        }
        _ => return Err(Error::missing("Unknown improvement operation.")),
    };
    tx.commit().await?;
    Ok(result)
}
