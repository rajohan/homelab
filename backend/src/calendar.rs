mod input;
mod output;

use chrono::{DateTime, Duration, Utc};
use input::{Appointment, Cursor, Range, Reference, Revision, Update, zone};
use output::{Event, PAGE, Page, item};
use schemars::{JsonSchema, generate::SchemaSettings};
use serde_json::Value;
use sqlx::{PgPool, Postgres, Row, Transaction, postgres::PgRow};
use uuid::Uuid;

use crate::{Error, mcp::serialized_schema};

const STALE: &str =
    "This event changed or was deleted. Reopen it to see the current details.";
const WAKE_RESTRICTED: &str =
    "Use the dashboard to change a Mira reminder or an appointment with a pending wake.";

/// Describe one externally callable calendar operation for MCP discovery.
pub fn schema(op: &str) -> Value {
    match op {
        "calendar.list" => shape::<Range>(),
        "calendar.get" => shape::<Reference>(),
        "calendar.create" => shape::<Appointment>(),
        "calendar.update" => shape::<Update>(),
        "calendar.delete" => shape::<Revision>(),
        _ => Value::Null,
    }
}

/// Describe the serialized domain result before MCP wraps it.
pub(crate) fn output_schema(op: &str) -> Value {
    match op {
        "calendar.list" => serialized_schema::<Page>(),
        "calendar.get" => serialized_schema::<Option<Event>>(),
        "calendar.create" | "calendar.update" => serialized_schema::<Revision>(),
        "calendar.delete" => serialized_schema::<()>(),
        _ => Value::Null,
    }
}

fn shape<T: JsonSchema>() -> Value {
    let mut settings = SchemaSettings::draft2020_12();
    settings.inline_subschemas = true;
    settings.meta_schema = None;
    settings
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value()
}

/// Execute an owner-scoped calendar operation for the dashboard or MCP transport.
pub async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "calendar.get" => Ok(serde_json::to_value(
            get(pool, owner, serde_json::from_value(input)?).await?,
        )?),
        "calendar.list" => Ok(serde_json::to_value(
            list(pool, owner, serde_json::from_value(input)?).await?,
        )?),
        "calendar.create" | "calendar.update" | "calendar.delete" => {
            let mut tx = pool.begin().await?;
            let result = write_in(&mut tx, owner, op, input, false).await?;
            tx.commit().await?;
            Ok(result)
        }
        _ => Err(Error::missing("Unknown calendar operation.")),
    }
}

pub(crate) async fn write_in(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    op: &str,
    input: Value,
    proposed_by_mira: bool,
) -> Result<Value, Error> {
    match op {
        "calendar.create" => {
            let event = serde_json::from_value(input)?;
            Ok(serde_json::to_value(
                save(tx, owner, event, None, proposed_by_mira).await?,
            )?)
        }
        "calendar.update" => {
            let Update {
                id,
                version,
                fields,
            } = serde_json::from_value(input)?;
            let revision = Revision { id, version }.checked()?;
            Ok(serde_json::to_value(
                save(tx, owner, fields, Some(revision), proposed_by_mira).await?,
            )?)
        }
        "calendar.delete" => {
            let revision = serde_json::from_value::<Revision>(input)?.checked()?;
            delete(tx, owner, revision).await?;
            Ok(Value::Null)
        }
        _ => Err(Error::missing("Unknown calendar operation.")),
    }
}

