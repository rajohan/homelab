pub(in crate::ops) mod bulk;
mod containers;
use super::{
    config::{self, Config, Driver, Target},
    report, selection,
};
use crate::{
    Error,
    calendar::automatic::Interruption,
    ops::{
        Publication, host,
        maintenance::{RestartPlans, batch},
        publish_notification,
        registry::{self, Definition},
        runtime::{Completion, Registry, claims::Claim},
    },
};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use std::{collections::BTreeSet, time::Duration};

pub(in crate::ops) const INSTALL_TIMEOUT: Duration = Duration::from_secs(1480);

fn sources(t: &Target, c: &Config) -> Result<BTreeSet<String>, Error> {
    if matches!(t.driver, Driver::Docker { .. }) {
        crate::ops::applications::control::update_sources(&t.source, &c.targets)
    } else {
        Ok(BTreeSet::from([t.source.clone()]))
    }
}
/// A release can stop a resolver during activation. Its peer must stay available
/// for single and bulk installations, just as for configuration and restart jobs.
fn scope(t: &Target, c: &Config, plans: &RestartPlans<'_>) -> Result<Vec<String>, Error> {
    let sources = sources(t, c)?;
    Ok(c.targets
        .iter()
        .filter(|other| sources.contains(&other.source))
        .chain(plans.peers(t))
        .flat_map(Target::resource_keys)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect())
}
pub(in crate::ops) fn register(entries: &mut Registry) -> Result<(), Error> {
    let config = config::load()?;
    let plans = RestartPlans::load(&config.targets)?;
    for t in &config.targets {
        let description = if t.latest() {
            "Install the latest release after individual operator confirmation."
        } else if t.restarts_vm() {
            "Install the approved Home Assistant OS version, restart its VM and verify the active boot slot."
        } else {
            "Install an explicitly approved version and verify the result without rebooting the host."
        };
        Definition {
            key: format!("updates.install.{}", t.id),
            label: format!("Update {}", t.label),
            description: description.into(),
            resource_class: "interactive".into(),
            capability: "updates:apply".into(),
            resource_keys: scope(t, &config, &plans)?,
            timeout_ms: 1_500_000,
            attempt_limit: 1,
            retry_safe: false,
            interval_seconds: None,
            admission: Some("integration".into()),
        }
        .register(entries)?;
    }
    bulk::register(entries, &config, &plans)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    target: String,
    item: String,
    revision: String,
    automatic: bool,
    install_latest: Option<bool>,
    policy_version: Option<i32>,
}
fn changed() -> Error {
    Error::conflict("The approved update or its host configuration has changed.")
}
type Tx<'a> = Transaction<'a, Postgres>;

