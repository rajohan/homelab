//! Read-only projection. The restart admission and worker checks remain independent.
mod site;

use super::{inventory, maintenance};
use crate::Error;
use chrono::{DateTime, Duration, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::BTreeSet;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Host,
    Application,
    Restart,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    kind: Kind,
    #[schemars(length(min = 1, max = 1024))]
    id: String,
    revision: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Inventory {
    captured_at: DateTime<Utc>,
    hosts: Vec<Asset>,
    applications: Vec<Asset>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Asset {
    id: String,
    name: String,
    host: Option<String>,
    kind: Option<String>,
    node: Option<String>,
    pve_instance: Option<String>,
    project: Option<String>,
    resource_source: Option<String>,
    state: String,
}

impl Asset {
    fn parent_of(&self, other: &Self) -> bool {
        self.kind.as_deref() == Some("node")
            && matches!(other.kind.as_deref(), Some("vm" | "container"))
            && self.pve_instance.as_ref().is_some_and(|s| !s.is_empty())
            && self.pve_instance == other.pve_instance
            && other.node.as_deref().is_some_and(|node| {
                !node.is_empty() && node == self.node.as_deref().unwrap_or(&self.name)
            })
    }
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Relation {
    Guest,
    Hosted,
    Dependent,
    Provider,
    Peer,
}

#[derive(Serialize, JsonSchema)]
struct Link {
    relation: Relation,
    basis: String,
    id: String,
    name: String,
    host: Option<String>,
    project: Option<String>,
    state: String,
}

#[derive(Serialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct Impact {
    captured_at: String,
    links: Vec<Link>,
    notes: BTreeSet<String>,
    dashboard_clients: Option<usize>,
    owner_runs: Option<i64>,
    host_jobs: Option<i64>,
}

impl Impact {
    fn add(&mut self, item: &Asset, relation: Relation, basis: &str) {
        if self
            .links
            .iter()
            .any(|link| link.id == item.id && link.project == item.project)
        {
            return;
        }
        self.links.push(Link {
            relation,
            basis: basis.to_owned(),
            id: item.id.clone(),
            name: item.name.clone(),
            host: item.host.clone(),
            project: item.project.clone(),
            state: item.state.clone(),
        });
    }
    fn note(&mut self, text: &str) {
        self.notes.insert(text.to_owned());
    }
}

struct Focus<'a> {
    restart: bool,
    host: Option<&'a Asset>,
    app: Option<&'a Asset>,
    unit: Option<String>,
}

fn unique<'a>(mut rows: impl Iterator<Item = &'a Asset>) -> Option<&'a Asset> {
    let one = rows.next()?;
    rows.next().is_none().then_some(one)
}

// Read in the dispatch transaction. A shared node name is not sufficient
// to assign a guest to a Proxmox instance.
pub(crate) async fn running_guests(
    db: &mut sqlx::PgConnection,
    host: &str,
) -> Result<Vec<String>, Error> {
    let hosts = sqlx::query_scalar::<_,sqlx::types::Json<Vec<Asset>>>(
        "SELECT value->'hosts' FROM operation_snapshots
         WHERE key='infrastructure.inventory' AND jsonb_typeof(value->'hosts')='array'
           AND captured_at BETWEEN statement_timestamp()-interval '3 minutes' AND statement_timestamp()"
    ).fetch_optional(db).await?;
    let Some(hosts) = hosts else {
        return Ok(Vec::new());
    };
    let Some(parent) = unique(hosts.iter().filter(|h| h.host.as_deref() == Some(host)))
    else {
        return Ok(Vec::new());
    };
    Ok(hosts
        .iter()
        .filter(|guest| guest.state == "healthy" && parent.parent_of(guest))
        .filter_map(|guest| guest.host.clone())
        .collect())
}

