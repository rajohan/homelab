use super::*;
use crate::ops::runtime::{Registry, claims::Claim};
use futures_util::{StreamExt, stream::FuturesOrdered};
use std::{collections::HashMap, time::Duration};

const DISCOVER: &str = r#"{"key":"applications.discover","label":"Refresh application inventory","description":"Read safe metadata for allowlisted applications without changing their state.","resourceClass":"network","capability":"applications:read","resourceKeys":["applications:inventory"],"timeoutMs":60000,"attemptLimit":3,"retrySafe":true,"intervalSeconds":60}"#;

pub(in crate::ops) fn register(reg: &mut Registry) -> Result<(), Error> {
    if !targets()?.is_empty() {
        let def: registry::Definition = serde_json::from_str(DISCOVER)?;
        reg.insert(def.key.clone(), (def, DISCOVER.into()));
        for op in [
            control::Operation::Start,
            control::Operation::Stop,
            control::Operation::Restart,
        ] {
            reg.insert(op.key(), control::definition(op, &[])?);
        }
    }
    Ok(())
}
pub(in crate::ops) async fn discover(pool: &PgPool, claim: &Claim) -> Result<(), Error> {
    empty(&claim.payload)?;
    claim
        .progress(
            pool,
            "Reading application inventory from the configured hosts.",
        )
        .await?;
    refresh(pool, claim).await
}
async fn refresh(pool: &PgPool, claim: &Claim) -> Result<(), Error> {
    let targets = targets()?;
    let (previous, _) = snapshot(&mut *pool.acquire().await?, &targets).await?;
    let mut previous: HashMap<_, _> = previous
        .into_iter()
        .flat_map(|i| i.hosts)
        .map(|h| (h.id.clone(), h))
        .collect();
    let mut results = FuturesOrdered::new();
    for t in &targets {
        results.push_back(async move {
            let result = tokio::time::timeout(Duration::from_secs(20), async {
                docker::Docker::new(t)?.inventory().await
            })
            .await;
            (t, result)
        });
    }
    let mut inventory = Inventory {
        captured_at: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        hosts: vec![],
    };
    while let Some((target, result)) = results.next().await {
        let (available, applications) = match result {
            Ok(Ok(apps)) => (true, apps),
            _ => (
                false,
                previous
                    .remove(&target.id)
                    .map(|h| h.applications)
                    .unwrap_or_default(),
            ),
        };
        inventory.hosts.push(Host {
            id: target.id.clone(),
            label: target.label.clone(),
            available,
            applications,
        });
    }
    bound(&mut inventory)?;
    let mut tx = claim.transaction(pool).await?;
    let (prior, _) = snapshot(&mut tx, &targets).await?;
    let quiet = delivery::quiet_hosts(&mut tx).await?;
    let mut pending =
        delivery::Pending::load(&mut tx, "notifications.pending.applications").await?;
    for h in &inventory.hosts {
        let before = prior
            .as_ref()
            .and_then(|i| i.hosts.iter().find(|r| r.id == h.id));
        let was_up = before.is_none_or(|r| r.available);
        let publish = if h.available {
            pending.resolved(&h.id) && !was_up
        } else {
            pending.announce(&h.id, was_up, quiet.contains(&h.id))
        };
        if !publish {
            continue;
        }
        let (status, title, message, severity) = if h.available {
            (
                "up",
                "available",
                "The worker can read this host again. Application controls are available.",
                "success",
            )
        } else {
            (
                "down",
                "unavailable",
                "The worker could not refresh this host. Application actions are disabled until it recovers.",
                "warning",
            )
        };
        publish_notification(
            &mut tx,
            "applications",
            &Publication {
                key: format!("{}:{status}:{}", h.id, inventory.captured_at),
                title: format!("{}: applications {title}", h.label),
                message: message.into(),
                severity: severity.into(),
                destination: Some("applications".into()),
            },
            None,
        )
        .await?;
    }
    pending.save(&mut tx).await?;
    sqlx::query("INSERT INTO operation_snapshots(key,value,captured_at) VALUES('applications.inventory',$1,statement_timestamp())
         ON CONFLICT(key) DO UPDATE SET value=EXCLUDED.value,captured_at=EXCLUDED.captured_at").bind(json!(inventory)).execute(&mut *tx).await?;
    crate::events::append(
        &mut tx,
        "system:operations",
        "applications.observed",
        "applications.inventory",
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

pub(in crate::ops) async fn lifecycle(pool: &PgPool, claim: &Claim) -> Result<(), Error> {
    let intent = control::Intent::read(claim.payload.clone())?;
    let targets = targets()?;
    let target = targets
        .iter()
        .find(|t| t.id == intent.host)
        .ok_or_else(config_error)?;
    if intent.operation.key() != claim.action {
        return Err(config_error());
    }
    let locks = control::host_keys(target, &targets)?;
    let mut tx = claim.transaction(pool).await?;
    let eligible:bool=sqlx::query_scalar("SELECT created_at>=now()-interval '2 minutes' AND resource_keys @> $2::text[] FROM job_runs WHERE id=$1").bind(claim.id).bind(locks).fetch_one(&mut *tx).await?;
    if !eligible {
        return Err(Error::precondition(
            "Application authorization expired or the target changed.",
        ));
    }
    tx.commit().await?;
    let result =
        actions::perform(pool, claim, &docker::Docker::new(target)?, &intent).await;
    // The action's own outcome is the job's outcome. A stale inventory is corrected by the next
    // collection, so it must not turn a completed action into a failure.
    if let Err(error) = refresh(pool, claim).await {
        tracing::warn!(error = %error.1, "Application inventory refresh failed after the job");
    }
    result
}