async fn get(
    pool: &PgPool,
    owner: &str,
    reference: Reference,
) -> Result<Option<Event>, Error> {
    let display_zone = reference.time_zone.as_deref().map(zone).transpose()?;
    let reminder = crate::CALLER.with(|caller| match caller {
        crate::Caller::MiraRun(run) => run.reminder_run(),
        _ => None,
    });
    let row = sqlx::query("SELECT * FROM mira_calendar_events WHERE owner=$1 AND id=$2
        AND ($3::uuid IS NULL OR (mira_reminder_run_id=$3 AND mira_reminder_until>clock_timestamp()))")
        .bind(owner).bind(reference.id).bind(reminder)
        .fetch_optional(pool)
        .await?;
    row.as_ref().map(|row| item(row, display_zone)).transpose()
}

async fn list(pool: &PgPool, owner: &str, range: Range) -> Result<Page, Error> {
    let tz = zone(&range.time_zone)?;
    if range.start >= range.end
        || range.end - range.start > Duration::days(input::MAX_RANGE_DAYS)
    {
        return Err(Error::bad(&format!(
            "Choose a range of up to {} days.",
            input::MAX_RANGE_DAYS
        )));
    }
    let rows = sqlx::query(
        "SELECT * FROM mira_calendar_events WHERE owner=$1 AND (
        (NOT all_day AND starts_at < $3 AND ends_at > $2) OR
        (all_day AND starts_at < (($3::timestamptz AT TIME ZONE $4) AT TIME ZONE 'UTC')
             AND ends_at > (($2::timestamptz AT TIME ZONE $4) AT TIME ZONE 'UTC')))
        AND ($6::uuid IS NULL OR (starts_at,id) > ($5::timestamptz,$6::uuid))
        ORDER BY starts_at,id LIMIT $7",
    )
    .bind(owner)
    .bind(range.start)
    .bind(range.end)
    .bind(tz.name())
    .bind(range.after.as_ref().map(|c| c.starts_at))
    .bind(range.after.as_ref().map(|c| c.id))
    .bind(PAGE as i64 + 1)
    .fetch_all(pool)
    .await?;
    let items = rows
        .iter()
        .take(PAGE)
        .map(|row| item(row, Some(tz)))
        .collect::<Result<Vec<_>, _>>()?;
    let next = if rows.len() > PAGE {
        let row = &rows[PAGE - 1];
        Some(Cursor {
            starts_at: row.try_get("starts_at")?,
            id: row.try_get("id")?,
        })
    } else {
        None
    };
    Ok(Page { items, next })
}

async fn save(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    mut event: Appointment,
    current: Option<Revision>,
    proposed_by_mira: bool,
) -> Result<Revision, Error> {
    event.validate()?;
    let (id, version, kind) = if let Some(Revision { id, version }) = current {
        let old = lock_event(tx, owner, id, version).await?;
        let old_mira_at: Option<DateTime<Utc>> = old.try_get("mira_reminder_at")?;
        let mira_at = event.mira_reminder_at.resolve(old_mira_at);
        if crate::is_machine() && mira_at != old_mira_at {
            return Err(Error::forbidden(WAKE_RESTRICTED));
        }
        let operator_at = event
            .operator_reminder_at
            .resolve(old.try_get("operator_reminder_at")?);
        let name = event
            .time_zone
            .as_deref()
            .or(old.try_get::<Option<&str>, _>("time_zone")?);
        let deadline =
            event.wake_deadline(name.map(zone).transpose()?, operator_at, mira_at)?;
        let run: Option<Uuid> = old.try_get("mira_reminder_run_id")?;
        // Extending an expired appointment can make a missed reminder eligible again.
        let checked_at: DateTime<Utc> = old.try_get("checked_at")?;
        if crate::is_machine()
            && run.is_none()
            && deadline.is_some_and(|end| end > checked_at)
        {
            return Err(Error::forbidden(WAKE_RESTRICTED));
        }
        if mira_at != old_mira_at
            && let Some(run) = run
        {
            cancel_reminder(tx, owner, run).await?;
        }
        let version: i32 = sqlx::query_scalar(
            "UPDATE mira_calendar_events SET
            title=$3, notes=$4, location=$5, all_day=$6, starts_at=$7, ends_at=$8,
            time_zone=$9, version=version+1,
            operator_reminded_at=CASE WHEN operator_reminder_at=$10 THEN operator_reminded_at END,
            mira_reminder_run_id=CASE WHEN mira_reminder_at=$11 THEN mira_reminder_run_id END,
            operator_reminder_at=$10, mira_reminder_at=$11, mira_reminder_until=$12
            WHERE owner=$1 AND id=$2 RETURNING version",
        )
        .bind(owner)
        .bind(id)
        .bind(&event.title)
        .bind(&event.notes)
        .bind(&event.location)
        .bind(event.all_day)
        .bind(event.starts_at)
        .bind(event.ends_at)
        .bind(name)
        .bind(operator_at)
        .bind(mira_at)
        .bind(deadline)
        .fetch_one(&mut **tx)
        .await?;
        (id, version, "calendar.updated")
    } else {
        let operator_at = event.operator_reminder_at.resolve(None);
        let mira_at = event.mira_reminder_at.resolve(None);
        if crate::is_machine() && mira_at.is_some() {
            return Err(Error::forbidden(WAKE_RESTRICTED));
        }
        let deadline = event.wake_deadline(
            event.time_zone.as_deref().map(zone).transpose()?,
            operator_at,
            mira_at,
        )?;
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO mira_calendar_events
             (owner,title,notes,location,all_day,starts_at,ends_at,time_zone,created_by,
              operator_reminder_at,mira_reminder_at,mira_reminder_until,id)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$13,$9,$10,$11,$12)",
        )
        .bind(owner)
        .bind(&event.title)
        .bind(&event.notes)
        .bind(&event.location)
        .bind(event.all_day)
        .bind(event.starts_at)
        .bind(event.ends_at)
        .bind(event.time_zone.as_deref())
        .bind(operator_at)
        .bind(mira_at)
        .bind(deadline)
        .bind(id)
        .bind(if proposed_by_mira { "mira" } else { "operator" })
        .execute(&mut **tx)
        .await?;
        (id, 1, "calendar.created")
    };
    crate::event(tx, owner, kind, &id.to_string()).await?;
    Ok(Revision { id, version })
}

