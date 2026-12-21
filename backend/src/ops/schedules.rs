use super::{audit, lock_queue, object};
use crate::Error;
use chrono::{DateTime, Duration, Local, SecondsFormat, Utc};
use croner::parser::{CronParser, Seconds, Year};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

#[derive(Clone, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Schedule {
    Interval { interval_seconds: i64 },
    Daily { time: String },
    Cron { expression: String },
}

const MIN_INTERVAL_SECONDS: i64 = 60;
const MAX_INTERVAL_SECONDS: i64 = 2_592_000;
const MAX_CRON_LENGTH: usize = 200;

fn invalid() -> Error {
    Error::bad("Enter a valid schedule with a future occurrence.")
}
impl Schedule {
    pub fn next(
        &self,
        after: DateTime<Utc>,
        anchor: DateTime<Utc>,
    ) -> Result<DateTime<Utc>, Error> {
        // A mistyped TZ is a deployment fault. It is reported once and schedules run in UTC,
        // because failing here would end the worker on every scheduling pass.
        static ZONE: std::sync::OnceLock<Option<chrono_tz::Tz>> =
            std::sync::OnceLock::new();
        let zone = *ZONE.get_or_init(|| {
            let name = std::env::var("TZ").ok()?;
            // No zone means the machine's local time, so an unknown one must name UTC itself.
            Some(name.parse().unwrap_or_else(|_| {
                tracing::warn!("TZ is not a known time zone. Schedules use UTC");
                chrono_tz::UTC
            }))
        });
        self.next_with_zone(after, anchor, zone)
    }
    pub(crate) fn next_in(
        &self,
        after: DateTime<Utc>,
        anchor: DateTime<Utc>,
        zone: chrono_tz::Tz,
    ) -> Result<DateTime<Utc>, Error> {
        self.next_with_zone(after, anchor, Some(zone))
    }
    fn next_with_zone(
        &self,
        after: DateTime<Utc>,
        anchor: DateTime<Utc>,
        zone: Option<chrono_tz::Tz>,
    ) -> Result<DateTime<Utc>, Error> {
        let expression = match self {
            Self::Interval { interval_seconds } => {
                if !(MIN_INTERVAL_SECONDS..=MAX_INTERVAL_SECONDS)
                    .contains(interval_seconds)
                {
                    return Err(invalid());
                }
                if anchor > after {
                    return Ok(anchor);
                }
                let multiples =
                    (after - anchor).num_milliseconds() / (interval_seconds * 1000) + 1;
                let span = Duration::try_seconds(
                    multiples
                        .checked_mul(*interval_seconds)
                        .ok_or_else(invalid)?,
                )
                .ok_or_else(invalid)?;
                return anchor.checked_add_signed(span).ok_or_else(invalid);
            }
            Self::Daily { time } => {
                if time.len() != 5 || !time.is_ascii() || &time[2..3] != ":" {
                    return Err(invalid());
                }
                let hour = time[..2].parse::<u8>().map_err(|_| invalid())?;
                let minute = time[3..].parse::<u8>().map_err(|_| invalid())?;
                if hour > 23 || minute > 59 || format!("{hour:02}:{minute:02}") != *time {
                    return Err(invalid());
                }
                format!("{minute} {hour} * * *")
            }
            Self::Cron { expression } => expression.trim().to_string(),
        };
        let fields: Vec<_> = expression.split_whitespace().collect();
        if expression.len() > MAX_CRON_LENGTH
            || fields.len() != 5
            || !fields.iter().enumerate().all(|(index, field)| {
                let aliases: &[&str] = match index {
                    3 => &[
                        "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP",
                        "OCT", "NOV", "DEC",
                    ],
                    4 => &["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"],
                    _ => &[],
                };
                field
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"*/,-".contains(&b))
                    && field
                        .split(|c: char| !c.is_ascii_alphabetic())
                        .filter(|word| !word.is_empty())
                        .all(|word| {
                            aliases.iter().any(|alias| alias.eq_ignore_ascii_case(word))
                        })
            })
        {
            return Err(invalid());
        }
        // A wildcard step in either day field combines the two day restrictions with AND.
        let wildcard =
            |s: &str| s.split(',').next().and_then(|s| s.split('/').next()) == Some("*");
        let cron = CronParser::builder()
            .seconds(Seconds::Disallowed)
            .year(Year::Disallowed)
            .dom_and_dow(wildcard(fields[2]) || wildcard(fields[4]))
            .build()
            .parse(&expression)
            .map_err(|_| invalid())?;
        let next = if let Some(zone) = zone {
            cron.find_next_occurrence(&after.with_timezone(&zone), false)
                .map(|d| d.to_utc())
        } else {
            cron.find_next_occurrence(&after.with_timezone(&Local), false)
                .map(|d| d.to_utc())
        }
        .map_err(|_| invalid())?;
        if next <= after {
            return Err(invalid());
        }
        Ok(next)
    }
}

