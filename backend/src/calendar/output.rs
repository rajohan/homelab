use super::input::Cursor;
use crate::Error;
use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use chrono_tz::Tz;
use schemars::JsonSchema;
use serde::Serialize;
use sqlx::{Row, postgres::PgRow};
use uuid::Uuid;

pub(super) const PAGE: usize = 100;

#[derive(Serialize, JsonSchema)]
#[serde(transparent)]
struct Timestamp(#[schemars(with = "DateTime<Utc>")] String);

#[derive(Serialize, JsonSchema)]
#[serde(untagged)]
enum LocalTime {
    Date(NaiveDate),
    Time(Timestamp),
}

#[derive(Serialize, JsonSchema)]
enum ZoneSource {
    #[serde(rename = "event")]
    Event,
    #[serde(rename = "requested display zone")]
    Requested,
    #[serde(rename = "Mira schedule default")]
    Default,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Creator {
    System,
    Mira,
    Operator,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LocalTimes {
    time_zone: String,
    zone_source: ZoneSource,
    starts_at: LocalTime,
    ends_at: LocalTime,
    operator_reminder_at: Option<Timestamp>,
    mira_reminder_at: Option<Timestamp>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Event {
    id: Uuid,
    title: String,
    notes: String,
    location: String,
    all_day: bool,
    starts_at: Timestamp,
    ends_at: Timestamp,
    time_zone: Option<String>,
    created_by: Creator,
    version: i32,
    operator_reminder_at: Option<Timestamp>,
    mira_reminder_at: Option<Timestamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mira_reminder_settings: Option<crate::mira::reminders::WakeSettings>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mira_reminder_queued: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    maintenance: Option<super::maintenance::Scope>,
    local_times: LocalTimes,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    #[schemars(length(max = PAGE))]
    pub items: Vec<Event>,
    pub next: Option<Cursor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub incidents: Option<Vec<super::maintenance::Occurrence>>,
}

pub(super) fn item(row: &PgRow, display_zone: Option<Tz>) -> Result<Event, Error> {
    let starts_at: DateTime<Utc> = row.try_get("starts_at")?;
    let ends_at: DateTime<Utc> = row.try_get("ends_at")?;
    let operator_at: Option<DateTime<Utc>> = row.try_get("operator_reminder_at")?;
    let mira_at: Option<DateTime<Utc>> = row.try_get("mira_reminder_at")?;
    let all_day: bool = row.try_get("all_day")?;
    let stored_zone: Option<String> = row.try_get("time_zone")?;
    let (tz, zone_source) = match (stored_zone.as_deref(), display_zone) {
        (Some(name), _) => (super::input::zone(name)?, ZoneSource::Event),
        (None, Some(tz)) => (tz, ZoneSource::Requested),
        (None, None) => (chrono_tz::Europe::Oslo, ZoneSource::Default),
    };
    let utc =
        |at: DateTime<Utc>| Timestamp(at.to_rfc3339_opts(SecondsFormat::Millis, true));
    let local = |at: DateTime<Utc>| {
        Timestamp(
            at.with_timezone(&tz)
                .to_rfc3339_opts(SecondsFormat::Millis, false),
        )
    };
    let local_event = |at: DateTime<Utc>| {
        if all_day {
            LocalTime::Date(at.date_naive())
        } else {
            LocalTime::Time(local(at))
        }
    };
    Ok(Event {
        id: row.try_get("id")?,
        title: row.try_get("title")?,
        notes: row.try_get("notes")?,
        location: row.try_get("location")?,
        all_day,
        starts_at: utc(starts_at),
        ends_at: utc(ends_at),
        time_zone: stored_zone,
        created_by: match row.try_get::<&str, _>("created_by")? {
            "system" => Creator::System,
            "mira" => Creator::Mira,
            "operator" => Creator::Operator,
            _ => return Err(Error::precondition("Unknown calendar event creator.")),
        },
        version: row.try_get("version")?,
        operator_reminder_at: operator_at.map(utc),
        mira_reminder_at: mira_at.map(utc),
        mira_reminder_settings: if crate::is_external() {
            None
        } else {
            row.try_get::<Option<sqlx::types::Json<_>>, _>("mira_reminder_settings")?
                .map(|settings| settings.0)
        },
        mira_reminder_queued: (!crate::is_external()
            && row
                .try_get::<Option<Uuid>, _>("mira_reminder_run_id")?
                .is_some())
        .then_some(true),
        maintenance: row
            .try_get::<Option<sqlx::types::Json<super::maintenance::Scope>>, _>(
                "maintenance",
            )?
            .map(|scope| scope.0),
        local_times: LocalTimes {
            time_zone: tz.name().to_owned(),
            zone_source,
            starts_at: local_event(starts_at),
            ends_at: local_event(ends_at),
            operator_reminder_at: operator_at.map(local),
            mira_reminder_at: mira_at.map(local),
        },
    })
}
