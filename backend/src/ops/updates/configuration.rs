//! Host configuration: what `homelab-host host-files` reports for each host, and the
//! operator-confirmed actions that bring a host in line with its installed release.
use super::config::{self, Config, Driver, Target};
use crate::{
    Error,
    ops::{
        audit, empty, host, lock_queue,
        maintenance::{self, Restart, RestartPlans},
        registry::{self, Definition},
        responses::updates::{HostConfiguration, HostFiles},
        runtime::{Completion, Registry, claims::Claim},
    },
};
use chrono::{DateTime, Utc};
use futures_util::{StreamExt, stream::FuturesUnordered};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use std::{collections::HashMap, time::Duration};
use uuid::Uuid;

const CATALOGS: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/host_catalog.rs"));
const OWN_ACCESS: &str = "/etc/sudoers.d/homelab-updater-rust";
const INSPECT: &str = "configuration.inspect";
const APPLY: &str = "configuration.apply.";
const UNREACHABLE: &str = "The host did not answer the configuration check.";
const OTHER_HOST: &str =
    "Another host answered the configuration check than the one it was meant for.";
const UNCONFIRMED: &str = "The host took the change but did not answer the check after it. Check its configuration again.";
const PEER: &str = "A host that shares a critical service with this one did not answer its configuration check. Nothing was changed.";
const MOVED: &str = "The host's configuration is no longer what was confirmed. Nothing was changed. Check it again and confirm what it lists now.";
const EXTERNAL: &str = "The dashboard cannot verify the restart of this unit, so it is not restarted from here. Nothing was changed.";
const EXPIRED: &str = "The confirmation expired in the queue. Nothing was changed.";

/// One connection per host: the one its operating system updates use.
fn hosts(targets: &[Target]) -> impl Iterator<Item = &Target> {
    targets.iter().filter(|t| matches!(t.driver, Driver::Apt))
}

pub(in crate::ops) fn register(registry: &mut Registry) -> Result<(), Error> {
    let targets = config::load()?.targets;
    if hosts(&targets).next().is_none() {
        return Ok(());
    }
    Definition {
        key: INSPECT.into(),
        label: "Check host configuration".into(),
        description: "Compare each host's scripts, units and configuration with its installed release without changing the host.".into(),
        resource_class: "network".into(),
        capability: "updates:refresh".into(),
        resource_keys: Vec::new(),
        timeout_ms: 600_000,
        attempt_limit: 1,
        retry_safe: true,
        interval_seconds: Some(3600),
        admission: None,
    }
    .register(registry)?;
    let plans = RestartPlans::load(&targets)?;
    for target in hosts(&targets) {
        // Sharing the peers' keys keeps two such hosts from changing at the same time,
        // and from changing while the other one restarts or installs an update.
        let mut keys = target.resource_keys();
        for peer in plans.peers(target) {
            for key in peer.resource_keys() {
                if !keys.contains(&key) {
                    keys.push(key);
                }
            }
        }
        Definition {
            key: format!("{APPLY}{}", target.source),
            label: format!("Change host configuration: {}", target.source),
            description: "Write the release's files, install an approved guarded file, restart a unit or remove a retired account on this host.".into(),
            resource_class: "interactive".into(),
            capability: "updates:apply".into(),
            resource_keys: keys,
            // Peer checks, the check before the change, the change and the check after it.
            timeout_ms: 1_080_000,
            attempt_limit: 1,
            retry_safe: false,
            interval_seconds: None,
            admission: Some("integration".into()),
        }
        .register(registry)?;
    }
    Ok(())
}

/// What is kept per host. A check that fails keeps the last report beside the error.
#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    report: Option<HostFiles>,
    reported_at: Option<DateTime<Utc>>,
    error: Option<String>,
}

pub(in crate::ops) async fn observe(target: &Target) -> Result<HostFiles, Error> {
    let data =
        host::call(target, "host-files", &Value::Null, Duration::from_secs(45)).await?;
    // A connection that leads to another machine must not show that machine's files
    // under this host's name, or change them.
    if data["host"].as_str() != Some(target.source.as_str()) {
        return Err(Error::precondition(OTHER_HOST));
    }
    let mut report: HostFiles =
        serde_json::from_value(data).map_err(|_| Error::precondition(UNREACHABLE))?;
    // Its earlier copy does not allow these checks, so restoring it would lock the
    // dashboard out of the host.
    report.restorable.retain(|path| path != OWN_ACCESS);
    Ok(report)
}

