use super::{
    evidence::Observation,
    recipe::{self, Kind, Recipe},
    worker::{PREFIX, observe},
};
use crate::{
    Error,
    ops::{
        host,
        updates::config::{self, Driver, Target},
    },
};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::{BTreeMap, HashSet},
    time::Duration,
};
use tokio::time::{Instant, timeout, timeout_at};

pub(super) fn report_owner<'a>(
    recipes: &'a [Recipe],
    connections: &[Target],
    service: &Target,
) -> Option<&'a Recipe> {
    recipes.iter().rfind(|r| {
        r.kind == Kind::Host
            && connections
                .iter()
                .any(|c| c.id == r.connection && c.same_endpoint(service))
    })
}

// Sharing a restart report does not give the worker permission to inspect
// a service through another account, SSH policy or host tool.
fn candidates(recipes: &[Recipe], connections: &[Target]) -> BTreeMap<String, String> {
    let target = |r: &Recipe| connections.iter().find(|t| t.id == r.connection);
    recipes
        .iter()
        .filter(|r| r.kind == Kind::Service)
        .filter_map(|s| {
            let service = target(s)?;
            let owner = report_owner(recipes, connections, service)?;
            let host = target(owner)?;
            (host.source == service.source
                && host.user == service.user
                && host.sudo == service.sudo
                && host.known_hosts_file == service.known_hosts_file
                && host.identity_file == service.identity_file
                && !matches!(host.driver, Driver::HomeAssistant { .. })
                && !matches!(service.driver, Driver::HomeAssistant { .. }))
            .then(|| (format!("{PREFIX}{}", s.id), format!("{PREFIX}{}", owner.id)))
        })
        .collect()
}

pub(in crate::ops) fn groups() -> Result<Value, Error> {
    let connections = config::load()?.targets;
    let recipes = recipe::load(&connections)?;
    Ok(json!(candidates(&recipes, &connections)))
}

pub(super) async fn members<'a>(
    pool: &PgPool,
    host: &Recipe,
    recipes: &'a [Recipe],
    connections: &[Target],
) -> Result<Vec<&'a Recipe>, Error> {
    let action = format!("{PREFIX}{}", host.id);
    let mut eligible = candidates(recipes, connections);
    eligible.retain(|_, owner| owner == &action);
    if eligible.is_empty() {
        return Ok(Vec::new());
    }
    let active: HashSet<String> = sqlx::query_scalar::<_, String>(concat!(
        "WITH ",
        inspection_groups!(),
        "SELECT action FROM inspection_groups WHERE follows=$2"
    ))
    .bind(json!(eligible))
    .bind(&action)
    .fetch_all(pool)
    .await?
    .into_iter()
    .collect();
    Ok(recipes
        .iter()
        .filter(|s| active.contains(&format!("{PREFIX}{}", s.id)))
        .collect())
}
pub(super) type Readings = BTreeMap<String, Observation>;

/// Preserve successful peers if a unit was missing. Old tools reject the batch
/// field, so keep the read-only single-unit path until those hosts are upgraded.
pub(super) async fn inspect(
    target: &Target,
    members: &[&Recipe],
    deadline: Instant,
) -> Result<(Observation, Readings), Error> {
    let units = members
        .iter()
        .filter_map(|s| s.service.as_deref())
        .collect::<HashSet<_>>();
    let mut readings = Readings::new();
    let request = json!({"unit":null, "full":true, "units":units});
    let expired =
        || Error::precondition("The host restart check exceeded its read budget.");
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(expired());
    }
    let host = match host::call(target, "maintenance-inspect", &request, remaining).await
    {
        Ok(mut data) => {
            let rows = data
                .as_object_mut()
                .and_then(|m| m.remove("units"))
                .unwrap_or_default();
            let host = Observation::parse(&data)
                .ok_or_else(|| Error::precondition("Invalid host observation."))?;
            for name in units {
                if let Some(o) = Observation::parse(&rows[name])
                    && o.boot_id == host.boot_id
                    && o.active.is_some()
                    && o.fleet.is_none()
                {
                    readings.insert(name.to_owned(), o);
                }
            }
            host
        }
        Err(error) => {
            if Instant::now() >= deadline {
                return Err(error);
            }
            let host =
                timeout_at(deadline, observe(target, None, true, false, &host::call))
                    .await
                    .map_err(|_| expired())??;
            // Use a small number of simultaneous, read-only SSH calls on old
            // hosts. A slow unit must not discard the results of its peers.
            let mut remaining = units.into_iter();
            let mut pending = stream::FuturesUnordered::new();
            while Instant::now() < deadline {
                for name in remaining.by_ref().take(3 - pending.len()) {
                    pending.push(async move {
                        let read = observe(target, Some(name), false, false, &host::call);
                        (name, timeout(Duration::from_secs(6), read).await)
                    });
                }
                let Ok(Some((name, result))) = timeout_at(deadline, pending.next()).await
                else {
                    break;
                };
                if let Ok(Ok(o)) = result
                    && o.boot_id == host.boot_id
                    && o.active.is_some()
                    && o.fleet.is_none()
                {
                    readings.insert(name.to_owned(), o);
                }
            }
            host
        }
    };
    Ok((host, readings))
}
