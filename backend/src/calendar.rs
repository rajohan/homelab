mod input;

use chrono::{DateTime, Duration, SecondsFormat, Utc};
use chrono_tz::Tz;
use input::{Appointment, Range, Reference, Revision, zone};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Row, Transaction, postgres::PgRow};
use uuid::Uuid;

use crate::Error;

const STALE: &str =
    "This event changed or was deleted. Reopen it to see the current details.";
const WAKE_RESTRICTED: &str =
    "Use the dashboard to change a Mira reminder or an appointment with a pending wake.";

/// Describe one externally callable calendar operation for MCP discovery.
pub fn schema(op: &str) -> Value {
    let instant = json!({"type": "string", "format": "date-time"});
    let id = json!({"type": "string", "format": "uuid"});
    let version = json!({"type": "integer", "minimum": 1});
    let time_zone = json!({"type": "string", "minLength": 1, "maxLength": 100,
        "description": "IANA time zone, for example Europe/Oslo."});
    let (properties, required) = match op {
        "calendar.list" => (
            json!({
                "start": instant, "end": instant, "timeZone": time_zone,
                "after": {"type": "object", "additionalProperties": false,
                    "properties": {"id": id, "startsAt": instant},
                    "required": ["id", "startsAt"]}
            }),
            json!(["start", "end", "timeZone"]),
        ),
        "calendar.get" => (json!({"id": id, "timeZone": time_zone}), json!(["id"])),
        "calendar.delete" => (
            json!({"id": id, "version": version}),
            json!(["id", "version"]),
        ),
        "calendar.create" | "calendar.update" => {
            let mut fields = json!({
                "title": {"type": "string", "minLength": 1, "maxLength": 160},
                "notes": {"type": "string", "maxLength": 8000},
                "location": {"type": "string", "maxLength": 240},
                "allDay": {"type": "boolean", "description": "All-day dates use midnight UTC and an exclusive end."},
                "startsAt": instant, "endsAt": instant, "timeZone": time_zone,
                "miraReminderAt": {"anyOf": [instant, {"type": "null"}],
                    "description": "Mira wake time. Changing a wake requires the signed-in operator."},
                "operatorReminderAt": {"anyOf": [instant, {"type": "null"}],
                    "description": "Omit to keep the reminder (off on creation), or set null to disable."}
            });
            let mut required =
                vec!["title", "notes", "location", "allDay", "startsAt", "endsAt"];
            if op == "calendar.update" {
                fields["id"] = id;
                fields["version"] = version;
                required.extend(["id", "version"]);
            }
            (fields, json!(required))
        }
        _ => return Value::Null,
    };
    json!({"type": "object", "additionalProperties": false, "properties": properties,
        "required": required})
}

/// Execute an owner-scoped calendar operation for the dashboard or MCP transport.
pub async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "calendar.get" => get(pool, owner, serde_json::from_value(input)?).await,
        "calendar.list" => list(pool, owner, serde_json::from_value(input)?).await,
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
        "calendar.create" | "calendar.update" => {
            let update = op == "calendar.update";
            if !update && (input.get("id").is_some() || input.get("version").is_some()) {
                return Err(Error::bad(
                    "An event ID and version are assigned on creation.",
                ));
            }
            let mut appointment: Appointment = serde_json::from_value(input)?;
            appointment.validate()?;
            if update
                && (appointment.id.is_none() || appointment.version.unwrap_or(0) < 1)
            {
                return Err(Error::bad(
                    "Editing an event requires its ID and current version.",
                ));
            }
            save(tx, owner, appointment, proposed_by_mira).await
        }
        "calendar.delete" => delete(tx, owner, serde_json::from_value(input)?).await,
        _ => Err(Error::missing("Unknown calendar operation.")),
    }
}

