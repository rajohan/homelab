use super::{
    discovered,
    evidence::{Active, Bus, Evidence, Observation, Sample, ServiceEvidence, Unit},
    recipe::{self, Kind, Recipe},
};
use crate::{
    Error,
    ops::{
        empty, sha256,
        updates::config::{self, Target as Connection},
    },
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
struct Reading<'a> {
    observed: Option<Observation>,
    captured: Option<&'a str>,
    reported: Option<Option<bool>>,
    unit: Option<&'a str>,
}

fn local<'a>(
    r: &Recipe,
    current: Option<&'a Sample>,
    owner: Option<&'a Sample>,
    has_host: bool,
) -> Reading<'a> {
    let own = current.filter(|s| s.current.is_some());
    let mut view = Reading {
        observed: own
            .filter(|s| s.fresh)
            .and_then(|s| s.current.as_ref())
            .map(Observation::without_fleet),
        captured: own.map(|s| s.captured.as_str()),
        ..Default::default()
    };
    if r.kind != Kind::Service || !has_host {
        return view;
    }
    let host = owner.filter(|s| s.fresh);
    let report = host.and_then(|s| s.current.as_ref());
    let fleet = report.and_then(|o| o.fleet.as_ref());
    let measured = fleet.filter(|f| f.evidence == Evidence::Measured);
    let own_newer = own.zip(host).is_some_and(|(a, b)| a.at >= b.at);
    let host_newer =
        own.zip(host).is_none_or(|(a, b)| b.at >= a.at) || view.observed.is_none();
    if let Some(state) = &mut view.observed
        && state.active == Some(Active::Inactive)
        && report.is_none_or(|h| {
            h.boot_id == state.boot_id && (measured.is_none() || own_newer)
        })
    {
        view.reported = Some(Some(false));
        state.service_restart_required = Some(false);
        state.service_evidence = Some(Some(ServiceEvidence::Stopped));
        return view;
    }
    let Some((host_state, measured)) = report.zip(measured) else {
        if let Some(state) = &mut view.observed
            && state.active != Some(Active::Inactive)
        {
            state.service_restart_required = None;
            state.service_evidence = Some(fleet.map(|f| f.evidence.into()));
        }
        view.reported = Some(None);
        return view;
    };
    let unit = view
        .observed
        .as_ref()
        .and_then(|s| s.canonical_unit.as_deref())
        .or(r.service.as_deref())
        .unwrap_or("");
    let pending = measured.services.iter().find(|e| e.matches(unit));
    if host_newer
        && let Some(p) = pending.filter(|e| e.restartable && e.invocation_id.is_some())
    {
        let mut state = host_state.without_fleet();
        state.active = Some(Active::Active);
        state.canonical_unit = Some(p.unit.clone());
        state.invocation_id.clone_from(&p.invocation_id);
        state.service_evidence = Some(Some(ServiceEvidence::Measured));
        state.service_restart_required = Some(true);
        state.health = false;
        return Reading {
            observed: Some(state),
            captured: host.map(|s| s.captured.as_str()),
            reported: Some(Some(true)),
            unit: None,
        };
    }
    if let Some(state) = &mut view.observed {
        if let Some(p) = pending {
            state.canonical_unit = Some(p.unit.clone());
        }
        if state.boot_id != host_state.boot_id
            || pending.is_some_and(|p| {
                state.active != Some(Active::Active)
                    || (p.invocation_id.is_some()
                        && p.invocation_id != state.invocation_id)
            })
        {
            state.invocation_id = None;
            state.service_restart_required = None;
            state.service_evidence = Some(Some(ServiceEvidence::CheckFailed));
            view.reported = Some(None);
            return view;
        }
        state.service_evidence = Some(Some(if state.active == Some(Active::Inactive) {
            ServiceEvidence::Stopped
        } else {
            ServiceEvidence::Measured
        }));
        state.service_restart_required = Some(pending.is_some());
    }
    view.reported = Some(Some(pending.is_some()));
    view.unit = pending.map(|p| p.unit.as_str());
    view
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Plan {
    pub target: String,
    label: String,
    impact: String,
    kind: Kind,
    pub revision: String,
    captured_at: Option<String>,
    pub allowed: bool,
    proxmox: bool,
    pub external: bool,
    pub reason: Option<String>,
    pub host: Host,
    source: String,
    pub inspect_target: String,
    fleet_evidence: Option<Evidence>,
    pub discovered: bool,
    pub unit: Option<String>,
    service_evidence: Option<ServiceEvidence>,
    pub observed: bool,
    active: Option<Active>,
    last_reported_required: Option<bool>,
    last_reported_at: Option<String>,
    pub required: Option<bool>,
}
#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct Host {
    id: String,
    pub label: String,
}
pub(super) const MAIN_WAIT: &str =
    "Waiting for Main's system bus checks and active agent work to clear.";