/// Keeps what a check that began at `since` saw, unless a later check was saved
/// meanwhile: an hourly check must not put back what a change has just replaced.
async fn save(
    tx: &mut Transaction<'_, Postgres>,
    source: &str,
    since: DateTime<Utc>,
    observed: &Result<HostFiles, Error>,
) -> Result<(), Error> {
    let stored = match observed {
        Ok(report) => json!({"report":report,"reportedAt":Utc::now(),"error":null}),
        Err(_) => json!({"report":null,"reportedAt":null,"error":UNREACHABLE}),
    };
    sqlx::query("INSERT INTO operation_snapshots AS prior(key,value,captured_at) VALUES('configuration:'||$1,$2,clock_timestamp())
         ON CONFLICT(key) DO UPDATE SET captured_at=excluded.captured_at,value=CASE WHEN excluded.value->>'error' IS NULL
           THEN excluded.value ELSE prior.value||jsonb_build_object('error',excluded.value->'error') END
         WHERE prior.captured_at<$3")
        .bind(source)
        .bind(stored)
        .bind(since)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Read the selected reports with a single timestamp and database snapshot.
async fn stored<'c, 'a>(
    db: impl sqlx::Executor<'c, Database = Postgres>,
    sources: impl Iterator<Item = &'a str>,
) -> Result<HashMap<String, (Stored, DateTime<Utc>, bool)>, Error> {
    let keys = sources
        .map(|source| format!("configuration:{source}"))
        .collect::<Vec<_>>();
    let rows = sqlx::query_as::<_, (String, Value, DateTime<Utc>, bool)>(
        "SELECT split_part(key,':',2),value,captured_at,captured_at>now()-interval '2 hours'
         FROM operation_snapshots WHERE key=ANY($1)",
    )
    .bind(&keys)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(source, value, at, fresh)| {
            // An unreadable report must not stop the scheduler or authorize a change.
            let kept =
                serde_json::from_value::<Stored>(value).unwrap_or_else(|_| Stored {
                    error: Some(
                        "Check the host again. Its last report is unreadable.".into(),
                    ),
                    ..Stored::default()
                });
            let current = fresh && kept.error.is_none() && kept.report.is_some();
            (source, (kept, at, current))
        })
        .collect())
}

pub(in crate::ops) fn catalog_match(source: &str, report: &HostFiles) -> Option<bool> {
    let digest = report.catalog.as_deref()?;
    CATALOGS
        .iter()
        .find(|(host, _)| *host == source)
        .map(|(_, expected)| *expected == digest)
}

/// Before a new updater operation can run, the installed host tool must know it and
/// the operator must have approved its sudo rule. Inspecting host files already checks
/// both, including immediately after a guarded change.
pub(in crate::ops) async fn updater_setup(
    db: &mut PgConnection,
    source: &str,
) -> Result<Option<&'static str>, Error> {
    let mut reports = stored(db, std::iter::once(source)).await?;
    let Some((kept, _, current)) = reports.remove(source) else {
        return Ok(Some("Check the host configuration first."));
    };
    if kept.error.is_some() {
        return Ok(Some("The host configuration check failed. Try again."));
    }
    let Some(report) = kept.report.filter(|_| current) else {
        return Ok(Some("Refresh the host configuration."));
    };
    if catalog_match(source, &report) != Some(true) {
        return Ok(Some(
            "Update the host tool and check the configuration again.",
        ));
    }
    if report
        .guarded
        .iter()
        .chain(&report.missing)
        .any(|path| path == OWN_ACCESS)
    {
        return Ok(Some("Review and apply the updater's sudo rule."));
    }
    Ok(None)
}

pub(super) fn drift(source: &str, value: Value) -> Option<bool> {
    let r: HostFiles = serde_json::from_value(value).ok()?;
    Some(has_drift(source, &r))
}

