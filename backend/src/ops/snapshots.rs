use super::{
    empty, object,
    page::{self, Cursor, Sort},
};
use crate::Error;
use chrono::{DateTime, Utc};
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
    args["before"] = json!({"type":"string","format":"date-time"});
    object(args, &["groupId"])
}

pub(super) fn configured(key: &str) -> bool {
    std::env::var(key).is_ok_and(|s| !s.is_empty())
}
fn catalog_configured() -> bool {
    configured("HOMELAB_DASHBOARD_PBS_URL") && configured("HOMELAB_DASHBOARD_PBS_TOKEN")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SnapshotPage {
    group_id: String,
    before: Option<DateTime<Utc>>,
    limit: Option<i32>,
    sort: Option<Sort>,
    cursor: Option<Cursor>,
}

fn sort_value<'a>(item: &'a Value, key: &str, unknown: bool) -> &'a Value {
    if unknown { &Value::Null } else { &item[key] }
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
        .filter(|item| {
            item["groupId"].as_str() == Some(input.group_id.as_str())
                && (input.sort.is_some()
                    || input.before.is_none_or(|before| {
                        item["createdAt"]
                            .as_str()
                            .and_then(|date| DateTime::parse_from_rfc3339(date).ok())
                            .is_some_and(|date| date < before)
                    }))
        })
        .collect();
    let next = if list.len() > n {
        Some(list[n - 1]["createdAt"].clone())
    } else {
        None
    };
    let mut sorted_next = None;
    if let Some(sort) = input.sort {
        let key = match sort.id.as_str() {
            "created" => "createdAt",
            "size" => "sizeBytes",
            "verification" => "verification",
            "protected" => "protected",
            _ => return Err(Error::bad("Unknown backup sort column.")),
        };
        let unknown = (stale || !catalog_configured())
            && matches!(key, "verification" | "protected");
        if let Some(cursor) = input.cursor {
            if sort != cursor.sort
                || cursor.id.is_empty()
                || cursor.id.encode_utf16().count() > 500
            {
                return Err(Error::bad("The sorting cursor does not match this table."));
            }
            list.retain(|item| {
                page::compare_value(
                    sort_value(item, key, unknown),
                    &cursor.value,
                    sort.direction,
                )
                .then_with(|| item["id"].as_str().cmp(&Some(&cursor.id)))
                .is_gt()
            });
        }
        list.sort_by(|a, b| {
            page::compare_value(
                sort_value(a, key, unknown),
                sort_value(b, key, unknown),
                sort.direction,
            )
            .then_with(|| a["id"].as_str().cmp(&b["id"].as_str()))
        });
        if list.len() > n {
            let last = list[n - 1];
            sorted_next = Some(
                json!({"id":last["id"],"sort":sort,"value":sort_value(last,key,unknown)}),
            );
        }
    }
    list.truncate(n);
    Ok(
        json!({"snapshots":list,"nextSortCursor":sorted_next,"stale":stale,"nextCursor":next}),
    )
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
    let (inventory, stale) = match row {
        Some(r) => (r.try_get("inventory")?, r.try_get("stale")?),
        None => (Value::Null, true),
    };
    Ok(json!({"configured":configured,"inventory":inventory,"stale":stale}))
}
