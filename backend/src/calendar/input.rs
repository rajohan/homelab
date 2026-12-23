use chrono::{DateTime, Duration, NaiveTime, Offset, TimeZone, Utc};
use chrono_tz::{GapInfo, TZ_VARIANTS, Tz};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

use crate::Error;

pub(super) const MIN_VERSION: i32 = 1;
pub(super) const MAX_RANGE_DAYS: i64 = 93;
const TITLE_MIN: usize = 1;
pub(super) const TITLE_MAX: usize = 160;
const NOTES_MAX: usize = 8_000;
const LOCATION_MAX: usize = 240;
const ZONE_MIN: usize = 1;
const ZONE_MAX: usize = 100;

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Appointment {
    #[schemars(length(min = TITLE_MIN, max = TITLE_MAX), extend("x-maxUtf16Length" = TITLE_MAX))]
    pub title: String,
    #[schemars(length(max = NOTES_MAX), extend("x-maxUtf16Length" = NOTES_MAX))]
    pub notes: String,
    #[schemars(length(max = LOCATION_MAX), extend("x-maxUtf16Length" = LOCATION_MAX))]
    pub location: String,
    /// All-day dates use midnight UTC and an exclusive end.
    pub all_day: bool,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "ZoneName")]
    pub time_zone: Option<ZoneName>,
    /// Omit to keep the previous reminder, or set null to disable it.
    #[serde(default, skip_serializing_if = "Reminder::keep")]
    #[schemars(with = "Option<DateTime<Utc>>")]
    pub operator_reminder_at: Reminder,
    /// Changing a Mira wake time requires the signed-in operator.
    #[serde(default, skip_serializing_if = "Reminder::keep")]
    #[schemars(with = "Option<DateTime<Utc>>")]
    pub mira_reminder_at: Reminder,
    /// Dashboard only. Omit to keep the wake preferences. An empty object restores inheritance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "crate::mira::reminders::WakeSettings")]
    pub mira_reminder_settings: Option<crate::mira::reminders::WakeSettings>,
    /// Timed maintenance with independent service selections for each host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maintenance: Option<super::maintenance::Scope>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Update {
    pub id: Uuid,
    #[schemars(range(min = MIN_VERSION))]
    pub version: i32,
    #[serde(flatten)]
    pub fields: Appointment,
}

#[derive(Default)]
pub(super) enum Reminder {
    #[default]
    Keep,
    Set(Option<DateTime<Utc>>),
}

impl<'de> Deserialize<'de> for Reminder {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        Option::deserialize(input).map(Self::Set)
    }
}

impl Serialize for Reminder {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.resolve(None).serialize(serializer)
    }
}

impl Reminder {
    fn keep(&self) -> bool {
        matches!(self, Self::Keep)
    }
    pub fn resolve(&self, previous: Option<DateTime<Utc>>) -> Option<DateTime<Utc>> {
        match self {
            Self::Keep => previous,
            // A dashboard round trip at millisecond precision must not rearm a wake.
            Self::Set(Some(at))
                if previous.is_some_and(|old| {
                    old.timestamp_millis() == at.timestamp_millis()
                }) =>
            {
                previous
            }
            Self::Set(value) => *value,
        }
    }
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Reference {
    pub id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "ZoneName")]
    pub time_zone: Option<ZoneName>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Revision {
    pub id: Uuid,
    #[schemars(range(min = MIN_VERSION))]
    pub version: i32,
}

impl Revision {
    pub(super) fn checked(self) -> Result<Self, Error> {
        if self.version < MIN_VERSION {
            return Err(Error::bad("Use the current event version."));
        }
        Ok(self)
    }
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Cursor {
    pub id: Uuid,
    pub starts_at: DateTime<Utc>,
}

/// IANA time zone, for example Europe/Oslo.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub(super) struct ZoneName(
    #[schemars(length(min = ZONE_MIN, max = ZONE_MAX), extend("x-maxUtf16Length" = ZONE_MAX))]
    pub String,
);