pub(in crate::ops) fn has_drift(source: &str, r: &HostFiles) -> bool {
    catalog_match(source, r) == Some(false)
        || r.apply_pending == Some(true)
        || !r.changed.is_empty()
        || !r.removed.is_empty()
        || !r.guarded.is_empty()
        || !r.missing.is_empty()
        || !r.not_enabled.is_empty()
        || !r.retired_accounts.is_empty()
}

pub(super) async fn read(pool: &PgPool, conf: &Config) -> Result<Value, Error> {
    let plans = RestartPlans::load(&conf.targets)?;
    let mut reports =
        stored(pool, hosts(&conf.targets).map(|t| t.source.as_str())).await?;
    let mut rows = Vec::new();
    for target in hosts(&conf.targets) {
        let (kept, checked_at, current) = match reports.remove(&target.source) {
            Some((kept, at, current)) => (kept, Some(at), current),
            None => (Stored::default(), None, false),
        };
        let mut proxmox_restarts = Vec::new();
        for unit in kept.report.iter().flat_map(|r| &r.restart_required) {
            if matches!(plans.restart(target, unit), Some(Restart::Proxmox)) {
                proxmox_restarts.push(unit.clone());
            }
        }
        rows.push(HostConfiguration {
            desired_version: env!("CARGO_PKG_VERSION"),
            catalog_match: kept
                .report
                .as_ref()
                .and_then(|r| catalog_match(&target.source, r)),
            label: conf
                .sources
                .iter()
                .find(|s| s.id == target.source)
                .map_or_else(|| target.source.clone(), |s| s.label.clone()),
            source: target.source.clone(),
            checked_at,
            current,
            reported_at: kept.reported_at,
            error: kept.error,
            report: kept.report,
            critical: !plans.peers(target).is_empty(),
            proxmox_restarts,
        });
    }
    Ok(json!(rows))
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Action {
    Apply,
    ApplyGuarded,
    Restore,
    Restart,
    RetireAccount,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Request {
    target: String,
    checked_at: DateTime<Utc>,
    action: Action,
    item: Option<String>,
    request_id: Uuid,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Change {
    action: Action,
    checked_at: DateTime<Utc>,
    catalog: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    item: Option<String>,
    /// For `apply`, which writes whatever differs: what the operator saw would change.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    reviewed: Vec<String>,
}

/// Everything an `apply` would do according to this report.
fn pending(report: &HostFiles) -> Vec<String> {
    let mut all = [
        ("write", &report.changed),
        ("remove", &report.removed),
        ("enable", &report.not_enabled),
    ]
    .into_iter()
    .flat_map(|(verb, items)| items.iter().map(move |item| format!("{verb}:{item}")))
    .collect::<Vec<_>>();
    all.sort();
    all
}

/// Whether the report lists what the action would change.
fn permits(report: &HostFiles, action: Action, item: Option<&str>) -> bool {
    let listed =
        |list: &[String]| item.is_some_and(|item| list.iter().any(|i| i == item));
    match action {
        Action::Apply => {
            item.is_none()
                && report.apply_pending.is_some()
                && !pending(report).is_empty()
        }
        Action::ApplyGuarded => listed(&report.guarded),
        Action::Restore => listed(&report.restorable),
        Action::Restart => listed(&report.restart_required),
        Action::RetireAccount => listed(&report.retired_accounts),
    }
}

/// The restart plan of the unit a change restarts, if it has one. A unit whose plan has
/// neither the worker nor Proxmox restart it stays listed, and is restarted outside the
/// dashboard.
fn plan(
    plans: &RestartPlans<'_>,
    host: &Target,
    action: Action,
    item: Option<&str>,
) -> Option<(String, Restart)> {
    match (action, item) {
        (Action::Restart, Some(unit)) => plans
            .restart(host, unit)
            .map(|plan| (unit.to_owned(), plan)),
        _ => None,
    }
}

fn recheck() -> Error {
    Error::precondition(
        "Check this host's configuration again before changing it: the last report is missing, failed or older than two hours.",
    )
}

/// Queue one confirmed change. Only what the host's last report lists can be requested.
pub(super) async fn request(
    pool: &PgPool,
    conf: &Config,
    actor: &str,
    input: Value,
) -> Result<Value, Error> {
    if crate::is_external()
        || !actor.starts_with("human:")
        || !crate::has_grant("updates:apply")
        || !crate::has_grant("jobs:run")
    {
        return Err(Error::forbidden(
            "A recently verified operator must confirm a host configuration change.",
        ));
    }
    let p: Request = serde_json::from_value(input)?;
    let target = hosts(&conf.targets)
        .find(|t| t.source == p.target)
        .ok_or_else(|| Error::missing("This host is not configured."))?;
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    let (def, raw) =
        registry::definition(&mut tx, &format!("{APPLY}{}", target.source)).await?;
    // The answer to an accepted request can be lost. Sending it again has to return
    // that job, also after the job has changed what the host reports.
    let key = format!("{actor}:configuration:{}", p.request_id);
    if let Some((id, action, payload)) = sqlx::query_as::<_, (Uuid, String, Value)>(
        "SELECT id,action,payload FROM job_runs WHERE idempotency_key=$1",
    )
    .bind(&key)
    .fetch_optional(&mut *tx)
    .await?
    {
        if action != def.key
            || payload["action"] != json!(p.action)
            || payload["item"] != json!(p.item)
            || payload["checked_at"] != json!(p.checked_at)
        {
            return Err(Error::conflict(
                "The request ID was already used for a different job.",
            ));
        }
        return Ok(crate::ops::responses::id(id));
    }
    let plans = RestartPlans::load(&conf.targets)?;
    let peers = plans.peers(target);
    let mut reports = stored(
        &mut *tx,
        std::iter::once(target)
            .chain(peers.iter().copied())
            .map(|t| t.source.as_str()),
    )
    .await?;
    let report = reports
        .remove(&target.source)
        .filter(|(_, at, current)| *current && *at == p.checked_at)
        .and_then(|(kept, _, _)| kept.report)
        .ok_or_else(recheck)?;
    let item = p.item.as_deref().unwrap_or_default();
    let valid = permits(&report, p.action, p.item.as_deref());
    let label = match p.action {
        Action::Apply => format!("Apply configuration on {}", target.source),
        Action::ApplyGuarded => format!("Install {item} on {}", target.source),
        Action::Restore => format!("Restore {item} on {}", target.source),
        Action::Restart => format!("Restart {item} on {}", target.source),
        Action::RetireAccount => {
            format!("Remove account {item} on {}", target.source)
        }
    };
    if !valid {
        return Err(Error::conflict(
            "The host's configuration changed. Check it again and confirm what it lists now.",
        ));
    }
    if let Some((_, Restart::External(reason))) =
        plan(&plans, target, p.action, p.item.as_deref())
    {
        return Err(Error::precondition(&reason));
    }
    for peer in peers {
        if !reports
            .get(&peer.source)
            .is_some_and(|(_, _, current)| *current)
        {
            return Err(Error::precondition(&format!(
                "{} shares a critical service with this host and has no successful configuration check from the last two hours. Check configuration first.",
                peer.source
            )));
        }
    }
    let change = Change {
        action: p.action,
        checked_at: p.checked_at,
        catalog: report.catalog.clone().ok_or_else(recheck)?,
        item: p.item.clone(),
        reviewed: match p.action {
            Action::Apply => pending(&report),
            _ => Vec::new(),
        },
    };
    let id =
        registry::enqueue_integration(&mut tx, &def, &raw, actor, &key, &change, &label)
            .await?;
    audit(&mut tx, actor, "configuration.requested", &id.to_string()).await?;
    tx.commit().await?;
    Ok(crate::ops::responses::id(id))
}

/// Read every host's report. A host that does not answer keeps its last report.
pub(in crate::ops) async fn inspect(pool: &PgPool, claim: &Claim) -> Result<(), Error> {
    empty(&claim.payload)?;
    let targets = config::load()?.targets;
    let total = hosts(&targets).count();
    if total == 0 {
        return claim.summary("No hosts configured.");
    }
    let mut completed = 0;
    claim
        .progress(
            pool,
            &format!("Checking host configuration · 0 of {total}."),
        )
        .await?;
    let mut failed = Vec::new();
    // A few at a time: a host that does not answer takes its whole time allowance.
    async fn check(
        target: &Target,
    ) -> (&Target, DateTime<Utc>, Result<HostFiles, Error>) {
        let since = Utc::now();
        (target, since, observe(target).await)
    }
    let mut waiting = hosts(&targets);
    let mut checks = FuturesUnordered::new();
    for target in waiting.by_ref().take(4) {
        checks.push(check(target));
    }
    let mut outdated = Vec::new();
    while let Some((target, since, observed)) = checks.next().await {
        if let Some(next) = waiting.next() {
            checks.push(check(next));
        }
        if observed.is_err() {
            failed.push(target.source.as_str());
        }
        let mut tx = claim.transaction(pool).await?;
        save(&mut tx, &target.source, since, &observed).await?;
        tx.commit().await?;
        completed += 1;
        let status = if observed.is_ok() {
            "reported"
        } else {
            "check failed"
        };
        claim
            .progress(
                pool,
                &format!(
                    "{completed} of {total} checked · {} {status}.",
                    target.source
                ),
            )
            .await?;
        if let Ok(report) = observed
            && !report.restart_invocations.is_empty()
        {
            outdated.push((target, report.restart_invocations));
        }
    }
    // Once every host has answered: the checks still running would wait meanwhile.
    for (target, units) in outdated {
        claim
            .progress(
                pool,
                &format!("Reviewing restart requirements on {}.", target.source),
            )
            .await?;
        maintenance::batch::outdated(pool, claim, &targets, target, &units).await?;
    }
    failed.sort_unstable();
    let message = if failed.is_empty() {
        format!("Configuration checked · {total} of {total} answered.")
    } else {
        format!(
            "{} of {total} answered. Check failed for {}.",
            total - failed.len(),
            failed.join(", ")
        )
    };
    claim.summary(&message)
}

/// Brings the hourly check forward to now, after Proxmox restarted a unit that a host
/// may list as waiting for a restart.
pub(in crate::ops) async fn soon(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<(), Error> {
    sqlx::query("UPDATE job_schedules SET next_run_at=now() WHERE action=$1 AND enabled AND next_run_at>now()")
        .bind(INSPECT)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

fn changed() -> Error {
    Error::conflict("The host or the confirmed change is no longer configured.")
}

/// Run one confirmed change on its host, then read the host's configuration again.
pub(in crate::ops) async fn apply(
    pool: &PgPool,
    claim: &Claim,
) -> Result<Completion, Error> {
    let change: Change = serde_json::from_value(claim.payload.clone())?;
    let targets = config::load()?.targets;
    let source = claim.action.strip_prefix(APPLY).ok_or_else(changed)?;
    let target = hosts(&targets)
        .find(|t| t.source == source)
        .ok_or_else(changed)?;
    let fresh: bool = sqlx::query_scalar(
        "SELECT created_at+interval '5 minutes'>clock_timestamp() FROM job_runs WHERE id=$1",
    )
    .bind(claim.id)
    .fetch_one(pool)
    .await?;
    if !fresh {
        return Ok(Completion::Refused(EXPIRED));
    }
    // The other host of a critical pair has to answer right now, not an hour ago.
    let plans = RestartPlans::load(&targets)?;
    for peer in plans.peers(target) {
        claim
            .progress(pool, &format!("Checking {} first.", peer.source))
            .await?;
        let since = Utc::now();
        let observed = observe(peer).await;
        let mut tx = claim.transaction(pool).await?;
        save(&mut tx, &peer.source, since, &observed).await?;
        tx.commit().await?;
        if observed.is_err() {
            claim.progress(pool, PEER).await?;
            return Ok(Completion::Refused(PEER));
        }
    }
    // The host may have changed since the confirmation: another release of its tool,
    // or a file someone edited. Only what was confirmed is done.
    let since = Utc::now();
    let observed = observe(target).await;
    let mut tx = claim.transaction(pool).await?;
    save(&mut tx, &target.source, since, &observed).await?;
    tx.commit().await?;
    let current = observed?;
    if current.catalog.as_ref() != Some(&change.catalog)
        || !permits(&current, change.action, change.item.as_deref())
        || (matches!(change.action, Action::Apply)
            && pending(&current) != change.reviewed)
    {
        claim.progress(pool, MOVED).await?;
        return Ok(Completion::Refused(MOVED));
    }
    let planned = plan(&plans, target, change.action, change.item.as_deref());
    if matches!(planned, Some((_, Restart::External(_)))) {
        claim.progress(pool, EXTERNAL).await?;
        return Ok(Completion::Refused(EXTERNAL));
    }
    let waiting = format!("Requesting configuration change on {}", target.source);
    claim.progress(pool, &waiting).await?;
    let mut request = Map::new();
    // The host makes the change only when it is the one named here.
    request.insert("host".into(), json!(target.source));
    request.insert("catalog".into(), json!(change.catalog));
    request.insert("action".into(), json!(change.action));
    if let Some(item) = &change.item {
        request.insert("target".into(), json!(item));
    }
    // A unit with a restart plan is restarted the way that plan says: the host checks
    // what the plan requires first, such as the other DNS server, and the unit's health
    // afterwards. Before that, systemd reads the files the unit waits for.
    if planned.is_some() {
        request.insert("action".into(), json!("reload"));
        request.remove("target");
    } else {
        use crate::calendar::automatic::Interruption;
        let seconds = i64::from(claim.timeout_ms) / 1000;
        match (change.action, change.item.as_deref()) {
            (Action::Restart, Some(unit)) => {
                let impact = Interruption::restart(
                    unit,
                    &target.source,
                    Some(unit),
                    seconds,
                    false,
                );
                claim.maintenance(pool, impact).await?;
            }
            // Applying host files can stop retired units and refresh several services.
            (Action::Apply, _) => {
                let impact = Interruption::host(
                    format!("Apply configuration on {}", target.source),
                    &target.source,
                    seconds,
                );
                claim.maintenance(pool, impact).await?;
            }
            _ => {}
        }
    }
    let mut receipt = claim
        .wait_for_host(
            pool,
            &waiting,
            host::call(
                target,
                "host-files-action",
                &Value::Object(request),
                Duration::from_secs(840),
            ),
        )
        .await;
    // For a unit Proxmox restarts: whether it was asked to, or why not.
    let mut admitted = None;
    if let (Some((unit, plan)), Ok(reloaded)) = (&planned, &receipt)
        && reloaded["refused"].is_null()
    {
        if matches!(plan, Restart::Proxmox) {
            match maintenance::restart::controlled(pool, claim, &plans, target, unit)
                .await
            {
                Ok(refusal) => admitted = Some(refusal),
                Err(e) => receipt = Err(e),
            }
        } else {
            receipt = maintenance::restart::planned(pool, claim, &plans, target, unit)
                .await
                .map(|()| Value::Null);
        }
    }
    let _ = claim
        .progress(
            pool,
            &format!("Checking configuration again on {}.", target.source),
        )
        .await;
    // Whatever the host answered, what it reports now replaces the reviewed report.
    let since = Utc::now();
    let observed = observe(target).await;
    let mut tx = claim.transaction(pool).await?;
    save(&mut tx, &target.source, since, &observed).await?;
    tx.commit().await?;
    let receipt = receipt?;
    if let Some(code) = receipt["refused"].as_str() {
        let message = homelab_versions::update_failure("host-files-action", code)
            .ok_or_else(changed)?;
        claim.progress(pool, message).await?;
        return Ok(Completion::Refused(message));
    }
    if let Some(Some(refusal)) = admitted {
        claim.progress(pool, refusal).await?;
        return Ok(Completion::Refused(refusal));
    }
    let Ok(after) = observed else {
        // Without the check after it, the page would show the old report as current.
        claim.progress(pool, UNCONFIRMED).await?;
        return Err(Error::precondition(UNCONFIRMED));
    };
    if after.catalog.as_ref() != Some(&change.catalog)
        || (matches!(change.action, Action::Apply) && after.apply_pending != Some(false))
        || (admitted.is_none() && permits(&after, change.action, change.item.as_deref()))
    {
        let unresolved = "The follow-up check could not confirm this change. Review the new configuration report before retrying.";
        claim.progress(pool, unresolved).await?;
        return Err(Error::precondition(unresolved));
    }
    claim
        .summary(if admitted.is_some() {
                "Proxmox restarts the unit once running jobs have finished. Worker activity shows the result, and the host is checked again after it."
            } else {
                "The follow-up check confirmed the requested change."
            },
        )?;
    Ok(Completion::Succeeded)
}
