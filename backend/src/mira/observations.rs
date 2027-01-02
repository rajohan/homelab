use super::*;
use chrono::{SecondsFormat, Utc};
use serde::Serialize;
use sqlx::Row;

pub(super) const OPS: &[Operation] = &[Operation::new::<Empty>(
    "mira_dashboard_state",
    "Read stored health and freshness. API clients need each area's read permission for named observations. A restricted section is unknown, not healthy. The pbs-verification task covers the scheduled PBS job. lastSuccessfulSnapshotCheck covers one dashboard-requested copy. Neither proves a restore.",
    "mira:observations:read",
)];
const HOST_FIELDS: &[&str] = &["name", "kind", "node", "state"];
const BACKUP_FIELDS: &[&str] = &[
    "host",
    "task",
    "state",
    "lastSuccessAt",
    "lastFailureAt",
    "maximumAgeSeconds",
];

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Inventory {
    captured_at: String,
    stale: bool,
    total: i64,
    items: Vec<Value>,
}

// The observation is a projection of a stored row. Older captures can lack a field.
fn inventory_schema(row: Value, fields: &[&str]) -> schemars::Schema {
    let mut inventory = crate::mcp::serialized_schema::<Inventory>();
    let properties: serde_json::Map<_, _> = fields
        .iter()
        .map(|key| {
            let field = row["properties"]
                .get(*key)
                .expect("field on the inventory row");
            ((*key).to_owned(), field.clone())
        })
        .collect();
    inventory["properties"]["items"]["items"] =
        json!({"type":"object","properties":properties,"additionalProperties":false});
    schemars::json_schema!({"anyOf":[inventory,{"type":"null"}]})
}
fn hosts_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    inventory_schema(crate::ops::host_row_schema(), HOST_FIELDS)
}
fn backups_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    inventory_schema(crate::ops::backup_row_schema(), BACKUP_FIELDS)
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Limited<T> {
    items: Vec<T>,
    truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    restricted: Option<bool>,
}

