//! Maintenance changes delivery, never observations or the incident timeline.
//! Monitor and Sentinel keep their direct senders and local end times.
mod unifi;
mod worker;
pub(crate) use unifi::hooks as unifi_hooks;
pub(super) use worker::{before_dispatch, run};

use crate::Error;
use chrono::{DateTime, Utc};
use homelab_versions::notifications::{Network, Policy, Services, Window};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction, types::Json};
use std::collections::BTreeSet;

type Tx<'a> = Transaction<'a, Postgres>;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    enabled: bool,
    #[schemars(range(min = 0))]
    version: i32,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Phone {
    enabled: bool,
    version: i32,
    monitor: bool,
    sentinel: bool,
    unifi: Option<bool>,
}

const SETTING: &str = "notifications.phone";

async fn setting(tx: &mut Tx<'_>) -> Result<Change, Error> {
    Ok(sqlx::query_scalar::<_, Json<Change>>(
        "SELECT value FROM operation_snapshots WHERE key=$1",
    )
    .bind(SETTING)
    .fetch_optional(&mut **tx)
    .await?
    .map(|v| v.0)
    .unwrap_or(Change {
        enabled: true,
        version: 0,
    }))
}

async fn snapshot(tx: &mut Tx<'_>, key: &str, value: Value) -> Result<(), Error> {
    sqlx::query("INSERT INTO operation_snapshots(key,value,captured_at) VALUES($1,$2,clock_timestamp())
        ON CONFLICT(key) DO UPDATE SET value=excluded.value,captured_at=excluded.captured_at")
        .bind(key).bind(value).execute(&mut **tx).await?;
    Ok(())
}

pub(super) async fn preference(
    pool: &PgPool,
    actor: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    if op == "ops_notifications_setPhone" {
        let data: Change = serde_json::from_value(input)?;
        // Compare even when two operators race to create the first preference.
        let written=sqlx::query("INSERT INTO operation_snapshots(key,value,captured_at)
            SELECT $1,jsonb_build_object('enabled',$2::boolean,'version',1),clock_timestamp() WHERE $3::int=0
            ON CONFLICT DO NOTHING")
            .bind(SETTING).bind(data.enabled).bind(data.version).execute(&mut *tx).await?;
        if written.rows_affected()==0 && (data.version<=0 ||
            sqlx::query("UPDATE operation_snapshots SET value=jsonb_build_object('enabled',$2::boolean,'version',$3::int+1),
                captured_at=clock_timestamp() WHERE key=$1 AND (value->>'version')::int=$3")
            .bind(SETTING).bind(data.enabled).bind(data.version)
            .execute(&mut *tx).await?.rows_affected()!=1) {
            return Err(Error::conflict("Phone alerts changed. Refresh Settings and try again."));
        }
        crate::events::append(
            &mut tx,
            actor,
            if data.enabled {
                "notifications.phone.enabled"
            } else {
                "notifications.phone.disabled"
            },
            SETTING,
        )
        .await?;
    } else {
        super::empty(&input)?;
    }
    let state = setting(&mut tx).await?;
    let digest = super::http::hash_identity(&Policy {
        phone_off: !state.enabled,
        windows: windows(&mut tx).await?,
    })?;
    let rows=sqlx::query_as::<_,(String, bool)>(
        "SELECT key, (value->'ok'='true'::jsonb AND captured_at BETWEEN statement_timestamp()-interval '6 minutes' AND statement_timestamp()
            AND (key='notifications.unifi' OR ((value->>'version')::int=$1 AND value->>'digest'=$2))) IS TRUE
         FROM operation_snapshots WHERE key IN ('notifications.monitor','notifications.sentinel','notifications.unifi')")
        .bind(state.version).bind(digest).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    let confirmed = |host: &str| rows.iter().find(|(k, _)| k == host).map(|(_, v)| *v);
    Ok(serde_json::to_value(Phone {
        enabled: state.enabled,
        version: state.version,
        monitor: confirmed("notifications.monitor") == Some(true),
        sentinel: confirmed("notifications.sentinel") == Some(true),
        unifi: confirmed("notifications.unifi"),
    })?)
}

async fn windows(tx: &mut Tx<'_>) -> Result<Vec<Window>, Error> {
    let Some(owner) = std::env::var("HOMELAB_MIRA_DASHBOARD_OWNER")
        .ok()
        .filter(|s| !s.trim().is_empty())
    else {
        return Ok(vec![]);
    };
    let rows=sqlx::query_as::<_,(DateTime<Utc>, DateTime<Utc>,Json<crate::calendar::maintenance::Scope>,Option<String>)>(
        "SELECT starts_at,ends_at,maintenance,CASE WHEN created_by='system' THEN maintenance_source END
         FROM mira_calendar_events WHERE owner=$1 AND maintenance IS NOT NULL
         AND starts_at>statement_timestamp()-interval '12 hours' AND starts_at<=statement_timestamp()+interval '1 minute'
         AND ends_at>statement_timestamp() ORDER BY starts_at, id LIMIT 257")
        .bind(owner).fetch_all(&mut **tx).await?;
    let mut windows = vec![];
    for (start, end, scope, source) in rows {
        let network = source.as_deref().and_then(unifi::source);
        windows.push(Window {
            start,
            end,
            targets: scope.0.targets,
            network,
        });
    }
    Ok(windows)
}

/// Persist only currently active, never-announced episodes alongside the
/// collector transaction. A disappearing one must not generate a recovery.
pub(super) struct Pending {
    key: &'static str,
    ids: BTreeSet<String>,
}

impl Pending {
    pub(super) async fn load(tx: &mut Tx<'_>, key: &'static str) -> Result<Self, Error> {
        let ids = sqlx::query_scalar::<_, Json<BTreeSet<String>>>(
            "SELECT value FROM operation_snapshots WHERE key=$1",
        )
        .bind(key)
        .fetch_optional(&mut **tx)
        .await?
        .map(|j| j.0)
        .unwrap_or_default();
        Ok(Self { key, ids })
    }

    pub(super) fn announce(&mut self, id: &str, opened: bool, quiet: bool) -> bool {
        if !opened && !self.ids.contains(id) {
            return false;
        }
        if quiet {
            self.ids.insert(id.to_owned());
            false
        } else {
            self.ids.remove(id);
            true
        }
    }

    pub(super) fn resolved(&mut self, id: &str) -> bool {
        !self.ids.remove(id)
    }

    pub(super) async fn save(self, tx: &mut Tx<'_>) -> Result<(), Error> {
        snapshot(tx, self.key, json!(self.ids)).await
    }
}

pub(super) async fn quiet_hosts(tx: &mut Tx<'_>) -> Result<BTreeSet<String>, Error> {
    let now = Utc::now();
    Ok(windows(tx)
        .await?
        .into_iter()
        .filter(|w| w.active(now) && w.network.is_none())
        .flat_map(|w| w.targets)
        .filter(|t| matches!(t.services, Services::All))
        .map(|t| t.host)
        .collect())
}

/// Compile once per observation, not once per alert.
pub(super) async fn quiet_rules(
    tx: &mut Tx<'_>,
) -> Result<
    Vec<(
        DateTime<Utc>,
        Vec<homelab_versions::notifications::Selector>,
    )>,
    Error,
> {
    let now = Utc::now();
    Ok(windows(tx)
        .await?
        .into_iter()
        .filter(|w| w.active(now))
        .map(|w| (w.start, w.selectors()))
        .collect())
}
