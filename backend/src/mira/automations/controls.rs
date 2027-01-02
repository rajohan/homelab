use super::{schedule::MiraSchedule, *};
use crate::mira::{integration_records::mail::inbox::organize, skills};

pub(in crate::mira) const OPS: &[Operation] = &[
    Operation::new::<Empty>(
        "mira_controls_list",
        "Read feature switches and deliberate pauses. Disabled optional permissions are not failures. Mail organization is separate from receiving mail.",
        "mira:automations:read",
    ),
    Operation::operator::<Change>(
        "mira_controls_set",
        "Change one versioned operator control, optionally until a specified instant.",
    ),
];
const KEYS: &[&str] = &[
    "autonomy",
    "integration:agentmail",
    organize::CONTROL,
    "code:main",
    "integration:github",
    "computer:browser",
];
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Change {
    key: String,
    #[serde(rename = "inboxId")]
    inbox_id: Option<String>,
    #[schemars(range(min = 1))]
    version: i32,
    enabled: bool,
    reason: Option<String>,
    until: Option<DateTime<Utc>>,
}
fn known() -> Result<Vec<String>, Error> {
    Ok(skills::ids()?
        .map(|id| format!("skill:{id}"))
        .chain(KEYS.iter().map(|k| k.to_string()))
        .collect())
}
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in crate::mira) struct Switch {
    key: String,
    enabled: bool,
    reason: Option<String>,
    until: Option<String>,
    version: i32,
}
async fn list(pool: &PgPool, owner: &str) -> Result<Value, Error> {
    let mut rows=sqlx::query_scalar::<_,sqlx::types::Json<Switch>>("SELECT jsonb_build_object('key',s.key,'enabled',s.enabled,'reason',s.reason,'until',coalesce(s.skill_resume_at,s.until),'version',s.version) FROM mira_switches s WHERE s.owner=$1 AND (s.key NOT LIKE 'automation:%' OR EXISTS(SELECT 1 FROM mira_automations a WHERE a.owner=s.owner AND a.deleted_at IS NULL AND s.key='automation:'||a.id::text)) ORDER BY s.key").bind(owner).fetch_all(pool).await?;
    let keys = known()?;
    rows.retain(|row| row.key.starts_with("automation:") || keys.contains(&row.key));
    for key in keys {
        if !rows.iter().any(|r| r.key == key) {
            let default = key == "autonomy";
            rows.push(sqlx::types::Json(Switch {
                key,
                enabled: default,
                reason: (!default).then(|| "Not enabled yet.".into()),
                until: None,
                version: 1,
            }));
        }
    }
    Ok(json!(rows))
}
async fn reset_occurrences(
    tx: &mut Tx<'_>,
    owner: &str,
    key: &str,
    now: DateTime<Utc>,
) -> Result<(), Error> {
    let automation = key.strip_prefix("automation:");
    if key != "autonomy" && automation.is_none() {
        return Ok(());
    }
    let rows=sqlx::query_as::<_,(Uuid,Value)>("SELECT id,schedule FROM mira_automations WHERE owner=$1 AND deleted_at IS NULL AND ($2::text IS NULL OR id::text=$2) ORDER BY id FOR UPDATE").bind(owner).bind(automation).fetch_all(&mut **tx).await?;
    for (id, schedule) in rows {
        let next = serde_json::from_value::<MiraSchedule>(schedule)?.next(now, now)?;
        sqlx::query("UPDATE mira_automations SET next_run_at=$2 WHERE id=$1")
            .bind(id)
            .bind(next)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}
async fn available(tx: &mut Tx<'_>, key: &str) -> Result<bool, Error> {
    let Some(id) = key.strip_prefix("skill:") else {
        return Ok(true);
    };
    if !skills::ids()?.any(|installed| installed == id) {
        return Ok(false);
    }
    Ok(sqlx::query_scalar(concat!(
        "SELECT EXISTS(SELECT 1 FROM mira_runtime_status WHERE id=1 AND ready AND ",
        fresh_heartbeat!("heartbeat_at"),
        " AND skill_catalog_worker_id=worker_id AND skill_catalog_hash=$1)"
    ))
    .bind(skills::catalog_hash()?)
    .fetch_one(&mut **tx)
    .await?)
}
/// The browser never supplies a binding. The independently configured receiver and worker must agree about the owner's target.
async fn binding(
    tx: &mut Tx<'_>,
    owner: &str,
    key: &str,
) -> Result<Option<String>, Error> {
    let Some(integration) = key.strip_prefix("integration:") else {
        if key != "code:main" {
            return Ok(None);
        }
        let Some(digest) = main_binding::hash(owner)? else {
            return Ok(None);
        };
        return Ok(sqlx::query_scalar(concat!("SELECT binding_hash FROM mira_integration_receivers WHERE key='code:main' AND binding_hash=$1 AND ", fresh_heartbeat!("heartbeat_at"), " FOR SHARE")).bind(digest).fetch_optional(&mut **tx).await?);
    };
    Ok(sqlx::query_scalar(concat!("SELECT receiver.binding_hash FROM mira_integration_receivers receiver JOIN mira_runtime_status r ON r.id=1 WHERE receiver.key=$2 AND length(receiver.binding_hash)=64 AND ", fresh_heartbeat!("receiver.heartbeat_at"), " AND ", fresh_heartbeat!("r.heartbeat_at"), " AND r.integrations @> jsonb_build_array(jsonb_build_object('owner',$1::text,'key',$2::text,'bindingHash',receiver.binding_hash) || CASE WHEN $2='github' THEN '{\"sendConfigured\":true}'::jsonb ELSE '{}'::jsonb END) FOR SHARE OF receiver")).bind(owner).bind(integration).fetch_optional(&mut **tx).await?)
}
fn requires_binding(key: &str) -> bool {
    key.starts_with("integration:") || key == "code:main"
}
async fn pause(tx: &mut Tx<'_>, owner: &str, key: &str) -> Result<(), Error> {
    let automation = key.strip_prefix("automation:");
    let event = (key == "integration:agentmail").then_some("agentmail");
    if event.is_some() {
        // A pause or rebind must never transfer standing permission to a new mailbox.
        sqlx::query("WITH revoked AS (
            UPDATE mira_switches SET enabled=false,reason='Mail paused.',version=version+1,changed_at=clock_timestamp()
            WHERE owner=$1 AND key=$2 AND enabled RETURNING changed_at)
            UPDATE mira_control_windows SET ended_at=revoked.changed_at FROM revoked
            WHERE owner=$1 AND key=$2 AND ended_at IS NULL")
            .bind(owner).bind(organize::CONTROL).execute(&mut **tx).await?;
    }
    if key == "autonomy" {
        sqlx::query("UPDATE mira_runs r SET cancel_requested=true WHERE r.owner=$1 AND r.state='running' AND EXISTS(SELECT 1 FROM mira_calendar_events e WHERE e.owner=r.owner AND e.mira_reminder_run_id=r.id)").bind(owner).execute(&mut **tx).await?;
    } else if automation.is_none() && event.is_none() {
        return Ok(());
    }
    sqlx::query("WITH stopped AS (UPDATE mira_runs r SET state='interrupted',message='Automation paused before execution.',finished_at=clock_timestamp() WHERE r.owner=$1 AND NOT r.manual AND r.state='queued' AND r.automation_id IS NOT NULL AND ($2::text IS NULL OR r.automation_id::text=$2) AND ($3::text IS NULL OR EXISTS(SELECT 1 FROM mira_automations a WHERE a.id=r.automation_id AND a.schedule->>'event'=$3)) RETURNING assistant_message_id) UPDATE mira_messages SET state='interrupted' WHERE id IN(SELECT assistant_message_id FROM stopped)").bind(owner).bind(automation).bind(event).execute(&mut **tx).await?;
    sqlx::query("UPDATE mira_event_deliveries d SET state='skipped' FROM mira_automations a WHERE d.automation_id=a.id AND a.owner=$1 AND d.state='pending' AND ($2::text IS NULL OR a.id::text=$2) AND ($3::text IS NULL OR a.schedule->>'event'=$3)").bind(owner).bind(automation).bind(event).execute(&mut **tx).await?;
    Ok(())
}
pub(in crate::mira) fn schedule_key(key: &str) -> Result<Uuid, Error> {
    key.strip_prefix("automation:")
        .and_then(|s| Uuid::parse_str(s).ok().filter(|id| id.to_string() == s))
        .ok_or_else(|| Error::bad("Choose a schedule from mira_controls_list."))
}

/// A switch and its automation have separate revisions. Check both inside
/// the ordinary scheduler lock, so an edit cannot change what resumes.
pub(in crate::mira) async fn reviewed_schedule(
    pool: &PgPool,
    owner: &str,
    input: Value,
    version: i32,
) -> Result<Value, Error> {
    set(pool, owner, serde_json::from_value(input)?, Some(version)).await
}

async fn set(
    pool: &PgPool,
    owner: &str,
    q: Change,
    reviewed: Option<i32>,
) -> Result<Value, Error> {
    if q.version < 1
        || q.enabled && (q.reason.is_some() || q.until.is_some())
        || !q.enabled
            && q.reason
                .as_ref()
                .is_none_or(|s| bounded(s, 1, 1000).is_err())
    {
        return Err(Error::bad(
            "Provide a reason for pausing and clear it when enabling.",
        ));
    }
    let mut tx = pool.begin().await?;
    super::controls(&mut tx, owner).await?;
    if let Some(version) = reviewed {
        let id = schedule_key(&q.key)?;
        if q.inbox_id.is_some() || !sqlx::query_scalar::<_,bool>(
            "SELECT EXISTS(SELECT FROM mira_automations WHERE owner=$1 AND id=$2 AND version=$3 AND deleted_at IS NULL)")
            .bind(owner).bind(id).bind(version).fetch_one(&mut *tx).await? {
            return Err(Error::conflict("The schedule changed before approval."));
        }
    }
    change(&mut tx, owner, q).await?;
    tx.commit().await?;
    Ok(Value::Null)
}

/// Resume only the reviewed schedule. The caller holds the owner's controls lock
/// so permission and scheduling either commit together or both remain unchanged.
pub(in crate::mira) async fn enable_schedule(
    tx: &mut Tx<'_>,
    owner: &str,
    id: Uuid,
    version: i32,
) -> Result<(), Error> {
    let key = format!("automation:{id}");
    if !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT FROM mira_switches WHERE owner=$1 AND key=$2 AND version=$3 AND NOT enabled)")
        .bind(owner).bind(&key).bind(version).fetch_one(&mut **tx).await? {
        return Err(Error::conflict("This schedule changed. Review it again."));
    }
    change(
        tx,
        owner,
        Change {
            key,
            version,
            enabled: true,
            inbox_id: None,
            reason: None,
            until: None,
        },
    )
    .await
}