pub(super) const BACKUP_WAIT: &str =
    "Waiting for the active Proxmox backup to finish before restarting the scheduler.";
pub(super) struct Entry {
    pub target: Recipe,
    pub backup_active: Option<bool>,
    pub main_recovery: Option<Bus>,
    pub configuration: String,
    pub observation: Option<Observation>,
    pub measured_at: Option<i64>,
    pub plan: Plan,
}

impl Entry {
    pub fn job_action(&self) -> String {
        if self.plan.discovered {
            format!("maintenance.reported.{}", self.plan.inspect_target)
        } else {
            format!("maintenance.restart.{}", self.target.id)
        }
    }
}

struct Group<'a> {
    id: &'a str,
    label: &'a str,
    source: &'a str,
    owner: Option<&'a Recipe>,
    sample: Option<&'a Sample>,
}
impl Group<'_> {
    fn plan(
        &self,
        r: &Recipe,
        read: &Reading<'_>,
        config: &str,
        found: Option<&Unit>,
        historical: Option<(Option<bool>, &str)>,
    ) -> Result<Entry, Error> {
        #[derive(Serialize)]
        struct Revision<'a> {
            configuration: &'a str,
            observation: &'a Option<Observation>,
        }
        let revision = sha256(&serde_json::to_vec(&Revision {
            configuration: config,
            observation: &read.observed,
        })?);
        let state = read.observed.as_ref();
        let controller = r.proxmox.is_some() || r.physical_node == Some(true);
        let authorized = r.worker_independent || controller;
        let ready = state.is_some_and(|s| {
            r.kind == Kind::Host
                || (s.active == Some(Active::Active) && s.invocation_id.is_some())
        });
        // A host report can clear a restart requirement without identifying the
        // running service. Only registered targets have their own inspection job.
        let inspect = if !ready && found.is_none() {
            r
        } else {
            self.owner.unwrap_or(r)
        };
        let mut allowed = authorized && ready;
        let mut reason = if !authorized {
            r.external_reason.as_deref()
        } else if allowed {
            None
        } else {
            Some(
                "Refresh the restart status. A stopped or unavailable service cannot be restarted here.",
            )
        };
        let unit = read
            .unit
            .or_else(|| state.and_then(|s| s.canonical_unit.as_deref()))
            .or(r.service.as_deref());
        let bus = match unit {
            Some("dbus.service") if found.is_none() => Some(
                "This configured service needs the host's qualified D-Bus recovery recipe.",
            ),
            Some("dbus.service") => found
                .and_then(|e| e.bus_recovery.as_ref())
                .unwrap_or(&Bus::Unavailable)
                .reason(),
            Some("dbus-broker.service") => Bus::Implementation.reason(),
            _ => None,
        };
        let denied = found.is_some_and(|e| !e.restartable);
        if bus.is_some() {
            reason = bus;
        } else if denied && state.is_some() && authorized {
            reason = Some(
                "The host could not confirm a restartable running service instance.",
            );
        }
        allowed = allowed && !denied && bus.is_none();
        let mut backup_active = None;
        if unit == Some("pvescheduler.service") {
            backup_active = self
                .sample
                .filter(|s| s.fresh)
                .and_then(|s| s.current.as_ref()?.fleet.as_ref())
                .and_then(|f| {
                    f.services.iter().find(|s| s.unit == "pvescheduler.service")
                })
                .and_then(|s| s.backup_active);
            if allowed && backup_active != Some(false) {
                allowed = false;
                reason = Some(if backup_active == Some(true) {
                    BACKUP_WAIT
                } else {
                    "Refresh the host to check for active Proxmox backups."
                });
            }
        }
        let label = found.and_then(|e| e.label.as_deref()).unwrap_or(&r.label);
        let required = read.reported.unwrap_or_else(|| {
            state.and_then(|s| {
                if r.kind == Kind::Host {
                    s.reboot_required
                } else {
                    s.service_restart_required
                }
            })
        });
        let fleet = if r.kind == Kind::Host {
            self.sample
                .filter(|s| s.fresh)
                .and_then(|s| s.current.as_ref())
                .and_then(|o| o.fleet.as_ref())
                .map(|f| f.evidence)
        } else {
            None
        };
        Ok(Entry {
            target: r.clone(),
            backup_active,
            main_recovery: found
                .filter(|s| inspect.main_bus_follow_up(&s.unit) && s.restartable)
                .and_then(|s| s.bus_recovery.clone()),
            measured_at: self
                .sample
                .filter(|_| fleet == Some(Evidence::Measured))
                .map(|s| s.at.timestamp_millis()),
            configuration: config.to_owned(),
            observation: read.observed.as_ref().map(Observation::without_fleet),
            plan: Plan {
                target: r.id.clone(),
                label: label.to_owned(),
                impact: r.impact.clone(),
                kind: r.kind,
                revision,
                captured_at: read.captured.map(str::to_owned),
                allowed,
                proxmox: controller,
                external: !authorized
                    || (denied && r.home_assistant != Some(true))
                    || bus.is_some(),
                reason: reason.map(str::to_owned),
                host: Host {
                    id: self.id.to_owned(),
                    label: self.label.to_owned(),
                },
                source: self.source.to_owned(),
                inspect_target: inspect.id.clone(),
                fleet_evidence: fleet,
                discovered: found.is_some(),
                unit: unit.map(str::to_owned),
                service_evidence: state.and_then(|s| s.service_evidence.flatten()),
                observed: state.is_some(),
                active: state.and_then(|s| s.active),
                last_reported_required: historical.and_then(|h| h.0),
                last_reported_at: historical.map(|h| h.1.to_owned()),
                required,
            },
        })
    }
}