fn schedule_schema() -> Value {
    json!({"type":"object","oneOf":[
    object(json!({"kind":{"const":"interval"},"intervalSeconds":{"type":"integer","minimum":MIN_INTERVAL_SECONDS,"maximum":MAX_INTERVAL_SECONDS}}),&["kind","intervalSeconds"]),
    object(json!({"kind":{"const":"daily"},"time":{"type":"string","pattern":"^([01][0-9]|2[0-3]):[0-5][0-9]$"}}),&["kind","time"]),
    object(json!({"kind":{"const":"cron"},"expression":{"type":"string","minLength":9,"maxLength":MAX_CRON_LENGTH,"pattern":r"^\s*\S+(?:\s+\S+){4}\s*$"}}),&["kind","expression"])]})
}

pub(super) fn schema(op: &str) -> Value {
    let id = json!({"type":"string","format":"uuid"});
    let version = json!({"type":"integer","minimum":1});
    match op {
        "ops_schedules_list" => object(json!({}), &[]),
        "ops_schedules_preview" => schedule_schema(),
        "ops_schedules_update" => object(
            json!({"id":id,"version":version,"schedule":schedule_schema()}),
            &["id", "version", "schedule"],
        ),
        "ops_schedules_setEnabled" => object(
            json!({"id":id,"version":version,"enabled":{"type":"boolean"},"reason":{"type":["string","null"],"maxLength":1000},"until":{"type":["integer","null"],"minimum":1}}),
            &["id", "version", "enabled", "reason", "until"],
        ),
        _ => unreachable!(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    id: Uuid,
    version: i32,
    schedule: Schedule,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Enabled {
    id: Uuid,
    version: i32,
    enabled: bool,
    reason: Option<String>,
    until: Option<i64>,
}

async fn current(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    version: i32,
) -> Result<Value, Error> {
    if version < 1 {
        return Err(Error::bad("Invalid schedule version."));
    }
    sqlx::query_scalar(with_worker_catalog!("SELECT s.schedule FROM job_schedules s WHERE s.id=$1 AND s.version=$2 AND EXISTS (SELECT FROM catalogs WHERE value ? s.action) FOR UPDATE OF s"))
        .bind(id).bind(version).fetch_optional(&mut **tx).await?.ok_or_else(||Error::conflict("The schedule changed. Refresh before trying again."))
}

pub(super) async fn call(
    pool: &PgPool,
    actor: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "ops_schedules_list" => {
            super::empty(&input)?;
            let groups = super::maintenance::checks::groups()?;
            let rows:Vec<Value>=sqlx::query_scalar(with_worker_catalog!(concat!(", ", inspection_groups!(), r#"SELECT to_jsonb(r) FROM (SELECT s.id,s.action,g.follows,s.enabled,s.schedule,
                s.disable_reason AS "disableReason",s.disabled_until::text AS "disabledUntil",
                coalesce(host.next_run_at,s.next_run_at)::text AS "nextRunAt",s.version,
                (SELECT jsonb_build_object('id',j.id,'state',j.state) FROM job_runs j WHERE j.action IN(s.action,host.action) AND j.state IN ('queued','running') ORDER BY j.id LIMIT 1) AS "activeRun",
                d->>'label' AS label,d->>'description' AS description,d->>'resourceClass' AS "resourceClass",
                (d->>'attemptLimit')::int AS "attemptLimit",(d->>'timeoutMs')::int AS "timeoutMs",true AS "manualRunAvailable"
                FROM job_schedules s JOIN LATERAL (SELECT (value->>s.action)::jsonb AS d FROM catalogs
                    WHERE value ? s.action ORDER BY started_at DESC,id DESC LIMIT 1) def ON true
                LEFT JOIN inspection_groups g ON g.action=s.action
                LEFT JOIN job_schedules host ON host.action=g.follows
                WHERE d->>'intervalSeconds' IS NOT NULL ORDER BY s.action LIMIT 300) r ORDER BY r.action"#)))
                .bind(groups).fetch_all(pool).await?;
            Ok(json!(rows))
        }
        "ops_schedules_preview" => {
            let schedule: Schedule = serde_json::from_value(input)?;
            let mut at = Utc::now();
            let mut values = Vec::with_capacity(3);
            for _ in 0..3 {
                at = schedule.next(at, at)?;
                values.push(at.to_rfc3339_opts(SecondsFormat::Millis, true));
            }
            Ok(json!({"occurrences":values}))
        }
        "ops_schedules_update" => {
            let edit: Edit = serde_json::from_value(input)?;
            let now = Utc::now();
            let next = edit.schedule.next(now, now)?;
            let mut tx = pool.begin().await?;
            lock_queue(&mut tx).await?;
            current(&mut tx, edit.id, edit.version).await?;
            sqlx::query("UPDATE job_schedules SET schedule=$1,next_run_at=$2,version=version+1 WHERE id=$3")
                .bind(sqlx::types::Json(edit.schedule)).bind(next).bind(edit.id).execute(&mut *tx).await?;
            audit(
                &mut tx,
                actor,
                "jobs.schedule_changed",
                &edit.id.to_string(),
            )
            .await?;
            tx.commit().await?;
            Ok(crate::ops::responses::ok())
        }
        "ops_schedules_setEnabled" => {
            if !input
                .as_object()
                .is_some_and(|v| v.contains_key("reason") && v.contains_key("until"))
            {
                return Err(Error::bad(
                    "Specify the disable reason and optional resume time.",
                ));
            }
            let req: Enabled = serde_json::from_value(input)?;
            let reason = req.reason.as_deref().map(str::trim);
            if req.enabled && (reason.is_some() || req.until.is_some())
                || !req.enabled
                    && reason.is_none_or(|s| {
                        s.is_empty()
                            || s.encode_utf16().count() > 1000
                            || s.chars().any(char::is_control)
                    })
            {
                return Err(Error::bad("Disabled schedules require a reason."));
            }
            let now = Utc::now();
            let until = req
                .until
                .map(|m| {
                    DateTime::<Utc>::from_timestamp_millis(m)
                        .filter(|d| *d > now)
                        .ok_or_else(|| {
                            Error::bad("Choose a future time to resume the schedule.")
                        })
                })
                .transpose()?;
            let mut tx = pool.begin().await?;
            lock_queue(&mut tx).await?;
            let schedule: Schedule =
                serde_json::from_value(current(&mut tx, req.id, req.version).await?)?;
            let next = schedule.next(now, now)?;
            sqlx::query("UPDATE job_schedules SET enabled=$1,disable_reason=$2,disabled_until=$3,next_run_at=$4,version=version+1 WHERE id=$5")
                .bind(req.enabled).bind(reason).bind(until).bind(next).bind(req.id).execute(&mut *tx).await?;
            audit(
                &mut tx,
                actor,
                if req.enabled {
                    "jobs.schedule_enabled"
                } else {
                    "jobs.schedule_disabled"
                },
                &req.id.to_string(),
            )
            .await?;
            tx.commit().await?;
            Ok(crate::ops::responses::ok())
        }
        _ => Err(Error::missing("Unknown schedule operation.")),
    }
}
