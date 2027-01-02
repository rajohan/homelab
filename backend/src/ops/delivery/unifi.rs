//! Accept explicit starts only. Neither a missing gateway, an available
//! upgrade, a new firmware version nor a CEF datagram can suppress alerts.
use super::{Network, Tx, snapshot};
use crate::{Error, ops::http};
use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    routing::post,
};
use reqwest::header::HeaderValue;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    time::Duration,
};
use subtle::ConstantTimeEq;
use uuid::Uuid;

pub(super) const STATE: &str = "notifications.unifi";

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Config {
    site_id: Uuid,
    devices: BTreeMap<Uuid, Network>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    offset: u32,
    total_count: usize,
    data: Vec<Device>,
}
#[derive(Deserialize)]
struct Device {
    id: Uuid,
    state: String,
}

impl Config {
    pub(super) fn read() -> Option<Result<Self, ()>> {
        let raw = env::var("HOMELAB_UNIFI_UPDATES").unwrap_or_default();
        if raw.is_empty()
            && env::var("HOMELAB_UNIFI_API_KEY")
                .unwrap_or_default()
                .is_empty()
        {
            return None;
        }
        Some(
            serde_json::from_str::<Self>(&raw)
                .map_err(|_| ())
                .and_then(|config| {
                    if !(1..=32).contains(&config.devices.len())
                        || config.devices.values().any(|k| *k == Network::Controller)
                    {
                        return Err(());
                    }
                    Ok(config)
                }),
        )
    }

    async fn poll(&self) -> Result<BTreeMap<Network, Phase>, Error> {
        let key = env::var("HOMELAB_UNIFI_API_KEY").map_err(|_| http::failed())?;
        if !(16..=512).contains(&key.len()) {
            return Err(http::failed());
        }
        let mut header = HeaderValue::from_str(&key).map_err(|_| http::failed())?;
        header.set_sensitive(true);
        let url = format!(
            "https://router.home.rajohan.no/proxy/network/integration/v1/sites/{}/devices?limit=100",
            self.site_id
        );
        let response = http::client()?
            .get(url)
            .header("X-API-Key", header)
            .timeout(Duration::from_secs(3))
            .send()
            .await
            .map_err(|_| http::failed())?;
        let page: Page = http::decode(response, 524_288).await?;
        self.phases(page)
    }

    fn phases(&self, page: Page) -> Result<BTreeMap<Network, Phase>, Error> {
        let mut seen = BTreeSet::new();
        let mut statuses = BTreeMap::new();
        if page.offset != 0
            || page.total_count != page.data.len()
            || page.total_count > 100
        {
            return Err(http::failed());
        }
        for item in page.data {
            if !seen.insert(item.id) {
                return Err(http::failed());
            }
            if let Some(kind) = self.devices.get(&item.id) {
                let phase = match item.state.as_str() {
                    "UPDATING" => Phase::Updating,
                    "ONLINE" => Phase::Online,
                    _ => Phase::Unknown,
                };
                let entry = statuses.entry(*kind).or_insert(Phase::Online);
                *entry = (*entry).max(phase);
            }
        }
        if !self.devices.keys().all(|id| seen.contains(id)) {
            return Err(http::failed());
        }
        Ok(statuses)
    }
}

#[derive(Clone, Copy, Ord, PartialOrd, Eq, PartialEq)]
enum Phase {
    Online,
    Unknown,
    Updating,
}

const PROFILES: [(Network, &str, &str); 4] = [
    (Network::Gateway, "unifi:gateway", "UniFi gateway"),
    (Network::Controller, "unifi:network", "UniFi Network"),
    (Network::Switch, "unifi:switch", "UniFi uplink switch"),
    (Network::AccessPoint, "unifi:ap", "UniFi access point"),
];

pub(super) fn source(key: &str) -> Option<Network> {
    PROFILES
        .iter()
        .find(|(_, id, _)| *id == key)
        .map(|(kind, _, _)| *kind)
}

