//! Planned outages remain visible to monitoring and notification delivery.
//! Only a signed-in operator may defer an owner's investigation of one rule.
use super::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use std::collections::BTreeSet;

#[derive(Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Scope {
    #[schemars(length(min = 1, max = 160))]
    host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 160))]
    service: Option<String>,
    /// Exact incident name. Only the operator can set this in the dashboard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 160))]
    defer_rule: Option<String>,
}

const RESTRICTED: &str =
    "Use the dashboard to change a window that defers investigations.";

pub(super) fn check(
    event: Option<&Appointment>,
    old: Option<&PgRow>,
    proposed: bool,
) -> Result<(), Error> {
    let next = event.and_then(|a| a.maintenance.as_ref());
    let prior = old
        .map(|row| row.try_get::<Option<Json<Scope>>, _>("maintenance"))
        .transpose()?
        .flatten();
    let previous = prior.as_deref();
    let protected = previous.is_some_and(|scope| scope.defer_rule.is_some());
    if (protected || next.is_some_and(|scope| scope.defer_rule.is_some()))
        && (proposed || crate::is_external())
    {
        return Err(Error::forbidden(RESTRICTED));
    }
    let (Some(event), Some(scope)) = (event, next) else {
        return Ok(());
    };
    for name in [
        Some(&scope.host),
        scope.service.as_ref(),
        scope.defer_rule.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        if name.trim() != name
            || name.is_empty()
            || name.chars().count() > 160
            || name.contains(['*', '?'])
            || name.chars().any(char::is_control)
        {
            return Err(Error::bad(
                "Choose an exact host, service and rule without wildcards.",
            ));
        }
    }
    if event.all_day || event.ends_at - event.starts_at > Duration::hours(12) {
        return Err(Error::bad(
            "Use a timed maintenance window of up to 12 hours.",
        ));
    }
    // Changing the scope or reactivating an expired window must never sweep up
    // an earlier incident. A live window may still be stopped or shortened.
    if scope.defer_rule.is_some() && event.starts_at < Utc::now() {
        let Some(old) = old else {
            return Err(Error::bad(
                "Schedule deferred investigations before the window starts.",
            ));
        };
        let end = old.try_get::<DateTime<Utc>, _>("ends_at")?;
        if previous != next
            || old.try_get::<DateTime<Utc>, _>("starts_at")? != event.starts_at
            || (end <= Utc::now() && event.ends_at > end)
        {
            return Err(Error::bad("Choose a future start for a new deferral."));
        }
    }
    Ok(())
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Window {
    id: Uuid,
    title: String,
    starts_at: DateTime<Utc>,
    ends_at: DateTime<Utc>,
    eligible: bool,
    observed_at: DateTime<Utc>,
}

/// Show original calendar evidence even after a problem resolves.
pub(crate) async fn context(
    pool: &PgPool,
    owner: &str,
    incident: Uuid,
) -> Result<Vec<Window>, Error> {
    let rows=sqlx::query_scalar::<_,Json<Window>>(concat!(
  "SELECT jsonb_build_object('id',window_id,'title',title,'startsAt',starts_at,'endsAt',ends_at,'eligible',eligible,'observedAt',observed_at)
   FROM (",include_str!("maintenance.sql")," AND i.id=$2) m
   ORDER BY eligible DESC, starts_at DESC,window_id LIMIT 8"
 )).bind(owner).bind(incident).fetch_all(pool).await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

/// A poll just after the window may still have the pre-end observation.
/// Wait for confirmation before queueing work. Only fresh sources qualify.
pub(crate) async fn deferred(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    now: DateTime<Utc>,
) -> Result<BTreeSet<String>, Error> {
    Ok(sqlx::query_scalar::<_, String>(concat!(
 "SELECT incident::text FROM (",include_str!("maintenance.sql"),
 " AND w.starts_at>$2::timestamptz-interval '12 hours 3 minutes' AND w.starts_at<=$2
   AND (w.ends_at>$2 OR i.observed_at<w.ends_at)
   AND i.state='active' AND i.started_at<=$2) m WHERE eligible"
 ))
    .bind(owner)
    .bind(now)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect())
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Occurrence {
    window: Uuid,
    id: Uuid,
    name: String,
    at: DateTime<Utc>,
    severity: String,
    state: String,
    eligible: bool,
    observed_at: DateTime<Utc>,
    total: i64,
}

// Join once for this page of windows. Keep active problems first and retain
// the full count when the list is clipped. Calendar grants never imply alert access.
pub(super) async fn occurrences(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    ids: &[Uuid],
) -> Result<Vec<Occurrence>, Error> {
    let rows=sqlx::query_scalar::<_,Json<Occurrence>>(concat!(
 "WITH matches AS (",include_str!("maintenance.sql"),
 " AND w.id=ANY($2)), ranked AS (
 SELECT *,count(*) OVER(PARTITION BY window_id) AS total,
 row_number() OVER(PARTITION BY window_id ORDER BY (state='active') DESC,started_at DESC,incident) AS rank FROM matches)
 SELECT jsonb_build_object('window',window_id,'id',incident,'name',name,'at',started_at,
 'state',state,'severity',severity,'eligible',eligible,'observedAt',observed_at,'total',total)
 FROM ranked WHERE rank<=8 ORDER BY window_id,rank"
 )).bind(owner).bind(ids).fetch_all(&mut **tx).await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}
