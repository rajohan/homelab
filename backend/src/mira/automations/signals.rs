//! Recheck the current observation before dispatch. Store one small ledger per
//! running rule, so restarts do not rediscover a continuing outage. History uses
//! the ordinary event and delivery records and never doubles as the ledger.
use super::{
    events, observations,
    schedule::{MiraSchedule, Trigger},
    *,
};
use chrono::Duration;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize, Deserialize)]
struct Episode {
    id: Uuid,
    scope: String,
    seen: DateTime<Utc>,
}
#[derive(Serialize, Deserialize, Default)]
struct Watch {
    enabled_at: Option<DateTime<Utc>>,
    blocked: bool,
    #[serde(default)]
    episodes: BTreeMap<String, Episode>,
}

const KEY: &str = "mira.operational-watches";
const ENABLED:&str="SELECT a.id,a.owner,a.schedule,
    EXISTS(SELECT FROM mira_flows f WHERE f.owner=a.owner
       AND f.id::text=a.schedule#>>'{conditions,flow,id}' AND f.version::text=a.schedule#>>'{conditions,flow,version}') AS flow_ready,
    greatest(s.changed_at,g.changed_at) AS enabled_at
    FROM mira_automations a
    JOIN mira_switches s ON s.owner=a.owner AND s.key='automation:'||a.id::text AND s.enabled
    LEFT JOIN mira_switches g ON g.owner=a.owner AND g.key='autonomy'
    WHERE a.deleted_at IS NULL AND a.kind='summary' AND a.schedule->>'kind'='event'
      AND a.schedule ? 'conditions' AND coalesce(g.enabled,true)
    ORDER BY a.id";

pub(super) async fn poll(
    pool: &PgPool,
    tx: &mut Tx<'_>,
    now: DateTime<Utc>,
) -> Result<Vec<Uuid>, Error> {
    // On the normal (sub-second) scheduler path let Postgres skip the large
    // JSON value altogether. Only the observation pass needs its episodes.
    let previous=sqlx::query_scalar::<_,Option<sqlx::types::Json<BTreeMap<Uuid,Watch>>>>(
        "SELECT CASE WHEN captured_at>$2::timestamptz-interval '30 seconds' AND captured_at<=$2 THEN NULL ELSE value END
        FROM operation_snapshots WHERE key=$1")
        .bind(KEY).bind(now).fetch_optional(&mut **tx).await?;
    if matches!(previous, Some(None)) {
        return Ok(vec![]);
    }
    let previous = previous.flatten();
    let definitions = sqlx::query(ENABLED).fetch_all(&mut **tx).await?;
    if definitions.is_empty() {
        if previous.is_some() {
            sqlx::query("DELETE FROM operation_snapshots WHERE key=$1")
                .bind(KEY)
                .execute(&mut **tx)
                .await?;
        }
        return Ok(vec![]);
    }
    let mut watches = previous.map(|m| m.0).unwrap_or_default();
    let mut current = BTreeSet::new();
    let mut ready = vec![];
    let mut closed = vec![];
    let mut access = BTreeMap::new();
    let mut readings = BTreeMap::new();
    let mut deferred = BTreeMap::new();
    for row in definitions {
        let id: Uuid = row.get("id");
        let owner: String = row.get("owner");
        let since: DateTime<Utc> = row.get("enabled_at");
        current.insert(id);
        if !try_controls(tx, &owner).await? {
            continue;
        }
        // A completed edit could have preceded the successful try-lock.
        let schedule: Value = row.get("schedule");
        if !sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM mira_automations a
             JOIN mira_switches s ON s.owner=a.owner AND s.key='automation:'||a.id::text AND s.enabled
             LEFT JOIN mira_switches g ON g.owner=a.owner AND g.key='autonomy'
             WHERE a.id=$1 AND a.schedule=$2 AND a.deleted_at IS NULL AND a.kind='summary'
             AND coalesce(g.enabled,true) AND greatest(s.changed_at,g.changed_at)=$3)")
            .bind(id).bind(&schedule).bind(since).fetch_one(&mut **tx).await?{continue}
        let MiraSchedule::Trigger(Trigger::Event {
            event,
            conditions: Some(rule),
        }) = serde_json::from_value(schedule.clone())?
        else {
            continue;
        };
        let Some(op) = event.operation() else {
            continue;
        };
        let Some(kind) = schedule["event"].as_str() else {
            continue;
        };
        if rule.flow.is_some() && !row.get::<bool, _>("flow_ready") {
            continue;
        }
        let watch = watches.entry(id).or_default();
        if watch.enabled_at != Some(since) {
            *watch = Watch {
                enabled_at: Some(since),
                ..Watch::default()
            };
        }
        if !access.contains_key(&owner) {
            let machine = authority::dashboard_access(pool, &owner)
                .await
                .map(|(_, machine)| machine);
            access.insert(owner.clone(), machine);
        }
        watch.blocked = !access
            .get(&owner)
            .and_then(Option::as_ref)
            .is_some_and(|m| dashboard::allows(m, op, false));
        if watch.blocked {
            continue;
        }
        let source = match readings.entry(event) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(observations::read(tx, event, now).await?)
            }
        };
        // The owner lock serializes this read with dashboard edits. Each poll
        // sees a fresh window and incident state, even for a delayed trigger.
        if event == schedule::Event::IncidentOpened && !deferred.contains_key(&owner) {
            deferred.insert(
                owner.clone(),
                crate::calendar::maintenance::deferred(tx, &owner, now).await?,
            );
        }
        let mut captured = 0;
        let mut matched = BTreeSet::new();
        for reading in &source.matches {
            if reading.at < since {
                continue;
            }

            let names = reading.names.iter().map(String::as_str).collect::<Vec<_>>();
            let outcome = rule.evaluate(
                &names,
                reading.severity,
                reading.usage,
                reading.at.min(now),
            );
            let Some(eligible) = outcome.eligible_at else {
                continue;
            };
            let key = turns::fingerprint(&(
                kind,
                &reading.scope,
                &reading.id,
                &reading.occurrence,
            ))?;
            matched.insert(key.clone());
            if event == schedule::Event::IncidentOpened
                && reading.severity != Some(conditions::Severity::Error)
                && deferred
                    .get(&owner)
                    .is_some_and(|set| set.contains(&reading.id))
            {
                // Do not spend a delivery or consume a cooldown. If the condition
                // clears in the meantime it leaves no delayed work behind.
                continue;
            }
            if let Some(existing) = watch.episodes.get_mut(&key) {
                existing.seen = now;
                ready.push(existing.id);
                continue;
            }
            // A burst of failed jobs cannot monopolize the scheduler. Keep
            // matching known observations and pick up new ones next pass.
            if captured >= 20 {
                continue;
            }
            captured += 1;
            let event_id = Uuid::now_v7();
            let reference = if reading.scope.is_empty() {
                reading.id.clone()
            } else {
                json!({"resource":reading.id,"names":names,"usedPercent":reading.usage,"observedAt":reading.at}).to_string()
            };
            events::record(
                tx,
                &owner,
                events::Occurrence {
                    kind,
                    key: &event_id.to_string(),
                    reference: &reference,
                    at: reading.at.min(now),
                    task: None,
                    subscriber: Some((id, event_id)),
                },
                eligible,
            )
            .await?;
            watch.episodes.insert(
                key,
                Episode {
                    id: event_id,
                    scope: reading.scope.clone(),
                    seen: now,
                },
            );
            ready.push(event_id);
        }
        // Missing or outdated evidence is not a recovery. Wait for a new
        // observation instead of dispatching from, or rearming on, stale data.
        watch.episodes.retain(|key, episode| {
            let keep = matched.contains(key)
                || (!source.current.contains(&episode.scope)
                    && episode.seen > now - Duration::days(7));
            if !keep {
                closed.push(episode.id)
            }
            keep
        });
    }
    if !closed.is_empty() {
        sqlx::query("UPDATE mira_event_deliveries SET state='skipped' WHERE state='pending' AND event_id=ANY($1)")
            .bind(closed).execute(&mut **tx).await?;
    }
    watches.retain(|id, _| current.contains(id));
    sqlx::query("INSERT INTO operation_snapshots(key,captured_at,value) VALUES($1,$2,$3)
        ON CONFLICT(key) DO UPDATE SET captured_at=excluded.captured_at,value=excluded.value")
        .bind(KEY).bind(now).bind(json!(watches)).execute(&mut **tx).await?;
    Ok(ready)
}

pub(super) async fn blocked(pool: &PgPool, id: Uuid) -> Result<bool, Error> {
    Ok(sqlx::query_scalar::<_, bool>(
        "SELECT coalesce((value->$2->>'blocked')::boolean,false)
        FROM operation_snapshots WHERE key=$1 AND captured_at>now()-interval '2 minutes'",
    )
    .bind(KEY)
    .bind(id.to_string())
    .fetch_optional(pool)
    .await?
    .unwrap_or(false))
}
