//! Recovery observations are independent. A verified copy never implies
//! successful restoration, valid credentials or a working replacement host.
use super::{
    empty,
    responses::{
        monitoring::{BackupGroup, Verification},
        updates::HostFiles,
    },
    runtime::backups,
    snapshots,
    updates::configuration,
};
use crate::Error;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashMap;

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Alignment {
    Current,
    Drift,
    Restart,
    Unknown,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Inputs {
    checked_at: DateTime<Utc>,
    alignment: Alignment,
    external: Option<bool>,
    runtime: Option<bool>,
}

#[derive(Serialize, JsonSchema)]
struct Exercise {
    date: String,
    scope: String,
    source: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Readiness {
    task_id: String,
    group: String,
    group_id: Option<String>,
    host: Option<String>,
    backup: Option<String>,
    latest_at: Option<String>,
    verification: Option<Verification>,
    catalog_current: bool,
    inputs: Option<Inputs>,
    instructions: Option<String>,
    exercise: Option<Exercise>,
    replacement_tested_at: Option<String>,
}

// These are the exact checks in the dated drill log. Keep them bound to
// both host and PBS group. Do not transfer evidence to a reused guest ID.
fn exercise(group: &str, host: &str) -> Option<Exercise> {
    let scope = match (group, host) {
        ("host/pve", "pve") => {
            "Recovered ten guest definitions, storage and datacenter settings. Checked the cluster configuration database offline."
        }
        ("host/sentinel", "sentinel") => {
            "Restored eight files including DNS failover and UPS settings. Matched the files and checked DNS independently."
        }
        ("vm/106", "db") => {
            "Restored two Dashboard dumps from DB snapshots into isolated PostgreSQL on Main. Checked record digests, access and upgrades."
        }
        ("vm/101", "main") => {
            "Compared 320 uploaded originals from the Main snapshot with the restored database. All sizes and hashes matched."
        }
        ("vm/103", "mesh") => {
            "Booted a restored disk without networking. Rebuilt managed files, rebooted and checked local services."
        }
        _ => return None,
    };
    let source = if host == "mesh" {
        "mesh-boot-from-pbs-14-december"
    } else {
        "selective-pbs-recovery-14-december"
    };
    Some(Exercise {
        date: "2026-12-14".into(),
        scope: scope.into(),
        source: format!(
            "https://github.com/rajohan/homelab/blob/ab073f7c88eb8c0063bf7d4f2e5fae620267d52e/docs/2.0.md#{source}"
        ),
    })
}

fn instructions(host: &str) -> Option<String> {
    Some(match host{
        "pve"=>"Restore cluster and storage settings, bridges and guest definitions. Check startup order and DNS before reconnecting guests.",
        "sentinel"=>"Check DNS independently and verify UPS signals, shutdown order and automatic recovery.",
        "adguard"=>"Restore filtering and sync settings. Check DNS answers and failover with the second resolver available.",
        "main"=>"Pair original uploads and workspace checkpoints with the DB recovery point. Keep workers isolated until ownership and provider sessions are confirmed.",
        "db"=>"Provision roles and extensions, restore each database and check ownership, grants, schema, pool access and known records.",
        "edge"=>"Check routing and certificates. Verify sign-in and access denial with Dashboard offline.",
        "mesh"=>"Restore machine identity separately. Test DNS and intended routes from a client.",
        "monitor"=>"Check monitoring state, fresh samples, log intake and isolated alert routing.",
        "nas"=>"Check storage mappings, shares, ownership and a file checksum before enabling clients.",
        "nextcloud"=>"Pair the database with files and shared NAS data. Check app versions, mounts and a sample download.",
        "pbs"=>"Recover datastore access and keys independently. Restore one guest in isolation and verify its contents.",
        "homeassistant"|"ha"=>"Restore the appliance separately. Check configuration and device mappings with automations isolated.",
        _=>return None
    }.into())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Guest {
    kind: String,
    state: Option<String>,
    guest_id: Option<String>,
    host: Option<String>,
}

fn identify(guests: &[Guest], group: &str) -> Option<String> {
    let (kind, id) = group.split_once('/')?;
    let (expected, prefix) = match kind {
        "host" => return Some(id.to_owned()),
        "ct" => ("container", "lxc/"),
        "vm" => ("vm", "qemu/"),
        _ => return None,
    };
    let mut matching = guests.iter().filter(|g| {
        g.kind == expected
            && g.guest_id.as_deref().and_then(|v| v.strip_prefix(prefix)) == Some(id)
    });
    let first = matching.next()?;
    if matching.next().is_some()
        || !matches!(first.state.as_deref(), Some("healthy" | "stopped"))
    {
        return None;
    }
    first
        .host
        .as_ref()
        .filter(|v| !v.is_empty())
        .map(|v| v.to_ascii_lowercase())
}

fn inputs(host: &str, report: &Value, at: DateTime<Utc>) -> Option<Inputs> {
    let value: HostFiles = HostFiles::deserialize(report).ok()?;
    let alignment = if configuration::has_drift(host, &value) {
        Alignment::Drift
    } else if configuration::catalog_match(host, &value) != Some(true) {
        Alignment::Unknown
    } else if !value.restart_required.is_empty() {
        Alignment::Restart
    } else {
        Alignment::Current
    };
    Some(Inputs {
        checked_at: at,
        alignment,
        external: value.external_inputs_present,
        runtime: value.runtime_secrets_present,
    })
}

pub(super) async fn read(pool: &PgPool, input: Value) -> Result<Value, Error> {
    empty(&input)?;
    if std::env::var("HOMELAB_DASHBOARD_MAINTENANCE_PROFILE").as_deref() != Ok("homelab")
    {
        return Ok(json!([]));
    }
    let catalog = snapshots::catalog_configured();
    let metrics = snapshots::configured("HOMELAB_DASHBOARD_METRICS_URL");
    // Read the related observations in one statement. Never fetch the
    // individual snapshot manifest or expose host paths in this projection.
    let rows=sqlx::query_as::<_,(String,DateTime<Utc>,Option<Value>)>(
        "SELECT key,captured_at,CASE key WHEN 'backups' THEN value->'backups'
          WHEN 'backups.catalog' THEN value->'groups'
          WHEN 'infrastructure.inventory' THEN value->'hosts'
          ELSE value->'report' END
         FROM operation_snapshots WHERE captured_at<=now() AND (
           ($1 AND key='backups.catalog' AND captured_at>now()-interval '15 minutes')
           OR ($2 AND key='backups' AND captured_at>now()-interval '3 minutes')
           OR ($3 AND key='infrastructure.inventory' AND captured_at>now()-interval '3 minutes')
           OR ($4 AND starts_with(key,'configuration:') AND captured_at>now()-interval '2 hours'
              AND value->>'error' IS NULL AND jsonb_typeof(value->'report')='object'))"
    ).bind(catalog).bind(metrics).bind(metrics && crate::has_grant("infrastructure:read")).bind(crate::has_grant("updates:read")).fetch_all(pool).await?;
    let mut groups = None;
    let mut guests = Vec::new();
    let mut tasks = Value::Null;
    let mut files = HashMap::new();
    for (key, at, value) in rows {
        let Some(value) = value else { continue };
        match key.as_str() {
            "backups.catalog" => {
                groups = serde_json::from_value::<Vec<BackupGroup>>(value).ok()
            }
            "backups" => tasks = value,
            "infrastructure.inventory" => {
                guests = serde_json::from_value(value).unwrap_or_default()
            }
            _ => {
                if let Some(host) = key.strip_prefix("configuration:")
                    && let Some(data) = inputs(host, &value, at)
                {
                    files.insert(host.to_owned(), data);
                }
            }
        }
    }
    let mut result = Vec::new();
    for (identity, task) in backups::PBS_BACKUPS {
        let Some((store, group)) = identity.split_once(':') else {
            continue;
        };
        let host = identify(&guests, group);
        let name = host.as_deref().unwrap_or_default();
        let task_id = backups::task_id("pbs", task)?;
        let backup = tasks
            .as_array()
            .into_iter()
            .flatten()
            .find(|r| r["id"] == task_id)
            .and_then(|r| r["state"].as_str())
            .map(str::to_owned);
        let current = groups.as_ref().into_iter().flatten().find(|r| {
            r.datastore == store
                && r.namespace.is_empty()
                && r.name == group
                && r.summary.as_ref().and_then(|s| s.task_id.as_ref()) == Some(&task_id)
        });
        let latest = current.filter(|g| {
            g.snapshot_count > 0
                && g.latest_at
                    .parse::<DateTime<Utc>>()
                    .is_ok_and(|t| t <= Utc::now())
        });
        result.push(Readiness {
            group_id: current.map(|r| r.id.clone()),
            group: group.into(),
            task_id,
            backup,
            latest_at: latest.map(|r| r.latest_at.clone()),
            verification: latest
                .and_then(|r| r.summary.as_ref())
                .map(|s| s.latest_verification),
            catalog_current: groups.is_some(),
            inputs: files.remove(name),
            instructions: instructions(name),
            exercise: exercise(group, name),
            replacement_tested_at: None,
            host,
        });
    }
    Ok(json!(result))
}
