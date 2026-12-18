//! Planned outages remain visible to monitoring and notification delivery.
//! New agent deferrals require exact targets and current, eligible rules.
pub(crate) mod automatic;
use super::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use std::collections::BTreeSet;

const MAX_HOSTS: usize = 128;
const MAX_NAMES: usize = 256;
// Use the same UTF-16 bound as the alert collector and browser.
const NAME_LIMIT: usize = 200;

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Scope {
    /// Choose the services separately on each host. A host may appear only once.
    #[schemars(length(min = 1, max = MAX_HOSTS))]
    targets: Vec<Target>,
    /// Exact incident names. Leave empty to keep investigations on. Use current noncritical rules only.
    #[serde(default)]
    #[schemars(length(max = MAX_NAMES), inner(length(min = 1, max = NAME_LIMIT)))]
    defer_rules: Vec<String>,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
struct Target {
    #[schemars(length(min = 1, max = NAME_LIMIT), extend("x-maxUtf16Length" = NAME_LIMIT))]
    host: String,
    /// Explicitly include all services on this host or supply a non-empty list of exact names.
    services: Services,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema, PartialEq)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
enum Services {
    All,
    Only(
        #[schemars(length(min = 1, max = MAX_NAMES), inner(length(min = 1, max = NAME_LIMIT)))]
         Vec<String>,
    ),
}

fn exact(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name.encode_utf16().count() <= NAME_LIMIT
        && !name.contains(['*', '?'])
        && !name.chars().any(char::is_control)
}

fn validate_names(names: &mut [String]) -> Result<(), Error> {
    if names.len() > MAX_NAMES || !names.iter().all(|name| exact(name)) {
        return Err(Error::bad(
            "Choose exact service and rule names without wildcards.",
        ));
    }
    names.sort_unstable();
    if names.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(Error::bad("Choose each service or rule only once."));
    }
    Ok(())
}

impl Scope {
    // Keep names in a stable order and reject ambiguous duplicate selections.
    pub(crate) fn validate(&mut self) -> Result<(), Error> {
        if !(1..=MAX_HOSTS).contains(&self.targets.len()) {
            return Err(Error::bad(&format!(
                "Choose between 1 and {MAX_HOSTS} hosts."
            )));
        }
        self.targets.sort_unstable_by(|a, b| a.host.cmp(&b.host));
        let mut last = None;
        for target in &mut self.targets {
            if !exact(&target.host) || last == Some(&target.host) {
                return Err(Error::bad("Choose each host once by its exact name."));
            }
            last = Some(&target.host);
            if let Services::Only(names) = &mut target.services {
                if names.is_empty() {
                    return Err(Error::bad(
                        "Select services or choose all services for this host.",
                    ));
                }
                validate_names(names)?;
            }
        }
        validate_names(&mut self.defer_rules)
    }

    // Let the operator release individual targets or rules as work finishes.
    // Adding a host, service or rule requires a new future start.
    fn covers(&self, next: &Self) -> bool {
        next.defer_rules
            .iter()
            .all(|rule| self.defer_rules.contains(rule))
            && self.covers_targets(next)
    }

    fn covers_targets(&self, next: &Self) -> bool {
        next.targets.iter().all(|target| {
            let Some(prior) = self.targets.iter().find(|item| item.host == target.host)
            else {
                return false;
            };
            match (&prior.services, &target.services) {
                (Services::All, _) => true,
                (Services::Only(_), Services::All) => false,
                (Services::Only(allowed), Services::Only(chosen)) => {
                    chosen.iter().all(|name| allowed.contains(name))
                }
            }
        })
    }

    fn defers(&self) -> bool {
        !self.defer_rules.is_empty()
    }
}

// Match the same inventory as the calendar picker. A probe's display name
// does not identify an incident service. Do not guess from a partial label.
impl Scope {
    pub(crate) async fn check_inventory(
        &self,
        tx: &mut Transaction<'_, Postgres>,
    ) -> Result<(), Error> {
        let known: bool = sqlx::query_scalar(include_str!("targets.sql"))
            .bind(Json(&self.targets))
            .fetch_one(&mut **tx)
            .await?;
        if !known {
            return Err(Error::precondition(
                "Choose hosts and services from the current infrastructure inventory.",
            ));
        }
        if self.defers() {
            let eligible = eligible_rules(tx).await?;
            if self.defer_rules.iter().any(|name| !eligible.contains(name)) {
                return Err(Error::precondition(
                    "Choose current, healthy noncritical monitoring rules or keep investigations on.",
                ));
            }
        }
        Ok(())
    }
}

// A rule name can occur in several groups. All definitions have to qualify.
pub(super) async fn eligible_rules(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<BTreeSet<String>, Error> {
    Ok(sqlx::query_scalar::<_,String>(
        "SELECT rule->>'name' FROM operation_snapshots,
         LATERAL jsonb_array_elements(value->'rules') AS rules(rule)
         WHERE key='monitoring.rules' AND captured_at BETWEEN clock_timestamp()-interval '3 minutes' AND clock_timestamp()
           AND rule->>'name' IS NOT NULL
         GROUP BY rule->>'name'
         HAVING bool_and((rule->'deferralCandidate'='true'::jsonb AND rule->>'health'='healthy') IS TRUE)"
    ).fetch_all(&mut **tx).await?.into_iter().collect())
}

pub(super) async fn check(
    tx: &mut Transaction<'_, Postgres>,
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
    let deferred = previous.is_some_and(Scope::defers) || next.is_some_and(Scope::defers);
    let creator = old
        .map(|row| row.try_get::<&str, _>("created_by"))
        .transpose()?;
    if (proposed || crate::is_external())
        && (creator == Some("system")
            || deferred
                && (!proposed || crate::is_machine() || creator == Some("operator")))
    {
        return Err(Error::forbidden(
            "Use the dashboard to change this maintenance window.",
        ));
    }
    let (Some(event), Some(scope)) = (event, next) else {
        return Ok(());
    };
    if event.all_day || event.ends_at - event.starts_at > Duration::hours(12) {
        return Err(Error::bad(
            "Use a timed maintenance window of up to 12 hours.",
        ));
    }
    if proposed && scope.defers() {
        // Keep an early release possible during an outage, even if the
        // inventory or the monitoring service has stopped responding.
        let narrowing = if let Some(row) = old {
            previous.is_some_and(|prior| prior.covers(scope))
                && row.try_get::<DateTime<Utc>, _>("starts_at")? == event.starts_at
                && row.try_get::<DateTime<Utc>, _>("ends_at")? >= event.ends_at
        } else {
            false
        };
        if !narrowing {
            scope.check_inventory(tx).await?;
        }
    }
    // Extending the scope or reactivating an expired window must never sweep up
    // an earlier incident. A live window may still be stopped or shortened.
    if scope.defers() && event.starts_at < Utc::now() {
        let Some(old) = old else {
            return Err(Error::bad(
                "Schedule deferred investigations before the window starts.",
            ));
        };
        let end = old.try_get::<DateTime<Utc>, _>("ends_at")?;
        if !previous.is_some_and(|prior| prior.covers(scope))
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
    host: String,
    service: Option<String>,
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
 SELECT jsonb_build_object('window',window_id,'id',incident,'name',name,'host',host,'service',service,'at',started_at,
 'state',state,'severity',severity,'eligible',eligible,'observedAt',observed_at,'total',total)
 FROM ranked WHERE rank<=8 ORDER BY window_id,rank"
 )).bind(owner).bind(ids).fetch_all(&mut **tx).await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}
