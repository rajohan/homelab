pub(super) mod admission;
pub(crate) use admission::reviewed_service;
pub(in crate::ops) mod batch;
pub(in crate::ops) mod checks;
pub(in crate::ops) mod coordinator;
mod discovered;
mod evidence;
pub(super) mod plans;
mod recipe;
pub(in crate::ops) mod restart;
pub(in crate::ops) mod worker;
use super::{jobs::MESSAGE, object, sha256, updates::config::Target};
use crate::Error;
use chrono::{DateTime, SecondsFormat};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Postgres, QueryBuilder};
use std::collections::HashMap;
use uuid::Uuid;

// Missing optional fields take their schema default. Explicit null is accepted only
// by fields whose wire type is nullable.
fn optional_field<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

const NOTIFIED: &str = "ops_notifications_restartBatch";
pub(super) fn is_status(op: &str) -> bool {
    matches!(
        op,
        NOTIFIED
            | "ops_maintenance_plans"
            | "ops_maintenance_controllerStatus"
            | "ops_maintenance_batchStatus"
    )
}
pub(super) fn schema(op: &str) -> Value {
    if op == "ops_maintenance_plans" {
        return object(json!({}), &[]);
    }
    object(
        json!({"id":{"type":"string","format":"uuid"}}),
        if op == NOTIFIED { &["id"] } else { &[] },
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    id: Option<Uuid>,
}

pub(super) async fn read(
    pool: &PgPool,
    actor: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    if op == "ops_maintenance_plans" {
        return plans::list(pool, input).await;
    }
    let Selection { id } = serde_json::from_value(input)?;
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    if op == "ops_maintenance_controllerStatus" {
        let row: Option<Value> = sqlx::query_scalar(
            "SELECT jsonb_build_object('label',value->>'label','phase',value->>'phase','started',to_timestamp((value->>'started')::bigint)::text)
             FROM operation_snapshots WHERE starts_with(key,'maintenance.proxmox.run:')
             AND ($1::uuid IS NULL OR (key='maintenance.proxmox.run:'||$1::text AND value->>'actor'=$2))
             ORDER BY (value->>'started')::bigint DESC,key DESC LIMIT 1")
            .bind(id).bind(actor).fetch_optional(&mut *tx).await?;
        tx.commit().await?;
        return Ok(json!(row));
    }
    let snapshot: Option<Value> = if op == NOTIFIED {
        let id = id.ok_or_else(|| Error::bad("Select a restart notification."))?;
        sqlx::query_scalar("SELECT value FROM operation_snapshots s WHERE s.key='maintenance.batch:'||$1::text AND EXISTS (
            SELECT FROM dashboard_notifications n WHERE n.source='maintenance' AND n.source_key='restart-batch:'||$1::text
            AND n.severity='warning' AND n.destination='jobs' AND (n.recipient IS NULL OR n.recipient=$2))")
            .bind(id.to_string()).bind(actor).fetch_optional(&mut *tx).await?
    } else {
        let linked = match id {
            Some(parent) => super::activity::agent_jobs(&mut tx, actor, id)
                .await?
                .contains_key(&parent),
            None => false,
        };
        sqlx::query_scalar("SELECT value FROM operation_snapshots s WHERE starts_with(key,'maintenance.batch:')
            AND ($1::uuid IS NULL OR (key='maintenance.batch:'||$1::text AND (value->>'actor'=$2 OR
            (value->>'actor'='system:updates' AND EXISTS(SELECT FROM job_runs WHERE id=(s.value->>'parent')::uuid AND (requested_by=$2 OR ($3 AND id=$1)))))))
            ORDER BY (value->>'phase'='running') DESC,(value->>'phase'='waiting') DESC,captured_at DESC,key DESC LIMIT 1")
            .bind(id).bind(actor).bind(linked).fetch_optional(&mut *tx).await?
    };
    let result = match snapshot {
        Some(batch) => progress(&mut tx, &batch, op != NOTIFIED && id.is_some()).await?,
        None => Value::Null,
    };
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn messages(
    conn: &mut PgConnection,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, String>, Error> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut query = QueryBuilder::<Postgres>::new("SELECT id,coalesce(");
    query.push(MESSAGE).push(",CASE WHEN state='running' THEN 'Running the restart.' ELSE 'Checking the result.' END) FROM job_runs WHERE id=ANY(").push_bind(ids).push(")");
    Ok(query
        .build_query_as()
        .fetch_all(conn)
        .await?
        .into_iter()
        .collect())
}

pub(super) fn active_step<'a>(
    step: &Value,
    messages: &'a HashMap<Uuid, String>,
) -> Option<(String, &'a str)> {
    let message = match step["state"].as_str()? {
        "waiting" if step["reason"] == plans::BACKUP_WAIT => plans::BACKUP_WAIT,
        "waiting" if step["reason"] == plans::MAIN_WAIT => plans::MAIN_WAIT,
        "waiting" if step["waitingSince"].as_i64().is_some_and(|t| t != 0) => {
            "Waiting for a fresh restart check."
        }
        "running" => child(step)
            .and_then(|id| messages.get(&id))
            .map(String::as_str)
            .unwrap_or(if step["channel"] == "controller" {
                "Awaiting Proxmox verification."
            } else {
                "Checking the restart result."
            }),
        _ => return None,
    };
    Some((label(step), message))
}
fn child(step: &Value) -> Option<Uuid> {
    step["child"].as_str()?.parse().ok()
}

pub(super) struct RestartChecks(std::collections::HashSet<Uuid>);

impl RestartChecks {
    /// A child job can expire in the queue without ever issuing a restart.
    pub(super) async fn load<'a>(
        conn: &mut PgConnection,
        steps: impl Iterator<Item = &'a Value>,
    ) -> Result<Self, Error> {
        let ids = steps
            .filter(|s| {
                s["channel"] == "job" && s["state"] == "failed" && s["notStarted"] != true
            })
            .filter_map(child)
            .collect::<Vec<_>>();
        let expired = if ids.is_empty() {
            Default::default()
        } else {
            sqlx::query_scalar("SELECT id FROM job_runs WHERE id=ANY($1)
                AND (starts_with(action,'maintenance.reported.') OR starts_with(action,'maintenance.restart.'))
                AND state='failed' AND attempt=1 AND NOT retry_safe AND results='[]'::jsonb AND started_at>created_at+interval '5 minutes'")
                .bind(&ids).fetch_all(&mut *conn).await?.into_iter().collect()
        };
        Ok(Self(expired))
    }
    pub(super) fn attempted(&self, step: &Value) -> bool {
        step["notStarted"] != true && child(step).is_some_and(|id| !self.0.contains(&id))
    }
    pub(super) fn reason<'a>(&self, step: &'a Value) -> &'a str {
        if child(step).is_some_and(|id| self.0.contains(&id)) {
            "Confirmation expired in the worker queue before the restart was sent."
        } else {
            step["reason"].as_str().unwrap_or("Review restart status.")
        }
    }
}
fn label(step: &Value) -> String {
    format!(
        "{} · {}",
        step["hostLabel"].as_str().unwrap_or_default(),
        step["label"].as_str().unwrap_or_default()
    )
}

async fn progress(
    conn: &mut PgConnection,
    batch: &Value,
    live: bool,
) -> Result<Value, Error> {
    let steps = batch["steps"]
        .as_array()
        .ok_or_else(|| Error::conflict("Invalid restart batch."))?;
    let running = steps
        .iter()
        .filter(|s| live && s["channel"] == "job" && s["state"] == "running")
        .filter_map(child)
        .collect::<Vec<_>>();
    let checks = RestartChecks::load(conn, steps.iter()).await?;
    let messages = messages(conn, &running).await?;
    let mut failed = 0;
    let mut skipped = Vec::new();
    let mut follow_up = Vec::new();
    let mut active = Vec::new();
    let mut descriptions = Vec::new();
    let mut completed = 0;
    let mut pending = 0;
    for step in steps {
        if let Some((target, message)) = active_step(step, &messages) {
            descriptions.push(json!({"target":target,"message":message}));
        }
        match step["state"].as_str() {
            Some("done") => completed += 1,
            Some("waiting") => pending += 1,
            Some("running") => active.push(step["label"].as_str().unwrap_or_default()),
            Some("failed" | "skipped") => {
                let reason = checks.reason(step);
                let target =
                    sha256(&serde_json::to_vec(&[&step["host"], &step["unit"]])?);
                let details =
                    json!({"target":target, "label":label(step), "reason":reason});
                if step["state"] == "skipped" {
                    skipped.push(details);
                } else {
                    if checks.attempted(step) {
                        failed += 1;
                    }
                    follow_up.push(details);
                }
            }
            _ => return Err(Error::conflict("Unknown restart step state.")),
        }
    }
    let requested = batch["requested"]
        .as_i64()
        .and_then(DateTime::from_timestamp_millis)
        .ok_or_else(|| Error::conflict("Invalid restart timestamp."))?;
    Ok(
        json!({"id":batch["id"],"phase":batch["phase"],"requestedAt":requested.to_rfc3339_opts(SecondsFormat::Millis,true),
        "total":steps.len(),"completed":completed,"skipped":skipped.len(),"skippedServices":skipped,
        "failed":failed,"notAttempted":follow_up.len()-failed,"followUp":follow_up,"pending":pending,
        "active":(!active.is_empty()).then(||active.join(" · ")),"activeSteps":descriptions}),
    )
}

/// Export the exact recipes this controller is allowed to execute during provisioning.
pub(crate) fn host_authorities(connection: &str) -> Result<Value, Error> {
    let connections = super::updates::config::load()?.targets;
    let recipes = recipe::load(&connections)?;
    let selected: Vec<_> = recipes
        .into_iter()
        .filter(|r| {
            r.proxmox
                .as_ref()
                .is_some_and(|p| p.connection == connection)
                || r.physical_node == Some(true) && r.connection == connection
        })
        .collect();
    if selected.is_empty() {
        return Err(Error::missing(
            "No maintenance controller uses this connection.",
        ));
    }
    Ok(serde_json::to_value(selected)?)
}

/// Produce the local allowlist, including configured service aliases handled by their own recipe.
pub(crate) fn local_authorities(connection: &str) -> Result<Value, Error> {
    let connections = super::updates::config::load()?.targets;
    let endpoint = connections
        .iter()
        .find(|c| c.id == connection)
        .ok_or_else(|| Error::missing("Unknown maintenance connection."))?;
    let recipes = recipe::load(&connections)?
        .into_iter()
        .filter(|r| {
            r.home_assistant != Some(true)
                && connections
                    .iter()
                    .any(|c| c.id == r.connection && c.same_endpoint(endpoint))
        })
        .collect::<Vec<_>>();
    if recipes.is_empty() {
        return Err(Error::missing(
            "No local maintenance recipes use this host.",
        ));
    }
    Ok(serde_json::to_value(recipes)?)
}

pub(crate) fn ha_authorities(connection: &str) -> Result<Value, Error> {
    use super::updates::config::{self, Driver};
    let connections = config::load()?.targets;
    let selected = connections
        .iter()
        .find(|c| c.id == connection)
        .ok_or_else(|| Error::missing("Unknown Home Assistant connection."))?;
    let Driver::HomeAssistant {
        vmid,
        guest,
        tls_server_name,
        ..
    } = &selected.driver
    else {
        return Err(Error::bad("Expected a Home Assistant connection."));
    };
    let recipes = recipe::load(&connections)?
        .into_iter()
        .filter(|r| r.home_assistant == Some(true) && r.connection == connection)
        .collect::<Vec<_>>();
    if recipes.is_empty() {
        return Err(Error::missing(
            "No Home Assistant maintenance recipes use this connection.",
        ));
    }
    Ok(
        json!({"guest":{"vmid":vmid,"guest":guest},"tlsServerName":tls_server_name,"targets":recipes}),
    )
}

pub(super) fn plans_schema() -> Value {
    crate::mcp::serialized_schema::<Vec<plans::Plan>>()
}

/// Who restarts the unit of a service plan.
pub(in crate::ops) enum Restart {
    /// The worker, which verifies the restart itself.
    Worker,
    /// Proxmox while jobs are paused, because the worker depends on the unit.
    Proxmox,
    /// Nobody from the dashboard, for this reason.
    External(String),
}

/// Resolve the policy once per configuration request, against that request's connections.
pub(in crate::ops) struct RestartPlans<'a> {
    connections: &'a [Target],
    recipes: Vec<recipe::Recipe>,
}

