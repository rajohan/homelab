use super::{
    checker,
    config::{self, Driver, Target},
    policies, report, selection,
};
use crate::{
    Error,
    ops::{
        empty,
        registry::{self, Definition},
        runtime::{Registry, claims::Claim},
    },
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

const CONTINUE: &str = "updates.apt-continue";
/// Further automatic attempts at one Nextcloud version after its update server stopped
/// offering it before installation, each at most once per hourly check.
const OFFER_RETRIES: usize = 24;
pub(in crate::ops) fn register(entries: &mut Registry) -> Result<(), Error> {
    let Some((refresh, _)) = entries.get("updates.releases") else {
        return Ok(());
    };
    if config::load()?.targets.is_empty() {
        return Ok(());
    }
    let mut more = refresh.clone();
    more.key = CONTINUE.into();
    more.label = "Check remaining automatic package updates".into();
    more.description="Refresh one host's package inventory and admit the next eligible update under its original policy.".into();
    more.capability = "updates:configure".into();
    more.admission = Some("integration".into());
    more.interval_seconds = None;
    more.resource_keys.insert(0, "updates:admission".into());
    Definition {
        key: "updates.automatic".into(),
        label: "Schedule automatic updates".into(),
        description:
            "Queue verified updates under each target's automatic update policy.".into(),
        resource_class: "network".into(),
        capability: "updates:configure".into(),
        resource_keys: more.resource_keys.clone(),
        timeout_ms: 60_000 + refresh.timeout_ms,
        attempt_limit: 1,
        retry_safe: true,
        interval_seconds: Some(3600),
        admission: None,
    }
    .register(entries)?;
    more.register(entries)
}

/// Brings the hourly check forward to now. A deployment and a new host tool both change
/// what a host can install, and each target's own policy still decides what is. The
/// scheduler holds a due check until no install is in flight, so a round gets one.
pub(in crate::ops) async fn soon(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<(), Error> {
    sqlx::query("UPDATE job_schedules SET next_run_at=now() WHERE action='updates.automatic' AND enabled AND next_run_at>now()")
        .execute(&mut **tx).await?;
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Continuation {
    pub source: String,
    pub parent: Uuid,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Install<'a> {
    target: &'a str,
    item: &'a str,
    revision: &'a str,
    automatic: bool,
    policy_version: i32,
}

fn reason(policy: Option<&policies::Policy>, control: &Value) -> Option<&'static str> {
    let Some(p) = policy.filter(|p| p.enabled) else {
        return Some("automatic updates off");
    };
    if control["allowed"] != true {
        return Some("installation unavailable");
    }
    match control["change"].as_str() {
        Some("minor" | "patch") => None,
        Some("digest") if p.allow_digest == Some(true) => None,
        Some("digest") => Some("digest-only updates off"),
        Some("major") => Some("major upgrade"),
        _ => Some("versions cannot be safely compared"),
    }
}

enum Decision {
    Queued,
    Waiting,
    Skip(&'static str),
}
struct Candidate<'a> {
    target: &'a Target,
    item: &'a Value,
    revision: &'a str,
    policy: i32,
    /// The install actions of the host tool on the candidate's source.
    tool: &'a [String],
}
async fn admit(
    tx: &mut Transaction<'_, Postgres>,
    c: Candidate<'_>,
    continuing: bool,
) -> Result<Decision, Error> {
    let t = c.target;
    if continuing && sqlx::query_scalar::<_,bool>("SELECT enabled FROM job_schedules WHERE action='updates.automatic' FOR SHARE").fetch_optional(&mut **tx).await?==Some(false){return Ok(Decision::Skip("automatic schedule paused"))}
    let enabled=sqlx::query_scalar::<_,bool>("SELECT enabled FROM update_policies WHERE target=$1 AND version=$2 AND configuration=$3 FOR SHARE").bind(&t.id).bind(c.policy).bind(t.revision()).fetch_optional(&mut **tx).await?;
    if enabled != Some(true) {
        return Ok(Decision::Skip("policy changed"));
    }
    let (mut key, previous) = selection::automatic_keys(t, c.item);
    if matches!(&t.driver, Driver::Native { release, .. } if release == "nextcloud") {
        // Nextcloud's update server can stop offering a version between the inventory
        // and the installation. The host refuses before changing anything and records
        // why, and the version gets a further attempt under a key of its own once the
        // server offers it again; any other outcome is final.
        let keys = std::iter::once(key.clone())
            .chain((1..=OFFER_RETRIES).map(|n| format!("{key}:offered-{n}")))
            .collect::<Vec<_>>();
        let earlier=sqlx::query_as::<_,(String,bool)>("SELECT idempotency_key,state='failed' AND EXISTS(SELECT FROM operation_audit WHERE target=r.id::text AND action='jobs.progress' AND message=$2) FROM job_runs r WHERE idempotency_key=ANY($1)")
            .bind(&keys).bind(super::NEXTCLOUD_NOT_OFFERED).fetch_all(&mut **tx).await?;
        let unused = keys
            .into_iter()
            .find(|k| !earlier.iter().any(|(used, _)| used == k));
        match unused {
            Some(next) if earlier.iter().all(|(_, waited)| *waited) => key = next,
            _ => return Ok(Decision::Skip("already attempted")),
        }
    }
    // A prior attempt is final unless the earlier planner explicitly refused
    // before dpkg. An ambiguous timeout must never authorize another install.
    let consumed=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM job_runs r WHERE idempotency_key=$1 OR
        (idempotency_key=ANY($2) AND NOT ((state='cancelled' AND message IS NOT DISTINCT FROM $3) OR (state='failed' AND EXISTS(
          SELECT FROM operation_audit WHERE target=r.id::text AND action='jobs.progress' AND message=$4)))))")
        .bind(&key).bind(&previous).bind(super::REVIEW).bind(super::APT_REVIEW).fetch_one(&mut **tx).await?;
    if consumed {
        return Ok(Decision::Skip("already attempted"));
    }
    let action = format!("updates.install.{}", t.id);
    // The host tool plans and installs everything on its host, so an update waits while a
    // new tool is being installed there. That tool then reads the versions again, in its
    // own form, and installs the update in a later pass.
    let tool = c.tool;
    let active=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM job_runs WHERE state IN('queued','running') AND (action=$1 OR action=ANY($4) OR ($2 AND (starts_with(action,'updates.install.') OR starts_with(action,'updates.batch.')) AND $3=ANY(resource_keys))))")
        .bind(&action).bind(matches!(t.driver,Driver::HomeAssistant{..})).bind(format!("updates:{}",t.source)).bind(tool).fetch_one(&mut **tx).await?;
    if active {
        return Ok(
            if matches!(t.driver, Driver::Apt | Driver::HomeAssistant { .. }) {
                Decision::Waiting
            } else {
                Decision::Skip("another installation is queued or running")
            },
        );
    }
    let (def, raw) = match registry::definition(tx, &action).await {
        Ok(v) => v,
        Err(e) if e.0 == axum::http::StatusCode::NOT_FOUND => {
            return Ok(Decision::Skip("no configured installer"));
        }
        Err(e) => return Err(e),
    };
    let payload = Install {
        target: &t.id,
        item: c.item["id"]
            .as_str()
            .ok_or_else(|| Error::bad("Missing software identity."))?,
        automatic: true,
        policy_version: c.policy,
        revision: c.revision,
    };
    registry::enqueue_integration(
        tx,
        &def,
        &raw,
        "system:automatic-updates",
        &key,
        &payload,
        &format!("Update {}", c.item["name"].as_str().unwrap_or(&t.label)),
    )
    .await?;
    Ok(Decision::Queued)
}

