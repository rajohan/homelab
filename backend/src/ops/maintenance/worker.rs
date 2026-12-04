use super::{
    evidence::Observation,
    recipe::{self, Kind},
};
use crate::{
    Error,
    ops::{
        empty, host,
        registry::Definition,
        runtime::{Registry, claims::Claim},
        updates::config::{self, Driver, Target},
    },
};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use std::time::Duration;

pub(in crate::ops) fn register(registry: &mut Registry) -> Result<(), Error> {
    let connections = config::load()?.targets;
    for recipe in recipe::load(&connections)? {
        let target = connections
            .iter()
            .find(|c| c.id == recipe.connection)
            .ok_or_else(|| Error::bad("Missing maintenance host."))?;
        let mut keys = vec![format!("snapshot:maintenance:{}", recipe.id)];
        keys.extend(target.resource_keys());
        Definition {
            key: format!("maintenance.inspect.{}", recipe.id),
            label: format!("Check restart status: {}", recipe.label),
            description:
                "Read restart requirements and service state without changing the host."
                    .into(),
            resource_class: "network".into(),
            capability: "updates:refresh".into(),
            resource_keys: keys,
            timeout_ms: 45_000,
            attempt_limit: 1,
            retry_safe: true,
            interval_seconds: Some(60),
            admission: None,
        }
        .register(registry)?;
        let mut keys = target.resource_keys();
        for peer in connections.iter().filter(|c| {
            recipe
                .lock_connections
                .as_ref()
                .is_some_and(|list| list.contains(&c.id))
        }) {
            for k in peer.resource_keys() {
                if !keys.contains(&k) {
                    keys.push(k);
                }
            }
        }
        for reported in [false, true] {
            let enabled = if reported {
                recipe.kind == Kind::Host
                    && recipe.restart_reported_services == Some(true)
            } else {
                recipe.worker_independent
            };
            if !enabled {
                continue;
            }
            let (kind, label) = if reported {
                (
                    "reported",
                    format!("Restart a reported service on {}", recipe.label),
                )
            } else {
                ("restart", format!("Restart {}", recipe.label))
            };
            Definition {
                key: format!("maintenance.{kind}.{}", recipe.id),
                label,
                description: recipe.impact.clone(),
                resource_class: "interactive".into(),
                capability: "maintenance:restart".into(),
                resource_keys: keys.clone(),
                timeout_ms: if recipe.kind == Kind::Host {
                    600_000
                } else {
                    360_000
                },
                attempt_limit: 1,
                retry_safe: false,
                interval_seconds: None,
                admission: Some("integration".into()),
            }
            .register(registry)?;
        }
    }
    Ok(())
}

pub(super) async fn observe(
    connection: &Target,
    unit: Option<&str>,
    full: bool,
    include_fleet: bool,
    call: &impl AsyncFn(&Target, &str, &Value, Duration) -> Result<Value, Error>,
) -> Result<Observation, Error> {
    let (verb, request) = match &connection.driver {
        Driver::HomeAssistant { vmid, guest, .. } => (
            "ha-maintenance-inspect",
            json!({"guest":{"vmid":vmid,"guest":guest},"unit":unit}),
        ),
        _ => (
            "maintenance-inspect",
            json!({"unit":unit,"full":full,"includeFleet":include_fleet}),
        ),
    };
    let data = call(connection, verb, &request, Duration::from_secs(40)).await?;
    Observation::parse(&data)
        .ok_or_else(|| Error::precondition("Invalid maintenance observation."))
}

pub(super) async fn save(
    tx: &mut Transaction<'_, Postgres>,
    id: &str,
    configuration: &str,
    observation: Option<&Observation>,
    is_host: bool,
) -> Result<(), Error> {
    let measured = matches!(
        observation
            .and_then(|o| o.fleet.as_ref())
            .map(|f| f.evidence),
        Some(super::evidence::Evidence::Measured)
    );
    sqlx::query("INSERT INTO operation_snapshots AS prior(key,value,captured_at) VALUES($1,$2,clock_timestamp())
         ON CONFLICT(key) DO UPDATE SET captured_at=excluded.captured_at,value=excluded.value||
           CASE WHEN $3 AND prior.value->>'configuration'=excluded.value->>'configuration'
                AND (excluded.value#>>'{observation,bootId}' IS NULL OR excluded.value#>>'{observation,bootId}'=
                     coalesce(prior.value#>>'{observation,bootId}',prior.value#>>'{lastMeasured,observation,bootId}'))
                THEN jsonb_build_object('lastMeasured',CASE WHEN prior.value#>>'{observation,fleet,evidence}'='measured'
                         THEN jsonb_build_object('observation',prior.value->'observation','capturedAt',prior.captured_at)
                         ELSE prior.value->'lastMeasured' END)
                ELSE '{}'::jsonb END")
        .bind(format!("maintenance:{id}")).bind(json!({"configuration":configuration,"observation":observation})).bind(is_host&&!measured)
        .execute(&mut **tx).await?;
    Ok(())
}

pub(in crate::ops) async fn inspect(
    pool: &PgPool,
    claim: &Claim,
    id: &str,
) -> Result<(), Error> {
    empty(&claim.payload)?;
    let connections = config::load()?.targets;
    let recipes = recipe::load(&connections)?;
    let recipe = recipes
        .iter()
        .find(|r| r.id == id)
        .ok_or_else(|| Error::missing("Maintenance target no longer exists."))?;
    let connection = connections
        .iter()
        .find(|c| c.id == recipe.connection)
        .ok_or_else(|| Error::missing("Maintenance host no longer exists."))?;
    let is_host = recipe.kind == Kind::Host;
    let address = connection.address();
    let shared_report = recipes.iter().filter(|r| r.kind == Kind::Host).any(|r| {
        connections
            .iter()
            .any(|c| c.id == r.connection && c.address() == address)
    });
    claim
        .progress(
            pool,
            "Checking the configured service and restart requirements.",
        )
        .await?;
    let result = observe(
        connection,
        recipe.service.as_deref(),
        is_host || !shared_report,
        false,
        &host::call,
    )
    .await;
    let mut tx = claim.transaction(pool).await?;
    save(
        &mut tx,
        id,
        &recipe.revision(&connections, None)?,
        result.as_ref().ok(),
        is_host,
    )
    .await?;
    tx.commit().await?;
    result.map(|_| ())
}
