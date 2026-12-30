use super::{
    admission,
    discovered::requires_fresh_ssh,
    evidence::{Active, Bus},
    plans::{self, Entry},
    recipe::{self, Kind},
    worker::{observe, save},
};
use crate::{
    Error,
    ops::{
        inbox::{Publication, publish_notification},
        lock_queue,
        runtime::{Registry, claims::Claim},
        updates::config,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{Acquire, PgPool, Postgres, Transaction};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

#[derive(PartialEq, Eq, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum State {
    Waiting,
    Running,
    Done,
    Skipped,
    Failed,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Step {
    host: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    port: Option<u16>,
    host_label: String,
    unit: String,
    label: String,
    boot_id: Uuid,
    invocation_id: Option<String>,
    state: State,
    checked_after: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    configuration: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    child: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    channel: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    not_started: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resource_keys: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    waiting_since: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    /// The unit runs with unit files of an earlier release, which Linux does not report:
    /// it needs the restart for as long as the same instance runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    outdated: Option<bool>,
    /// Only the receiver instance displaced by a verified Monitor tool install.
    #[serde(skip_serializing_if = "Option::is_none")]
    receiver_version: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Batch {
    id: Uuid,
    actor: String,
    requested: i64,
    phase: String,
    steps: Vec<Step>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    request_hash: Option<String>,
}
type Tx<'a> = Transaction<'a, Postgres>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::ops) struct ServiceChanges {
    boot_id: Uuid,
    services: Vec<AffectedService>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AffectedService {
    unit: String,
    #[serde(deserialize_with = "Option::deserialize")]
    invocation_id: Option<String>,
}

/// Merge receipts while the parent update job still owns its host and queue locks.
pub(in crate::ops) async fn stage(
    tx: &mut Tx<'_>,
    parent: Uuid,
    connection: &config::Target,
    installed: &str,
    changes: ServiceChanges,
    measured: i64,
) -> Result<usize, Error> {
    let count = changes.services.len();
    if count == 0 {
        return Ok(0);
    }
    if count > 1024 {
        return Err(Error::bad("Too many services in the restart observation."));
    }
    let host = connection.address();
    let monitor_tool = connection.id == "monitor-homelab-host"
        && connection.source == "monitor"
        && matches!(&connection.driver, config::Driver::Native {item, release, ..}
            if item == "application:homelab-host" && release == "homelab-host");
    let mut seen = HashSet::new();
    let mut steps = Vec::new();
    for service in changes.services {
        let u = &service.unit;
        if u.is_empty()
            || u.len() > 255
            || u.chars().any(char::is_control)
            || service
                .invocation_id
                .as_ref()
                .is_some_and(|s| !super::evidence::invocation(s))
            || !seen.insert(u.clone())
        {
            return Err(Error::bad("The service restart observation is invalid."));
        }
        steps.push(Step {
            host: host.clone(),
            port: Some(connection.port),
            host_label: connection.id.clone(),
            unit: u.clone(),
            receiver_version: (monitor_tool
                && u == homelab_versions::targets::UNIFI_RECEIVER)
                .then(|| installed.to_owned()),
            label: service.unit,
            boot_id: changes.boot_id,
            invocation_id: service.invocation_id,
            checked_after: measured,
            state: State::Waiting,
            target: None,
            configuration: None,
            child: None,
            channel: None,
            not_started: None,
            resource_keys: None,
            waiting_since: None,
            reason: None,
            outdated: None,
        });
    }
    merge(tx, parent, measured, steps).await?;
    Ok(count)
}

/// Adds steps to the system-owned batch of the job `parent` while that batch waits for
/// it, each in place of an earlier step for the same unit.
async fn merge(
    tx: &mut Tx<'_>,
    parent: Uuid,
    measured: i64,
    steps: Vec<Step>,
) -> Result<(), Error> {
    let key = format!("maintenance.batch:{parent}");
    let existing: Option<Value> = sqlx::query_scalar(
        "SELECT value FROM operation_snapshots WHERE key=$1 FOR UPDATE",
    )
    .bind(&key)
    .fetch_optional(&mut **tx)
    .await?;
    let mut batch: Batch = match existing {
        Some(raw) => serde_json::from_value(raw)?,
        None => Batch {
            id: parent,
            parent: Some(parent),
            actor: "system:updates".into(),
            requested: measured,
            phase: "waiting".into(),
            steps: vec![],
            request_hash: None,
        },
    };
    if batch.id != parent
        || batch.parent != Some(parent)
        || batch.phase != "waiting"
        || batch.actor != "system:updates"
    {
        return Err(Error::conflict(
            "The post-update restart batch has already advanced.",
        ));
    }
    for step in steps {
        if let Some(prior) = batch
            .steps
            .iter_mut()
            .find(|s| s.host == step.host && s.port == step.port && s.unit == step.unit)
        {
            *prior = step;
        } else {
            batch.steps.push(step);
        }
    }
    // Recover the bus first. Reconnecting it often clears all its affected clients.
    batch.steps.sort_by_key(|s| s.unit != "dbus.service");
    sqlx::query("INSERT INTO operation_snapshots(key,value,captured_at) VALUES($1,$2,clock_timestamp()) ON CONFLICT(key) DO UPDATE SET value=excluded.value,captured_at=excluded.captured_at").bind(key).bind(serde_json::to_value(batch)?).execute(&mut **tx).await?;
    Ok(())
}

/// The instances of units that ran with an earlier release's unit files and that a batch
/// tried to restart, newest last. Batch history expires, so they are kept apart from it.
const TRIED: &str = "maintenance.restart.tried";
/// How many such instances [`TRIED`] keeps. Each is one run of a unit, which a restart
/// replaces, so only recent ones can still be waiting.
const KEPT: i64 = 256;

/// Whether a batch has this instance of a unit that runs with an earlier release's unit
/// files to restart, or tried it: only one it skipped before trying leaves it to a later
/// batch.
async fn tried<'c>(
    db: impl sqlx::Executor<'c, Database = Postgres>,
    instance: &str,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT FROM operation_snapshots s CROSS JOIN jsonb_array_elements(s.value->'steps') e
        WHERE starts_with(s.key,'maintenance.batch:') AND e->>'invocationId'=$1 AND e->>'outdated'='true' AND e->>'state'<>'skipped')
        OR EXISTS(SELECT FROM operation_snapshots WHERE key=$2 AND value @> jsonb_build_array($1::text))")
        .bind(instance).bind(TRIED).fetch_one(db).await?)
}

