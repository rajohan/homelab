use super::{consent, device};
use crate::Error;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Filter {
    run_id: Option<Uuid>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Request {
    computer_id: Uuid,
    computer_version: i32,
    run_id: Uuid,
    mode: Mode,
    scope: Option<Scope>,
    #[serde(default = "keep")]
    keep_open: bool,
}
fn keep() -> bool {
    true
}
#[derive(Clone, Copy, Deserialize, serde::Serialize, JsonSchema, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Mode {
    View,
    Control,
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Scope {
    Window,
    Desktop,
    Displays,
}
pub(super) async fn list(
    pool: &PgPool,
    owner: &str,
    filter: Filter,
) -> Result<Value, Error> {
    let rows = sqlx::query(concat!(
        include_str!("access.sql"),
        " AND ($2::uuid IS NULL OR r.id=$2 OR (g.keep_open AND r.conversation_id=(
            SELECT conversation_id FROM mira_runs WHERE id=$2 AND owner=$1)))
          ORDER BY g.created_at DESC,g.id DESC LIMIT 50"
    ))
    .bind(owner)
    .bind(filter.run_id)
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(consent::summary)
        .collect::<Result<Vec<_>, _>>()
        .map(Value::Array)
}
pub(super) async fn request(
    pool: &PgPool,
    owner: &str,
    r: Request,
) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    device::lock_owner(&mut tx, owner).await?;
    let out = reserve(&mut tx, owner, &format!("human:{owner}"), r, false).await?;
    tx.commit().await?;
    Ok(out)
}

impl Request {
    pub(super) fn chat(computer_id: Uuid, computer_version: i32, run_id: Uuid) -> Self {
        Self {
            computer_id,
            computer_version,
            run_id,
            mode: Mode::Control,
            scope: Some(Scope::Displays),
            keep_open: false,
        }
    }
}