async fn visible<T>(
    allowed: bool,
    query: impl Future<Output = Result<Limited<T>, Error>>,
) -> Result<Limited<T>, Error> {
    if allowed {
        query.await
    } else {
        Ok(Limited {
            items: Vec::new(),
            truncated: false,
            restricted: Some(true),
        })
    }
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Service {
    unit: Option<String>,
    #[schemars(extend("const" = true))]
    required: bool,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RestartCheck {
    target: String,
    captured_at: String,
    stale: bool,
    service_evidence: Option<String>,
    reboot_required: Option<bool>,
    services: Option<Vec<Service>>,
    services_truncated: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct InstalledContainer {
    source: String,
    captured_at: Option<String>,
    stale: bool,
    container: Option<String>,
    image: String,
    version: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Incident {
    name: String,
    host: Option<String>,
    service: Option<String>,
    severity: String,
    state: String,
    observed_at: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Job {
    id: Uuid,
    label: String,
    state: String,
    created_at: String,
    finished_at: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    key: String,
    captured_at: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SnapshotCheck {
    job_id: Uuid,
    snapshot_created_at: String,
    finished_at: chrono::DateTime<Utc>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DashboardState {
    observed_at: String,
    /// Required grants for fields omitted from this summary.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    missing_permissions: Vec<&'static str>,
    incidents: Limited<Incident>,
    jobs: Limited<Job>,
    snapshots: Limited<Snapshot>,
    #[schemars(schema_with = "hosts_schema")]
    hosts: Option<Inventory>,
    #[schemars(schema_with = "backups_schema")]
    backups: Option<Inventory>,
    last_successful_snapshot_check: Option<SnapshotCheck>,
    host_restart_checks: Limited<RestartCheck>,
    installed_homelab_containers: Limited<InstalledContainer>,
}

pub(super) fn output_schema() -> Value {
    crate::mcp::serialized_schema::<DashboardState>()
}

fn project(row: &Value, fields: &[&str]) -> Value {
    Value::Object(
        fields
            .iter()
            .filter_map(|k| row.get(*k).map(|v| ((*k).to_owned(), v.clone())))
            .collect(),
    )
}
async fn inventory(
    pool: &PgPool,
    key: &str,
    field: &str,
    columns: &[&str],
) -> Result<Option<Inventory>, Error> {
    let row=sqlx::query("SELECT captured_at::text, captured_at<now()-interval '3 minutes' AS stale, jsonb_array_length(value->$2::text)::bigint AS total, ARRAY(SELECT v FROM jsonb_array_elements(value->$2::text) v LIMIT 100) AS rows FROM operation_snapshots WHERE key=$1 AND jsonb_typeof(value->$2::text)='array'").bind(key).bind(field).fetch_optional(pool).await?;
    Ok(row.map(|row| Inventory {
        captured_at: row.get("captured_at"),
        stale: row.get("stale"),
        total: row.get("total"),
        items: row
            .get::<Vec<Value>, _>("rows")
            .iter()
            .map(|v| project(v, columns))
            .collect(),
    }))
}
async fn restart_checks(pool: &PgPool) -> Result<Limited<RestartCheck>, Error> {
    let rows=sqlx::query("SELECT substring(key FROM length('maintenance:')+1) AS target, captured_at::text, captured_at<=now()-interval '2 minutes' AS stale, value#>'{observation,rebootRequired}' AS reboot,value#>'{observation,fleet}' AS fleet FROM operation_snapshots WHERE starts_with(key,'maintenance:') AND (value->'observation' ? 'fleet' OR value ? 'lastMeasured') ORDER BY key LIMIT 101").fetch_all(pool).await?;
    let truncated = rows.len() > 100;
    let mut items = vec![];
    for r in rows.into_iter().take(100) {
        let stale: bool = r.get("stale");
        let fleet = r.get::<Option<Value>, _>("fleet").unwrap_or_default();
        let measured = !stale && fleet["evidence"] == "measured";
        let services = fleet["services"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let incomplete = measured
            && services
                .iter()
                .any(|s| s.get("required") == Some(&Value::Null));
        let mut pending: Vec<_> = services
            .iter()
            .filter(|s| s.get("required").is_none_or(|v| v == true))
            .map(|s| Service {
                unit: s["unit"].as_str().map(str::to_owned),
                required: true,
            })
            .take(33)
            .collect();
        let cut = measured && pending.len() > 32;
        pending.truncate(32);
        items.push(RestartCheck {
            target: r.get("target"),
            captured_at: r.get("captured_at"),
            stale,
            service_evidence: if incomplete {
                Some("incomplete".into())
            } else {
                fleet["evidence"].as_str().map(str::to_owned)
            },
            reboot_required: if stale {
                None
            } else {
                r.get::<Option<Value>, _>("reboot")
                    .and_then(|v| v.as_bool())
            },
            services: measured.then_some(pending),
            services_truncated: cut,
        });
    }
    Ok(Limited {
        items,
        truncated,
        restricted: None,
    })
}
async fn snapshot_check(pool: &PgPool) -> Result<Option<SnapshotCheck>, Error> {
    let row = sqlx::query(
        "SELECT id, payload->>'createdAt' AS snapshot_created_at, finished_at
         FROM job_runs WHERE action='backups.control' AND payload->>'operation'='verify'
         AND state='succeeded' AND finished_at IS NOT NULL
         AND jsonb_typeof(payload->'createdAt')='string'
         ORDER BY finished_at DESC, id DESC LIMIT 1",
    )
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| SnapshotCheck {
        job_id: r.get("id"),
        snapshot_created_at: r.get("snapshot_created_at"),
        finished_at: r.get("finished_at"),
    }))
}

pub(super) async fn read(pool: &PgPool, input: Value) -> Result<Value, Error> {
    let _: Empty = serde_json::from_value(input)?;
    // Preserve the existing internal overview until the operator selects a
    // separate profile. After that even a paused profile limits named data.
    let scoped = if let Ok(run) = super::active_run() {
        super::dashboard::profile::exists(pool, run.owner()).await?
    } else {
        crate::is_machine()
    };
    let named = |grant: &str| !scoped || crate::has_grant(grant);
    let hosts = named("infrastructure:read");
    let backups = named("backups:read");
    let jobs = named("jobs:read");
    let updates = named("updates:read");
    let alerts = named("alerts:read");
    let missing_permissions = [
        (hosts, "infrastructure:read"),
        (backups, "backups:read"),
        (jobs, "jobs:read"),
        (updates, "updates:read"),
        (alerts, "alerts:read"),
    ]
    .into_iter()
    .filter_map(|(ok, name)| (!ok).then_some(name))
    .collect();
    let (hosts, backups, check, restarts, containers, incidents, jobs, snapshots) = tokio::try_join!(
        inventory(
            pool,
            "infrastructure.inventory",
            "hosts",
            if hosts { HOST_FIELDS } else { &["state"] }
        ),
        inventory(
            pool,
            "backups",
            "backups",
            if backups { BACKUP_FIELDS } else { &["state"] }
        ),
        async {
            if backups && jobs {
                snapshot_check(pool).await
            } else {
                Ok(None)
            }
        },
        visible(updates, restart_checks(pool)),
        visible(
            updates,
            rows(pool, include_str!("observation_containers.sql"), 100)
        ),
        visible(
            alerts,
            rows(
                pool,
                concat!(
                    "SELECT to_jsonb(i) FROM (SELECT name,host,service,severity,state,observed_at FROM operational_incidents WHERE state='active' ORDER BY ",
                    include_str!("../ops/incident_priority.sql"),
                    " DESC,id DESC LIMIT $1) i"
                ),
                30
            )
        ),
        visible(
            jobs,
            rows(
                pool,
                "SELECT to_jsonb(j) FROM (SELECT id,label,state,created_at,finished_at FROM job_runs ORDER BY id DESC LIMIT $1) j",
                30
            )
        ),
        // Snapshot keys can contain IDs from unrelated operations.
        visible(
            !scoped,
            rows(
                pool,
                "SELECT to_jsonb(s) FROM (SELECT key,captured_at FROM operation_snapshots ORDER BY key LIMIT $1) s",
                50
            )
        )
    )?;
    Ok(json!(DashboardState {
        observed_at: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        missing_permissions,
        incidents,
        jobs,
        snapshots,
        hosts,
        backups,
        last_successful_snapshot_check: check,
        host_restart_checks: restarts,
        installed_homelab_containers: containers,
    }))
}
async fn rows<T: serde::de::DeserializeOwned + Unpin + Send + 'static>(
    pool: &PgPool,
    query: &'static str,
    limit: u32,
) -> Result<Limited<T>, Error> {
    let records: Vec<sqlx::types::Json<T>> = sqlx::query_scalar(query)
        .bind(i64::from(limit) + 1)
        .fetch_all(pool)
        .await?;
    let limit = limit as usize;
    Ok(Limited {
        restricted: None,
        truncated: records.len() > limit,
        items: records.into_iter().take(limit).map(|row| row.0).collect(),
    })
}