/// Records that a batch tried to restart `instance`, so no later batch tries it again
/// after the batch's history expires.
async fn remember(tx: &mut Tx<'_>, instance: &str) -> Result<(), Error> {
    sqlx::query("INSERT INTO operation_snapshots(key,value,captured_at) VALUES($1,jsonb_build_array($2::text),clock_timestamp())
        ON CONFLICT(key) DO UPDATE SET captured_at=excluded.captured_at,value=(SELECT jsonb_agg(e ORDER BY n) FROM (
            SELECT e,n FROM jsonb_array_elements(operation_snapshots.value||jsonb_build_array($2::text)) WITH ORDINALITY t(e,n)
            ORDER BY n DESC LIMIT $3) kept)
        WHERE NOT operation_snapshots.value @> jsonb_build_array($2::text)")
        .bind(TRIED).bind(instance).bind(KEPT).execute(&mut **tx).await?;
    Ok(())
}

/// Has Proxmox restart, as a system-owned follow-up of the scheduled configuration check
/// `claim`, each unit that `host` runs with an earlier release's unit files and that the
/// worker depends on. `waiting` names the instance of each that waits. An instance is
/// tried once. A check someone started does not restart anything, since starting it needs
/// no permission to restart. Units the worker restarts itself, and units without a plan,
/// stay with the operator.
pub(in crate::ops) async fn outdated(
    pool: &PgPool,
    claim: &Claim,
    connections: &[config::Target],
    host: &config::Target,
    waiting: &BTreeMap<String, String>,
) -> Result<(), Error> {
    let requested: Option<String> =
        sqlx::query_scalar("SELECT requested_by FROM job_runs WHERE id=$1")
            .bind(claim.id)
            .fetch_optional(pool)
            .await?;
    if requested.as_deref() != Some("system:scheduler") {
        return Ok(());
    }
    let recipes = recipe::load(connections)?;
    let mut steps = Vec::new();
    for (unit, instance) in waiting {
        let Some(r) = recipes.iter().find(|r| {
            r.kind == Kind::Service
                && r.service.as_deref() == Some(unit.as_str())
                && r.proxmox.is_some()
                && !r.worker_independent
                && connections
                    .iter()
                    .any(|c| c.id == r.connection && c.same_endpoint(host))
        }) else {
            continue;
        };
        if tried(pool, instance).await? {
            continue;
        }
        let connection = connections
            .iter()
            .find(|c| c.id == r.connection)
            .ok_or_else(|| Error::missing("Maintenance host no longer exists."))?;
        // Read now, so the batch need not wait for the next reading, and only while the
        // instance that waits still runs.
        let Ok(state) = observe(
            connection,
            Some(unit),
            false,
            false,
            &crate::ops::host::call,
        )
        .await
        else {
            continue;
        };
        if state.active != Some(Active::Active)
            || state.invocation_id.as_ref() != Some(instance)
        {
            continue;
        }
        let configuration = r.revision(connections, None)?;
        let mut tx = claim.transaction(pool).await?;
        save(&mut tx, &r.id, &configuration, Some(&state), false).await?;
        tx.commit().await?;
        steps.push(Step {
            host: connection.address(),
            port: Some(connection.port),
            host_label: connection.id.clone(),
            unit: unit.clone(),
            label: r.label.clone(),
            boot_id: state.boot_id,
            invocation_id: state.invocation_id,
            state: State::Waiting,
            checked_after: 0,
            target: Some(r.id.clone()),
            configuration: Some(configuration),
            child: None,
            channel: None,
            not_started: None,
            resource_keys: None,
            waiting_since: None,
            reason: None,
            outdated: Some(true),
            receiver_version: None,
        });
    }
    if steps.is_empty() {
        return Ok(());
    }
    let mut tx = claim.queue_transaction(pool).await?;
    let mut untried = Vec::new();
    for step in steps {
        if !tried(&mut *tx, step.invocation_id.as_deref().unwrap_or_default()).await? {
            untried.push(step);
        }
    }
    if !untried.is_empty() {
        let now: i64 = sqlx::query_scalar(
            "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint",
        )
        .fetch_one(&mut *tx)
        .await?;
        merge(&mut tx, claim.id, now, untried).await?;
    }
    tx.commit().await?;
    Ok(())
}

struct Child {
    state: State,
    recent: bool,
    refusal: Option<String>,
}
async fn child(tx: &mut Tx<'_>, step: &Step) -> Result<Child, Error> {
    let id = step
        .child
        .ok_or_else(|| Error::conflict("Restart batch has no child operation."))?;
    let controller = step.channel.as_deref() == Some("controller");
    let row = if controller {
        sqlx::query_as::<_,(String,bool,Option<String>)>("SELECT value->>'phase',captured_at>=now()-interval '1 hour',
            CASE WHEN value->>'phase'='refused' THEN 'The controller declined the restart before dispatch. Review the current requirement.' END
            FROM operation_snapshots WHERE key='maintenance.proxmox.run:'||$1").bind(id.to_string()).fetch_optional(&mut **tx).await?
    } else {
        sqlx::query_as::<_,(String,bool,Option<String>)>("SELECT CASE
            WHEN state='failed' AND EXISTS(SELECT FROM operation_audit a WHERE a.target=$1::uuid::text AND a.actor='system:worker' AND a.action='jobs.restart_deferred') THEN 'deferred'
            WHEN state='succeeded' AND EXISTS(SELECT FROM jsonb_array_elements(results) r WHERE jsonb_array_length(r->'warnings')>0) THEN 'warnings' ELSE state END,
            COALESCE(finished_at>=now()-interval '1 hour',false),(SELECT r#>>'{warnings,0}' FROM jsonb_array_elements(results) r WHERE r->>'operation'='restart-not-started' LIMIT 1)
            FROM job_runs WHERE id=$1").bind(id).fetch_optional(&mut **tx).await?
    };
    let (state, recent, refusal) = row.unwrap_or_default();
    Ok(Child {
        state: match (controller, state.as_str()) {
            (true, "verified") | (false, "succeeded") => State::Done,
            (false, "deferred")
                if step.unit == "pvescheduler.service"
                    || homelab_versions::targets::main_bus_unit(&step.unit)
                        && refusal.as_deref() == Some(plans::MAIN_WAIT) =>
            {
                State::Waiting
            }
            (true, "waiting" | "submitted") | (false, "running" | "queued") => {
                State::Running
            }
            _ => State::Failed,
        },
        recent,
        refusal,
    })
}

#[derive(Default)]
struct Busy {
    hosts: HashSet<String>,
    resources: HashSet<String>,
    exclusive: bool,
}
impl Busy {
    fn add(&mut self, s: &Step) {
        self.hosts.insert(s.host.to_ascii_lowercase());
        if let Some(keys) = &s.resource_keys {
            self.resources.extend(keys.iter().cloned());
        }
        self.exclusive |= s.channel.as_deref() == Some("controller")
            || requires_fresh_ssh(&s.unit)
            || s.resource_keys.is_none();
    }
}
impl Step {
    fn end(&mut self, state: State, reason: &str) {
        self.state = state;
        self.reason = Some(reason.to_owned());
    }
    fn wait(&mut self, now: i64) -> bool {
        if let Some(start) = self.waiting_since {
            if now.saturating_sub(start) <= 300_000 {
                return false;
            }
            self.end(
                State::Failed,
                "A current restart measurement was unavailable.",
            );
        } else {
            self.waiting_since = Some(now);
        }
        true
    }
    async fn wait_for_main(
        &mut self,
        tx: &mut Tx<'_>,
        e: &Entry,
        now: i64,
    ) -> Result<Option<bool>, Error> {
        let Some(status) = &e.main_recovery else {
            return Ok(None);
        };
        // Never renew the original update's time window, including on a worker restart.
        let start = self
            .waiting_since
            .unwrap_or(self.checked_after)
            .min(self.checked_after);
        if !(0..=15 * 60_000).contains(&now.saturating_sub(start)) {
            self.not_started = Some(true);
            self.end(
                State::Failed,
                "Main's automatic restart window expired. Check the current requirement.",
            );
            return Ok(Some(true));
        }
        if matches!(status, Bus::Qualified) && !super::restart::agent_busy(tx).await? {
            return Ok(None);
        }
        if matches!(status, Bus::Implementation | Bus::UnitPolicy | Bus::Ups) {
            self.not_started = Some(true);
            self.end(
                State::Failed,
                status.reason().unwrap_or("Manual restart required."),
            );
            return Ok(Some(true));
        }
        let changed = self.reason.as_deref() != Some(plans::MAIN_WAIT);
        self.waiting_since = Some(start);
        self.reason = Some(plans::MAIN_WAIT.into());
        Ok(Some(changed))
    }
    async fn advance(
        &mut self,
        tx: &mut Tx<'_>,
        actor: &str,
        host: Option<&Entry>,
        service: Option<&Entry>,
        keys: Option<&[String]>,
        now: i64,
    ) -> Result<bool, Error> {
        if let Some(h) = host {
            self.host_label.clone_from(&h.plan.host.label);
        }
        if let Some(e) = service {
            self.label.clone_from(&e.target.label);
        }
        let outdated = self.outdated == Some(true);
        let current = if outdated {
            // Linux does not report this restart, so only the reading taken for this step
            // authorizes it. Nothing reads the unit again meanwhile.
            if service.is_some_and(|e| e.observation.is_none()) {
                self.end(
                    State::Skipped,
                    "The service reading expired before the restart could start. The next configuration check tries again.",
                );
                return Ok(true);
            }
            service.filter(|e| {
                e.observation.as_ref().is_some_and(|s| {
                    s.boot_id == self.boot_id
                        && s.active == Some(Active::Active)
                        && s.invocation_id == self.invocation_id
                })
            })
        } else {
            if host
                .and_then(|h| h.measured_at)
                .is_none_or(|stamp| stamp < self.checked_after)
                || service.is_some_and(|e| {
                    !e.plan.external
                        && (!e.plan.observed
                            || e.plan.required.is_none()
                            || e.plan.required == Some(true) && !e.plan.allowed)
                })
            {
                return Ok(self.wait(now));
            }
            service.filter(|e| {
                e.plan.required != Some(false)
                    && host
                        .and_then(|h| h.observation.as_ref())
                        .is_some_and(|s| s.boot_id == self.boot_id)
            })
        };
        let Some(e) = current else {
            self.end(
                State::Skipped,
                "The host or service no longer requires this restart.",
            );
            return Ok(true);
        };
        if actor == "system:updates"
            && !outdated
            && self.invocation_id.is_some()
            && self.invocation_id.as_ref()
                == e.observation
                    .as_ref()
                    .and_then(|s| s.invocation_id.as_ref())
            && let Some(changed) = self.wait_for_main(tx, e, now).await?
        {
            return Ok(changed);
        }
        if e.plan.external || self.invocation_id.is_none() {
            self.end(
                State::Failed,
                e.plan
                    .reason
                    .as_deref()
                    .unwrap_or("Manual restart required."),
            );
        } else if e
            .observation
            .as_ref()
            .and_then(|s| s.invocation_id.as_ref())
            != self.invocation_id.as_ref()
            || self
                .configuration
                .as_ref()
                .is_some_and(|s| *s != e.configuration)
        {
            self.end(State::Failed,"The service changed and still needs a restart. Review its current state.");
        } else {
            let controller = e.target.proxmox.is_some();
            if !controller && keys.is_none() {
                self.end(State::Failed, "The restart handler is unavailable.");
                return Ok(true);
            }
            let mut attempt = tx.begin().await?;
            match admission::dispatch(
                &mut attempt,
                actor,
                Uuid::now_v7(),
                e,
                !outdated,
                self.receiver_version.as_deref(),
            )
            .await
            {
                Ok(id) => {
                    attempt.commit().await?;
                    self.state = State::Running;
                    self.child = Some(id);
                    self.reason = None;
                    self.channel =
                        Some(if controller { "controller" } else { "job" }.into());
                    self.resource_keys = keys.map(<[_]>::to_vec);
                }
                Err(e) if e.0.is_client_error() => {
                    attempt.rollback().await?;
                    if e.0 == axum::http::StatusCode::TOO_MANY_REQUESTS {
                        return Ok(false);
                    }
                    self.not_started = Some(true);
                    self.end(State::Failed, &e.1);
                }
                Err(e) => return Err(e),
            }
        }
        if outdated
            && !matches!(self.state, State::Waiting | State::Skipped)
            && let Some(instance) = &self.invocation_id
        {
            remember(tx, instance).await?;
        }
        Ok(true)
    }
}
impl Batch {
    async fn reconcile(
        &mut self,
        tx: &mut Tx<'_>,
        now: i64,
    ) -> Result<(Busy, bool, bool), Error> {
        let mut busy = Busy::default();
        let mut changed = false;
        let mut recent = false;
        let mut uncertain = HashSet::new();
        for s in self.steps.iter_mut().filter(|s| s.state == State::Running) {
            let c = child(tx, s).await?;
            if c.state == State::Running {
                busy.add(s);
                continue;
            }
            changed = true;
            recent |= c.recent;
            s.state = c.state;
            if c.state == State::Waiting {
                // Only a fenced, pre-dispatch refusal can return a child to this state.
                s.waiting_since = if c.refusal.as_deref() == Some(plans::MAIN_WAIT) {
                    Some(
                        s.waiting_since
                            .unwrap_or(s.checked_after)
                            .min(s.checked_after),
                    )
                } else {
                    None
                };
                s.checked_after = now;
                s.child = None;
                s.channel = None;
                s.resource_keys = None;
                s.reason = c.refusal;
            } else if c.state == State::Failed {
                if let Some(refusal) = c.refusal {
                    s.not_started = Some(true);
                    s.reason = Some(refusal);
                } else {
                    s.reason = Some(
                        "Recovery was not verified. Inspect the service before retrying."
                            .into(),
                    );
                    uncertain.insert(s.host.to_ascii_lowercase());
                }
            }
        }
        for s in self.steps.iter_mut().filter(|s| {
            s.state == State::Waiting && uncertain.contains(&s.host.to_ascii_lowercase())
        }) {
            s.end(
                State::Failed,
                "Paused after an unverified restart on this host.",
            );
        }
        Ok((busy, changed, recent))
    }
    async fn dispatch(
        &mut self,
        tx: &mut Tx<'_>,
        registry: &Registry,
        mut busy: Busy,
        capacity: usize,
        now: i64,
    ) -> Result<bool, Error> {
        let connections = config::load()?.targets;
        let recipes = recipe::load(&connections)?;
        let entries = plans::fleet(tx, &recipes, &connections).await?;
        let addresses: HashMap<_, _> = connections
            .iter()
            .map(|c| (c.id.as_str(), (c.address(), c.port)))
            .collect();
        let mut hosts = HashMap::new();
        let mut services: HashMap<_, Vec<&Entry>> = HashMap::new();
        for e in &entries {
            let (address, port) = &addresses[e.target.connection.as_str()];
            let endpoint = (address.as_str(), *port);
            if e.target.kind == Kind::Host {
                hosts.entry(endpoint).or_insert(e);
            } else if let Some(unit) = e.plan.unit.as_deref() {
                services.entry((endpoint, unit)).or_default().push(e);
            }
        }
        let mut visited = busy.hosts.clone();
        let mut changed = false;
        for s in self.steps.iter_mut().filter(|s| s.state == State::Waiting) {
            let addr = s.host.to_ascii_lowercase();
            if visited.contains(&addr) {
                continue;
            }
            // A retained step without its original port cannot authorize a restart.
            let Some(port) = s.port else {
                s.end(State::Failed, "The SSH endpoint for this restart could not be identified. Refresh the restart status.");
                changed = true;
                continue;
            };
            let endpoint = (addr.as_str(), port);
            let service = services.get(&(endpoint, s.unit.as_str())).and_then(|v| {
                v.iter()
                    .copied()
                    .find(|e| s.target.as_ref().is_none_or(|t| *t == e.target.id))
            });
            if service.is_some_and(|e| {
                e.backup_active == Some(true) && e.plan.required == Some(true)
            }) {
                if s.reason.as_deref() != Some(plans::BACKUP_WAIT) {
                    s.reason = Some(plans::BACKUP_WAIT.into());
                    s.waiting_since = None;
                    changed = true;
                }
                // The scheduler is waiting for vzdump, not using a worker or the host.
                continue;
            }
            visited.insert(addr.clone());
            let keys = service
                .and_then(|e| registry.get(&e.job_action()))
                .map(|(d, _)| d.resource_keys.as_slice());
            let exclusive = requires_fresh_ssh(&s.unit)
                || service.is_some_and(|e| e.target.proxmox.is_some());
            if exclusive && !busy.hosts.is_empty()
                || keys
                    .is_some_and(|keys| keys.iter().any(|k| busy.resources.contains(k)))
            {
                continue;
            }
            changed |= s
                .advance(
                    tx,
                    &self.actor,
                    hosts.get(&endpoint).copied(),
                    service,
                    keys,
                    now,
                )
                .await?;
            if s.state == State::Running {
                busy.add(s);
                if busy.exclusive || busy.hosts.len() >= capacity {
                    break;
                }
            }
        }
        Ok(changed)
    }
    async fn save(&mut self, tx: &mut Tx<'_>, key: &str) -> Result<(), Error> {
        self.phase = if self
            .steps
            .iter()
            .any(|s| matches!(s.state, State::Waiting | State::Running))
        {
            "running"
        } else if self.steps.iter().any(|s| s.state == State::Failed) {
            let message = self
                .steps
                .iter()
                .filter(|s| s.state == State::Failed)
                .take(3)
                .map(|s| {
                    format!(
                        "{} · {}: {}",
                        s.host_label,
                        s.label,
                        s.reason.as_deref().unwrap_or("Review restart status.")
                    )
                })
                .collect::<Vec<_>>()
                .join(" · ");
            let notice = Publication {
                key: format!("restart-batch:{}", self.id),
                title: "Service restarts need attention".into(),
                message: message.chars().take(490).collect(),
                severity: "warning".into(),
                destination: Some("jobs".into()),
            };
            publish_notification(tx, "maintenance", &notice, None).await?;
            "attention"
        } else {
            "complete"
        }
        .into();
        sqlx::query("UPDATE operation_snapshots SET value=$2,captured_at=clock_timestamp() WHERE key=$1").bind(key).bind(serde_json::to_value(self)?).execute(&mut **tx).await?;
        Ok(())
    }
}

pub(super) async fn tick(pool: &PgPool, registry: &Registry) -> Result<(), Error> {
    let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM operation_snapshots WHERE starts_with(key,'maintenance.batch:') AND value->>'phase' IN ('waiting','running'))").fetch_one(pool).await?;
    if !exists {
        return Ok(());
    }
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    let row:Option<(String,Value,bool,i64)>=sqlx::query_as("SELECT key,value,captured_at<now()-interval '1 hour' AND NOT(value ? 'parent'),floor(extract(epoch FROM clock_timestamp())*1000)::bigint
        FROM operation_snapshots s WHERE starts_with(key,'maintenance.batch:') AND value->>'phase' IN ('waiting','running')
        AND NOT EXISTS(SELECT FROM release_deployments WHERE finished_at IS NULL) AND NOT EXISTS(SELECT FROM operation_snapshots WHERE key='maintenance.proxmox.active')
        AND NOT EXISTS(SELECT FROM job_runs WHERE id=(s.value->>'parent')::uuid AND state IN ('queued','running'))
        AND coalesce((value->>'nextBackupCheck')::bigint,0)<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
        ORDER BY (value->>'phase'='running') DESC,(value->>'requested')::bigint,key LIMIT 1 FOR UPDATE").fetch_optional(&mut *tx).await?;
    if let Some((key, value, expired, now)) = row {
        let mut b: Batch = serde_json::from_value(value)?;
        if key != format!("maintenance.batch:{}", b.id) || b.steps.len() > 8192 {
            return Err(Error::conflict("Invalid restart batch."));
        }
        let (busy, mut changed, recent) = b.reconcile(&mut tx, now).await?;
        let (paused,capacity):(bool,i32)=sqlx::query_as("SELECT coalesce((SELECT paused FROM worker_control WHERE id=1),false),coalesce(sum(capacity-reserved_capacity),0)::int FROM workers WHERE NOT draining AND heartbeat_at>clock_timestamp()-interval '30 seconds'").fetch_one(&mut *tx).await?;
        if !paused && b.steps.iter().any(|s| s.state == State::Waiting) {
            if expired && !recent {
                for s in b.steps.iter_mut().filter(|s| s.state == State::Waiting) {
                    s.end(State::Failed,"Confirmation expired after an hour without progress. Review current requirements.");
                }
                changed = true;
            } else if !busy.exclusive && busy.hosts.len() < (capacity.max(0) as usize) {
                changed |= b
                    .dispatch(&mut tx, registry, busy, capacity as usize, now)
                    .await?;
            }
        }
        if changed {
            b.save(&mut tx, &key).await?;
        }
        let mut pending = b.steps.iter().filter(|s| s.state == State::Waiting);
        if !b.steps.iter().any(|s| s.state == State::Running)
            && pending.clone().next().is_some()
            && (pending
                .clone()
                .any(|s| s.reason.as_deref() == Some(plans::MAIN_WAIT))
                || pending.all(|s| s.reason.as_deref() == Some(plans::BACKUP_WAIT)))
        {
            // Let other batches run between probes. Polling must not renew the confirmation.
            sqlx::query("UPDATE operation_snapshots SET value=jsonb_set(value,'{nextBackupCheck}',to_jsonb($2::bigint)) WHERE key=$1")
                .bind(&key).bind(now+30_000).execute(&mut *tx).await?;
        }
    }
    tx.commit().await?;
    Ok(())
}
