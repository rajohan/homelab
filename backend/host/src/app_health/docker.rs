mod health;
mod namespace;

use super::{Container, Metrics, native};
use crate::{Result, command, files};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::BTreeSet, net::SocketAddr, path::Path, time::Duration};
use tokio::time::Instant;

const DOCKER: &str = "/usr/bin/docker";
const STATE: &str = concat!(
    r#"{"id":{{json .Id}},"service":{{json (index .Config.Labels "com.docker.compose.service")}}"#,
    r#","running":{{json .State.Running}},"paused":{{json .State.Paused}}"#,
    r#","restarting":{{json .State.Restarting}},"dead":{{json .State.Dead}}"#,
    r#","health":{{if .State.Health}}{{json .State.Health.Status}}{{else}}null{{end}}"#,
    r#","restart_count":{{json .RestartCount}},"started_at":{{json .State.StartedAt}}"#,
);
const RESOURCES: &str = concat!(
    r#","memory_limit":{{json .HostConfig.Memory}}"#,
    r#","cpu_nano":{{json .HostConfig.NanoCpus}},"cpu_quota":{{json .HostConfig.CpuQuota}}"#,
    r#","cpu_period":{{json .HostConfig.CpuPeriod}},"cpu_set":{{json .HostConfig.CpusetCpus}}"#,
);
const PID: &str = r#","pid":{{json .State.Pid}}"#;
const NETWORK: &str = r#","network_mode":{{json .HostConfig.NetworkMode}}"#;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    host: String,
    projects: Vec<Project>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    project: String,
    services: Vec<String>,
    namespace: Option<Namespace>,
    pgadmin: Option<PgAdmin>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Namespace {
    provider: String,
    dependents: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PgAdmin {
    address: SocketAddr,
}

fn identity(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

impl Policy {
    fn read(path: &Path, host: &str) -> Result<Self> {
        files::trusted_ancestors(path)?;
        let policy: Self = serde_json::from_slice(&files::read(path, 65_536)?)?;
        let mut projects = BTreeSet::new();
        if policy.host != host || !(1..=50).contains(&policy.projects.len()) {
            return Err("invalid_app_health_inventory".into());
        }
        for p in &policy.projects {
            let mut services = BTreeSet::new();
            if !identity(&p.project)
                || !projects.insert(&p.project)
                || !(1..=50).contains(&p.services.len())
                || !p.services.iter().all(|s| identity(s) && services.insert(s))
            {
                return Err("invalid_app_health_project".into());
            }
            if let Some(ns) = &p.namespace {
                let mut seen = BTreeSet::new();
                if !services.contains(&ns.provider)
                    || ns.dependents.is_empty()
                    || !ns.dependents.iter().all(|s| {
                        s != &ns.provider && services.contains(s) && seen.insert(s)
                    })
                {
                    return Err("invalid_app_health_namespace_inventory".into());
                }
            }
            if let Some(probe) = &p.pgadmin
                && (p.namespace.is_some()
                    || p.services.len() != 1
                    || probe.address.port() == 0)
            {
                return Err("invalid_app_health_pgadmin_inventory".into());
            }
        }
        Ok(policy)
    }
}

async fn run(path: &str, args: &[&str], deadline: Instant) -> Result<String> {
    let remaining = deadline
        .saturating_duration_since(Instant::now())
        .min(Duration::from_secs(10));
    if remaining.is_zero() {
        return Err("app_health_deadline".into());
    }
    let mut cmd = command::prepared(path, args, false, None)?;
    cmd.env_remove("HOME")
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin");
    let (status, text, _) = command::capture_command(cmd, None, remaining).await?;
    if !status.success() || text.chars().nth(128 * 1024).is_some() {
        return Err("app_health_metadata_unavailable".into());
    }
    Ok(text)
}

pub(super) fn docker_id(id: &str) -> bool {
    (12..=64).contains(&id.len()) && crate::software::hex(id, id.len())
}

enum Details {
    Health,
    Namespace,
    Resources,
}

async fn inspect(
    project: &str,
    service: Option<&str>,
    details: Details,
    deadline: Instant,
) -> Result<Vec<Value>> {
    let project_label = format!("label=com.docker.compose.project={project}");
    let service_label;
    let mut args = vec!["ps", "-aq", "--filter", project_label.as_str()];
    if let Some(s) = service {
        service_label = format!("label=com.docker.compose.service={s}");
        args.extend(["--filter", &service_label]);
    }
    args.extend(["--filter", "label=com.docker.compose.oneoff=False"]);
    let output = run(DOCKER, &args, deadline).await?;
    let ids: Vec<_> = output.split_whitespace().collect();
    if ids.len() > 50 || ids.iter().any(|id| !docker_id(id)) {
        return Err("invalid_app_health_container_ids".into());
    }
    if ids.is_empty() || service.is_some() && ids.len() != 1 {
        return Ok(Vec::new());
    }
    let [extra, network] = match details {
        Details::Health => ["", ""],
        Details::Namespace => [PID, NETWORK],
        Details::Resources => [RESOURCES, NETWORK],
    };
    let format = [STATE, extra, network, "}"].concat();
    let mut args = vec!["inspect", "--format", &format];
    args.extend(ids);
    let output = run(DOCKER, &args, deadline).await?;
    output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).map_err(Into::into))
        .collect()
}

pub(super) async fn collect(
    host: &str,
    now: f64,
    metrics: &mut Metrics,
    resources_only: bool,
    containers: &mut Vec<Container>,
    config: &Path,
) -> Result<()> {
    let policy = Policy::read(config, host)?;
    for project in policy.projects {
        let deadline = Instant::now() + Duration::from_secs(20);
        if let Some(probe) = &project.pgadmin {
            if !resources_only {
                let service = native::pgadmin(probe.address, now).await?;
                metrics.emit(
                    "homelab_app_inventory_unexpected",
                    0,
                    &[("project", &project.project)],
                );
                service.emit(metrics, &project.project, &project.services[0], None);
            }
            continue;
        }
        let namespace = project.namespace.as_ref().filter(|_| !resources_only);
        let details = if resources_only {
            Details::Resources
        } else if namespace.is_some() {
            Details::Namespace
        } else {
            Details::Health
        };
        let mut rows = inspect(&project.project, None, details, deadline).await?;
        if let Some(ns) = namespace {
            namespace::observe(&project.project, &mut rows, ns, deadline).await;
        }
        if !resources_only {
            health::render(&project, &rows, now, metrics)?;
            continue;
        }
        for row in rows {
            let fields = row.as_object().ok_or("invalid_app_health_container")?;
            if fields
                .get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| !id.is_empty())
                && row["running"] == true
                && project
                    .services
                    .iter()
                    .any(|s| row["service"] == s.as_str())
            {
                containers.push(Container {
                    project: project.project.clone(),
                    row,
                });
            }
        }
    }
    Ok(())
}