/// Read the confirmation and enqueue the post-install inventory before contacting the host.
/// Its resource keys hold the refresh until the worker releases this host.
async fn prepare(
    claim: &Claim,
    pool: &PgPool,
    t: &Target,
    keys: &[String],
    input: &Input,
) -> Result<Option<Value>, Error> {
    let mut tx = claim.queue_transaction(pool).await?;
    let (active,actor,locks):(bool,String,Vec<String>)=sqlx::query_as("SELECT created_at>=now()-interval '5 minutes',requested_by,resource_keys FROM job_runs WHERE id=$1")
        .bind(claim.id).fetch_one(&mut *tx).await?;
    let single = claim.action.starts_with("updates.install.");
    let needs_human = t.latest() || t.restarts_vm();
    if needs_human && (!single || !actor.starts_with("human:") || input.automatic)
        || input.install_latest != t.latest().then_some(true)
        || single && !active
        || !keys.iter().all(|k| locks.contains(k))
        || input.automatic != (actor == "system:automatic-updates")
    {
        return Err(changed());
    }
    let data = report::read(&mut *tx, &t.source)
        .await?
        .ok_or_else(changed)?;
    let Some(item) = data["items"]
        .as_array()
        .ok_or_else(changed)?
        .iter()
        .find(|i| i["id"] == input.item)
    else {
        return Ok(None);
    };
    let control = selection::control(t, &data, item);
    if matches!(t.driver, Driver::Apt) && single && !report::apt_fresh(&data)
        || input.automatic && selection::waiting_for_planner(&data, item)
        || control["allowed"] != true
        || control["revision"] != input.revision
        || !single && (input.automatic || control["change"] == "major")
    {
        return Err(changed());
    }
    if input.automatic {
        let policy=sqlx::query_as::<_,(bool,bool)>("SELECT enabled,allow_digest FROM update_policies WHERE target=$1 AND version=$2 AND configuration=$3 FOR SHARE")
            .bind(&t.id).bind(input.policy_version.ok_or_else(changed)?).bind(t.revision()).fetch_optional(&mut *tx).await?;
        if !policy.is_some_and(|(enabled, digest)| {
            enabled
                && (matches!(control["change"].as_str(), Some("minor" | "patch"))
                    || (control["change"] == "digest" && t.digest_policy() && digest))
        }) {
            return Err(changed());
        }
    } else if input.policy_version.is_some() {
        return Err(changed());
    }
    let more = matches!(t.driver, Driver::Apt)
        && input.automatic
        && data["items"].as_array().is_some_and(|rows| {
            rows.iter().any(|r| {
                r["kind"] == "os" && r["id"] != input.item && r["status"] == "available"
            })
        });
    let follow_action = if more {
        "updates.apt-continue"
    } else {
        "updates.releases"
    };
    let (mut follow, _) = registry::definition(&mut tx, follow_action).await?;
    for key in locks {
        if !follow.resource_keys.contains(&key) {
            follow.resource_keys.push(key)
        }
    }
    let raw = serde_json::to_string(&follow)?;
    let key = format!("updates-installed:{}:{}", claim.id, t.source);
    if more {
        registry::enqueue_integration(
            &mut tx,
            &follow,
            &raw,
            "system:updates",
            &key,
            &super::automatic::Continuation {
                source: t.source.clone(),
                parent: claim.id,
            },
            &follow.label,
        )
        .await?;
    } else {
        registry::enqueue(
            &mut tx,
            &follow,
            &raw,
            "system:updates",
            &key,
            json!({"source":t.source}),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Some(item.clone()))
}

async fn warning(
    tx: &mut Tx<'_>,
    key: String,
    title: String,
    message: &str,
) -> Result<(), Error> {
    let notice = Publication {
        key,
        title,
        message: message.into(),
        severity: "warning".into(),
        destination: Some("jobs".into()),
    };
    publish_notification(tx, "updates", &notice, None).await?;
    Ok(())
}
pub(in crate::ops) async fn record(
    claim: &Claim,
    pool: &PgPool,
    target: &Target,
    item: &Value,
    receipt: Value,
    sole_endpoint: bool,
) -> Result<usize, Error> {
    let version = receipt["installed"]
        .as_str()
        .filter(|v| {
            item["available"] == *v
                || target.latest()
                    && *v != item["installed"].as_str().unwrap_or("")
                    && v.len() <= 100
                    && v.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
                    && v.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".+_~-".contains(&b))
        })
        .ok_or_else(changed)?;
    let reboot = receipt["rebootRequired"].as_bool();
    let source_reboot = reboot.filter(|_| sole_endpoint);
    let health = match &target.driver {
        Driver::Apt if reboot.is_some() => "not-checked",
        Driver::Docker { .. } if receipt.get("restartChanges").is_some() => {
            return Err(changed());
        }
        Driver::Native { .. } | Driver::Docker { .. } => receipt["health"]
            .as_str()
            .filter(|s| matches!(*s, "passed" | "not-checked" | "preserved-stopped"))
            .ok_or_else(changed)?,
        Driver::HomeAssistant { .. } => receipt["health"]
            .as_str()
            .filter(|s| matches!(*s, "passed" | "preserved-stopped"))
            .ok_or_else(changed)?,
        _ => return Err(changed()),
    };
    let mut tx = claim.queue_transaction(pool).await?;
    let observed: DateTime<Utc> = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&mut *tx)
        .await?;
    let source = &target.source;
    if matches!(target.driver, Driver::Docker { .. }) {
        containers::record(&mut tx, claim, target, item, &receipt, observed).await?;
    } else {
        for key in [
            format!("updates:{source}"),
            format!("updates.resolved:{source}"),
        ] {
            let Some(mut data) = sqlx::query_scalar::<_, Value>(
                "SELECT value FROM operation_snapshots WHERE key=$1 FOR UPDATE",
            )
            .bind(&key)
            .fetch_optional(&mut *tx)
            .await?
            else {
                continue;
            };
            let Some(row) = data["items"].as_array_mut().and_then(|items| {
                items.iter_mut().find(|r| {
                    r["id"] == item["id"] && r["installed"] == item["installed"]
                })
            }) else {
                continue;
            };
            row["installed"] = version.into();
            if row["available"] == item["available"] || row["available"].is_null() {
                row["available"] = version.into();
                row["status"] = "current".into();
            }
            data["rebootRequired"] = json!(source_reboot);
            data["rebootObservedAt"] =
                observed.to_rfc3339_opts(SecondsFormat::Millis, true).into();
            sqlx::query("UPDATE operation_snapshots SET value=$2,captured_at=greatest(captured_at,$3) WHERE key=$1").bind(key).bind(data).bind(observed).execute(&mut *tx).await?;
        }
    }
    let mut warnings = Vec::new();
    let mut count = 0;
    match receipt.get("restartChanges") {
        Some(Value::Null) => {
            let message = "The update was installed, but its service restart requirements could not be measured. Check Restarts for this host.";
            warnings.push(message);
            warning(
                &mut tx,
                format!(
                    "observation-failed:{}:service-restarts:{}",
                    claim.id,
                    crate::ops::sha256(source.as_bytes())
                ),
                format!("{source}: check service restarts"),
                message,
            )
            .await?;
        }
        Some(value) => {
            count = batch::stage(
                &mut tx,
                claim.id,
                target,
                version,
                serde_json::from_value(value.clone())?,
                observed.timestamp_millis(),
            )
            .await?
        }
        None => (),
    }
    let result = json!([{"label":item["name"],"operation":"update","installed":version,"health":health,"rebootRequired":reboot,"warnings":warnings}]);
    let saved = sqlx::query(
        "UPDATE job_runs SET results=results||$2 WHERE id=$1 AND jsonb_array_length(results)<$3",
    )
    .bind(claim.id)
    .bind(result)
    .bind(crate::ops::jobs::RESULT_LIMIT)
    .execute(&mut *tx)
    .await?;
    if saved.rows_affected() != 1 {
        return Err(Error::precondition(
            "Could not record the installed version. Review the host before retrying.",
        ));
    }
    // A failed observation invalidates the previous answer, even if it was recent.
    report::restart(&mut tx, source, json!(source_reboot), observed).await?;
    if reboot == Some(true)
        && matches!(target.driver, Driver::Apt | Driver::HomeAssistant { .. })
    {
        warning(&mut tx,format!("reboot:{}",claim.id),format!("{}: restart required",target.label),"The update completed. A host restart is required and has not been performed automatically.").await?;
    }
    if matches!(&target.driver, Driver::Native { release, .. } if release == "homelab-host")
    {
        // A new host tool can make more of its host installable, such as the programs
        // it carries into Home Assistant.
        super::automatic::soon(&mut tx).await?;
    }
    tx.commit().await?;
    Ok(count)
}