pub(in crate::ops) async fn list(pool: &PgPool, input: Value) -> Result<Value, Error> {
    empty(&input)?;
    let connections = config::load()?.targets;
    let recipes = recipe::load(&connections)?;
    let rows = fleet(&mut *pool.acquire().await?, &recipes, &connections).await?;
    Ok(serde_json::to_value(
        rows.into_iter().map(|r| r.plan).collect::<Vec<_>>(),
    )?)
}

async fn samples<'a>(
    db: &mut PgConnection,
    recipes: impl IntoIterator<Item = &'a Recipe>,
    connections: &[Connection],
) -> Result<HashMap<&'a str, (String, Option<Sample>)>, Error> {
    let mut data = HashMap::new();
    let mut keys = Vec::new();
    for r in recipes {
        keys.push(format!("maintenance:{}", r.id));
        data.insert(r.id.as_str(), (r.revision(connections, None)?, None));
    }
    let rows = sqlx::query_as::<_, (String, Value, String, DateTime<Utc>, bool)>(
        "SELECT substr(key,13),value,captured_at::text,captured_at,captured_at>now()-interval '2 minutes'
         FROM operation_snapshots WHERE key=ANY($1)",
    ).bind(keys).fetch_all(db).await?;
    for (id, value, stamp, at, fresh) in rows {
        if let Some((hash, sample)) = data.get_mut(id.as_str()) {
            *sample = Sample::from_snapshot(&value, hash, stamp, at, fresh);
        }
    }
    Ok(data)
}

// A lightweight service probe does not run needrestart. Join its observation
// with the same host evidence as the Restarts view, without probing again.
pub(super) async fn shared_requirement(
    db: &mut PgConnection,
    service: &Recipe,
    host: &Recipe,
    connections: &[Connection],
) -> Result<Option<bool>, Error> {
    let data = samples(db, [service, host], connections).await?;
    let reading = local(
        service,
        data[service.id.as_str()].1.as_ref(),
        data[host.id.as_str()].1.as_ref(),
        true,
    );
    Ok(reading.reported.flatten())
}

