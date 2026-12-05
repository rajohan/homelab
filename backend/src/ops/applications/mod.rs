use super::*;
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

mod actions;
pub(super) mod control;
mod docker;
pub(super) mod logs;
pub(in crate::ops) mod worker;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Target {
    id: String,
    label: String,
    projects: Vec<String>,
    update_sources: Option<Vec<String>>,
    endpoint: url::Url,
    tls: Option<Tls>,
    logs: Option<LogSettings>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tls {
    ca: String,
    certificate: String,
    key: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LogSettings {
    labels: BTreeMap<String, String>,
    service_label: String,
    #[serde(default)]
    service_prefix: String,
    service_value: Option<ServiceValue>,
    project_label: Option<String>,
    legacy: Option<Legacy>,
}
#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum ServiceValue {
    Service,
    Container,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Legacy {
    until: DateTime<Utc>,
    service_label: String,
    services: Vec<Mapping>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mapping {
    project: String,
    service: String,
    value: String,
}
fn config_error() -> Error {
    Error::precondition("Check the managed application configuration.")
}
fn project(s: &str) -> bool {
    (1..=80).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
}
fn host(s: &str) -> bool {
    (1..=32).contains(&s.len())
        && s.as_bytes()[0].is_ascii_lowercase()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn targets() -> Result<Vec<Target>, Error> {
    let raw = std::env::var("HOMELAB_DASHBOARD_APPLICATION_TARGETS")
        .unwrap_or_else(|_| "[]".into());
    let list: Vec<Target> = serde_json::from_str(&raw).map_err(|_| config_error())?;
    let mut seen = HashSet::new();
    if list.len() > 20 {
        return Err(config_error());
    }
    for target in &list {
        if !host(&target.id)
            || !seen.insert(&target.id)
            || target.label.trim().is_empty()
            || target.label.encode_utf16().count() > 80
            || !(1..=50).contains(&target.projects.len())
            || target.projects.iter().any(|p| !project(p))
            || target.projects.iter().collect::<HashSet<_>>().len()
                != target.projects.len()
            || target.update_sources.as_ref().is_some_and(|sources| {
                sources.is_empty()
                    || sources.len() > 50
                    || sources.iter().any(|s| {
                        !(1..=48).contains(&s.len())
                            || !s.as_bytes()[0].is_ascii_lowercase()
                            || !s.bytes().all(|b| {
                                b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'
                            })
                    })
                    || sources.iter().collect::<HashSet<_>>().len() != sources.len()
            })
        {
            return Err(config_error());
        }
        if let Some(log) = &target.logs {
            log.validate(&target.projects)?;
        }
        target.check_endpoint()?;
    }
    Ok(list)
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Inventory {
    captured_at: String,
    hosts: Vec<Host>,
}
#[derive(Deserialize, Serialize, schemars::JsonSchema)]
struct Host {
    id: String,
    label: String,
    available: bool,
    applications: Vec<App>,
}
#[derive(Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
struct App {
    id: String,
    host: String,
    container_id: String,
    name: String,
    container_name: String,
    project: String,
    image: String,
    image_id: String,
    state: String,
    health: Option<String>,
    started_at: String,
    revision: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Vec<String>")]
    namespace_parents: Option<Vec<String>>,
    ports: Vec<Port>,
    mounts: Vec<Mount>,
    networks: Vec<String>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    action_revision: Option<String>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Vec<String>")]
    related_applications: Option<Vec<String>>,
}
#[derive(Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Port {
    container: String,
    host_address: String,
    host_port: String,
}
#[derive(Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Mount {
    r#type: String,
    source: String,
    destination: String,
    read_only: bool,
}

type Snapshot = (Value, DateTime<Utc>, bool);

async fn snapshot(
    db: &mut sqlx::PgConnection,
    targets: &[Target],
) -> Result<(Option<Inventory>, bool), Error> {
    let row:Option<Snapshot>=sqlx::query_as("SELECT value,captured_at,captured_at>statement_timestamp()-interval '2 minutes' AND captured_at<=statement_timestamp()
        FROM operation_snapshots WHERE key='applications.inventory' AND octet_length(value::text)<=16777216").fetch_optional(db).await?;
    let Some((value, captured, fresh)) = row else {
        return Ok((None, false));
    };
    let mut inv: Inventory = serde_json::from_value(value).map_err(|_| http::failed())?;
    inv.captured_at = captured.to_rfc3339_opts(SecondsFormat::Millis, true);
    inv.hosts.retain_mut(|h| {
        let Some(t) = targets.iter().find(|t| t.id == h.id) else {
            return false;
        };
        h.label.clone_from(&t.label);
        h.applications.retain(|a| t.projects.contains(&a.project));
        true
    });
    bound(&mut inv)?;
    Ok((Some(inv), fresh))
}
fn bound(inv: &mut Inventory) -> Result<(), Error> {
    let empty = inv
        .hosts
        .iter()
        .map(|h| json!({"id":h.id,"label":h.label,"available":false,"applications":[]}))
        .collect::<Vec<_>>();
    let mut total =
        serde_json::to_vec(&json!({"capturedAt":inv.captured_at,"hosts":empty}))?.len();
    for h in &mut inv.hosts {
        let mut bytes = 2;
        let bounded = h.applications.len() <= 200
            && h.applications.iter().all(|a| {
                let len = serde_json::to_vec(a).expect("known metadata").len();
                bytes += len + 1;
                len <= 32 * 1024 && bytes <= 1024 * 1024
            });
        let extra = bytes.saturating_sub(2);
        if bounded && total + extra <= 8 * 1024 * 1024 {
            total += extra;
        } else {
            h.available = false;
            h.applications.clear();
        }
    }
    Ok(())
}
#[derive(Clone, Copy)]
enum Selection<'a> {
    Container(&'a str),
    Project(&'a str),
}
impl Host {
    fn select(&self, selection: Selection<'_>, fresh: bool) -> Result<Vec<&App>, Error> {
        if !self.available || !fresh {
            return Err(Error::precondition(
                "Application inventory is unavailable or stale. Refresh before trying again.",
            ));
        }
        select(self.applications.iter(), selection)
    }
}
fn select<'a>(
    apps: impl Iterator<Item = &'a App> + Clone,
    selection: Selection<'_>,
) -> Result<Vec<&'a App>, Error> {
    let mut rows = apps
        .clone()
        .filter(|a| match selection {
            Selection::Container(id) => a.container_id == id,
            Selection::Project(p) => a.project == p,
        })
        .collect::<Vec<_>>();
    let root = rows
        .first()
        .ok_or_else(|| Error::missing("The selected application group is unavailable."))?
        .project
        .as_str();
    let mut selected: HashSet<&str> =
        rows.iter().map(|a| a.container_id.as_str()).collect();
    loop {
        let before = rows.len();
        for app in apps.clone() {
            if !selected.contains(app.container_id.as_str())
                && app
                    .namespace_parents
                    .as_ref()
                    .is_some_and(|s| s.iter().any(|p| selected.contains(p.as_str())))
            {
                if app.project != root {
                    return Err(Error::precondition(
                        "A shared namespace crosses project boundaries.",
                    ));
                }
                rows.push(app);
                selected.insert(&app.container_id);
            }
        }
        if rows.len() > 50 {
            return Err(Error::missing(
                "The selected application group exceeds the action limit.",
            ));
        }
        if before == rows.len() {
            return Ok(rows);
        }
    }
}
fn revision(rows: &[&App], selection: Selection<'_>) -> String {
    if matches!(selection, Selection::Container(_))
        && let [app] = rows
    {
        return app.revision.clone();
    }
    let mut generations = rows
        .iter()
        .map(|a| (&a.container_id, &a.revision))
        .collect::<Vec<_>>();
    generations.sort_unstable();
    sha256(&serde_json::to_vec(&generations).expect("strings"))
}
pub(super) async fn inventory(pool: &PgPool, input: Value) -> Result<Value, Error> {
    empty(&input)?;
    let targets = targets()?;
    let (mut inventory, fresh) = snapshot(&mut *pool.acquire().await?, &targets).await?;
    let mut projects = vec![];
    if let Some(inv) = &mut inventory {
        for h in &mut inv.hosts {
            let mut seen = HashSet::new();
            for a in &h.applications {
                if seen.insert(&a.project) {
                    let group = h
                        .applications
                        .iter()
                        .filter(|r| r.project == a.project)
                        .collect::<Vec<_>>();
                    projects.push(crate::ops::responses::applications::Project {
                        host: h.id.clone(),
                        name: a.project.clone(),
                        revision: revision(&group, Selection::Project(&a.project)),
                    });
                }
            }
            if fresh && h.available {
                for i in 0..h.applications.len() {
                    let source = &h.applications[i];
                    let selection = Selection::Container(&source.container_id);
                    let (rev, names) = match h.select(selection, fresh) {
                        Ok(rows) => (
                            revision(&rows, selection),
                            Some(
                                rows.iter()
                                    .filter(|a| a.container_id != source.container_id)
                                    .map(|a| a.name.clone())
                                    .collect(),
                            ),
                        ),
                        Err(_) => (String::new(), None),
                    };
                    h.applications[i].action_revision = Some(rev);
                    h.applications[i].related_applications = names;
                }
            }
        }
    }
    let logs = http::Endpoint::optional("LOGS")?.is_some();
    Ok(json!(crate::ops::responses::applications::Applications {
        inventory,
        fresh,
        configured: !targets.is_empty(),
        log_hosts: targets
            .iter()
            .filter(|t| logs && t.logs.is_some())
            .map(|t| t.id.clone())
            .collect(),
        projects
    }))
}