pub(in crate::ops) async fn install(
    pool: &PgPool,
    claim: &Claim,
) -> Result<Completion, Error> {
    let input: Input = serde_json::from_value(claim.payload.clone())?;
    let config = config::load()?;
    let target = config
        .targets
        .iter()
        .find(|t| {
            t.id == input.target && claim.action == format!("updates.install.{}", t.id)
        })
        .ok_or_else(changed)?;
    apply(
        pool,
        claim,
        target,
        &scope(target, &config, &RestartPlans::load(&config.targets)?)?,
        &input,
        "",
        &config,
    )
    .await
}

// Derive the impact from the verified recipe, never a client-supplied scope.
// Staging a tool or bootloader has no running service to disturb. Package
// scripts, in contrast, can restart services outside the named package.
fn interruption(target: &Target, item: &str) -> Option<Interruption> {
    use config::Recipe;
    let title = format!("Update {}", target.label);
    let host = config::monitoring_host(target);
    let seconds = i64::from(super::install::ENTRY_BUDGET) / 1000;
    let service = match &target.driver {
        Driver::Apt => return Some(Interruption::host(title, host, seconds)),
        Driver::Docker {
            service,
            namespace_dependents,
            ..
        } => {
            let services = std::iter::once(service.as_str())
                .chain(namespace_dependents.iter().flatten().map(String::as_str));
            return Some(Interruption::services(title, host, services, seconds));
        }
        Driver::Native { recipe, .. } => match recipe {
            Recipe::Component { service, .. } | Recipe::Binary { service, .. } => {
                service.as_deref()?
            }
            Recipe::Exporter { service, .. } | Recipe::Package { service, .. } => {
                service.as_str()
            }
            Recipe::Nextcloud { .. } => "nextcloud",
            Recipe::Tool { .. } | Recipe::Bootloader { .. } => return None,
        },
        Driver::HomeAssistant { .. } => {
            if target.restarts_vm() {
                return Some(Interruption::host(title, host, seconds));
            }
            if item.starts_with("ha:card:") || item.starts_with("ha:program:") {
                return None;
            }
            item
        }
    };
    Some(Interruption::services(title, host, [service], seconds))
}

