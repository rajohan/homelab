//! A manual preview may also cover the registered host tools and the two
//! Home Assistant programs. No connection data is sent to the browser.
mod install;
use super::*;
use crate::ops::{
    maintenance::RestartPlans,
    registry::{self, Definition},
    runtime::{Completion, claims::Claim as Job},
    updates::config::{Driver, Target},
};
use config::Deployment;
use homelab_versions::preview::Archives;
use serde::Serialize;
use std::collections::BTreeSet;

pub(in crate::ops) const JOB: &str = "homelab.preview-tools";
const REPO: &str = "rajohan/homelab";
// Each install can take 1,480s, with separate inventory reads before and after.
// Match the queue limit for a single non-retryable batch.
const MAX_TIMEOUT_MS: i32 = 7 * 86_400_000;
const PER_TOOL_MS: i32 = 1_800_000;

#[derive(Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Pin {
    id: String,
    label: String,
    revision: String,
}

#[derive(Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Package {
    archives: Archives,
    hosts: Vec<Pin>,
    programs: Vec<Pin>,
}

fn changed() -> Error {
    Error::precondition(
        "The verified pre-release archives or configured tools changed. Prepare the release again.",
    )
}

struct Targets<'a> {
    all: &'a [Target],
    hosts: Vec<&'a Target>,
    programs: Vec<&'a Target>,
}

impl<'a> Targets<'a> {
    fn load(cfg: &'a Deployment) -> Result<Self, Error> {
        let mut hosts = Vec::new();
        let mut programs = Vec::new();
        for t in &cfg.connections {
            match &t.driver {
                Driver::Native { item, release, .. } if release == "homelab-host" => {
                    if item != "application:homelab-host" {
                        return Err(changed());
                    }
                    hosts.push(t);
                }
                Driver::HomeAssistant { item, .. }
                    if matches!(
                        item.as_str(),
                        "ha:program:certificate-receive" | "ha:program:core-restart"
                    ) =>
                {
                    programs.push(t)
                }
                _ => (),
            }
        }
        // The guest uses the archive on its hypervisor. Do not silently add
        // an unconfigured host or use another login for that operation.
        if hosts.len() + programs.len() > crate::ops::jobs::RESULT_LIMIT as usize
            || programs.iter().any(|p| {
                !hosts.iter().any(|h| {
                    h.host.eq_ignore_ascii_case(&p.host)
                        && h.port == p.port
                        && h.user == p.user
                        && h.identity_file == p.identity_file
                        && h.known_hosts_file == p.known_hosts_file
                        && h.sudo == p.sudo
                })
            })
        {
            return Err(changed());
        }
        hosts.sort_unstable_by_key(|t| &t.id);
        programs.sort_unstable_by_key(|t| &t.id);
        Ok(Self {
            all: &cfg.connections,
            hosts,
            programs,
        })
    }

    fn package(&self, archives: Archives) -> Package {
        let pins = |targets: &[&Target], hosts: bool| {
            targets
                .iter()
                .map(|t| Pin {
                    id: t.id.clone(),
                    label: if hosts {
                        t.source.clone()
                    } else {
                        t.label.clone()
                    },
                    revision: t.revision(),
                })
                .collect()
        };
        Package {
            archives,
            hosts: pins(&self.hosts, true),
            programs: pins(&self.programs, false),
        }
    }

    fn locks(&self) -> Result<Vec<String>, Error> {
        let plans = RestartPlans::load(self.all)?;
        let mut keys = BTreeSet::from([
            JOB.to_string(),
            "snapshot:updates".into(),
            "updates:admission".into(),
        ]);
        for target in self.hosts.iter().chain(&self.programs) {
            for host in std::iter::once(*target).chain(plans.peers(target)) {
                keys.extend(host.resource_keys());
            }
        }
        Ok(keys.into_iter().collect())
    }
}

/// An incomplete preview gets the same build status and link as missing images.
/// No previous confirmation should remain available after a new check for it.
pub(super) fn missing(cfg: &Deployment, publication: &Value) -> Result<bool, Error> {
    Ok(publication["version"]
        .as_str()
        .is_some_and(published::is_prerelease)
        && publication["hostArchives"].is_null()
        && !Targets::load(cfg)?.hosts.is_empty())
}

