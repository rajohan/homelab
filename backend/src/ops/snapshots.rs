use super::{
    empty, object,
    page::{self, Cursor, Sort},
};
use crate::Error;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};

const BACKUP_FIELDS: &[&str] = &["created", "size", "verification", "protected"];
pub(super) fn schema(op: &str) -> Value {
    if op != "ops_backups_snapshots" {
        return object(json!({}), &[]);
    }
    let mut args = page::params(BACKUP_FIELDS);
    args["groupId"] = json!({"type":"string","pattern":"^[a-f0-9]{64}$"});
    object(args, &["groupId"])
}

pub(super) fn configured(key: &str) -> bool {
    std::env::var(key).is_ok_and(|s| !s.is_empty())
}
pub(super) fn catalog_configured() -> bool {
    configured("HOMELAB_DASHBOARD_PBS_URL") && configured("HOMELAB_DASHBOARD_PBS_TOKEN")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SnapshotPage {
    group_id: String,
    limit: Option<i32>,
    sort: Option<Sort>,
    cursor: Option<Cursor>,
}

async fn snapshots(pool: &PgPool, input: SnapshotPage) -> Result<Value, Error> {
    if input.group_id.len() != 64
        || !input
            .group_id
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err(Error::bad("Invalid backup group."));
    }
    let n = page::limit(input.limit)? as usize;
    let row:Option<(Value,bool)>=sqlx::query_as("SELECT value->'snapshots',captured_at<now()-interval '15 minutes' FROM operation_snapshots WHERE key='backups.catalog'")
        .fetch_optional(pool).await?;
    let (raw, stale) = row.unwrap_or((Value::Null, true));
    let mut list: Vec<&Value> = raw
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item["groupId"].as_str() == Some(input.group_id.as_str()))
        .collect();
    let sort = input.sort.unwrap_or_else(|| Sort::descending("created"));
    let key = match sort.id.as_str() {
        "created" => "createdAt",
        "size" => "sizeBytes",
        "verification" => "verification",
        "protected" => "protected",
        _ => return Err(Error::bad("Unknown backup sort column.")),
    };
    let unknown =
        (stale || !catalog_configured()) && matches!(key, "verification" | "protected");
    let next = page::inventory(&mut list, key, unknown, sort, input.cursor.as_ref(), n)?;
    Ok(json!({"snapshots":list,"stale":stale,"nextCursor":next}))
}

pub(super) async fn call(pool: &PgPool, op: &str, input: Value) -> Result<Value, Error> {
    if op == "ops_backups_snapshots" {
        return snapshots(pool, serde_json::from_value(input)?).await;
    }
    empty(&input)?;
    if op == "ops_infrastructure_summary" {
        return Ok(sqlx::query_scalar::<_, Value>(
            "SELECT value FROM operation_snapshots WHERE key='infrastructure'",
        )
        .fetch_optional(pool)
        .await?
        .unwrap_or(Value::Null));
    }
    let (key, seconds, configured) = match op {
        "ops_alerts_rules" => (
            "monitoring.rules",
            180,
            configured("HOMELAB_DASHBOARD_RULES_URL"),
        ),
        "ops_backups_inventory" => {
            ("backups", 180, configured("HOMELAB_DASHBOARD_METRICS_URL"))
        }
        "ops_backups_catalog" => ("backups.catalog", 900, catalog_configured()),
        _ => return Err(Error::missing("Unknown snapshot.")),
    };
    let row=sqlx::query("SELECT CASE WHEN key='backups.catalog' THEN value-'snapshots' ELSE value END AS inventory,captured_at<now()-$2*interval '1 second' AS stale FROM operation_snapshots WHERE key=$1")
        .bind(key).bind(seconds as f64).fetch_optional(pool).await?;
    let (mut inventory, stale) = match row {
        Some(r) => (r.try_get("inventory")?, r.try_get("stale")?),
        None => (Value::Null, true),
    };
    if key == "backups.catalog" && configured && !stale {
        super::runtime::backups::control::offer(pool, &mut inventory).await?;
    }
    Ok(json!({"configured":configured,"inventory":inventory,"stale":stale}))
}
