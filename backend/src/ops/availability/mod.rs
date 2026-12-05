pub(super) mod archive;
mod raw;
mod source;
use crate::{
    Error,
    ops::{
        history,
        http::{Endpoint, failed},
        inventory, object,
    },
};
use chrono::{DateTime, SecondsFormat, Utc};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use source::{Kind, Source};
use sqlx::{PgPool, Row};
use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::{
    sync::{Mutex, OnceCell},
    time::Instant,
};

const DAY: i64 = 1440;
const TOTAL: i64 = 365 * DAY;
const MONTH: usize = 30;
const OLDER: usize = 67;
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Period {
    Day,
    Week,
    Month,
    Year,
}
#[derive(Serialize, schemars::JsonSchema)]
struct PeriodSummary {
    period: Period,
    available: i64,
    observed: i64,
    expected: i64,
}
#[derive(Serialize, schemars::JsonSchema)]
struct LongHistory<'a> {
    month: &'a [Counts],
    year: Vec<Counts>,
}
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Output<'a> {
    measure: &'a str,
    captured_at: String,
    first_sample_at: Option<String>,
    monitor_unavailable: bool,
    step_seconds: u32,
    recent_minutes: &'a str,
    long_history: LongHistory<'a>,
    periods: Vec<PeriodSummary>,
}

pub(super) fn output_schema() -> Value {
    crate::mcp::serialized_schema::<Output>()
}