impl std::ops::Deref for ZoneName {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(extend("x-maxRangeDays" = MAX_RANGE_DAYS))]
pub(super) struct Range {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub time_zone: ZoneName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Cursor")]
    pub after: Option<Cursor>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub maintenance_only: bool,
}

pub(super) fn zone(name: &str) -> Result<Tz, Error> {
    if !(ZONE_MIN..=ZONE_MAX).contains(&name.encode_utf16().count()) {
        return Err(Error::bad("Use an IANA time zone."));
    }
    name.parse()
        .ok()
        .or_else(|| {
            TZ_VARIANTS
                .iter()
                .copied()
                .find(|tz| tz.name().eq_ignore_ascii_case(name))
        })
        .ok_or_else(|| Error::bad("Use an IANA time zone."))
}

impl Appointment {
    pub fn validate(&mut self) -> Result<(), Error> {
        self.title = self.title.trim().to_owned();
        self.notes = self.notes.trim().to_owned();
        self.location = self.location.trim().to_owned();
        if !(TITLE_MIN..=TITLE_MAX).contains(&self.title.encode_utf16().count())
            || self.notes.encode_utf16().count() > NOTES_MAX
            || self.location.encode_utf16().count() > LOCATION_MAX
        {
            return Err(Error::bad(&format!(
                "Use a title of {TITLE_MIN}–{TITLE_MAX} characters, notes up to {NOTES_MAX} and a location up to {LOCATION_MAX}."
            )));
        }
        if self.ends_at <= self.starts_at
            || self.all_day
                && (self.starts_at.time() != NaiveTime::MIN
                    || self.ends_at.time() != NaiveTime::MIN)
        {
            return Err(Error::bad(
                "Choose an end after the start. All-day dates use midnight UTC with an exclusive end.",
            ));
        }
        if let Some(scope) = &mut self.maintenance {
            scope.validate()?;
        }
        if let Some(name) = &self.time_zone {
            zone(name)?;
        }
        Ok(())
    }

    pub fn wake_deadline(
        &self,
        tz: Option<Tz>,
        operator: Option<DateTime<Utc>>,
        mira: Option<DateTime<Utc>>,
    ) -> Result<Option<DateTime<Utc>>, Error> {
        if operator.is_none() && mira.is_none() {
            return Ok(None);
        }
        let end = match (self.all_day, tz) {
            (false, _) => self.ends_at,
            (true, None) => self
                .ends_at
                .checked_add_signed(Duration::hours(12))
                .ok_or_else(|| Error::bad("Invalid calendar end."))?,
            (true, Some(tz)) => {
                let local = self.ends_at.naive_utc();
                // ECMAScript's compatible disambiguation chooses the first occurrence
                // of a repeated midnight and shifts a skipped midnight by the gap.
                tz.from_local_datetime(&local)
                    .earliest()
                    .map(|dt| dt.to_utc())
                    .or_else(|| {
                        let (_, before) = GapInfo::new(&local, &tz)?.begin?;
                        before
                            .fix()
                            .from_local_datetime(&local)
                            .single()
                            .map(|dt| dt.to_utc())
                    })
                    .ok_or_else(|| Error::bad("Invalid calendar end in its time zone."))?
            }
        };
        if operator.is_some_and(|at| at > end)
            || mira
                .is_some_and(|at| at > end || self.all_day && tz.is_some() && at == end)
        {
            return Err(Error::bad(
                "Choose reminder times no later than the end of the event. A Mira reminder for an all-day event must precede its local end.",
            ));
        }
        Ok(match mira {
            None => None,
            Some(at) if at == end => Some(
                end.checked_add_signed(Duration::minutes(1))
                    .ok_or_else(|| Error::bad("Invalid calendar reminder."))?,
            ),
            Some(_) => Some(end),
        })
    }
}
