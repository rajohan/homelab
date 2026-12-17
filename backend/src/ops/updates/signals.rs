//! The executor receives only fresh source names and Boolean conditions.
//! The collector and the operator inventory remain the source of these facts.
use super::{configuration, report};
use crate::Error;
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{Postgres, Transaction};

pub(crate) async fn update_signals(
    tx: &mut Transaction<'_, Postgres>,
    security: bool,
) -> Result<Vec<(String, DateTime<Utc>, bool)>, Error> {
    let query = if security {
        "SELECT substring(o.key FROM 9),o.captured_at,coalesce(r.value,o.value)
        FROM operation_snapshots o
        LEFT JOIN operation_snapshots r ON r.key='updates.resolved:'||substring(o.key FROM 9)
          AND r.value->>'capturedAt'=o.value->>'capturedAt'
          AND r.captured_at BETWEEN now()-interval '26 hours' AND now()+interval '1 minute'
        WHERE o.key LIKE 'updates:%' AND o.captured_at BETWEEN now()-interval '26 hours' AND now()+interval '1 minute'"
    } else {
        "SELECT substring(key FROM 15),captured_at,value->'report' FROM operation_snapshots
        WHERE key LIKE 'configuration:%' AND value->>'error' IS NULL
          AND jsonb_typeof(value->'report')='object' AND captured_at BETWEEN now()-interval '2 hours' AND now()+interval '1 minute'"
    };
    let mut result = Vec::new();
    for (id, at, value) in sqlx::query_as::<_, (String, DateTime<Utc>, Value)>(query)
        .fetch_all(&mut **tx)
        .await?
    {
        let matched = if security {
            if report::stale(&value) {
                continue;
            }
            let Some(items) = value["items"].as_array() else {
                continue;
            };
            items
                .iter()
                .any(|item| item["status"] == "available" && item["security"] == true)
        } else {
            let Some(matched) = configuration::drift(&id, value) else {
                continue;
            };
            matched
        };
        result.push((id, at, matched))
    }
    Ok(result)
}