fn item(row: &PgRow, display_zone: Option<Tz>) -> Result<Value, Error> {
    let starts_at: DateTime<Utc> = row.try_get("starts_at")?;
    let ends_at: DateTime<Utc> = row.try_get("ends_at")?;
    let operator_at: Option<DateTime<Utc>> = row.try_get("operator_reminder_at")?;
    let mira_at: Option<DateTime<Utc>> = row.try_get("mira_reminder_at")?;
    let all_day: bool = row.try_get("all_day")?;
    let stored_zone: Option<&str> = row.try_get("time_zone")?;
    let (tz, zone_source) = match (stored_zone, display_zone) {
        (Some(name), _) => (zone(name)?, "event"),
        (None, Some(tz)) => (tz, "requested display zone"),
        (None, None) => (chrono_tz::Europe::Oslo, "Mira schedule default"),
    };
    let iso = |at: DateTime<Utc>| at.to_rfc3339_opts(SecondsFormat::Millis, true);
    let local = |at: DateTime<Utc>| {
        at.with_timezone(&tz)
            .to_rfc3339_opts(SecondsFormat::Millis, false)
    };
    let local_event = |at: DateTime<Utc>| {
        if all_day {
            at.date_naive().to_string()
        } else {
            local(at)
        }
    };
    Ok(json!({
        "id": row.try_get::<Uuid, _>("id")?,
        "title": row.try_get::<&str, _>("title")?,
        "notes": row.try_get::<&str, _>("notes")?,
        "location": row.try_get::<&str, _>("location")?,
        "allDay": all_day,
        "startsAt": iso(starts_at),
        "endsAt": iso(ends_at),
        "timeZone": stored_zone,
        "createdBy": row.try_get::<&str, _>("created_by")?,
        "version": row.try_get::<i32, _>("version")?,
        "operatorReminderAt": operator_at.map(iso),
        "miraReminderAt": mira_at.map(iso),
        "localTimes": {
            "timeZone": tz.name(),
            "zoneSource": zone_source,
            "startsAt": local_event(starts_at),
            "endsAt": local_event(ends_at),
            "operatorReminderAt": operator_at.map(local),
            "miraReminderAt": mira_at.map(local)
        }
    }))
}

async fn get(pool: &PgPool, owner: &str, reference: Reference) -> Result<Value, Error> {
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
    match row {
        Some(row) => item(&row, display_zone),
        None => Ok(Value::Null),
    }
}

async fn list(pool: &PgPool, owner: &str, range: Range) -> Result<Value, Error> {
    let tz = zone(&range.time_zone)?;
    if range.start >= range.end || range.end - range.start > Duration::days(93) {
        return Err(Error::bad("Choose a range of up to 93 days."));
    }
    let rows = sqlx::query(
        "SELECT * FROM mira_calendar_events WHERE owner=$1 AND (
        (NOT all_day AND starts_at < $3 AND ends_at > $2) OR
        (all_day AND starts_at < (($3::timestamptz AT TIME ZONE $4) AT TIME ZONE 'UTC')
             AND ends_at > (($2::timestamptz AT TIME ZONE $4) AT TIME ZONE 'UTC')))
        AND ($6::uuid IS NULL OR (starts_at,id) > ($5::timestamptz,$6::uuid))
        ORDER BY starts_at,id LIMIT 101",
    )
    .bind(owner)
    .bind(range.start)
    .bind(range.end)
    .bind(tz.name())
    .bind(range.after.as_ref().map(|c| c.starts_at))
    .bind(range.after.as_ref().map(|c| c.id))
    .fetch_all(pool)
    .await?;
    let items = rows
        .iter()
        .take(100)
        .map(|row| item(row, Some(tz)))
        .collect::<Result<Vec<_>, _>>()?;
    let next = if rows.len() > 100 {
        let row = &rows[99];
        json!({
            "startsAt": row.try_get::<DateTime<Utc>, _>("starts_at")?,
            "id": row.try_get::<Uuid, _>("id")?
        })
    } else {
        Value::Null
    };
    Ok(json!({"items": items, "next": next}))
}

async fn save(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    event: Appointment,
    proposed_by_mira: bool,
) -> Result<Value, Error> {
    let (id, version, kind) = if let Some(id) = event.id {
        let old = lock_event(tx, owner, id, event.version).await?;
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
        .bind(&event.time_zone)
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
    Ok(json!({"id": id, "version": version}))
}

async fn delete(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    reference: Revision,
) -> Result<Value, Error> {
    if reference.version < 1 {
        return Err(Error::bad("Use the current event version."));
    }
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("mira:proposals:{owner}"))
        .execute(&mut **tx)
        .await?;
    let id = reference.id;
    let row = lock_event(tx, owner, id, Some(reference.version)).await?;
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
    Ok(Value::Null)
}

async fn lock_event(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    id: Uuid,
    version: Option<i32>,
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
