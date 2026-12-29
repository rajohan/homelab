use super::{
    checks,
    evidence::Observation,
    recipe::{self, Kind},
};
use crate::{
    Error,
    ops::{
        empty, host,
        registry::Definition,
        runtime::{Registry, claims::Claim},
        updates::{
            config::{self, Driver, Target},
            report,
        },
    },
};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use std::{
    collections::{BTreeMap, HashSet},
    time::Duration,
};

pub(in crate::ops) const PREFIX: &str = "maintenance.inspect.";
fn inspection(
    key: String,
    label: &str,
    description: &str,
    resource_keys: Vec<String>,
) -> Definition {
    Definition {
        key,
        label: format!("Check restart status: {label}"),
        description: description.into(),
        resource_class: "network".into(),
        capability: "updates:refresh".into(),
        resource_keys,
        timeout_ms: 45_000,
        attempt_limit: 2,
        retry_safe: true,
        interval_seconds: Some(60),
        admission: None,
    }
}

pub(in crate::ops) fn register(registry: &mut Registry) -> Result<(), Error> {
    let connections = config::load()?.targets;
    let mut covered = HashSet::new();
    for recipe in recipe::load(&connections)? {
        let target = connections
            .iter()
            .find(|c| c.id == recipe.connection)
            .ok_or_else(|| Error::bad("Missing maintenance host."))?;
        let mut keys = vec![format!("snapshot:maintenance:{}", recipe.id)];
        keys.extend(target.resource_keys());
        inspection(
            format!("{PREFIX}{}", recipe.id),
            &recipe.label,
            "Read restart requirements and service state without changing the host.",
            keys,
        )
        .register(registry)?;
        if recipe.kind == Kind::Host {
            covered.insert(target.source.as_str());
        }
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
    for target in &connections {
        if covered.insert(target.source.as_str()) {
            inspection(
                format!("updates.restart.{}", target.source),
                &target.source,
                "Read the update source's restart requirement without changing the host.",
                target.resource_keys(),
            )
            .register(registry)?;
        }
    }
    Ok(())
}

pub(in crate::ops) async fn inspect_source(
    pool: &PgPool,
    claim: &Claim,
    source: &str,
) -> Result<(), Error> {
    empty(&claim.payload)?;
    let connections = config::load()?.targets;
    let target = connections
        .iter()
        .find(|c| c.source == source)
        .ok_or_else(|| {
            Error::missing("Update source no longer has a host connection.")
        })?;
    let observed_at = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(pool)
        .await?;
    claim
        .progress(pool, &format!("Checking reboot requirements on {source}."))
        .await?;
    let required = if target.sole_endpoint_for_source(&connections) {
        observe(target, None, false, false, &host::call)
            .await
            .ok()
            .and_then(|o| o.reboot_required)
    } else {
        None
    };
    let mut tx = claim.transaction(pool).await?;
    report::restart(&mut tx, source, json!(required), observed_at).await?;
    tx.commit().await?;
    restart_summary(claim, source, required)
}

fn restart_summary(
    claim: &Claim,
    target: &str,
    required: Option<bool>,
) -> Result<(), Error> {
    let status = restart_status(required);
    claim.summary(&format!("{target} · {status}."))
}

fn restart_status(required: Option<bool>) -> &'static str {
    match required {
        Some(true) => "restart required",
        Some(false) => "no restart required",
        None => "restart requirement unknown",
    }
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
    // Start before configuration and progress writes. Leave five seconds of
    // the job's own deadline to persist the host and any completed readings.
    let deadline = tokio::time::Instant::now()
        + Duration::from_millis(claim.timeout_ms.saturating_sub(5_000).max(0) as u64);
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
    let shared_report = checks::report_owner(&recipes, &connections, connection);
    claim
        .progress(
            pool,
            "Checking the configured service and restart requirements.",
        )
        .await?;
    let observed_at = if is_host {
        Some(
            sqlx::query_scalar("SELECT clock_timestamp()")
                .fetch_one(pool)
                .await?,
        )
    } else {
        None
    };
    let members = if is_host {
        checks::members(pool, recipe, &recipes, &connections).await?
    } else {
        Vec::new()
    };
    let (result, readings) = if members.is_empty() {
        (
            observe(
                connection,
                recipe.service.as_deref(),
                is_host || shared_report.is_none(),
                false,
                &host::call,
            )
            .await,
            BTreeMap::new(),
        )
    } else {
        claim
            .progress(
                pool,
                &format!(
                    "Checking restart requirements for {} and {} services.",
                    recipe.label,
                    members.len()
                ),
            )
            .await?;
        match checks::inspect(connection, &members, deadline).await {
            Ok((host, readings)) => (Ok(host), readings),
            Err(e) => (Err(e), BTreeMap::new()),
        }
    };
    let mut tx = claim.transaction(pool).await?;
    save(
        &mut tx,
        id,
        &recipe.revision(&connections, None)?,
        result.as_ref().ok(),
        is_host,
    )
    .await?;
    if let Some(observed_at) = observed_at {
        let required = if connection.sole_endpoint_for_source(&connections) {
            result
                .as_ref()
                .ok()
                .and_then(|observation| observation.reboot_required)
        } else {
            None
        };
        report::restart(&mut tx, &connection.source, json!(required), observed_at)
            .await?;
    }
    let mut warnings = Vec::new();
    for service in &members {
        let state = service
            .service
            .as_deref()
            .and_then(|unit| readings.get(unit));
        save(
            &mut tx,
            &service.id,
            &service.revision(&connections, None)?,
            state,
            false,
        )
        .await?;
        if state.is_none() {
            warnings.push(json!({"label":service.label,"operation":"restart-check","installed":null,
                "health":"not-checked","rebootRequired":null,"warnings":["The service state could not be verified."]}));
        }
    }
    let required = match (&result, shared_report) {
        (Err(_), _) => None,
        (Ok(observed), _) if is_host => observed.reboot_required,
        (Ok(_), Some(host))
            if !matches!(connection.driver, Driver::HomeAssistant { .. }) =>
        {
            super::plans::shared_requirement(&mut tx, recipe, host, &connections).await?
        }
        (Ok(observed), _) => observed.service_restart_required,
    };
    tx.commit().await?;
    result?;
    if members.is_empty() {
        return restart_summary(claim, &recipe.label, required);
    }
    let status = restart_status(required);
    claim.finish_report(
        &format!(
            "{} · Host: {status}. Checked {} of {} services.",
            recipe.label,
            members.len() - warnings.len(),
            members.len()
        ),
        Some(Value::Array(warnings)),
    )
}