impl Inventory {
    fn host(&self, source: &str) -> Option<&Asset> {
        unique(self.hosts.iter().filter(|h| {
            h.host
                .as_deref()
                .is_some_and(|name| name.eq_ignore_ascii_case(source))
        }))
    }
    fn project(
        &self,
        focus: Focus<'_>,
        homelab: bool,
    ) -> (Impact, Vec<String>, bool, bool) {
        let mut result = Impact {
            captured_at: self.captured_at.to_rfc3339(),
            ..Impact::default()
        };
        let mut hosts = Vec::new();
        if let Some(host) = focus.host {
            hosts.push(host);
            if focus.app.is_some() || focus.unit.is_some() {
                result.add(host, Relation::Provider, "Host");
            } else {
                for other in &self.hosts {
                    if host.parent_of(other) {
                        hosts.push(other);
                        result.add(other, Relation::Guest, "Proxmox guest");
                    } else if other.parent_of(host) {
                        result.add(other, Relation::Provider, "Proxmox node");
                    }
                }
            }
        }
        let sources = hosts
            .iter()
            .filter_map(|h| {
                h.host
                    .as_deref()
                    .filter(|s| !s.is_empty() && self.host(s).is_some())
            })
            .collect::<Vec<_>>();
        if sources.len() != hosts.len() || sources.is_empty() {
            result
                .note("Some host identities could not be matched to a unique exporter.");
        }
        let reboot = focus.unit.is_none() && focus.app.is_none();
        for app in &self.applications {
            if let Some(source) = app.host.as_deref()
                && sources.contains(&source)
                && (reboot
                    || homelab
                        && focus
                            .unit
                            .as_deref()
                            .is_some_and(|unit| site::belongs(app, source, unit)))
            {
                result.add(
                    app,
                    Relation::Hosted,
                    if reboot {
                        "Hosted here"
                    } else {
                        "Service unit"
                    },
                );
            }
        }
        let (dashboard, mira) = if homelab {
            site::connect(self, &focus, &sources, &mut result)
        } else {
            (false, false)
        };
        if focus.unit.is_some()
            && !result
                .links
                .iter()
                .any(|link| !matches!(link.relation, Relation::Provider))
        {
            result.note("No monitored application is mapped to this unit.");
        }
        (
            result,
            sources
                .iter()
                .map(|host| format!("updates:{}", host.to_ascii_lowercase()))
                .collect(),
            dashboard,
            mira,
        )
    }
}

pub(super) async fn read(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let Request { kind, id, revision } = serde_json::from_value(input)?;
    if id.is_empty()
        || id.chars().count() > 1024
        || matches!(kind, Kind::Restart) != revision.is_some()
    {
        return Err(Error::bad(
            "Select one current resource or a versioned restart plan.",
        ));
    }
    let unavailable =
        || Error::bad("Refresh the inventory and select the current resource.");
    let saved = inventory::read(pool).await?.ok_or_else(unavailable)?;
    let data: Inventory = Inventory::deserialize(saved.as_ref())?;
    let age = Utc::now() - data.captured_at;
    if age < Duration::zero() || age > Duration::minutes(3) {
        return Err(unavailable());
    }
    let focus = match kind {
        Kind::Host => Focus {
            restart: false,
            host: Some(
                unique(data.hosts.iter().filter(|h| h.id == id))
                    .ok_or_else(unavailable)?,
            ),
            app: None,
            unit: None,
        },
        Kind::Application => {
            let app = unique(data.applications.iter().filter(|a| a.id == id))
                .ok_or_else(unavailable)?;
            Focus {
                restart: false,
                host: app.host.as_deref().and_then(|name| data.host(name)),
                app: Some(app),
                unit: None,
            }
        }
        Kind::Restart => {
            if !crate::has_grant("updates:read") {
                return Err(Error::forbidden("Restart plan access required."));
            }
            let list = maintenance::plans::list(pool, json!({})).await?;
            let plan = list
                .as_array()
                .into_iter()
                .flatten()
                .find(|p| {
                    p["target"] == id && p["revision"].as_str() == revision.as_deref()
                })
                .ok_or_else(|| {
                    Error::bad("The restart plan changed. Review it again.")
                })?;
            let host = data
                .host(plan["source"].as_str().ok_or_else(unavailable)?)
                .ok_or_else(unavailable)?;
            let unit = match plan["kind"].as_str() {
                Some("host") => None,
                Some("service") => {
                    Some(plan["unit"].as_str().ok_or_else(unavailable)?.to_owned())
                }
                _ => return Err(unavailable()),
            };
            Focus {
                restart: true,
                host: Some(host),
                app: None,
                unit,
            }
        }
    };
    let homelab = std::env::var("HOMELAB_DASHBOARD_MAINTENANCE_PROFILE").as_deref()
        == Ok("homelab");
    let (mut result, keys, dashboard, mira) = data.project(focus, homelab);
    if dashboard && !crate::is_external() {
        result.dashboard_clients = crate::events::recent_dashboard_clients();
    }
    if mira && crate::has_grant("mira:runs:read") && !crate::is_machine() {
        result.owner_runs=Some(sqlx::query_scalar("SELECT count(*) FROM mira_runs WHERE owner=$1 AND state='running' AND lease_expires_at>now()").bind(owner).fetch_one(pool).await?);
    }
    if !keys.is_empty() && crate::has_grant("jobs:read") {
        result.host_jobs=Some(sqlx::query_scalar("SELECT count(*) FROM job_runs WHERE state='running' AND lease_expires_at>now() AND resource_keys && $1::text[]").bind(keys).fetch_one(pool).await?);
    }
    Ok(json!(result))
}