/// Stable releases retain their existing policy. A preview with no registered
/// tools is a services-only confirmation.
pub(super) fn prepare(
    cfg: &Deployment,
    publication: &Value,
) -> Result<Option<Value>, Error> {
    let version = publication["version"].as_str().ok_or_else(changed)?;
    if !published::is_prerelease(version) {
        return Ok(None);
    }
    let targets = Targets::load(cfg)?;
    if targets.hosts.is_empty() {
        return Ok(None);
    }
    let archives: Archives = serde_json::from_value(publication["hostArchives"].clone())
        .map_err(|_| changed())?;
    if publication["repository"] != REPO
        || publication["verified"] != true
        || !archives.matches(version)
    {
        return Err(changed());
    }
    Ok(Some(json!(targets.package(archives))))
}

fn decode(plan: &Value) -> Option<Package> {
    let p: Package = serde_json::from_value(plan.get("tools")?.clone()).ok()?;
    (plan["release"]["repository"] == REPO
        && p.archives.matches(plan["release"]["version"].as_str()?)
        && !p.hosts.is_empty()
        && p.hosts.len() + p.programs.len() <= crate::ops::jobs::RESULT_LIMIT as usize
        && p.hosts.iter().chain(&p.programs).all(|t| {
            config::identifier(&t.id)
                && (1..=100).contains(&t.label.encode_utf16().count())
                && evidence::hash(&json!(t.revision), 64)
        }))
    .then_some(p)
}

pub(super) fn summary(plan: &Value) -> Option<Value> {
    let package = decode(plan)?;
    let labels =
        |pins: Vec<Pin>| pins.into_iter().map(|pin| pin.label).collect::<Vec<_>>();
    Some(json!({"hosts":labels(package.hosts),"programs":labels(package.programs)}))
}

fn approved<'a>(
    cfg: &'a Deployment,
    plan: &Value,
) -> Result<(Targets<'a>, Archives), Error> {
    let package = decode(plan).ok_or_else(changed)?;
    let targets = Targets::load(cfg)?;
    if targets.package(package.archives.clone()) != package {
        return Err(changed());
    }
    Ok((targets, package.archives))
}

/// Never reinterpret a prepared service-only release as permission to update tools.
pub(super) fn confirm(cfg: &Deployment, plan: &Value) -> Result<(), Error> {
    if plan.get("tools").is_some() {
        approved(cfg, plan)?;
    } else if plan["release"]["version"]
        .as_str()
        .is_some_and(published::is_prerelease)
        && !Targets::load(cfg)?.hosts.is_empty()
    {
        return Err(changed());
    }
    Ok(())
}

pub(super) fn definition() -> Definition {
    Definition {
        key: JOB.into(),
        label: "Install pre-release tools".into(),
        description: "Install and verify the tools confirmed with a pre-release.".into(),
        resource_class: "interactive".into(),
        capability: "updates:apply".into(),
        resource_keys: vec![JOB.into()],
        timeout_ms: MAX_TIMEOUT_MS,
        attempt_limit: 1,
        retry_safe: false,
        interval_seconds: None,
        admission: Some("integration".into()),
    }
}

fn key(id: Uuid) -> String {
    format!("{JOB}:{id}")
}

pub(super) async fn busy(db: &mut sqlx::PgConnection) -> Result<bool, Error> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT FROM job_runs WHERE action=$1 AND state IN ('queued','running'))")
        .bind(JOB).fetch_one(db).await?)
}

async fn enqueue(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    plan: &Value,
) -> Result<Uuid, Error> {
    let cfg = Deployment::load()?;
    let (targets, archives) = approved(&cfg, plan)?;
    let actor:String=sqlx::query_scalar(
        "SELECT requested_by FROM release_deployments WHERE id=$1 AND plan=$2 AND state='succeeded'
         AND policy_version IS NULL AND finished_at IS NOT NULL AND starts_with(requested_by,'human:')
         AND created_at >= clock_timestamp()-interval '3 hours'"
    ).bind(id).bind(plan).fetch_optional(&mut **tx).await?.ok_or_else(changed)?;
    let mut job = definition();
    job.resource_keys = targets.locks()?;
    let count = targets.hosts.len() + targets.programs.len();
    job.timeout_ms = (PER_TOOL_MS * count as i32).min(MAX_TIMEOUT_MS);
    let raw = serde_json::to_string(&job)?;
    registry::enqueue_integration(
        tx,
        &job,
        &raw,
        &actor,
        &key(id),
        &json!({"deployment":id}),
        &format!("Install pre-release tools {}", archives.version),
    )
    .await
}