#[derive(Clone, Copy, Default, Serialize, schemars::JsonSchema)]
struct Counts {
    available: i64,
    observed: i64,
}
impl std::ops::AddAssign for Counts {
    fn add_assign(&mut self, other: Self) {
        self.observed += other.observed;
        self.available += other.available;
    }
}
fn sum(items: &[Counts]) -> Counts {
    items.iter().fold(Counts::default(), |mut a, &b| {
        a += b;
        a
    })
}
#[derive(Clone)]
struct History {
    end: i64,
    next_day: Option<i64>,
    first: Option<f64>,
    minutes: Vec<u8>,
    intervals: Vec<Counts>,
}
impl History {
    fn start(&self) -> i64 {
        self.end - TOTAL
    }
    fn interval(&self, i: usize) -> (i64, i64) {
        let (from, span) = if i < OLDER {
            (self.start() + i as i64 * 5 * DAY, 5 * DAY)
        } else {
            (
                self.end - MONTH as i64 * DAY + (i - OLDER) as i64 * DAY,
                DAY,
            )
        };
        (from, from + span)
    }
    fn set_first(&mut self, t: f64) {
        self.first = Some(self.first.map_or(t, |prev| prev.min(t)));
    }
    fn idx(&self, m: i64) -> usize {
        (m - self.start() - 1) as usize
    }
    fn slice(&self, lo: i64, hi: i64) -> &[u8] {
        &self.minutes[self.idx(lo)..=self.idx(hi)]
    }
    fn observe(&mut self, interval: usize, minute: i64, val: u8) {
        let i = self.idx(minute);
        if self.minutes[i] == b'?' {
            self.minutes[i] = val;
            self.intervals[interval].observed += 1;
            self.intervals[interval].available += i64::from(val == b'1');
        }
    }
    fn output(self, measure: &str, unavailable: bool) -> Result<Value, Error> {
        let month = &self.intervals[OLDER..];
        let year: Vec<_> = self.intervals[..OLDER]
            .iter()
            .copied()
            .chain(month.chunks(5).map(sum))
            .collect();
        let mut periods = Vec::new();
        for (label, days, totals) in [
            (Period::Day, 1, sum(&month[29..])),
            (Period::Week, 7, sum(&month[23..])),
            (Period::Month, 30, sum(month)),
            (Period::Year, 365, sum(&year)),
        ] {
            let expected = self.first.map_or(0, |first| {
                (self.end - (first / 60.0).ceil() as i64 + 1).clamp(0, days * DAY)
            });
            periods.push(PeriodSummary {
                period: label,
                available: totals.available,
                observed: totals.observed,
                expected,
            });
        }
        let iso = |seconds: f64| {
            DateTime::from_timestamp_millis((seconds * 1000.0) as i64)
                .map(|d| d.to_rfc3339_opts(SecondsFormat::Millis, true))
        };
        let recent = std::str::from_utf8(self.slice(self.end - 7 * DAY + 1, self.end))
            .map_err(|_| failed())?;
        Ok(json!(Output {
            measure,
            captured_at: iso((self.end * 60) as f64).ok_or_else(failed)?,
            first_sample_at: self.first.and_then(iso),
            step_seconds: 60,
            recent_minutes: recent,
            monitor_unavailable: unavailable,
            long_history: LongHistory { month, year },
            periods
        }))
    }
}
async fn archived(
    pool: &PgPool,
    kind: Kind,
    id: &str,
    end: i64,
) -> Result<History, Error> {
    let mut h = History {
        end,
        next_day: None,
        first: None,
        minutes: vec![b'?'; TOTAL as usize],
        intervals: vec![Counts::default(); OLDER + MONTH],
    };
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    if let Some((next,first))=sqlx::query_as::<_,(i32,Option<i32>)>("SELECT next_day,first_minute FROM availability_backfill WHERE kind=$1 AND resource=$2").bind(kind.key()).bind(id).fetch_optional(&mut *tx).await?{
        h.next_day=Some(i64::from(next));if let Some(first)=first{h.set_first(first as f64*60.0);}
    }
    let rows=sqlx::query("SELECT day,first_minute,observed::text AS observed,healthy::text AS healthy FROM availability_days WHERE kind=$1 AND resource=$2 AND day BETWEEN $3 AND $4 ORDER BY day").bind(kind.key()).bind(id).bind(((h.start()+1)/DAY) as i32).bind((end/DAY) as i32).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    for row in rows {
        let day = i64::from(row.try_get::<i32, _>("day")?) * DAY;
        let first = day + i64::from(row.try_get::<i32, _>("first_minute")?);
        if first <= end {
            h.set_first((first * 60) as f64);
        }
        let obs = row.try_get::<&str, _>("observed")?.as_bytes();
        let up = row.try_get::<&str, _>("healthy")?.as_bytes();
        for m in day.max(h.start() + 1)..=(day + DAY - 1).min(end) {
            let slot = (m - day) as usize;
            if obs[slot] == b'1' {
                let idx = h.idx(m) as i64;
                let older = OLDER as i64 * 5 * DAY;
                let period = if idx < older {
                    idx / (5 * DAY)
                } else {
                    OLDER as i64 + (idx - older) / DAY
                };
                h.observe(period as usize, m, up[slot]);
            }
        }
    }
    Ok(h)
}
async fn collect(
    pool: &PgPool,
    kind: Kind,
    id: &str,
    source: Source,
) -> Result<Value, Error> {
    let end = (Utc::now().timestamp() - 30) / 60;
    let archive = archived(pool, kind, id, end).await?;
    if let Some(endpoint) = Endpoint::optional("METRICS")? {
        let mut combined = archive.clone();
        match tokio::time::timeout(
            Duration::from_secs(25),
            raw::merge(&endpoint, &source, &mut combined),
        )
        .await
        {
            Ok(Ok(())) => return combined.output(source.measure, false),
            result if archive.first.is_none() => {
                return Err(result.ok().and_then(Result::err).unwrap_or_else(failed));
            }
            _ => {}
        }
    } else if archive.first.is_none() {
        return Err(Error::precondition(
            "Availability history has not been collected for this resource.",
        ));
    }
    archive.output(source.measure, true)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    kind: Kind,
    id: String,
}
pub(super) fn schema() -> Value {
    object(
        json!({"kind":{"enum":source::KINDS.iter().map(|k|k.key()).collect::<Vec<_>>()},"id":{"type":"string","minLength":1,"maxLength":1024}}),
        &["kind", "id"],
    )
}
type Cached = (Instant, Arc<OnceCell<Value>>);
pub(super) async fn read(pool: &PgPool, input: Value) -> Result<Value, Error> {
    let Request { kind, id } = serde_json::from_value(input)?;
    history::check_id(&id)?;
    let inv = match inventory::read(pool).await {
        Ok(i) => i,
        Err(_) => history::saved(pool).await?,
    }
    .ok_or_else(|| {
        Error::precondition("Monitoring has not collected a resource inventory yet.")
    })?;
    let row = history::find(&inv, kind.group(), &id).ok_or_else(|| {
        Error::missing("This resource is not in the latest monitoring inventory.")
    })?;
    let source = source::build(kind, row)?;
    static CACHE: OnceLock<Mutex<IndexMap<(String, String), Cached>>> = OnceLock::new();
    let store = CACHE.get_or_init(Mutex::default);
    let key = (kind.key().to_owned(), id.clone());
    let entry = {
        let mut entries = store.lock().await;
        entries.retain(|_, (t, value)| {
            if value.get().is_some() {
                t.elapsed() < Duration::from_secs(300)
            } else {
                Arc::strong_count(value) > 1
            }
        });
        if let Some((_, item)) = entries.get(&key) {
            Arc::clone(item)
        } else {
            if entries
                .values()
                .filter(|(_, cell)| cell.get().is_none())
                .count()
                >= 4
            {
                return Err(Error(
                    axum::http::StatusCode::TOO_MANY_REQUESTS,
                    "Other availability histories are loading. Please try again shortly."
                        .into(),
                ));
            }
            if entries.len() >= 128
                && let Some(i) =
                    entries.values().position(|(_, cell)| cell.get().is_some())
            {
                entries.shift_remove_index(i);
            }
            let item = Arc::new(OnceCell::new());
            entries.insert(key, (Instant::now(), item.clone()));
            item
        }
    };
    entry
        .get_or_try_init(|| collect(pool, kind, &id, source))
        .await
        .cloned()
}
