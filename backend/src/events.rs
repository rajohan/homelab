use crate::{Caller, Error};
use chrono::{DateTime, Utc};
use rmcp::{
    ErrorData,
    model::{CustomRequest, CustomResult, ErrorCode},
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;
mod contracts;
mod webhooks;
use contracts::{Definition, Definitions, Delivery, Event, EventData, PollResult};
pub(crate) use contracts::{EXTENSION, transports};
pub(crate) use webhooks::{check_configuration, deliver};

#[derive(Clone, Copy)]
enum Scope {
    Operator,
    Maintenance,
    Operations,
    Inbox,
}
impl Scope {
    // An automatic window belongs to one calendar but describes infrastructure.
    // Require both grants for discovery, polling, positions and webhook delivery.
    fn allowed(self, caller: &Caller, operation: &str) -> bool {
        caller.allows(operation)
            && (!matches!(self, Self::Maintenance)
                || caller.allows("ops_infrastructure_inventory"))
    }
    fn owner(self, caller: &Caller) -> String {
        match self {
            Self::Operator | Self::Maintenance => caller.owner().to_owned(),
            Self::Operations => "system:operations".into(),
            Self::Inbox => caller.actor_id(),
        }
    }
}
const STREAMS: &[(&str, &str, Scope, &str)] = &[
    (
        "automation",
        "mira_automations_list",
        Scope::Operator,
        "Changes to your Mira automation definitions.",
    ),
    (
        "presets",
        "mira_automations_list",
        Scope::Operator,
        "Installation of your Mira automation presets.",
    ),
    (
        "control",
        "mira_controls_list",
        Scope::Operator,
        "Changes to your Mira feature switches and pauses.",
    ),
    (
        "run",
        "mira_runs_list",
        Scope::Operator,
        "State changes for your Mira runs.",
    ),
    (
        "improvement",
        "mira_improvements_grant",
        Scope::Operator,
        "Changes to repository improvement permissions and reviewed attempts.",
    ),
    (
        "code",
        "mira_code_list",
        Scope::Operator,
        "Changes to your reviewed code publications.",
    ),
    (
        "code_jobs",
        "mira_code_jobs_list",
        Scope::Operator,
        "Changes to your code jobs.",
    ),
    (
        "mail",
        "mira_mail_drafts_list",
        Scope::Operator,
        "Changes to your outgoing mail drafts.",
    ),
    (
        "releases",
        "ops_releases_deployment_overview",
        Scope::Operations,
        "Changes to release preparation, deployment policies and outcomes.",
    ),
    (
        "task",
        "tasks.list",
        Scope::Operator,
        "Changes to your task board and task progress.",
    ),
    (
        "calendar",
        "calendar.list",
        Scope::Operator,
        "Changes to your appointments.",
    ),
    (
        "maintenance",
        "calendar.list",
        Scope::Maintenance,
        "Changes to automatic maintenance windows in your calendar.",
    ),
    (
        "conversation",
        "mira_conversations_list",
        Scope::Operator,
        "Changes to your conversations.",
    ),
    (
        "reply",
        "mira_conversations_list",
        Scope::Operator,
        "Completed replies in your chats and linked tasks.",
    ),
    (
        "attention",
        "mira_proposals_inbox",
        Scope::Operator,
        "New questions and restart approvals for you.",
    ),
    (
        "memory",
        "mira_memory_list",
        Scope::Operator,
        "Changes to your saved memories.",
    ),
    (
        "knowledge",
        "mira_knowledge_library",
        Scope::Operator,
        "Changes to your knowledge library, including private pages.",
    ),
    (
        "shared_knowledge",
        "mira_knowledge_list",
        Scope::Operator,
        "Refresh shared knowledge after a page changes or is withdrawn.",
    ),
    (
        "agent",
        "mira_agents_list",
        Scope::Operator,
        "Changes to your specialist agents.",
    ),
    (
        "report",
        "mira_reports_list",
        Scope::Operator,
        "Changes to your reports.",
    ),
    (
        "file",
        "mira_files_list",
        Scope::Operator,
        "Changes to your chat files.",
    ),
    (
        "jobs",
        "ops_jobs_list",
        Scope::Operations,
        "Job queue and run changes.",
    ),
    (
        "worker",
        "ops_worker_overview",
        Scope::Operations,
        "Worker availability and controls.",
    ),
    (
        "schedules",
        "ops_schedules_list",
        Scope::Operations,
        "Job schedule changes.",
    ),
    (
        "alerts",
        "ops_alerts_list",
        Scope::Operations,
        "Changes to monitored incidents.",
    ),
    (
        "updates",
        "ops_updates_inventory",
        Scope::Operations,
        "Changes to observed software updates.",
    ),
    (
        "infrastructure",
        "ops_infrastructure_inventory",
        Scope::Operations,
        "Changes to observed hosts, guests and applications.",
    ),
    (
        "applications",
        "ops_applications_inventory",
        Scope::Operations,
        "Changes to managed containers and Compose projects.",
    ),
    (
        "backups",
        "ops_backups_inventory",
        Scope::Operations,
        "Changes to observed backup coverage.",
    ),
    (
        "computer",
        "computers_list",
        Scope::Operator,
        "Changes to computer pairing.",
    ),
    (
        "notifications",
        "ops_notifications_list",
        Scope::Operations,
        "New shared notifications.",
    ),
    (
        "inbox",
        "ops_notifications_list",
        Scope::Inbox,
        "Changes to your own notification inbox.",
    ),
];

pub(crate) const POSITIONS_URI: &str = "homelab://events/positions";

// Aggregate the existing dashboard heartbeat in this process. Background
// clients can poll for sounds too, so this is reach, never proof of occupancy.
fn dashboard_clients(caller: Option<&Caller>) -> Option<usize> {
    use std::{
        collections::HashMap,
        sync::{LazyLock, Mutex},
        time::Instant,
    };
    static RECENT: LazyLock<Mutex<HashMap<String, Instant>>> =
        LazyLock::new(Mutex::default);
    let mut recent = RECENT.lock().ok()?;
    recent.retain(|_, at| at.elapsed().as_secs() < 60);
    if let Some(Caller::Browser(browser)) = caller {
        recent.insert(crate::ops::sha256(browser.owner.as_bytes()), Instant::now());
    }
    Some(recent.len())
}

pub(crate) fn recent_dashboard_clients() -> Option<usize> {
    dashboard_clients(None)
}

/// Allow a client to refresh every view it watches with one read against the event index.
pub(crate) async fn positions(
    pool: &PgPool,
    caller: &Caller,
) -> Result<Value, ErrorData> {
    let (owners, names): (Vec<_>, Vec<_>) = STREAMS
        .iter()
        .filter(|item| item.2.allowed(caller, item.1))
        .map(|&(name, _, scope, _)| (scope.owner(caller), name))
        .unzip();
    let rows:Vec<(String,i64)>=sqlx::query_as(
        "SELECT watched.stream, coalesce(h.position,0)::bigint FROM unnest($1::text[],$2::text[]) AS watched(owner,stream)
         LEFT JOIN homelab_event_heads h USING(owner,stream)")
        .bind(owners).bind(names).fetch_all(pool).await.map_err(database)?;
    dashboard_clients(Some(caller));
    Ok(Value::Object(
        rows.into_iter()
            .map(|(stream, n)| (stream, Value::String(n.to_string())))
            .collect(),
    ))
}

/// Allocate the next position under a row lock held until the caller commits.
/// Sequence/UUID allocation alone can expose later commits ahead of an earlier writer.
pub async fn append(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    kind: &str,
    subject: &str,
) -> Result<(), Error> {
    let stream = kind.split('.').next().unwrap_or(kind);
    sqlx::query(
        "WITH next AS (
        INSERT INTO homelab_event_heads (owner,stream,position) VALUES ($1,$2,1)
        ON CONFLICT (owner,stream) DO UPDATE SET position=homelab_event_heads.position+1
        RETURNING position)
        INSERT INTO homelab_domain_events (id,owner,stream,position,kind,subject)
        SELECT $3,$1,$2,position,$4,$5 FROM next",
    )
    .bind(owner)
    .bind(stream)
    .bind(Uuid::now_v7())
    .bind(kind)
    .bind(subject)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Snapshot the automations eligible at the original occurrence, inside the owner's controls lock.
pub(crate) async fn capture_subscribers(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    kind: &str,
    event_id: Uuid,
    eligible_at: DateTime<Utc>,
    available_at: DateTime<Utc>,
    selected: Option<Uuid>,
) -> Result<(), Error> {
    sqlx::query(include_str!("events/capture.sql"))
        .bind(owner)
        .bind(kind)
        .bind(event_id)
        .bind(eligible_at)
        .bind(available_at)
        .bind(selected)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Poll {
    #[schemars(schema_with = "contracts::stream_name")]
    name: String,
    #[serde(default)]
    #[schemars(schema_with = "contracts::arguments")]
    arguments: serde_json::Map<String, Value>,
    cursor: Option<String>,
    #[schemars(default, schema_with = "contracts::positive_count")]
    max_events: Option<u32>,
    #[schemars(default, schema_with = "contracts::nonnegative")]
    max_age_ms: Option<u64>,
    #[serde(rename = "_meta")]
    _meta: Option<Value>,
}

fn invalid() -> ErrorData {
    ErrorData::invalid_params("Invalid event arguments or cursor.", None)
}
fn database(_: sqlx::Error) -> ErrorData {
    ErrorData::internal_error("Event history is unavailable.", None)
}

fn cursor(name: &str, owner: &str, position: i64) -> String {
    format!("{name}/{owner}/{position}")
}

fn access(caller: &Caller, name: &str) -> Result<(&'static str, String), ErrorData> {
    let Some(&(name, op, scope, _)) = STREAMS.iter().find(|item| item.0 == name) else {
        return Err(ErrorData::new(
            ErrorCode(-32023),
            "Unknown event type.",
            Some(json!({"kind":"event"})),
        ));
    };
    if !scope.allowed(caller, op) {
        return Err(ErrorData::new(
            ErrorCode(-32024),
            "Event access is denied.",
            None,
        ));
    }
    Ok((name, scope.owner(caller)))
}

struct Page {
    start: i64,
    next: i64,
    more: bool,
    events: Vec<Event>,
    truncated: bool,
}

/// Snapshot both the watermark and rows in one statement. A retained-history gap
/// advances to the first available position and is signalled before delivering new rows.
async fn page(
    pool: &PgPool,
    name: &str,
    owner: &str,
    from: Option<&str>,
    limit: u32,
    age_ms: Option<u64>,
) -> Result<Page, ErrorData> {
    let after = from
        .map(|text| {
            text.strip_prefix(&format!("{name}/{owner}/"))
                .and_then(|n| n.parse::<i64>().ok())
                .filter(|&pos| pos >= 0 && text == cursor(name, owner, pos))
                .ok_or_else(invalid)
        })
        .transpose()?;
    let age = age_ms.map(|ms| ms.min(31_536_000_000) as i64);
    // A missing cursor starts at the head. The NULL comparison then selects no history.
    let rows = sqlx::query(
        "SELECT h.position AS head, e.*
         FROM homelab_event_heads h
         LEFT JOIN (
             SELECT position, id, occurred_at, kind, subject
             FROM homelab_domain_events
             WHERE owner=$1 AND stream=$2 AND position>$3
               AND ($4::bigint IS NULL OR occurred_at >= now()-$4::double precision*interval '1 millisecond')
             ORDER BY position LIMIT $5
         ) e ON true
         WHERE h.owner=$1 AND h.stream=$2 ORDER BY e.position",
    )
    .bind(owner)
    .bind(name)
    .bind(after)
    .bind(age)
    .bind(i64::from(limit))
    .fetch_all(pool)
    .await
    .map_err(database)?;
    let head: i64 = rows.first().map_or(0, |row| row.get("head"));
    let after = after.unwrap_or(head);
    if after > head {
        return Err(invalid());
    }
    let mut start = head;
    let mut next = head;
    let mut events = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(pos) = row.get::<Option<i64>, _>("position") else {
            break;
        };
        if events.is_empty() {
            start = pos - 1;
        } else if pos != next + 1 {
            // Let the next page report this gap before returning later events.
            break;
        }
        next = pos;
        events.push(Event {
            event_id: row.get("id"),
            name: name.into(),
            timestamp: row.get("occurred_at"),
            data: EventData {
                kind: row.get("kind"),
                subject: row.get("subject"),
            },
            cursor: cursor(name, owner, pos),
        });
    }
    Ok(Page {
        start,
        next,
        more: next < head,
        events,
        truncated: start > after,
    })
}

async fn poll(pool: &PgPool, caller: &Caller, p: Poll) -> Result<Value, ErrorData> {
    if !p.arguments.is_empty() || p.max_events == Some(0) {
        return Err(invalid());
    }
    let (name, owner) = access(caller, &p.name)?;
    let result = page(
        pool,
        name,
        &owner,
        p.cursor.as_deref(),
        p.max_events.unwrap_or(50).min(100),
        p.max_age_ms,
    )
    .await?;
    Ok(json!(PollResult {
        events: result.events,
        cursor: cursor(name, &owner, result.next),
        truncated: result.truncated,
        has_more: result.more,
        next_poll_ms: if result.more { 0 } else { 15_000 },
    }))
}

pub async fn request(
    pool: &PgPool,
    caller: &Caller,
    req: CustomRequest,
) -> Result<CustomResult, ErrorData> {
    let params = req.params.unwrap_or_else(|| json!({}));
    match req.method.as_str() {
        contracts::LIST => {
            if params.get("cursor").is_some_and(|v| !v.is_null()) {
                return Err(invalid());
            }
            let enabled =
                matches!(caller, Caller::Automation(_)) && webhooks::configured();
            let delivery = if enabled {
                &[Delivery::Poll, Delivery::Webhook][..]
            } else {
                &[Delivery::Poll][..]
            };
            let input = contracts::empty_arguments().to_value();
            let payload = contracts::payload_schema();
            let events = STREAMS
                .iter()
                .filter(|item| item.2.allowed(caller, item.1))
                .map(|(name, _, _, description)| Definition {
                    name,
                    description,
                    delivery,
                    input_schema: &input,
                    payload_schema: &payload,
                })
                .collect();
            Ok(CustomResult(json!(Definitions { events })))
        }
        contracts::POLL => Ok(CustomResult(
            poll(
                pool,
                caller,
                serde_json::from_value(params).map_err(|_| invalid())?,
            )
            .await?,
        )),
        contracts::SUBSCRIBE => Ok(CustomResult(
            webhooks::subscribe(pool, caller, params).await?,
        )),
        contracts::UNSUBSCRIBE => Ok(CustomResult(
            webhooks::unsubscribe(pool, caller, params).await?,
        )),
        _ => Err(ErrorData::new(
            ErrorCode::METHOD_NOT_FOUND,
            req.method,
            None,
        )),
    }
}
