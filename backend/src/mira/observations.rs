use super::*;
use chrono::{SecondsFormat, Utc};
use sqlx::Row;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}
pub(super) const OPS: &[Operation] = &[Operation::new::<Empty>(
    "mira_dashboard_state",
    "Read recorded incidents, recent jobs, per-host restarts, installed Homelab container versions and the last successful backup per task. The results include timestamps and stale flags.",
    "mira:observations:read",
)];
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
) -> Result<Value, Error> {
    let row=sqlx::query("SELECT captured_at::text, captured_at<now()-interval '3 minutes' AS stale, jsonb_array_length(value->$2::text)::bigint AS total, ARRAY(SELECT v FROM jsonb_array_elements(value->$2::text) v LIMIT 100) AS rows FROM operation_snapshots WHERE key=$1 AND jsonb_typeof(value->$2::text)='array'").bind(key).bind(field).fetch_optional(pool).await?;
    Ok(match row {
        None => Value::Null,
        Some(row) => {
            json!({"capturedAt":row.get::<String,_>("captured_at"),"stale":row.get::<bool,_>("stale"), "total":row.get::<i64,_>("total"),"items":row.get::<Vec<Value>,_>("rows").iter().map(|v|project(v,columns)).collect::<Vec<_>>()})
        }
    })
}
async fn restart_checks(pool: &PgPool) -> Result<Value, Error> {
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
            .map(|s| json!({"unit":s["unit"],"required":true}))
            .take(33)
            .collect();
        let cut = measured && pending.len() > 32;
        pending.truncate(32);
        items.push(json!({"target":r.get::<String,_>("target"),"capturedAt":r.get::<String,_>("captured_at"),"stale":stale,"serviceEvidence":if incomplete{json!("incomplete")}else{fleet["evidence"].clone()},"rebootRequired":if stale{None}else{r.get::<Option<Value>,_>("reboot")},"services":measured.then_some(pending),"servicesTruncated":cut}));
    }
    Ok(json!({"items":items,"truncated":truncated}))
}
pub(super) async fn read(pool: &PgPool, input: Value) -> Result<Value, Error> {
    let _: Empty = serde_json::from_value(input)?;
    let (hosts, backups, restarts, mut containers, incidents, jobs, snapshots) = tokio::try_join!(
        inventory(
            pool,
            "infrastructure.inventory",
            "hosts",
            &["name", "kind", "node", "state"]
        ),
        inventory(
            pool,
            "backups",
            "backups",
            &[
                "host",
                "task",
                "state",
                "lastSuccessAt",
                "lastFailureAt",
                "maximumAgeSeconds"
            ]
        ),
        restart_checks(pool),
        rows(pool, include_str!("observation_containers.sql")),
        rows(
            pool,
            "SELECT to_jsonb(i) FROM (SELECT name,host,service,severity,state,observed_at FROM operational_incidents WHERE state='active' ORDER BY observed_at DESC LIMIT 30) i"
        ),
        rows(
            pool,
            "SELECT to_jsonb(j) FROM (SELECT id,label,state,created_at,finished_at FROM job_runs ORDER BY id DESC LIMIT 30) j"
        ),
        rows(
            pool,
            "SELECT to_jsonb(s) FROM (SELECT key,captured_at FROM operation_snapshots ORDER BY key LIMIT 50) s"
        )
    )?;
    let cut = containers.len() > 100;
    containers.truncate(100);
    Ok(
        json!({"observedAt":Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true),"incidents":incidents,"jobs":jobs,"snapshots":snapshots,"hosts":hosts,"backups":backups,"hostRestartChecks":restarts,"installedHomelabContainers":{"items":containers,"truncated":cut}}),
    )
}
async fn rows(pool: &PgPool, query: &'static str) -> Result<Vec<Value>, Error> {
    Ok(sqlx::query_scalar(query).fetch_all(pool).await?)
}