async fn change(tx: &mut Tx<'_>, owner: &str, q: Change) -> Result<(), Error> {
    let now = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&mut **tx)
        .await?;
    if q.until.is_some_and(|time| time <= now) {
        return Err(Error::bad("Choose a future resume time."));
    }
    if q.key.starts_with("automation:") {
        let id = schedule_key(&q.key)?;
        if !sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM mira_automations WHERE owner=$1 AND id=$2 AND deleted_at IS NULL)").bind(owner).bind(id).fetch_one(&mut **tx).await?{return Err(Error::missing("Automation not found."))}
    } else if !known()?.contains(&q.key) {
        return Err(Error::bad("Unknown control."));
    }
    let skill = q.key.starts_with("skill:");
    if q.enabled && !available(tx, &q.key).await? {
        return Err(Error::precondition(
            "Mira must be connected with the same skill catalog.",
        ));
    }
    let hash = if q.key == organize::CONTROL {
        if q.until.is_some() {
            return Err(Error::bad(
                "Agent mail management requires explicit consent.",
            ));
        }
        organize::control_binding(tx, owner, q.inbox_id.as_deref(), q.enabled).await?
    } else if q.enabled && requires_binding(&q.key) {
        Some(binding(tx, owner, &q.key).await?.ok_or_else(|| {
            Error::precondition("The integration needs a matching connected target.")
        })?)
    } else {
        None
    };
    let inserted=sqlx::query("INSERT INTO mira_switches(owner,key,enabled,reason) VALUES($1,$2,$2='autonomy',CASE WHEN $2='autonomy' THEN NULL ELSE 'Not enabled yet.' END) ON CONFLICT DO NOTHING").bind(owner).bind(&q.key).execute(&mut **tx).await?.rows_affected();
    if inserted == 1 && q.key == "autonomy" {
        sqlx::query("INSERT INTO mira_control_windows(owner,key,version,started_at) VALUES($1,$2,1,'epoch')").bind(owner).bind(&q.key).execute(&mut **tx).await?;
    }
    let row=sqlx::query_as::<_,(i32,DateTime<Utc>)>("UPDATE mira_switches SET enabled=$3,reason=$4,until=$5,skill_resume_at=$6,version=version+1,changed_at=clock_timestamp(),binding_activated_at=CASE WHEN $7::text IS NOT NULL AND binding_hash IS DISTINCT FROM $7 THEN clock_timestamp() ELSE binding_activated_at END,binding_hash=coalesce($7,binding_hash) WHERE owner=$1 AND key=$2 AND version=$8 AND ($7::text IS NULL OR NOT enabled OR binding_hash=$7) RETURNING version,changed_at")
        .bind(owner).bind(&q.key).bind(q.enabled).bind(q.reason).bind(if skill{None}else{q.until}).bind(if skill{q.until}else{None}).bind(hash).bind(q.version).fetch_optional(&mut **tx).await?.ok_or_else(||Error::conflict("This control changed. Refresh before continuing."))?;
    sqlx::query("UPDATE mira_control_windows SET ended_at=$3 WHERE owner=$1 AND key=$2 AND ended_at IS NULL").bind(owner).bind(&q.key).bind(row.1).execute(&mut **tx).await?;
    if q.enabled {
        window(tx, owner, &q.key, row).await?;
    } else {
        pause(tx, owner, &q.key).await?;
    }
    reset_occurrences(tx, owner, &q.key, now).await?;
    crate::event(
        tx,
        owner,
        if q.enabled {
            "control.enabled"
        } else {
            "control.disabled"
        },
        &q.key,
    )
    .await?;
    Ok(())
}
async fn window(
    tx: &mut Tx<'_>,
    owner: &str,
    key: &str,
    row: (i32, DateTime<Utc>),
) -> Result<(), Error> {
    sqlx::query("INSERT INTO mira_control_windows(owner,key,version,started_at) VALUES($1,$2,$3,$4)").bind(owner).bind(key).bind(row.0).bind(row.1).execute(&mut **tx).await?;
    Ok(())
}
pub(super) async fn resume(tx: &mut Tx<'_>, now: DateTime<Utc>) -> Result<(), Error> {
    let owners=sqlx::query_scalar::<_,String>("SELECT DISTINCT owner FROM mira_switches WHERE NOT enabled AND coalesce(skill_resume_at,until)<=$1 ORDER BY owner").bind(now).fetch_all(&mut **tx).await?;
    for owner in owners {
        if !super::try_controls(tx, &owner).await? {
            continue;
        }
        resume_owner_locked(tx, &owner, now).await?;
    }
    Ok(())
}
pub(in crate::mira) async fn resume_owner(
    tx: &mut Tx<'_>,
    owner: &str,
    now: DateTime<Utc>,
) -> Result<(), Error> {
    super::controls(tx, owner).await?;
    resume_owner_locked(tx, owner, now).await
}
async fn resume_owner_locked(
    tx: &mut Tx<'_>,
    owner: &str,
    now: DateTime<Utc>,
) -> Result<(), Error> {
    let rows=sqlx::query_as::<_,(String,Option<String>)>("SELECT key,binding_hash FROM mira_switches WHERE owner=$1 AND NOT enabled AND coalesce(skill_resume_at,until)<=$2 ORDER BY key FOR UPDATE").bind(owner).bind(now).fetch_all(&mut **tx).await?;
    for (key, original) in rows {
        if !available(tx, &key).await?
            || (requires_binding(&key)
                && (original.is_none() || binding(tx, owner, &key).await? != original))
        {
            continue;
        }
        let row=sqlx::query_as("UPDATE mira_switches SET enabled=true,reason=NULL,changed_at=coalesce(skill_resume_at,until),until=NULL,skill_resume_at=NULL,version=version+1 WHERE owner=$1 AND key=$2 RETURNING version,changed_at").bind(owner).bind(&key).fetch_one(&mut **tx).await?;
        window(tx, owner, &key, row).await?;
        reset_occurrences(tx, owner, &key, now).await?;
        crate::event_as(tx, owner, "mira:scheduler", "control.resumed", &key).await?;
    }
    Ok(())
}
pub(in crate::mira) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    if op == "mira_controls_list" {
        let _: Empty = serde_json::from_value(input)?;
        list(pool, owner).await
    } else {
        set(pool, owner, serde_json::from_value(input)?, None).await
    }
}
pub(in crate::mira) mod main_binding;
