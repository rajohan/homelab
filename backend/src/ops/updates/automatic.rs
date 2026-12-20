mod attempts;
use self::attempts::Keys;
use super::{
    checker,
    config::{self, Driver, Target},
    install::{Active, active},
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

fn reason(
    policy: Option<&policies::Policy>,
    control: &Value,
    item: &Value,
    data: &Value,
) -> Option<&'static str> {
    if control["allowed"] != true {
        return Some("Installation unavailable.");
    }
    let Some(p) = policy else {
        return Some("Manual installation only.");
    };
    if p.configuration_changed {
        return Some("Review the changed configuration to enable automatic updates.");
    }
    if !p.enabled {
        return Some("Automatic updates are off for this target.");
    }
    if selection::waiting_for_planner(data, item) {
        return Some(if data["aptObservedAt"].is_null() {
            "Waiting for a fresh APT check."
        } else {
            "Update the Homelab host tool to check Samba dependencies automatically."
        });
    }
    match control["change"].as_str() {
        Some("minor" | "patch") => None,
        Some("digest") if p.allow_digest == Some(true) => None,
        Some("digest") => Some("No version labels. “Allow unversioned images” is off."),
        Some("major") => Some("Major upgrades require manual approval."),
        _ if item["kind"] == "container" => {
            Some("Image versions cannot be compared safely. Manual review required.")
        }
        _ => Some("Versions cannot be compared safely. Manual review required."),
    }
}

fn is_tool(t: &Target) -> bool {
    matches!(&t.driver, Driver::Native { release, .. } if release == "homelab-host")
}

fn host_tools<'a>(targets: &'a [Target], source: &str) -> Vec<&'a Target> {
    // Home Assistant is reached through the host tool of the host it runs on, which
    // is another source's: its updates wait for that tool as a host's own do.
    let through = targets
        .iter()
        .filter(|t| {
            t.source == source && matches!(t.driver, Driver::HomeAssistant { .. })
        })
        .map(|t| &t.host)
        .collect::<Vec<_>>();
    targets
        .iter()
        .filter(|t| is_tool(t) && (t.source == source || through.contains(&&t.host)))
        .collect()
}

fn busy(runs: &Active, t: &Target, tools: &[&Target]) -> bool {
    runs.targets.contains(&t.id)
        || tools.iter().any(|tool| runs.targets.contains(&tool.id))
        || matches!(t.driver, Driver::HomeAssistant { .. })
            && runs.resources.contains(&format!("updates:{}", t.source))
}

/// Describe the current decision without refreshing a host or reserving an attempt.
pub(super) async fn describe(
    pool: &PgPool,
    targets: &[Target],
    source: &str,
    report: &Value,
    rows: Vec<&Value>,
) -> Result<Vec<Value>, Error> {
    let candidates = rows
        .into_iter()
        .map(|item| {
            let target = selection::owner(targets, source, item);
            let keys = target
                .filter(|_| item["status"] == "available")
                .map(|t| Keys::new(t, item));
            (item, target, keys)
        })
        .collect::<Vec<_>>();
    let samba = candidates
        .iter()
        .find_map(|(row, target, keys)| {
            target.filter(|_| keys.is_some() && homelab_versions::samba_candidate(row))
        })
        .map(|t| Keys::samba(t, report))
        .unwrap_or_default();
    let keys = candidates
        .iter()
        .filter(|(row, _, _)| !homelab_versions::samba_candidate(row))
        .filter_map(|(_, _, k)| k.as_ref())
        .chain(&samba)
        .flat_map(Keys::all)
        .collect::<Vec<_>>();
    let tools = host_tools(targets, source);
    let (settings, history, running, paused) = if keys.is_empty() {
        Default::default()
    } else {
        tokio::try_join!(
            policies::read(pool, targets),
            attempts::read(pool, &keys),
            active(pool, targets),
            async {
                Ok(sqlx::query_scalar::<_,bool>("SELECT NOT enabled FROM job_schedules WHERE action='updates.automatic'")
                    .fetch_optional(pool).await?.unwrap_or(false))
            },
        )?
    };
    let mut items = Vec::with_capacity(candidates.len());
    for (row, target, keys) in candidates {
        let mut item = row.clone();
        let control = target
            .map(|t| selection::control(t, report, row))
            .unwrap_or(Value::Null);
        let mut review = false;
        if row["status"] == "available" {
            let why = if let (Some(t), Some(keys)) = (target, keys) {
                let policy = settings.iter().find(|p| p.target == t.id);
                let next = keys.next(&history, &samba);
                review = next == Err(attempts::DEPENDENCY);
                if let Some(blocked) = control["reason"].as_str() {
                    blocked
                } else if let Err(blocked) = next {
                    blocked
                } else if let Some(blocked) = reason(policy, &control, row, report) {
                    blocked
                } else if paused {
                    "Automatic update checks are paused."
                } else if running.replacing.contains(&t.id) {
                    "Waiting for an update that can recreate this container."
                } else if busy(&running, t, &tools) {
                    "Waiting for another installation on this host."
                } else if matches!(next, Ok((_, true))) {
                    "Stopped before installation. Eligible for a new automatic check."
                } else {
                    "Eligible for automatic updates."
                }
            } else {
                "No single installer matches this package."
            };
            item["automaticReason"] = why.into();
        }
        item["control"] = control;
        item["manualReview"] = review.into();
        items.push(item);
    }
    Ok(items)
}