impl<'a> RestartPlans<'a> {
    pub fn load(connections: &'a [Target]) -> Result<Self, Error> {
        Ok(Self {
            connections,
            recipes: recipe::load(connections)?,
        })
    }

    /// Service plans can use a different connection to the same endpoint.
    fn service(
        &self,
        host: &Target,
        unit: &str,
    ) -> Option<(&recipe::Recipe, &'a Target)> {
        self.recipes.iter().find_map(|r| {
            if r.kind != recipe::Kind::Service || r.service.as_deref() != Some(unit) {
                return None;
            }
            self.connections
                .iter()
                .find(|t| t.id == r.connection && t.same_endpoint(host))
                .map(|t| (r, t))
        })
    }

    /// Prefer the exact host connection over an alias of the same endpoint.
    fn owner(&self, host: &Target) -> Option<&recipe::Recipe> {
        let mut hosts = self.recipes.iter().filter(|r| r.kind == recipe::Kind::Host);
        hosts.clone().find(|r| r.connection == host.id).or_else(|| {
            hosts.find(|r| {
                self.connections
                    .iter()
                    .any(|t| t.id == r.connection && t.same_endpoint(host))
            })
        })
    }

    pub fn restart(&self, host: &Target, unit: &str) -> Option<Restart> {
        let (r, _) = self.service(host, unit)?;
        Some(if r.worker_independent {
            Restart::Worker
        } else if r.proxmox.is_some() {
            Restart::Proxmox
        } else {
            Restart::External(
                r.external_reason
                    .clone()
                    .unwrap_or_else(|| "Restart this unit outside the dashboard.".into()),
            )
        })
    }

    /// Keep the configured connection order and include each critical peer only once.
    pub fn peers(&self, host: &Target) -> Vec<&'a Target> {
        let ids =
            self.recipes
                .iter()
                .filter(|r| {
                    r.lock_connections.is_some()
                        && (r.connection == host.id
                            || r.kind == recipe::Kind::Host
                                && self.connections.iter().any(|c| {
                                    c.id == r.connection && c.same_endpoint(host)
                                }))
                })
                .flat_map(|r| r.lock_connections.iter().flatten().map(String::as_str))
                .collect::<Vec<_>>();
        self.connections
            .iter()
            .filter(|t| ids.contains(&t.id.as_str()) && !t.same_endpoint(host))
            .collect()
    }
}