/// The service receipt and the single follow-up job commit together. A full
/// queue or changed recipes must not strand verified services in recovery.
pub(super) async fn after_release(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    plan: &Value,
) -> Result<(), Error> {
    use sqlx::Acquire;
    let mut savepoint = tx.begin().await?;
    let (phase, message) = match enqueue(&mut savepoint, id, plan).await {
        Ok(_) => {
            savepoint.commit().await?;
            (
                "tools_pending",
                "Services verified. Follow the pre-release tools job for the remaining checks.",
            )
        }
        Err(e) if e.0.is_client_error() => {
            savepoint.rollback().await?;
            (
                "tools_review",
                "Services verified. The pre-release tools could not be queued. Review the targets and update them manually.",
            )
        }
        Err(e) => return Err(e),
    };
    sqlx::query("UPDATE release_deployments SET phase=$2,message=$3 WHERE id=$1")
        .bind(id)
        .bind(phase)
        .bind(message)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Resolve only the successful manual deployment which created this job.
async fn authorize<'a>(
    pool: &PgPool,
    job: &Job,
    cfg: &'a Deployment,
) -> Result<(Uuid, Targets<'a>, Archives), Error> {
    let id: Uuid = serde_json::from_value(job.payload["deployment"].clone())?;
    let mut tx = job.transaction(pool).await?;
    let (plan,locks):(Value,Vec<String>)=sqlx::query_as(
        "SELECT d.plan,j.resource_keys FROM job_runs j JOIN release_deployments d
         ON d.id=$1 AND d.requested_by=j.requested_by
         WHERE j.id=$2 AND j.action=$3 AND j.idempotency_key=$4 AND j.payload=$5 AND starts_with(j.requested_by,'human:')
         AND j.attempt=1 AND j.attempt_limit=1 AND NOT j.retry_safe
         AND d.policy_version IS NULL AND d.state='succeeded' AND d.phase='tools_pending'
         AND d.created_at >= clock_timestamp()-interval '3 hours'
         AND d.finished_at BETWEEN clock_timestamp()-interval '15 minutes' AND clock_timestamp()
         AND NOT EXISTS(SELECT FROM release_deployments WHERE finished_at IS NULL OR id>d.id)"
    ).bind(id).bind(job.id).bind(JOB).bind(key(id)).bind(json!({"deployment":id}))
        .fetch_optional(&mut *tx).await?.ok_or_else(changed)?;
    let (targets, archives) = approved(cfg, &plan)?;
    if !evidence::plan(&plan)
        || inventory::repository()?.as_deref() != Some(REPO)
        || archives.version != env!("CARGO_PKG_VERSION")
        || targets.locks()? != locks
    {
        return Err(changed());
    }
    tx.commit().await?;
    Ok((id, targets, archives))
}

pub(in crate::ops) async fn run(pool: &PgPool, job: &Job) -> Result<Completion, Error> {
    let cfg = Deployment::load()?;
    let (id, targets, archives) = match authorize(pool, job, &cfg).await {
        Ok(approval) => approval,
        Err(e) if e.0.is_client_error() => {
            return Ok(Completion::Refused(
                "The pre-release confirmation expired or the configured tools changed. Review the targets before installing.",
            ));
        }
        Err(e) => return Err(e),
    };
    let outcome = install::run(pool, job, &targets, &archives).await?;
    let mut tx = job.queue_transaction(pool).await?;
    crate::ops::updates::configuration::soon(&mut tx).await?;
    crate::ops::updates::automatic::soon(&mut tx).await?;
    if matches!(outcome, Completion::Succeeded) {
        // Preserve a verified outcome beyond the job history retention period.
        sqlx::query("UPDATE release_deployments SET phase='tools_verified',message='Services and all confirmed tools verified.',updated_at=now() WHERE id=$1")
            .bind(id).execute(&mut *tx).await?;
        job.summary(&format!(
            "Verified {} Linux hosts and {} Home Assistant programs on {}.",
            targets.hosts.len(),
            targets.programs.len(),
            archives.version
        ))?;
    }
    tx.commit().await?;
    Ok(outcome)
}