pub(in crate::ops) async fn run(pool: &PgPool, claim: &Claim) -> Result<(), Error> {
    let config = config::load()?;
    let settings = policies::read(pool, &config.targets).await?;
    let parent = if claim.action == CONTINUE {
        let c: Continuation = serde_json::from_value(claim.payload.clone())?;
        checker::refresh(pool, claim, Some(&c.source), true).await?;
        let parent=sqlx::query_as::<_,(String,i32)>("SELECT payload->>'target',(payload->>'policyVersion')::int FROM job_runs WHERE id=$1 AND NOT cancel_requested AND (state='succeeded' OR (state='cancelled' AND message=$2)) AND requested_by='system:automatic-updates' AND payload->>'automatic'='true' AND action='updates.install.'||(payload->>'target')").bind(c.parent).bind(super::REVIEW).fetch_optional(pool).await?;
        let Some((target, version)) = parent else {
            return Ok(());
        };
        if !config.targets.iter().any(|t| {
            t.id == target && t.source == c.source && matches!(t.driver, Driver::Apt)
        }) {
            return Ok(());
        }
        Some((target, version, c.source))
    } else {
        empty(&claim.payload)?;
        if settings.iter().any(|s| s.enabled) {
            checker::refresh(pool, claim, None, false).await?;
        }
        None
    };
    let (mut queued, mut waiting, mut available) = (0, 0, 0);
    let mut examples = Vec::new();
    let is_tool = |t: &Target| matches!(&t.driver, Driver::Native { release, .. } if release == "homelab-host");
    // A source with a host tool of its own comes first, so that tool's update is queued
    // before a source another host's tool serves is read.
    let mut sources = config.sources.iter().collect::<Vec<_>>();
    sources.sort_by_key(|source| {
        !config
            .targets
            .iter()
            .any(|t| t.source == source.id && is_tool(t))
    });
    for source in sources {
        if parent.as_ref().is_some_and(|(_, _, s)| s != &source.id) {
            continue;
        }
        let Some(data) = report::read(pool, &source.id).await? else {
            continue;
        };
        // Home Assistant is reached through the host tool of the host it runs on, which
        // is another source's: its updates wait for that tool as a host's own do.
        let through = config
            .targets
            .iter()
            .filter(|t| {
                t.source == source.id && matches!(t.driver, Driver::HomeAssistant { .. })
            })
            .map(|t| &t.host)
            .collect::<Vec<_>>();
        let tools = config
            .targets
            .iter()
            .filter(|t| {
                is_tool(t) && (t.source == source.id || through.contains(&&t.host))
            })
            .collect::<Vec<_>>();
        let tool = tools
            .iter()
            .map(|t| format!("updates.install.{}", t.id))
            .collect::<Vec<_>>();
        let mut items = data["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|i| i["status"] == "available")
            .collect::<Vec<_>>();
        // The host tool's own update comes first, so packages it would plan in this pass
        // wait for the new tool.
        items.sort_by_key(|i| !tools.iter().any(|t| selection::owns(t, i)));
        for item in items {
            available += 1;
            let mut matches = config
                .targets
                .iter()
                .filter(|t| t.source == source.id && selection::owns(t, item));
            let target = matches.next().filter(|_| matches.next().is_none());
            let decision = if let Some(t) = target {
                let p = settings.iter().find(|p| p.target == t.id);
                let control = selection::control(t, &data, item);
                let skip = if parent.as_ref().is_some_and(|(id, v, _)| {
                    id != &t.id || p.is_none_or(|p| p.version != *v)
                }) {
                    Some("policy changed")
                } else if matches!(t.driver, Driver::Apt) && !report::apt_fresh(&data) {
                    Some("package observation expired")
                } else if queued >= 50 {
                    Some("queue limit reached")
                } else {
                    reason(p, &control)
                };
                if let Some(why) = skip {
                    Decision::Skip(why)
                } else {
                    let mut tx = claim.queue_transaction(pool).await?;
                    let result = admit(
                        &mut tx,
                        Candidate {
                            target: t,
                            item,
                            revision: control["revision"].as_str().ok_or_else(|| {
                                Error::bad("Missing candidate revision.")
                            })?,
                            policy: p.expect("enabled policy").version,
                            tool: &tool,
                        },
                        parent.is_some(),
                    )
                    .await?;
                    tx.commit().await?;
                    result
                }
            } else {
                Decision::Skip("no configured installer")
            };
            match decision {
                Decision::Queued => queued += 1,
                Decision::Waiting => waiting += 1,
                Decision::Skip(why) if examples.len() < 3 => examples.push(format!(
                    "{}: {why}",
                    item["name"].as_str().unwrap_or("Package")
                )),
                Decision::Skip(_) => (),
            }
        }
    }
    let skipped = available - queued - waiting;
    let mut parts = vec![format!("{available} available"), format!("{queued} queued")];
    if waiting > 0 {
        parts.push(format!("{waiting} waiting for host installation"))
    }
    parts.push(format!("{skipped} skipped"));
    parts.extend(examples);
    let message = parts.join(" · ").chars().take(500).collect::<String>();
    claim.progress(pool, &message).await
}