/// Build only the registered host operation. Preview authorization, when
/// applicable, is added separately by the release worker after consent.
pub(in crate::ops) async fn install_request(
    target: &Target,
    id: &str,
    item: &Value,
    automatic: bool,
) -> Result<(&'static str, Value), Error> {
    Ok(match &target.driver {
        Driver::Apt => (
            "apt-install",
            json!({"item":{"name":id.strip_prefix("apt:").ok_or_else(changed)?,"installed":item["installed"],"available":item["available"]},"automatic":automatic}),
        ),
        Driver::Native { release, .. } => (
            "native-install",
            json!({"recipe":target.revision(),"item":id,"installed":item["installed"],"available":item["available"],"release":release,"automatic":automatic,"githubToken":crate::ops::http::github_token().await?}),
        ),
        Driver::Docker { .. } => (
            "docker-install",
            json!({"recipe":target.revision(),"mode":if !automatic{"manual"}else if selection::change(item)=="digest"{"digest"}else{"automatic"},"item":{"id":item["id"],"image":item["image"],"installed":item["installed"],"available":item["available"],"availableImage":item["availableImage"]}}),
        ),
        Driver::HomeAssistant {
            guest,
            vmid,
            tls_server_name,
            ..
        } => (
            "ha-install",
            json!({"guest":{"guest":guest,"vmid":vmid},"item":id,"installed":item["installed"],"available":item["available"],"mode":if target.latest(){"latest"}else if automatic{"automatic"}else{"manual"},"tlsServerName":tls_server_name,"checksum":item["availableChecksum"]}),
        ),
    })
}

async fn apply(
    pool: &PgPool,
    claim: &Claim,
    target: &Target,
    keys: &[String],
    input: &Input,
    prefix: &str,
    config: &Config,
) -> Result<Completion, Error> {
    let Some(item) = prepare(claim, pool, target, keys, input).await? else {
        let message = "The selected item is no longer in the inventory. Refresh Software and review the current update.";
        claim.progress(pool, message).await?;
        return Ok(Completion::Refused(message));
    };
    let name = item["name"].as_str().unwrap_or(&input.item);
    claim
        .progress(
            pool,
            &format!("{prefix}Preparing the approved update for {name}."),
        )
        .await?;
    let (operation, request) =
        install_request(target, &input.item, &item, input.automatic).await?;
    let waiting = format!(
        "{prefix}Waiting for {} to report the update result for {name}",
        target.source
    );
    claim.progress(pool, &waiting).await?;
    if let Some(impact) = interruption(target, &input.item) {
        claim
            .maintenance(pool, impact.covering(INSTALL_TIMEOUT))
            .await?;
    } else if !prefix.is_empty() {
        // An earlier member of this batch may have changed a running service.
        let mut tx = claim.transaction(pool).await?;
        crate::calendar::automatic::Work::Job(claim.id)
            .finish(&mut tx)
            .await?;
        tx.commit().await?;
    }
    let receipt = claim
        .wait_for_host(
            pool,
            &waiting,
            host::call(target, operation, &request, INSTALL_TIMEOUT),
        )
        .await?;
    if let Some(refusal) = receipt.get("refused") {
        if let Some(message) = refusal
            .as_str()
            .and_then(|code| homelab_versions::update_failure(operation, code))
        {
            claim.progress(pool, message).await?;
            if input.automatic && refusal == "apt_dependency_review" {
                return Ok(Completion::ManualReview);
            }
            return Ok(Completion::Refused(message));
        }
        return Err(changed());
    }
    let count = record(
        claim,
        pool,
        target,
        &item,
        receipt,
        target.sole_endpoint_for_source(&config.targets),
    )
    .await?;
    let mut message = String::from("The installed version has been verified.");
    if count > 0 {
        let unit = if count == 1 { "service" } else { "services" };
        message.push_str(&format!(" Restart follow-up recorded for {count} {unit}."));
    }
    if prefix.is_empty() {
        claim.summary(&message)?;
    } else {
        claim.progress(pool, &format!("{prefix}{message}")).await?;
    }
    Ok(Completion::Succeeded)
}
