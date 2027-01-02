mod input;
pub(crate) mod maintenance;
pub(crate) use maintenance::automatic;
mod output;

use crate::mcp::input_schema;
use crate::mira::reminders::WakeSettings;
use chrono::{DateTime, Duration, Utc};
use input::{Appointment, Cursor, Range, Reference, Revision, Update, zone};
use output::{Event, PAGE, Page, item};
use serde_json::Value;
use sqlx::types::Json;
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
        "calendar.list" => input_schema::<Range>(),
        "calendar.get" => input_schema::<Reference>(),
        "calendar.create" => input_schema::<Appointment>(),
        "calendar.update" => input_schema::<Update>(),
        "calendar.delete" => input_schema::<Revision>(),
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
            if !crate::is_external() {
                crate::mira::lock_controls(&mut tx, owner).await?;
            }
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
            delete(tx, owner, revision, proposed_by_mira).await?;
            Ok(Value::Null)
        }
        _ => Err(Error::missing("Unknown calendar operation.")),
    }
}

// Keep system-created appointments private even after an operator edit
// detaches the worker. Apply this predicate before pagination.
pub(crate) fn can_read_automatic() -> bool {
    crate::CALLER.with(|caller| caller.allows("ops_infrastructure_inventory"))
}

pub(crate) fn change_kind(creator: &str, action: &str) -> String {
    let stream = if creator == "system" {
        "maintenance"
    } else {
        "calendar"
    };
    format!("{stream}.{action}")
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
        AND ($4 OR created_by<>'system' OR ($3::uuid IS NOT NULL AND maintenance_source IS NULL))
        AND ($3::uuid IS NULL OR (mira_reminder_run_id=$3 AND mira_reminder_until>clock_timestamp()))")
        .bind(owner).bind(reference.id).bind(reminder).bind(can_read_automatic())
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
    // An edit between the two reads must not link the old scope to new incidents.
    let mut stable = if range.maintenance_only && !crate::is_external() {
        Some(
            pool.begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
                .await?,
        )
    } else {
        None
    };
    let query = sqlx::query(
        "SELECT * FROM mira_calendar_events WHERE owner=$1
        AND ($9 OR created_by<>'system') AND (NOT $8 OR maintenance IS NOT NULL) AND (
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
    .bind(range.maintenance_only)
    .bind(can_read_automatic());
    let rows = match stable.as_mut() {
        Some(tx) => query.fetch_all(&mut **tx).await,
        None => query.fetch_all(pool).await,
    }?;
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
    let incidents = if let Some(mut tx) = stable {
        let ids = rows
            .iter()
            .take(PAGE)
            .map(|row| row.get::<Uuid, _>("id"))
            .collect::<Vec<_>>();
        let matches = maintenance::occurrences(&mut tx, owner, &ids).await?;
        tx.commit().await?;
        Some(matches)
    } else {
        None
    };
    Ok(Page {
        items,
        next,
        incidents,
    })
}

async fn save(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    mut event: Appointment,
    current: Option<Revision>,
    proposed_by_mira: bool,
) -> Result<Revision, Error> {
    let previous = if let Some(Revision { id, version }) = current {
        let old = lock_event(tx, owner, id, version).await?;
        // The calendar returns milliseconds, PostgreSQL stores microseconds,
        // and a tool can send nanoseconds. Keep unchanged bounds exact.
        if event.maintenance.is_some() {
            for (field, time) in [
                ("starts_at", &mut event.starts_at),
                ("ends_at", &mut event.ends_at),
            ] {
                let stored = old.try_get::<DateTime<Utc>, _>(field)?;
                if stored.timestamp_millis() == time.timestamp_millis() {
                    *time = stored;
                }
            }
        }
        Some((id, old))
    } else {
        None
    };
    event.validate()?;
    maintenance::check(
        tx,
        Some(&event),
        previous.as_ref().map(|(_, row)| row),
        proposed_by_mira,
    )
    .await?;
    let (old_mira_at, run, saved) = match &previous {
        Some((_, row)) => (
            row.try_get("mira_reminder_at")?,
            row.try_get::<Option<Uuid>, _>("mira_reminder_run_id")?,
            row.try_get::<Option<Json<WakeSettings>>, _>("mira_reminder_settings")?,
        ),
        None => (None, None, None),
    };
    let mira_at = event.mira_reminder_at.resolve(old_mira_at);
    if crate::is_machine() && mira_at != old_mira_at {
        return Err(Error::forbidden(WAKE_RESTRICTED));
    }
    let preferences = if let Some(settings) = event.mira_reminder_settings.as_ref() {
        if crate::is_external() || proposed_by_mira {
            return Err(Error::forbidden(WAKE_RESTRICTED));
        }
        if mira_at.is_none() {
            return Err(Error::bad("Set a Mira reminder before choosing a model."));
        }
        let inherited = WakeSettings::default();
        if saved.as_deref().unwrap_or(&inherited) != settings {
            if run.is_some() && mira_at == old_mira_at {
                return Err(Error::conflict(
                    "This reminder has already been queued. Choose a new wake time to change its model.",
                ));
            }
            settings.validate(tx, saved.as_deref()).await?;
        }
        (settings != &inherited).then_some(Json(settings))
    } else {
        saved.as_deref().filter(|_| mira_at.is_some()).map(Json)
    };
    let (id, version, kind) = if let Some((id, old)) = previous {
        let operator_at = event
            .operator_reminder_at
            .resolve(old.try_get("operator_reminder_at")?);
        let name = event
            .time_zone
            .as_deref()
            .or(old.try_get::<Option<&str>, _>("time_zone")?);
        let deadline =
            event.wake_deadline(name.map(zone).transpose()?, operator_at, mira_at)?;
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
            maintenance_source=CASE WHEN created_by='system' AND maintenance_source LIKE 'unifi:%'
                AND maintenance=$13 AND starts_at=$7 AND ends_at>=$8 THEN maintenance_source END,
            operator_reminded_at=CASE WHEN operator_reminder_at=$10 THEN operator_reminded_at END,
            mira_reminder_run_id=CASE WHEN mira_reminder_at=$11 THEN mira_reminder_run_id END,
            operator_reminder_at=$10, mira_reminder_at=$11, mira_reminder_until=$12, maintenance=$13,
            mira_reminder_settings=$14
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
        .bind(event.maintenance.as_ref().map(sqlx::types::Json))
        .bind(preferences)
        .fetch_one(&mut **tx)
        .await?;
        (
            id,
            version,
            change_kind(old.try_get("created_by")?, "updated"),
        )
    } else {
        let operator_at = event.operator_reminder_at.resolve(None);
        let deadline = event.wake_deadline(
            event.time_zone.as_deref().map(zone).transpose()?,
            operator_at,
            mira_at,
        )?;
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO mira_calendar_events
             (owner,title,notes,location,all_day,starts_at,ends_at,time_zone,created_by,
              operator_reminder_at,mira_reminder_at,mira_reminder_until,id,maintenance,mira_reminder_settings)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$13,$9,$10,$11,$12,$14,$15)",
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
        .bind(event.maintenance.as_ref().map(sqlx::types::Json))
        .bind(preferences)
        .execute(&mut **tx)
        .await?;
        (id, 1, "calendar.created".to_owned())
    };
    crate::event(tx, owner, &kind, &id.to_string()).await?;
    Ok(Revision { id, version })
}

async fn delete(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    reference: Revision,
    proposed_by_mira: bool,
) -> Result<(), Error> {
    crate::mira::lock_proposals(tx, owner).await?;
    let id = reference.id;
    let row = lock_event(tx, owner, id, reference.version).await?;
    maintenance::check(tx, None, Some(&row), proposed_by_mira).await?;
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
    crate::event(
        tx,
        owner,
        &change_kind(row.try_get("created_by")?, "deleted"),
        &id.to_string(),
    )
    .await?;
    Ok(())
}

async fn lock_event(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    id: Uuid,
    version: i32,
) -> Result<PgRow, Error> {
    let row = sqlx::query(
        "SELECT created_by, time_zone, starts_at, ends_at, maintenance, operator_reminder_at, mira_reminder_at, mira_reminder_settings, mira_reminder_run_id, now() AS checked_at,
             (mira_reminder_at IS NOT NULL AND mira_reminder_until > now()) IS TRUE AS unexpired
         FROM mira_calendar_events WHERE owner=$1 AND id=$2 AND version=$3
          AND ($4 OR created_by<>'system') FOR UPDATE",
    )
    .bind(owner)
    .bind(id)
    .bind(version)
    .bind(!crate::is_external())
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