pub(super) async fn fleet(
    db: &mut PgConnection,
    recipes: &[Recipe],
    connections: &[Connection],
) -> Result<Vec<Entry>, Error> {
    let by_connection: HashMap<_, _> =
        connections.iter().map(|c| (c.id.as_str(), c)).collect();
    let groups = recipes
        .iter()
        .map(|r| by_connection[r.connection.as_str()].host_key())
        .collect::<Vec<_>>();
    let data = samples(db, recipes, connections).await?;
    let mut owners = HashMap::new();
    let mut labels = HashMap::new();
    let mut known = HashSet::new();
    let mut sorted = connections.iter().collect::<Vec<_>>();
    sorted.sort_by_key(|c| &c.id);
    for c in sorted {
        labels.entry(c.host_key()).or_insert(c.source.as_str());
    }
    let mut hosts = recipes
        .iter()
        .zip(&groups)
        .filter(|(r, _)| r.kind == Kind::Host)
        .collect::<Vec<_>>();
    for (r, h) in &hosts {
        owners.insert(h.as_str(), *r);
    }
    hosts.sort_by(|(a, _), (b, _)| b.id.cmp(&a.id));
    for (r, h) in hosts {
        labels.insert(h.clone(), &r.label);
    }
    for (r, h) in recipes.iter().zip(&groups) {
        let (_, sample) = &data[r.id.as_str()];
        if let Some(unit) = &r.service {
            known.insert((h.as_str(), unit.clone()));
            if let Some(alias) = sample
                .as_ref()
                .and_then(|s| s.current.as_ref())
                .and_then(|s| s.canonical_unit.as_ref())
            {
                known.insert((h.as_str(), alias.clone()));
            }
        }
    }
    let mut out = Vec::new();
    for (r, h) in recipes.iter().zip(&groups) {
        let owner = owners.get(h.as_str()).copied();
        let group = Group {
            id: h,
            label: labels[h],
            source: &by_connection[r.connection.as_str()].source,
            owner,
            sample: owner.and_then(|o| data[o.id.as_str()].1.as_ref()),
        };
        let measured = group.sample.and_then(Sample::measured);
        let (hash, sample) = &data[r.id.as_str()];
        let reading = local(r, sample.as_ref(), group.sample, owner.is_some());
        let unit = reading
            .unit
            .or_else(|| {
                sample
                    .as_ref()
                    .and_then(|s| s.current.as_ref())
                    .and_then(|s| s.canonical_unit.as_deref())
            })
            .or(r.service.as_deref());
        let historical = if r.kind == Kind::Service {
            unit.zip(measured).map(|(u, (_, f, s, _))| {
                (Some(f.services.iter().any(|e| e.matches(u))), s)
            })
        } else {
            None
        };
        out.push(group.plan(r, &reading, hash, None, historical)?);
        if owner.is_none_or(|o| o.id != r.id) {
            continue;
        }
        let Some((snapshot, fleet, stamp, fresh)) = measured else {
            continue;
        };
        for e in &fleet.services {
            if std::iter::once(&e.unit)
                .chain(e.aliases.iter().flatten())
                .any(|u| known.contains(&(h.as_str(), u.clone())))
            {
                continue;
            }
            let derived = discovered::recipe(r, &e.unit)?;
            let hash = derived.revision(connections, Some(&r.id))?;
            let required = e.required.unwrap_or(Some(true));
            let state = Observation {
                fleet: None,
                canonical_unit: None,
                service_evidence: Some(Some(ServiceEvidence::Measured)),
                boot_id: snapshot.boot_id,
                active: e
                    .active
                    .flatten()
                    .or(e.restartable.then_some(Active::Active)),
                invocation_id: e.invocation_id.clone(),
                reboot_required: snapshot.reboot_required,
                service_restart_required: required,
                health: false,
            };
            let reading = Reading {
                observed: fresh.then_some(state),
                captured: Some(stamp),
                reported: Some(if fresh { required } else { None }),
                unit: Some(&e.unit),
            };
            out.push(group.plan(
                &derived,
                &reading,
                &hash,
                Some(e),
                Some((required, stamp)),
            )?);
        }
    }
    Ok(out)
}
