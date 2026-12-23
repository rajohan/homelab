// An edited flow must be selected again. Filter before either scheduler's
// batch limit so an out-of-date selection cannot hold up unrelated work.
macro_rules! current_flow {
    () => {
        "(a.flow IS NULL OR EXISTS(SELECT FROM mira_flows f WHERE f.owner=a.owner
          AND f.id::text=a.flow->>'id' AND f.version::text=a.flow->>'version'))"
    };
}
pub(super) use current_flow;

// Before the conversation exists, mirror agents::defaults at enqueue.
// A model or effort on the automation keeps its own pair.
macro_rules! automation_ready {
    ($task:literal) => {
        connected_model!(
            "COALESCE(a.settings->>'model', CASE WHEN a.settings->>'effort' IS NULL THEN g.model END, s.model)",
            fallback_models!($task, "a.settings->'fallbackModels'")
        )
    };
}

mod continuations;
pub(in crate::mira) use continuations::request_continuation;
pub(super) mod controls;
pub(in crate::mira) mod events;
mod list;
mod preview;
pub(super) use list::Schedules;
pub(super) use preview::Forecast;
mod conditions;
mod observations;
mod schedule;
mod signals;
use super::{
    turns::{Turn, Tx},
    *,
};
use crate::calendar::maintenance::Scope;
use chrono::{DateTime, Utc};
pub(crate) use schedule::tick;
use serde::Serialize;
use sqlx::Row;
use sqlx::types::Json;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Run {
    id: Uuid,
    #[schemars(range(min = 1))]
    version: i32,
    request_id: Uuid,
}

