use crate::http::contracts::{ActivityEvent, ActivityPage};
use crate::{http::Failure, sessions::Principal};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{FromRow, PgConnection, Postgres, QueryBuilder};
use uuid::Uuid;

#[derive(Deserialize, schemars::JsonSchema)]
pub struct Query {
    #[serde(default)]
    #[schemars(with = "String", length(min = 1, max = 2048))]
    cursor: Option<String>,
    #[serde(default)]
    #[schemars(with = "String", length(max = 256))]
    sort: Option<String>,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Sort {
    id: Column,
    direction: Direction,
}
#[derive(Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Column {
    Event,
    Who,
    Time,
    Details,
}
#[derive(Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Direction {
    Ascending,
    Descending,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Chronological {
    id: Uuid,
    created_at: DateTime<Utc>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sorted {
    id: Uuid,
    sort: Sort,
    value: String,
}
#[derive(FromRow)]
struct Event {
    id: Uuid,
    event: String,
    created_at: DateTime<Utc>,
    sort_value: String,
}

fn invalid() -> Failure {
    Failure(
        400,
        "INVALID_CURSOR",
        "Refresh the activity list and try again.",
    )
}

pub async fn page(
    db: &mut PgConnection,
    p: &Principal,
    params: Query,
) -> Result<ActivityPage, Failure> {
    p.require_authenticated()?;
    let sort: Option<Sort> = params
        .sort
        .as_deref()
        .map(|s| {
            if s.len() > 256 {
                return Err(invalid());
            }
            serde_json::from_str(s).map_err(|_| invalid())
        })
        .transpose()?;
    let cursor = params
        .cursor
        .as_deref()
        .map(|s| {
            if s.is_empty() || s.len() > 2048 {
                return Err(invalid());
            }
            URL_SAFE_NO_PAD.decode(s).map_err(|_| invalid())
        })
        .transpose()?;
    let mut query =
        QueryBuilder::<Postgres>::new("SELECT * FROM (SELECT id,event,created_at,");
    match sort.as_ref().map(|s| &s.id) {
        Some(Column::Who) => {
            query.push_bind(&p.username).push("::text");
        }
        Some(Column::Event | Column::Details) => {
            query.push("lower(event)");
        }
        _ => {
            query.push("to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')");
        }
    }
    query
        .push(" AS sort_value FROM auth_audit_events WHERE user_id=")
        .push_bind(p.user)
        .push(") events");
    if let Some(sort) = &sort {
        let ascending = sort.direction == Direction::Ascending;
        if let Some(cursor) = cursor {
            let cursor: Sorted =
                serde_json::from_slice(&cursor).map_err(|_| invalid())?;
            if &cursor.sort != sort || cursor.value.len() > 500 {
                return Err(invalid());
            }
            query
                .push(if ascending {
                    " WHERE sort_value > "
                } else {
                    " WHERE sort_value < "
                })
                .push_bind(cursor.value.clone())
                .push(" OR (sort_value = ")
                .push_bind(cursor.value)
                .push(" AND id > ")
                .push_bind(cursor.id)
                .push(")");
        }
        query.push(if ascending {
            " ORDER BY sort_value ASC, id ASC"
        } else {
            " ORDER BY sort_value DESC, id ASC"
        });
    } else {
        if let Some(cursor) = cursor {
            let cursor: Chronological =
                serde_json::from_slice(&cursor).map_err(|_| invalid())?;
            query
                .push(" WHERE (created_at,id) < (")
                .push_bind(cursor.created_at)
                .push(",")
                .push_bind(cursor.id)
                .push(")");
        }
        query.push(" ORDER BY created_at DESC, id DESC");
    }
    query.push(" LIMIT 51");
    let mut rows = query.build_query_as::<Event>().fetch_all(db).await?;
    let more = rows.len() > 50;
    rows.truncate(50);
    let next = rows.last().filter(|_| more).map(|last| {
        let cursor = match sort {
            Some(sort) => json!({"sort":sort,"id":last.id,"value":last.sort_value}),
            None => json!({"id":last.id,"createdAt":last.sort_value}),
        };
        URL_SAFE_NO_PAD.encode(cursor.to_string())
    });
    let events = rows
        .into_iter()
        .map(|e| ActivityEvent {
            id: e.id,
            event: e.event,
            account: p.username.clone(),
            created_at: e.created_at,
        })
        .collect();
    Ok(ActivityPage {
        events,
        next_cursor: next,
    })
}