enum Decision {
    Queued,
    Waiting,
    Skip(&'static str),
}
struct Candidate<'a> {
    target: &'a Target,
    targets: &'a [Target],
    item: &'a Value,
    data: &'a Value,
    revision: &'a str,
    policy: i32,
    tools: &'a [&'a Target],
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
    let keys = Keys::new(t, c.item);
    let samba = if homelab_versions::samba_candidate(c.item) {
        Keys::samba(t, c.data)
    } else {
        vec![]
    };
    let lookup = if samba.is_empty() {
        keys.all().collect::<Vec<_>>()
    } else {
        samba.iter().flat_map(Keys::all).collect()
    };
    let history = attempts::read(&mut **tx, &lookup).await?;
    let key = match keys.next(&history, &samba) {
        Ok((key, _)) => key,
        Err(attempts::WAITING) => return Ok(Decision::Waiting),
        Err(why) => return Ok(Decision::Skip(why)),
    };
    let action = format!("updates.install.{}", t.id);
    // The host tool plans and installs everything on its host, so an update waits while a
    // new tool is being installed there. That tool then reads the versions again, in its
    // own form, and installs the update in a later pass.
    let running = active(&mut **tx, c.targets).await?;
    if running.replacing.contains(&t.id) {
        return Ok(Decision::Waiting);
    }
    // The provider may have finished between the scheduler's read and this
    // transaction. Do not spend an attempt on its consumer's previous ID.
    if c.targets.iter().any(|p| selection::recreates(p, t)) {
        let latest = report::read(&mut **tx, &t.source).await?;
        let current = latest.as_ref().and_then(|data| {
            let item = data["items"]
                .as_array()?
                .iter()
                .find(|i| i["id"] == c.item["id"])?;
            Some(selection::control(t, data, item))
        });
        if current.is_none_or(|control| {
            control["allowed"] != true || control["revision"] != c.revision
        }) {
            return Ok(Decision::Waiting);
        }
    }
    if busy(&running, t, c.tools) {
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
        key,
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
        let tools = host_tools(&config.targets, &source.id);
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
            let target = selection::owner(&config.targets, &source.id, item);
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
                    reason(p, &control, item, &data)
                };
                if let Some(why) = skip {
                    Decision::Skip(why)
                } else {
                    let mut tx = claim.queue_transaction(pool).await?;
                    let result = admit(
                        &mut tx,
                        Candidate {
                            target: t,
                            targets: &config.targets,
                            item,
                            data: &data,
                            revision: control["revision"].as_str().ok_or_else(|| {
                                Error::bad("Missing candidate revision.")
                            })?,
                            policy: p.expect("enabled policy").version,
                            tools: &tools,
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
    claim.summary(&message)
}