/// Never extend on retries. Keep the latch across worker restarts,
/// manual deletion of the event, missed polls and a stuck UPDATING report.
async fn record(
    tx: &mut Tx<'_>,
    kind: Network,
    phase: Phase,
    hook: bool,
) -> Result<(), Error> {
    let (_, key, name) = PROFILES
        .iter()
        .copied()
        .find(|(k, _, _)| *k == kind)
        .ok_or_else(http::failed)?;
    let latch = format!("notifications.{key}");
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(&latch)
        .execute(&mut **tx)
        .await?;
    let prev: Value =
        sqlx::query_scalar("SELECT value FROM operation_snapshots WHERE key=$1")
            .bind(&latch)
            .fetch_optional(&mut **tx)
            .await?
            .unwrap_or_default();
    if phase == Phase::Online && prev["updating"] == true {
        snapshot(tx, &latch, json!({"updating":false,"last":prev["last"]})).await?;
    }
    if phase != Phase::Updating || (!hook && prev["updating"] == true) {
        return Ok(());
    }
    let now = chrono::Utc::now().timestamp();
    if prev["last"]
        .as_i64()
        .is_some_and(|at| now.saturating_sub(at) < 2700)
    {
        if !hook {
            snapshot(tx, &latch, json!({"updating":true,"last":prev["last"]})).await?;
        }
        return Ok(());
    }
    let owner = env::var("HOMELAB_MIRA_DASHBOARD_OWNER")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(http::failed)?;
    let id = Uuid::now_v7();
    let seconds = match kind {
        Network::Gateway | Network::Switch => 1500.,
        _ => 600.,
    };
    let scope =
        json!({"targets":[{"host":"unifi","services":{"only":[name]}}],"deferRules":[]});
    sqlx::query("INSERT INTO mira_calendar_events
          (id,owner,title,notes,location,all_day,starts_at,ends_at,created_by,maintenance,maintenance_source)
        SELECT $1,$2,$3,'','',false,at,at+make_interval(secs=>$4),'system',$5,$6
        FROM (SELECT date_trunc('milliseconds',clock_timestamp()) AS at) t")
        .bind(id).bind(&owner).bind(format!("Update {name}")).bind(seconds)
        .bind(scope).bind(key).execute(&mut **tx).await?;
    snapshot(tx, &latch, json!({"updating":!hook,"last":now})).await?;
    crate::event_as(
        tx,
        &owner,
        "system:maintenance",
        "maintenance.created",
        &id.to_string(),
    )
    .await
}

pub(super) async fn observe(
    pool: &PgPool,
    configured: Option<&Result<Config, ()>>,
) -> Result<(), Error> {
    let Some(configured) = configured else {
        return Ok(());
    };
    let mut tx = pool.begin().await?;
    if !sqlx::query_scalar::<_, bool>(
        "SELECT pg_try_advisory_xact_lock(hashtextextended('homelab:unifi:poll',0))",
    )
    .fetch_one(&mut *tx)
    .await?
    {
        return Ok(());
    }
    let result = match configured {
        Ok(cfg) => cfg.poll().await,
        Err(_) => Err(http::failed()),
    };
    let ok = result.is_ok();
    if let Ok(statuses) = result {
        for (kind, phase) in statuses {
            record(&mut tx, kind, phase, false).await?;
        }
    }
    sqlx::query("INSERT INTO operation_snapshots(key,value,captured_at) VALUES($1,$2,clock_timestamp())
        ON CONFLICT(key) DO UPDATE SET value=excluded.value,captured_at=excluded.captured_at
        WHERE operation_snapshots.value IS DISTINCT FROM excluded.value OR operation_snapshots.captured_at<now()-interval '2 minutes'")
        .bind(STATE).bind(json!({"ok":ok})).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

// Some console updates stop Network before its adopted-device API can
// report the transition. These optional, start-only Alarm Manager actions
// have no API key and take no target, duration or matcher from the payload.
pub(crate) fn hooks(pool: PgPool) -> Router {
    let secret = env::var("HOMELAB_UNIFI_UPDATE_SECRET").unwrap_or_default();
    if secret.len() != 64 || !secret.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Router::new();
    }
    Router::new()
        .route("/api/unifi/gateway-update", post(receive))
        .route("/api/unifi/network-update", post(receive))
        .with_state((pool, secret))
}

async fn receive(
    State((pool, key)): State<(PgPool, String)>,
    req: Request,
) -> Result<StatusCode, StatusCode> {
    let mut keys = req.headers().get_all("x-homelab-update-key").iter();
    if req.uri().query().is_some()
        || keys
            .next()
            .is_none_or(|value| !bool::from(value.as_bytes().ct_eq(key.as_bytes())))
        || keys.next().is_some()
    {
        return Err(StatusCode::FORBIDDEN);
    }
    let kind = match req.uri().path() {
        "/api/unifi/gateway-update" => Network::Gateway,
        "/api/unifi/network-update" => Network::Controller,
        _ => return Err(StatusCode::NOT_FOUND),
    };
    let failure = StatusCode::SERVICE_UNAVAILABLE;
    let mut tx = pool.begin().await.map_err(|_| failure)?;
    record(&mut tx, kind, Phase::Updating, true)
        .await
        .map_err(|_| failure)?;
    tx.commit().await.map_err(|_| failure)?;
    Ok(StatusCode::NO_CONTENT)
}
