//! Propagate only changes and periodic repairs. Never put a dashboard
//! connection in the live path between a monitor and Pushover.
use super::{Policy, Tx, setting, snapshot, unifi, windows};
use crate::{
    Error,
    ops::{host, http::hash_identity, updates::config},
};
use chrono::Utc;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use tokio::sync::watch;

async fn apply(
    targets: &[config::Target],
    host: &str,
    policy: &Policy,
    digest: &str,
) -> Option<Value> {
    let target = targets
        .iter()
        .find(|t| config::monitoring_host(t) == host)?;
    let request = json!({"host":host,"issued":Utc::now().timestamp(),"policy":policy});
    if serde_json::to_vec(&request).ok()?.len() > 262_144 {
        return None;
    }
    let result = host::call(
        target,
        "notification-policy",
        &request,
        Duration::from_secs(10),
    )
    .await
    .ok()?;
    (result["host"] == host
        && result["digest"] == digest
        && (host != "monitor" || policy.phone_off == result["silence"].is_string()))
    .then(|| result["silence"].clone())
}

/// An installer can stop the database or the worker itself. Give both
/// delivery hosts a chance to accept the committed window before dispatch.
/// A broken monitor must not block repairs to that monitor.
pub(in crate::ops) async fn before_dispatch(pool: &PgPool) {
    if std::env::var_os("HOMELAB_MIRA_DASHBOARD_OWNER").is_none() {
        return;
    }
    let Ok(config) = config::load() else {
        return;
    };
    if !matches!(
        tokio::time::timeout(Duration::from_secs(4), tick(pool, &config.targets)).await,
        Ok(Ok(()))
    ) {
        tracing::warn!("Could not finish phone policy sync before dispatch");
    }
}

async fn tick(pool: &PgPool, targets: &[config::Target]) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    // Take the snapshot after any earlier sender has released this lock.
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('homelab:phone:delivery',0))",
    )
    .execute(&mut *tx)
    .await?;
    let state = setting(&mut tx).await?;
    let policy = Policy {
        phone_off: !state.enabled,
        windows: windows(&mut tx).await?,
    };
    let digest = hash_identity(&policy)?;
    let mut work = Vec::new();
    for host in ["monitor", "sentinel"] {
        let key = format!("notifications.{host}");
        let due=sqlx::query_scalar::<_,bool>("SELECT NOT EXISTS(
            SELECT FROM operation_snapshots WHERE key=$1 AND value->>'digest'=$2 AND (value->>'version')::int=$3
            AND captured_at BETWEEN statement_timestamp() - CASE WHEN value->'ok'='true' THEN interval '3 minutes'
                ELSE interval '15 seconds' END AND statement_timestamp())")
            .bind(&key).bind(&digest).bind(state.version).fetch_one(&mut *tx).await?;
        if due {
            work.push((host, key));
        }
    }
    let replies = futures_util::future::join_all(
        work.iter()
            .map(|(host, _)| apply(targets, host, &policy, &digest)),
    )
    .await;
    for ((_, key), silence) in work.into_iter().zip(replies) {
        let ok = silence.is_some();
        // Retain a previously confirmed phone-only silence ID if the reply
        // is lost. Silencing the phone must never hide inbox notifications.
        let silence = match silence {
            Some(id) => id,
            None => previous(&mut tx, &key).await?,
        };
        snapshot(
            &mut tx,
            &key,
            json!({"version":state.version,"digest":digest,"ok":ok,"silence":silence}),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn previous(tx: &mut Tx<'_>, key: &str) -> Result<Value, Error> {
    Ok(sqlx::query_scalar::<_, Option<Value>>(
        "SELECT value->'silence' FROM operation_snapshots WHERE key=$1",
    )
    .bind(key)
    .fetch_optional(&mut **tx)
    .await?
    .flatten()
    .unwrap_or_default())
}

pub(in crate::ops) async fn run(
    pool: &PgPool,
    mut shutdown: watch::Receiver<bool>,
    once: bool,
) -> Result<(), Error> {
    if once {
        return Ok(());
    }
    let targets = match config::load() {
        Ok(config) => config.targets,
        Err(_) => {
            tracing::warn!("No valid update targets for phone delivery");
            vec![]
        }
    };
    let network = unifi::Config::read();
    if network.is_none() {
        // Remove only the obsolete health indicator. Preserve the update
        // latches and the expiry of any window already opened.
        if sqlx::query("DELETE FROM operation_snapshots WHERE key=$1")
            .bind(unifi::STATE)
            .execute(pool)
            .await
            .is_err()
        {
            tracing::warn!("Could not clear the UniFi health indication");
        }
    }
    while !*shutdown.borrow() {
        // A broken delivery host must neither stop the worker nor gate observations.
        if let Err(_error) = unifi::observe(pool, network.as_ref()).await {
            tracing::warn!("Could not record UniFi update state");
        }
        if let Err(_error) = tick(pool, &targets).await {
            tracing::warn!("Could not synchronize phone delivery");
        }
        tokio::select! {
            _=tokio::time::sleep(Duration::from_secs(4))=>{},
            _=shutdown.changed()=>break,
        }
    }
    Ok(())
}