stored_enum!(Kind{Brief=>"brief",Summary=>"summary",Improvement=>"improvement",Memory=>"memory",Custom=>"custom"});
stored_enum!(Delivery{Reports=>"reports",Changes=>"changes",Silent=>"silent"});
fn changes() -> Delivery {
    Delivery::Changes
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Definition {
    #[schemars(length(min = 1, max = 160))]
    title: String,
    #[schemars(length(min = 1, max = 32000))]
    prompt: String,
    kind: Kind,
    #[serde(default = "changes")]
    delivery: Delivery,
    schedule: schedule::MiraSchedule,
    /// Run this saved revision before the lead finishes. Omit for the lead alone.
    flow: Option<Versioned>,
    /// For timed custom work only. Open the window while the automation runs.
    maintenance: Option<Scope>,
    settings: Option<settings::Settings>,
    /// The model the automation moves to when its model cannot run it, as a list of one.
    /// Empty uses the agent's, else the one in Mira's settings. Leave out to keep the
    /// current choice.
    #[serde(default)]
    #[schemars(with = "Fallbacks")]
    fallback_models: Option<Fallbacks>,
    #[schemars(range(min = 30, max = 3600))]
    budget_seconds: i32,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Automation {
    id: Uuid,
    version: i32,
    title: String,
    prompt: String,
    kind: Kind,
    delivery: Delivery,
    schedule: schedule::MiraSchedule,
    #[serde(skip_serializing_if = "Option::is_none")]
    flow: Option<Versioned>,
    #[serde(skip_serializing_if = "Option::is_none")]
    maintenance: Option<Scope>,
    settings: settings::Settings,
    /// The model the automation moves to when its model cannot run it, as a list of one.
    /// Empty uses the agent's, else the one in Mira's settings.
    fallback_models: Fallbacks,
    budget_seconds: i32,
    next_run_at: Option<String>,
}
/// Return both revisions from the save transaction. Changing an event also
/// replaces its control window, even while the schedule is paused.
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct SavedAutomation {
    id: Uuid,
    version: i32,
    paused_version: Option<i32>,
}

#[derive(Deserialize, JsonSchema)]
struct Update {
    id: Uuid,
    version: i32,
    #[serde(flatten)]
    definition: Definition,
}

pub(super) const OPS: &[Operation] = &[
    Operation::operator::<preview::Preview>(
        "mira_automations_preview",
        "Preview occurrences and evaluate a synthetic trigger without enqueuing work.",
    ),
    Operation::new::<list::List>(
        "mira_automations_list",
        "Search the owner's automations and model choices. Ordered by next run unless sorted by title or trigger.",
        "mira:automations:read",
    ),
    Operation::operator::<Definition>(
        "mira_automations_create",
        "Create a paused automation with a saved prompt and schedule.",
    ),
    Operation::operator::<Update>(
        "mira_automations_update",
        "Update the automation at its current version.",
    ),
    Operation::operator::<Versioned>(
        "mira_automations_delete",
        "Retire an automation and interrupt its queued runs.",
    ),
    Operation::operator::<Run>(
        "mira_automations_run",
        "Run the selected automation version once without changing its schedule or switches.",
    ),
    Operation::operator::<Empty>(
        "mira_automations_presets",
        "Install default automations in an empty collection, initially paused.",
    ),
];
/// Pollers can defer unclaimed work until their next tick while a control change is in progress.
pub(in crate::mira) async fn try_controls(
    tx: &mut Tx<'_>,
    owner: &str,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar(
        "SELECT pg_try_advisory_xact_lock(hashtextextended('mira:controls:'||$1,0))",
    )
    .bind(owner)
    .fetch_one(&mut **tx)
    .await?)
}
pub(in crate::mira) use super::lock_controls as controls;
async fn has_improvement(tx: &mut Tx<'_>, owner: &str, id: Uuid) -> Result<(), Error> {
    let active=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM mira_improvements WHERE owner=$1 AND automation_id=$2 AND state IN ('queued','checking','publishing','needs_attention'))")
      .bind(owner).bind(id).fetch_one(&mut **tx).await?;
    if active {
        return Err(Error::conflict(
            "Finish or review automatic code work first.",
        ));
    }
    Ok(())
}
async fn insert(
    tx: &mut Tx<'_>,
    owner: &str,
    id: Uuid,
    d: &Definition,
    next: Option<DateTime<Utc>>,
    settings: Value,
    reason: &str,
) -> Result<(), Error> {
    sqlx::query("INSERT INTO mira_automations(id,owner,title,prompt,kind,delivery,schedule,budget_seconds,next_run_at,settings,fallback_models,maintenance,flow) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,COALESCE($11,'[]'::jsonb),$12,$13)")
     .bind(id).bind(owner).bind(bounded(&d.title,1,160)?).bind(bounded(&d.prompt,1,32000)?).bind(d.kind.value()).bind(d.delivery.value()).bind(json!(d.schedule)).bind(d.budget_seconds).bind(next).bind(settings).bind(d.fallback_models.as_ref().map(|list| json!(list))).bind(d.maintenance.as_ref().map(Json)).bind(d.flow.map(Json)).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO mira_switches(owner,key,enabled,reason) VALUES($1,'automation:'||$2,false,$3)").bind(owner).bind(id.to_string()).bind(reason).execute(&mut **tx).await?;
    Ok(())
}
fn defaults() -> Value {
    json!({"model":null,"effort":null,"serviceTier":null})
}
async fn save(
    pool: &PgPool,
    owner: &str,
    mut d: Definition,
    current: Option<(Uuid, i32)>,
) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    controls(&mut tx, owner).await?;
    if !(30..=3600).contains(&d.budget_seconds) {
        return Err(Error::bad("Use a run limit between 30 and 3600 seconds."));
    }
    let now = Utc::now();
    let next = d.schedule.next(now, now)?;
    d.schedule.for_kind(&d.kind)?;
    if let schedule::MiraSchedule::Trigger(schedule::Trigger::Event { event, .. }) =
        &d.schedule
        && matches!(d.kind, Kind::Improvement)
        && sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT FROM mira_automations
         WHERE owner=$1 AND deleted_at IS NULL AND schedule->'event'=$3
           AND id IS DISTINCT FROM $2)",
        )
        .bind(owner)
        .bind(current.map(|(id, _)| id))
        .bind(json!(event))
        .fetch_one(&mut *tx)
        .await?
    {
        return Err(Error::conflict(
            "Edit the existing review automation for this event.",
        ));
    }
    if let Some(scope) = &mut d.maintenance {
        if !matches!(d.kind, Kind::Custom)
            || matches!(
                d.schedule,
                schedule::MiraSchedule::Trigger(schedule::Trigger::Event { .. })
            )
        {
            return Err(Error::bad(
                "Maintenance requires a timed custom automation.",
            ));
        }
        scope.validate()?;
        scope.check_inventory(&mut tx).await?;
    }
    if d.schedule.once() && next.is_none() {
        return Err(Error::bad("Choose a future time for this automation."));
    }
    let settings = if let Some(s) = &d.settings {
        Some(s.for_work(&mut tx, owner).await?)
    } else {
        None
    };
    let fallbacks = d.fallback_models.as_ref().map(|list| json!(list));
    let id = if let Some((id, version)) = current {
        if !matches!(d.kind, Kind::Improvement) {
            has_improvement(&mut tx, owner, id).await?
        }
        let (old,saved,flow)=sqlx::query_as::<_,(Value,Value,Option<Json<Versioned>>)>("SELECT schedule,fallback_models,flow FROM mira_automations WHERE id=$1 AND owner=$2 AND version=$3 AND deleted_at IS NULL FOR UPDATE").bind(id).bind(owner).bind(version).fetch_optional(&mut *tx).await?.ok_or_else(||Error::conflict("The automation changed. Refresh before saving."))?;
        if let Some(list) = &d.fallback_models {
            let saved: Fallbacks = serde_json::from_value(saved).unwrap_or_default();
            list.validate(&mut tx, Some(&saved)).await?;
        }
        let schedule = json!(d.schedule);
        // Editing a title or run limit must not postpone a future occurrence.
        // Recalculate missed occurrences just as on resume.
        sqlx::query("UPDATE mira_automations SET title=$2,prompt=$3,kind=$4,delivery=$5,schedule=$6,budget_seconds=$7,
            next_run_at=CASE WHEN schedule=$6 AND next_run_at>statement_timestamp() THEN next_run_at ELSE $8 END,
            version=version+1,settings=COALESCE($9,settings),fallback_models=COALESCE($10,fallback_models),maintenance=$11,flow=$12 WHERE id=$1")
          .bind(id).bind(bounded(&d.title,1,160)?).bind(bounded(&d.prompt,1,32000)?).bind(d.kind.value()).bind(d.delivery.value()).bind(&schedule).bind(d.budget_seconds).bind(next).bind(settings).bind(fallbacks).bind(d.maintenance.as_ref().map(Json)).bind(d.flow.map(Json)).execute(&mut *tx).await?;
        if old["event"] != schedule["event"]
            || old["conditions"] != schedule["conditions"]
            || (schedule["event"].is_string() && flow.map(|p| p.0) != d.flow)
        {
            sqlx::query("WITH changed AS (UPDATE mira_runs r SET state='interrupted',message='Automation trigger changed before execution.',finished_at=now() WHERE r.owner=$1 AND r.automation_id=$2 AND NOT r.manual AND r.state='queued' AND EXISTS(SELECT 1 FROM mira_event_deliveries d WHERE d.run_id=r.id) RETURNING assistant_message_id) UPDATE mira_messages SET state='interrupted' FROM changed WHERE id=changed.assistant_message_id").bind(owner).bind(id).execute(&mut *tx).await?;
            let key = format!("automation:{id}");
            sqlx::query("DELETE FROM mira_control_windows WHERE owner=$1 AND key=$2")
                .bind(owner)
                .bind(&key)
                .execute(&mut *tx)
                .await?;
            sqlx::query("WITH changed AS (UPDATE mira_switches SET version=version+1,changed_at=clock_timestamp() WHERE owner=$1 AND key=$2 RETURNING owner,key,version,changed_at,enabled) INSERT INTO mira_control_windows(owner,key,version,started_at) SELECT owner,key,version,changed_at FROM changed WHERE enabled").bind(owner).bind(key).execute(&mut *tx).await?;
            sqlx::query("UPDATE mira_event_deliveries SET state='skipped' WHERE automation_id=$1 AND state='pending'").bind(id).execute(&mut *tx).await?;
        }
        id
    } else {
        if let Some(list) = &d.fallback_models {
            list.validate(&mut tx, None).await?;
        }
        let id = Uuid::now_v7();
        insert(
            &mut tx,
            owner,
            id,
            &d,
            next,
            settings.unwrap_or_else(defaults),
            "Not enabled yet.",
        )
        .await?;
        id
    };
    if let Some(pin) = d.flow {
        let flow = flows::pinned(&mut tx, owner, pin).await?;
        if matches!(d.kind, Kind::Improvement) {
            // Updates can omit settings, so use the lead actually saved.
            let lead = sqlx::query_scalar::<_,Option<String>>(
                "SELECT settings->>'agent' FROM mira_automations WHERE id=$1 AND owner=$2")
                .bind(id).bind(owner).fetch_one(&mut *tx).await?;
            flow.check_submitter(lead.as_deref())?;
        }
    }
    crate::event(
        &mut tx,
        owner,
        if current.is_some() {
            "automation.updated"
        } else {
            "automation.created"
        },
        &id.to_string(),
    )
    .await?;
    let (version, paused_version) = sqlx::query_as::<_,(i32,Option<i32>)>(
        "SELECT a.version, CASE WHEN NOT s.enabled THEN s.version END
         FROM mira_automations a JOIN mira_switches s ON s.owner=a.owner AND s.key='automation:'||a.id::text
         WHERE a.owner=$1 AND a.id=$2"
    ).bind(owner).bind(id).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(json!(SavedAutomation {
        id,
        version,
        paused_version
    }))
}
async fn launch(
    tx: &mut Tx<'_>,
    owner: &str,
    actor: &str,
    id: Uuid,
    request: Uuid,
    manual_version: Option<i32>,
) -> Result<Value, Error> {
    let config = sqlx::query(
        "SELECT version,title,prompt,settings,kind,flow,budget_seconds,schedule->>'event' AS event,maintenance IS NOT NULL AS planned
         FROM mira_automations WHERE id=$1 AND owner=$2 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(id)
    .bind(owner)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| Error::missing("Automation not found."))?;
    if manual_version.is_some_and(|v| v != config.get::<i32, _>("version")) {
        return Err(Error::conflict(
            "The automation changed. Review it before running.",
        ));
    }
    if manual_version.is_some()
        && let Some(Json(pin)) = config.try_get("flow")?
    {
        flows::pinned(tx, owner, pin).await?;
    }
    if config.get::<Option<String>, _>("event").as_deref()
        == Some("documentation_approved")
    {
        return Err(Error::precondition(
            "Review a verified page in Knowledge to request a documentation pull request.",
        ));
    }
    if config.get::<Option<String>, _>("event").as_deref() == Some("cloudflare_changed") {
        return Err(Error::precondition(
            "Run Check Cloudflare IP ranges from Jobs to refresh this trigger.",
        ));
    }
    if config.get::<Option<String>, _>("event").as_deref() == Some("agentmail")
        && !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM mira_switches
             WHERE owner=$1 AND key='integration:agentmail' AND enabled)",
        )
        .bind(owner)
        .fetch_one(&mut **tx)
        .await?
    {
        return Err(Error::precondition("A required integration is disabled."));
    }
    if config.get::<String, _>("kind") == "memory"
        && config.get::<Value, _>("settings")["useMemory"] == false
    {
        return Err(Error::precondition(
            "Saved memory is disabled for this automation.",
        ));
    }
    let chat = Uuid::now_v7();
    let text: String = config.get("prompt");
    let kind: String = config.get("kind");
    sqlx::query(
        "INSERT INTO mira_conversations(id,owner,title,settings) VALUES($1,$2,$3,$4)",
    )
    .bind(chat)
    .bind(owner)
    .bind(config.get::<String, _>("title"))
    .bind(config.get::<Value, _>("settings"))
    .execute(&mut **tx)
    .await?;
    let hash = turns::fingerprint(&(chat, request, &text))?;
    let run = turns::enqueue_for(
        tx,
        owner,
        actor,
        Turn {
            chat,
            request,
            hash: &hash,
            text: &text,
            files: &[],
            device: None,
            manual: manual_version.is_some(),
            task: None,
            existing_message: None,
            to: turns::To::Mentions,
            ceiling: None,
        },
        Some((id, &kind, config.get("budget_seconds"))),
    )
    .await?;
    // Run now and timer ticks use the same pin. Queued runs cannot acquire
    // permission from a later edit. Event deliveries do not use this path.
    if config.get::<bool, _>("planned") {
        sqlx::query("UPDATE mira_runs SET maintenance_version=$2 WHERE id=$1")
            .bind(run)
            .bind(config.get::<i32, _>("version"))
            .execute(&mut **tx)
            .await?;
    }
    Ok(json!(output::StartedRun {
        id: run,
        conversation_id: chat
    }))
}
pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "mira_automations_preview" => preview::forecast(pool, owner, input).await,
        "mira_automations_list" => {
            list::list(pool, owner, serde_json::from_value(input)?).await
        }
        "mira_automations_create" => {
            save(pool, owner, serde_json::from_value(input)?, None).await
        }
        "mira_automations_update" => {
            let q: Update = serde_json::from_value(input)?;
            save(pool, owner, q.definition, Some((q.id, q.version))).await
        }
        "mira_automations_run" => {
            let q: Run = serde_json::from_value(input)?;
            let mut tx = pool.begin().await?;
            controls(&mut tx, owner).await?;
            let key = format!("{owner}:{}", q.request_id);
            sqlx::query(
                "SELECT pg_advisory_xact_lock(hashtextextended('mira:automation-request:'||$1,0))",
            )
            .bind(&key)
            .execute(&mut *tx)
            .await?;
            // A lost response can be retried after another edit. Only new runs need the version check.
            if let Some((id, conversation_id, automation_id)) =
                sqlx::query_as::<_, (Uuid, Uuid, Option<Uuid>)>(
                    "SELECT id,conversation_id,automation_id FROM mira_runs
                     WHERE owner=$1 AND request_key=$2",
                )
                .bind(owner)
                .bind(&key)
                .fetch_optional(&mut *tx)
                .await?
            {
                if automation_id != Some(q.id) {
                    return Err(Error::conflict(
                        "This request belongs to another operation.",
                    ));
                }
                return Ok(json!(output::StartedRun {
                    id,
                    conversation_id
                }));
            }
            let out = launch(
                &mut tx,
                owner,
                &crate::actor(owner),
                q.id,
                q.request_id,
                Some(q.version),
            )
            .await?;
            tx.commit().await?;
            Ok(out)
        }
        "mira_automations_delete" => {
            let q: Versioned = serde_json::from_value(input)?;
            let mut tx = pool.begin().await?;
            controls(&mut tx, owner).await?;
            has_improvement(&mut tx, owner, q.id).await?;
            require_changed(sqlx::query("UPDATE mira_automations SET deleted_at=now(),prompt='',title='Deleted automation',version=version+1,next_run_at=NULL WHERE id=$1 AND owner=$2 AND version=$3 AND deleted_at IS NULL").bind(q.id).bind(owner).bind(q.version).execute(&mut *tx).await?.rows_affected())?;
            sqlx::query("UPDATE mira_switches SET enabled=false,reason='Automation deleted.',until=NULL,version=version+1 WHERE owner=$1 AND key=$2").bind(owner).bind(format!("automation:{}",q.id)).execute(&mut *tx).await?;
            sqlx::query("WITH stopped AS (UPDATE mira_runs SET state='interrupted',message='Automation deleted before execution.',finished_at=now() WHERE automation_id=$1 AND owner=$2 AND state='queued' RETURNING assistant_message_id) UPDATE mira_messages SET state='interrupted' FROM stopped WHERE id=stopped.assistant_message_id").bind(q.id).bind(owner).execute(&mut *tx).await?;
            crate::event(&mut tx, owner, "automation.deleted", &q.id.to_string()).await?;
            tx.commit().await?;
            Ok(Value::Null)
        }
        "mira_automations_presets" => {
            let _: Empty = serde_json::from_value(input)?;
            let mut tx = pool.begin().await?;
            controls(&mut tx, owner).await?;
            if sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM mira_automations WHERE owner=$1 AND deleted_at IS NULL)").bind(owner).fetch_one(&mut *tx).await?{return Ok(json!(output::Presets { created:0 }))}
            let presets: Vec<Definition> =
                serde_json::from_str(include_str!("presets.json"))?;
            let now = Utc::now();
            for d in &presets {
                insert(
                    &mut tx,
                    owner,
                    Uuid::now_v7(),
                    d,
                    d.schedule.next(now, now)?,
                    defaults(),
                    "Review the schedule and integrations before enabling.",
                )
                .await?;
            }
            crate::event(&mut tx, owner, "presets.installed", "mira").await?;
            tx.commit().await?;
            Ok(json!(output::Presets {
                created: presets.len()
            }))
        }
        _ => Err(Error::missing("Unknown Mira automation operation.")),
    }
}