async fn delete(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    reference: Revision,
) -> Result<(), Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("mira:proposals:{owner}"))
        .execute(&mut **tx)
        .await?;
    let id = reference.id;
    let row = lock_event(tx, owner, id, reference.version).await?;
    sqlx::query("DELETE FROM mira_calendar_events WHERE owner=$1 AND id=$2")
        .bind(owner)
        .bind(id)
        .execute(&mut **tx)
        .await?;
    if let Some(run) = row.try_get("mira_reminder_run_id")? {
        cancel_reminder(tx, owner, run).await?;
    }
    sqlx::query(
        "DELETE FROM dashboard_notifications
         WHERE source='calendar' AND recipient=$1 AND source_key LIKE $2",
    )
    .bind(format!("human:{owner}"))
    .bind(format!("{id}:%"))
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE mira_tool_receipts t SET state='rejected',proposal=NULL,
        message='The calendar event was removed.',finished_at=now() FROM mira_runs r
        WHERE r.id=t.run_id AND r.owner=$1 AND t.state='awaiting_approval'
        AND t.tool IN ('mira_calendar_update','mira_calendar_delete') AND t.proposal->>'id'=$2",
    )
    .bind(owner)
    .bind(id.to_string())
    .execute(&mut **tx)
    .await?;
    crate::event(tx, owner, "calendar.deleted", &id.to_string()).await?;
    Ok(())
}

async fn lock_event(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    id: Uuid,
    version: i32,
) -> Result<PgRow, Error> {
    let row = sqlx::query(
        "SELECT time_zone, operator_reminder_at, mira_reminder_at, mira_reminder_run_id, now() AS checked_at,
             (mira_reminder_at IS NOT NULL AND mira_reminder_until > now()) IS TRUE AS unexpired
         FROM mira_calendar_events WHERE owner=$1 AND id=$2 AND version=$3 FOR UPDATE",
    )
    .bind(owner)
    .bind(id)
    .bind(version)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| Error::conflict(STALE))?;
    if crate::is_machine() {
        let run_id: Option<Uuid> = row.try_get("mira_reminder_run_id")?;
        let pending: bool = match run_id {
            Some(run_id) => {
                sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM mira_runs WHERE owner=$1 AND id=$2
                 AND state IN ('queued','running'))",
                )
                .bind(owner)
                .bind(run_id)
                .fetch_one(&mut **tx)
                .await?
            }
            None => row.try_get("unexpired")?,
        };
        if pending {
            return Err(Error::forbidden(WAKE_RESTRICTED));
        }
    }
    Ok(row)
}

// The scheduler can have claimed a run while its calendar reminder was edited.
// Queued runs stop immediately; a running executor observes its cancellation flag.
async fn cancel_reminder(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    id: Uuid,
) -> Result<(), Error> {
    let row = sqlx::query(
        "SELECT state, assistant_message_id FROM mira_runs WHERE owner=$1 AND id=$2 FOR UPDATE",
    )
    .bind(owner)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| Error::missing("Run not found."))?;
    let state: &str = row.try_get("state")?;
    if !matches!(state, "queued" | "running") {
        return Ok(());
    }
    sqlx::query(
        "UPDATE mira_runs SET cancel_requested=true,
        state=CASE WHEN state='queued' THEN 'interrupted' ELSE state END,
        finished_at=CASE WHEN state='queued' THEN now() ELSE finished_at END
        WHERE id=$1",
    )
    .bind(id)
    .execute(&mut **tx)
    .await?;
    if state == "queued" {
        sqlx::query("UPDATE mira_messages SET state='interrupted' WHERE id=$1")
            .bind(row.try_get::<Uuid, _>("assistant_message_id")?)
            .execute(&mut **tx)
            .await?;
    }
    crate::event(tx, owner, "run.cancel_requested", &id.to_string()).await
}
