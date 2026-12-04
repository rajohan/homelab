use super::{
    DAY, raw,
    source::{self, Index, KINDS, Kind},
};
use crate::{
    Error,
    ops::{
        http::{Endpoint, failed},
        metrics,
    },
};
use chrono::{DateTime, Utc};
use futures_util::{StreamExt, stream::FuturesUnordered};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use std::collections::{BTreeMap, HashMap};
use tokio::time::{Instant, timeout_at};

const CHECKS: [&str; 3] = [
    r#"{__name__=~"up|pve_up|probe_success|homelab_app_expected|homelab_app_present|homelab_app_running|homelab_app_ready|homelab_app_collector_success|homelab_app_last_run_timestamp_seconds|smartctl_device_smart_status|node_network_up|node_filesystem_device_error"}"#,
    r#"node_systemd_unit_state{state="active",name=~".+[.]service",name!~"user@.+"}"#,
    r#"homeassistant_entity_available{entity=~"sensor[.]system_monitor_disk_(use|free)_.+"}"#,
];
fn captured(inventory: &Value) -> Result<i64, Error> {
    DateTime::parse_from_rfc3339(inventory["capturedAt"].as_str().ok_or_else(failed)?)
        .map(|d| d.timestamp())
        .map_err(|_| failed())
}
#[derive(Serialize)]
struct Observation<'a> {
    kind: &'a str,
    resource: &'a str,
    status: Option<i32>,
}
pub(in crate::ops) struct Checkpoint {
    minute: i32,
    rows: Value,
}
pub(in crate::ops) async fn checkpoint(
    endpoint: &Endpoint,
    inventory: &Value,
) -> Result<Checkpoint, Error> {
    let at = (captured(inventory)? - 30) / 60 * 60;
    let mut pending = FuturesUnordered::new();
    for selector in CHECKS {
        pending.push(async move {
            metrics::instant(
                endpoint,
                &format!("last_over_time({selector}[1m]) keep_metric_names"),
                false,
                Some(at),
            )
            .await
        });
    }
    let mut samples = vec![];
    while let Some(part) = pending.next().await {
        samples.extend(part?);
    }
    let instances: HashMap<_, _> = samples
        .iter()
        .filter(|r| r.metric.get("__name__").is_some_and(|n| n == "up"))
        .map(|r| {
            let instance = r.metric.get("instance").map(String::as_str).unwrap_or("");
            (
                crate::ops::sha256(instance.as_bytes())[..16].to_owned(),
                instance,
            )
        })
        .collect();
    let mut index = Index::new(&samples);
    let mut observations = BTreeMap::new();
    for kind in KINDS {
        for row in inventory[kind.group()].as_array().into_iter().flatten() {
            let resource = row["id"].as_str().ok_or_else(failed)?;
            let mut src = source::build(kind, row)?;
            if let Some(instance) =
                src.exporter.as_ref().and_then(|hash| instances.get(hash))
            {
                src = src.resolve(instance);
            }
            let status = src.measured(|s| index.read(s), at);
            observations
                .entry((kind.key(), resource))
                .and_modify(|previous| *previous = None)
                .or_insert(status);
        }
    }
    let rows = observations
        .into_iter()
        .map(|((kind, resource), status)| Observation {
            kind,
            resource,
            status,
        })
        .collect::<Vec<_>>();
    Ok(Checkpoint {
        minute: (at / 60) as i32,
        rows: serde_json::to_value(rows)?,
    })
}
impl Checkpoint {
    pub(in crate::ops) async fn save(
        self,
        tx: &mut Transaction<'_, Postgres>,
    ) -> Result<(), Error> {
        let day = self.minute / 1440;
        let slot = self.minute % 1440;
        sqlx::query(r#"WITH saved AS (INSERT INTO availability_days(kind,resource,day,first_minute,observed,healthy)
            SELECT kind,resource,$1,$2,set_bit(B'0'::bit(1440),$2,(status IS NOT NULL)::int),
                set_bit(B'0'::bit(1440),$2,CASE WHEN status=1 THEN 1 ELSE 0 END)
            FROM jsonb_to_recordset($3) AS states(kind text,resource text,status integer)
            ON CONFLICT(kind,resource,day) DO UPDATE SET first_minute=least(availability_days.first_minute,excluded.first_minute),
                observed=availability_days.observed | excluded.observed,healthy=availability_days.healthy | (excluded.healthy & ~availability_days.observed)
            WHERE excluded.first_minute < availability_days.first_minute OR(get_bit(availability_days.observed,$2)=0 AND get_bit(excluded.observed,$2)=1)
            RETURNING kind,resource,first_minute)
            INSERT INTO availability_backfill AS cursor(kind,resource,next_day,first_minute)
            SELECT kind,resource,$4,$5 FROM saved WHERE first_minute=$2 ON CONFLICT(kind,resource) DO UPDATE SET first_minute=excluded.first_minute
            WHERE cursor.first_minute IS NULL OR cursor.first_minute>excluded.first_minute"#)
            .bind(day).bind(slot).bind(self.rows).bind(day-365).bind(self.minute).execute(&mut **tx).await?;
        Ok(())
    }
}
#[derive(Serialize)]
pub(in crate::ops) struct Recovered {
    kind: Kind,
    resource: String,
    day: i32,
    next_day: i32,
    first: i32,
    observed: String,
    healthy: String,
}
async fn recover(
    endpoint: &Endpoint,
    inventory: &Value,
    kind: Kind,
    id: String,
    next: Option<i32>,
    today: i64,
) -> Result<Recovered, Error> {
    let row =
        crate::ops::history::find(inventory, kind.group(), &id).ok_or_else(failed)?;
    let src = source::build(kind, row)?;
    let lower = captured(inventory)? / (DAY * 60) - 365;
    let next = next.map(i64::from).unwrap_or(lower).max(lower);
    let retained = raw::retained(
        endpoint,
        &src,
        (next * DAY - 1) * 60,
        (Utc::now().timestamp() / 60 - 1) * 60,
    )
    .await?;
    let day = retained
        .as_ref()
        .map(|r| (r.first / (DAY * 60) as f64).floor() as i64)
        .unwrap_or(today)
        .max(next);
    let mut first = DAY;
    let mut observed = vec![b'0'; DAY as usize];
    let mut healthy = observed.clone();
    if day < today
        && let Some(raw) = retained
    {
        let minute = (raw.first / 60.0).ceil() as i64;
        if (day * DAY..(day + 1) * DAY).contains(&minute) {
            first = minute - day * DAY;
        }
        let after = ((day * DAY).max(minute) - 1) * 60;
        let end = ((day + 1) * DAY - 1) * 60;
        if after < end {
            for (m, s) in raw::points(endpoint, &raw.expression, after, end).await? {
                let slot = m - day * DAY;
                first = first.min(slot);
                observed[slot as usize] = b'1';
                healthy[slot as usize] = s;
            }
        }
    }
    Ok(Recovered {
        kind,
        resource: id,
        day: day as i32,
        next_day: (day + 1).min(today) as i32,
        first: first as i32,
        observed: String::from_utf8(observed).expect("ASCII bits"),
        healthy: String::from_utf8(healthy).expect("ASCII bits"),
    })
}
pub(in crate::ops) async fn backfill(
    pool: &PgPool,
    endpoint: &Endpoint,
    inventory: &Value,
    deadline: Instant,
) -> Result<(Vec<Recovered>, bool), Error> {
    let minute = captured(inventory)? / 60;
    let today = (minute - 10) / DAY;
    let live: Vec<_> = KINDS
        .into_iter()
        .flat_map(|kind| {
            inventory[kind.group()]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(move |row| {
                    Some(json!({"kind":kind,"resource":row["id"].as_str()?}))
                })
        })
        .collect();
    let work:Vec<(String,String,Option<i32>)>=sqlx::query_as(r#"WITH live AS (SELECT DISTINCT kind,resource FROM jsonb_to_recordset($1) AS i(kind text,resource text))
        SELECT live.kind,live.resource,c.next_day FROM live LEFT JOIN availability_backfill c USING(kind,resource)
        WHERE c.next_day IS NULL OR c.next_day<$2 ORDER BY CASE WHEN $3::int%5<>0 THEN coalesce(c.next_day,0) END,md5(live.kind||live.resource||$4) LIMIT 12"#)
        .bind(json!(live)).bind(today as i32).bind(minute as i32).bind(minute.to_string()).fetch_all(pool).await?;
    let mut days = Vec::new();
    let mut failed = false;
    for group in work.chunks(3) {
        let mut reads = FuturesUnordered::new();
        for (kind, id, next) in group {
            let kind = serde_json::from_value(json!(kind))?;
            reads.push(recover(endpoint, inventory, kind, id.clone(), *next, today));
        }
        while !reads.is_empty() {
            match timeout_at(deadline, reads.next()).await {
                Ok(Some(Ok(day))) => days.push(day),
                Ok(Some(Err(_))) => failed = true,
                Err(_) => return Ok((days, true)),
                Ok(None) => break,
            }
        }
    }
    Ok((days, failed))
}
pub(in crate::ops) async fn save_backfill(
    tx: &mut Transaction<'_, Postgres>,
    batch: Vec<Recovered>,
) -> Result<(), Error> {
    if batch.is_empty() {
        return Ok(());
    }
    sqlx::query(r#"WITH batch AS (SELECT * FROM jsonb_to_recordset($1) AS b(kind text,resource text,day int,next_day int,first int,observed text,healthy text)),
        persisted AS (INSERT INTO availability_days(kind,resource,day,first_minute,observed,healthy)
        SELECT kind,resource,day,first,observed::bit(1440),healthy::bit(1440) FROM batch WHERE first<1440
        ON CONFLICT(kind,resource,day) DO UPDATE SET first_minute=least(availability_days.first_minute,excluded.first_minute),
        healthy=availability_days.healthy | (excluded.healthy & ~availability_days.observed),observed=availability_days.observed | excluded.observed)
        INSERT INTO availability_backfill AS cursor(kind,resource,next_day,first_minute)
        SELECT kind,resource,next_day,CASE WHEN first<1440 THEN day*1440+first END FROM batch
        ON CONFLICT(kind,resource) DO UPDATE SET next_day=greatest(cursor.next_day,excluded.next_day),first_minute=least(cursor.first_minute,excluded.first_minute)"#)
        .bind(serde_json::to_value(batch)?).execute(&mut **tx).await?;
    Ok(())
}
