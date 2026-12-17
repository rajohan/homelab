use crate::http::contracts::{ActivityEvent, ActivityPage};
use crate::{http::Failure, sessions::Principal};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, Postgres, QueryBuilder, Row};
use uuid::Uuid;

#[derive(Deserialize, schemars::JsonSchema)]
pub struct Query {
    #[serde(default)]
    #[schemars(with = "String", length(min = 1, max = 2048))]
    cursor: Option<String>,
    #[serde(default)]
    #[schemars(with = "String", length(max = 256))]
    sort: Option<String>,
    /// Restrict the account history before applying the time or event cursor.
    category: Option<Category>,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Category {
    Failures,
    Sessions,
    Methods,
    Passwords,
    Recovery,
    Applications,
}

impl Category {
    fn predicate(self) -> &'static str {
        match self {
            Self::Failures => " AND right(event,7)='_failed'",
            Self::Sessions => " AND event IN ('session_renewed','session_revoked','all_sessions_revoked','other_sessions_revoked')",
            Self::Methods => " AND (starts_with(event,'totp_') OR starts_with(event,'webauthn_')
                OR event IN ('factor_removed','security_key_failed','unsupported_webauthn_replaced'))",
            Self::Passwords => " AND (starts_with(event,'password_') OR event='operator_password_recovery')",
            Self::Recovery => " AND (starts_with(event,'recovery_') OR starts_with(event,'password_reset_')
                OR event IN ('operator_mfa_recovery','operator_password_recovery'))",
            Self::Applications => " AND starts_with(event,'application_access_')",
        }
    }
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
    Time,
}
#[derive(Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Direction {
    Ascending,
    Descending,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Cursor<T> {
    sort: Sort,
    category: Option<Category>,
    last: T,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Event {
    id: Uuid,
    event: String,
    created_at: DateTime<Utc>,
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
    let sort: Sort = params
        .sort
        .as_deref()
        .map(|s| {
            if s.len() > 256 {
                return Err(invalid());
            }
            serde_json::from_str(s).map_err(|_| invalid())
        })
        .transpose()?
        .unwrap_or(Sort {
            id: Column::Time,
            direction: Direction::Descending,
        });

    // Use the same ordering for the seek boundary and the page. Keeping time
    // as a timestamp lets Postgres use the account's time index in either direction.
    let mut query = QueryBuilder::<Postgres>::new(
        "SELECT id,event,created_at FROM auth_audit_events WHERE user_id=",
    );
    query.push_bind(p.user);
    if let Some(category) = params.category {
        query.push(category.predicate());
    }
    let column = match sort.id {
        Column::Time => "created_at",
        Column::Event => "lower(event)",
    };
    let ascending = sort.direction == Direction::Ascending;
    if let Some(raw) = params.cursor {
        if raw.is_empty() || raw.len() > 2048 {
            return Err(invalid());
        }
        let bytes = URL_SAFE_NO_PAD.decode(raw).map_err(|_| invalid())?;
        let cursor: Cursor<Event> =
            serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if cursor.sort != sort || cursor.category != params.category {
            return Err(invalid());
        }
        query.push(" AND (").push(column).push(if ascending {
            ",id) > ("
        } else {
            ",id) < ("
        });
        match sort.id {
            Column::Time => query.push_bind(cursor.last.created_at),
            Column::Event => query.push("lower(").push_bind(cursor.last.event).push(")"),
        };
        query.push(",").push_bind(cursor.last.id).push(")");
    }
    query
        .push(" ORDER BY ")
        .push(column)
        .push(if ascending {
            " ASC,id ASC"
        } else {
            " DESC,id DESC"
        })
        .push(" LIMIT 51");
    let mut rows = query
        .build()
        .try_map(|row| {
            Ok(Event {
                id: row.try_get("id")?,
                event: row.try_get("event")?,
                created_at: row.try_get("created_at")?,
            })
        })
        .fetch_all(db)
        .await?;
    let more = rows.len() > 50;
    rows.truncate(50);
    let next = rows
        .last()
        .filter(|_| more)
        .map(|last| {
            serde_json::to_vec(&Cursor {
                sort,
                category: params.category,
                last,
            })
            .map(|bytes| URL_SAFE_NO_PAD.encode(bytes))
            .map_err(|_| Failure::unavailable())
        })
        .transpose()?;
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
