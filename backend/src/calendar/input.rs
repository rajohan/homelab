use chrono::{DateTime, Duration, NaiveTime, Offset, TimeZone, Utc};
use chrono_tz::{GapInfo, TZ_VARIANTS, Tz};
use serde::{Deserialize, Deserializer};
use uuid::Uuid;

use crate::Error;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Appointment {
    pub id: Option<Uuid>,
    pub version: Option<i32>,
    pub title: String,
    pub notes: String,
    pub location: String,
    pub all_day: bool,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub time_zone: Option<String>,
    #[serde(default)]
    pub operator_reminder_at: Reminder,
    #[serde(default)]
    pub mira_reminder_at: Reminder,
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

impl Reminder {
    pub fn resolve(&self, previous: Option<DateTime<Utc>>) -> Option<DateTime<Utc>> {
        match self {
            Self::Keep => previous,
            Self::Set(value) => *value,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Reference {
    pub id: Uuid,
    pub time_zone: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Revision {
    pub id: Uuid,
    pub version: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Cursor {
    pub id: Uuid,
    pub starts_at: DateTime<Utc>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Range {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub time_zone: String,
    pub after: Option<Cursor>,
}

pub(super) fn zone(name: &str) -> Result<Tz, Error> {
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
        if self.title.is_empty()
            || self.title.encode_utf16().count() > 160
            || self.notes.encode_utf16().count() > 8_000
            || self.location.encode_utf16().count() > 240
        {
            return Err(Error::bad(
                "Use a title of 1–160 characters, notes up to 8000 and a location up to 240.",
            ));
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