/// Caller holds the owner lock. Only the paired device can accept this invitation.
pub(super) async fn reserve(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    actor: &str,
    r: Request,
    automatic: bool,
) -> Result<Value, Error> {
    if r.computer_version < 1 {
        return Err(Error::bad("Invalid computer version."));
    }
    let scope = match r.scope.unwrap_or(Scope::Window) {
        Scope::Window => "window",
        Scope::Desktop => "desktop",
        Scope::Displays => "displays",
    };
    let mode = match r.mode {
        Mode::View => "view",
        Mode::Control => "control",
    };
    let computer=sqlx::query("SELECT connection_id,expires_at,platform,companion_version,chat_control FROM mira_computers WHERE id=$1 AND owner=$2 AND version=$3 AND state='paired'
      AND expires_at>clock_timestamp() AND connection_expires_at>clock_timestamp() FOR UPDATE").bind(r.computer_id).bind(owner).bind(r.computer_version).fetch_optional(&mut **tx).await?
      .ok_or_else(|| Error::conflict("Computer changed or is offline. Refresh before allowing access."))?;
    if !super::sharing_compatible(&computer)? {
        return Err(Error::precondition(
            "Sharing requires a Windows app matching the dashboard version.",
        ));
    }
    if automatic && !computer.try_get::<bool, _>("chat_control")? {
        return Err(Error::precondition(
            "Select this PC and save Chat settings in the Windows app first.",
        ));
    }
    let open = sqlx::query(concat!(
        include_str!("access.sql"),
        " AND g.state IN ('pending','active')"
    ))
    .bind(owner)
    .fetch_all(&mut **tx)
    .await?;
    for row in open {
        if !row.try_get::<bool, _>("available")? {
            consent::stop(tx, owner, row.try_get("id")?, None, actor).await?;
        }
    }
    let (busy,recent):(bool,i64)=sqlx::query_as("SELECT coalesce(bool_or(state IN ('pending','active') AND (computer_id=$1 OR run_id=$2 OR (keep_open AND run_id IN
        (SELECT other.id FROM mira_runs other JOIN mira_runs requested ON requested.conversation_id=other.conversation_id AND requested.owner=other.owner
         WHERE requested.id=$2 AND requested.owner=$3)))),false),count(*) FILTER(WHERE automatic=$4 AND created_at>clock_timestamp()-interval '1 hour') FROM mira_computer_access WHERE owner=$3")
        .bind(r.computer_id).bind(r.run_id).bind(owner).bind(automatic).fetch_one(&mut **tx).await?;
    if busy || recent >= if automatic { 120 } else { 20 } {
        return Err(Error::precondition(
            "Computer access is already pending or active, or its request limit was reached.",
        ));
    }
    let id = Uuid::now_v7();
    // Issue bounded grants one second inside the PC's hard limits. The
    // notification can reach a slightly slower clock almost immediately.
    let result=sqlx::query("WITH timing AS MATERIALIZED (SELECT clock_timestamp() AS at),
        run AS (SELECT r.lease_token, CASE WHEN $5 THEN $6::timestamptz ELSE least($6::timestamptz,
          timing.at+CASE WHEN $11 THEN interval '8 hours' ELSE interval '5 minutes' END-interval '1 second',
          r.started_at+nullif(r.budget_seconds,0)*interval '1 second') END AS until,
          timing.at,jsonb_build_array(coalesce(u.version,1),a.version,s.version,CASE WHEN a.schedule->>'event'='agentmail' THEN i.version END) AS controls
          FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner CROSS JOIN timing
          LEFT JOIN mira_switches u ON u.owner=r.owner AND u.key='autonomy' LEFT JOIN mira_automations a ON a.id=r.automation_id AND a.owner=r.owner
          LEFT JOIN mira_switches s ON s.owner=r.owner AND s.key='automation:'||a.id::text LEFT JOIN mira_switches i ON i.owner=r.owner AND i.key='integration:agentmail'
          WHERE r.id=$3 AND r.owner=$2 AND r.state='running' AND NOT r.cancel_requested AND r.lease_expires_at>timing.at
          AND (NOT $11 OR (r.manual AND r.automation_id IS NULL AND r.task_id IS NULL AND r.ceiling_conversation_id IS NULL
              AND c.parent_run_id IS NULL AND c.settings->>'computer'=($4::uuid)::text AND r.settings->>'computer'=($4::uuid)::text))
          AND (r.budget_seconds=0 OR r.started_at+r.budget_seconds*interval '1 second'>timing.at) AND c.deleted_at IS NULL AND c.archived_at IS NULL AND coalesce(u.enabled,true)
          AND (NOT $5 OR (r.manual AND r.automation_id IS NULL)) AND (r.automation_id IS NULL OR (a.deleted_at IS NULL AND s.enabled AND (a.schedule->>'event' IS DISTINCT FROM 'agentmail' OR i.enabled))) FOR SHARE OF r)
        INSERT INTO mira_computer_access(id,owner,computer_id,computer_version,connection_id,run_id,run_lease,controls,mode,keep_open,scope,expires_at,created_at,automatic)
        SELECT $1,$2,$4,$7,$8,$3,lease_token,controls,$9,$5,$10,until,at,$11 FROM run WHERE until>at")
        .bind(id).bind(owner).bind(r.run_id).bind(r.computer_id).bind(r.keep_open).bind(computer.try_get::<DateTime<Utc>,_>("expires_at")?)
        .bind(r.computer_version).bind(computer.try_get::<Uuid,_>("connection_id")?).bind(mode).bind(scope).bind(automatic).execute(&mut **tx).await?;
    if result.rows_affected() != 1 {
        return Err(Error::precondition(
            "The selected run is no longer available for computer access.",
        ));
    }
    super::wake::signal(tx, computer.try_get("connection_id")?).await?;
    crate::event_as(
        tx,
        owner,
        actor,
        "computer.access_requested",
        &id.to_string(),
    )
    .await?;
    let row = consent::read(tx, owner, id)
        .await?
        .ok_or_else(device::refused)?;
    consent::summary(&row)
}
pub(super) async fn stop(pool: &PgPool, owner: &str, id: Uuid) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    device::lock_owner(&mut tx, owner).await?;
    consent::stop(&mut tx, owner, id, None, &format!("human:{owner}")).await?;
    tx.commit().await?;
    Ok(json!(null))
}
