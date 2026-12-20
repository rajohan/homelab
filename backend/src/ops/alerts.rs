use super::{
    object,
    page::{self, Cursor, Field, Kind, Sort},
    snapshots::configured,
};
use crate::Error;
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

const FIELDS: &[&str] = &["name", "host", "state", "time", "priority"];
const COLUMNS: &str = r#"id,name,host,service,severity,state,started_at::text AS "startedAt",
    to_char(resolved_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS "resolvedAt""#;

pub(super) fn schema(op: &str) -> Value {
    let id = json!({"type":"string","format":"uuid"});
    match op {
        "ops_alerts_occurrence" => object(
            json!({"kind":{"enum":["incident","notification"]},"id":id}),
            &["kind", "id"],
        ),
        "ops_alerts_list" => {
            let mut args = page::params(FIELDS);
            args["state"] = json!({"enum":["current","resolved"]});
            args["scope"] = json!({"enum":["active","suppressed"],"description":"Narrow the current feed. Counts remain global."});
            args["search"] = json!({"type":"string","maxLength":120,"description":"Find a rule, host or service across retained occurrences."});
            args["activity"] = json!({"type":"boolean","description":"Include hourly openings and resolutions for the last 24 hours on the first page."});
            args["hour"] = object(
                json!({
                    "start": {"type":"string","format":"date-time","description":"Exact start from an activity bucket. The next hour is excluded."},
                    "kind": {"enum":["opened","resolved"],"description":"Select a transition instead of state or scope. Openings include incidents that have since resolved."}
                }),
                &["start", "kind"],
            );
            object(args, &[])
        }
        _ => unreachable!(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Transition {
    Opened,
    Resolved,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hour {
    start: DateTime<Utc>,
    kind: Transition,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    state: Option<String>,
    scope: Option<String>,
    search: Option<String>,
    activity: Option<bool>,
    hour: Option<Hour>,
    sort: Option<Sort>,
    cursor: Option<Cursor>,
    limit: Option<i32>,
}

fn field(key: &str, resolved: bool) -> Result<Field, Error> {
    let (sql, kind) = match key {
        "name" => ("lower(name)", Kind::Text),
        "host" => ("lower(concat_ws(' ',host,service))", Kind::Text),
        "state" => ("state", Kind::Text),
        "priority" => (include_str!("incident_priority.sql"), Kind::Number),
        "time" if resolved => ("resolved_at", Kind::Timestamp),
        "time" => ("started_at", Kind::Timestamp),
        _ => return Err(Error::bad("Unknown incident sort column.")),
    };
    Ok(Field {
        sql,
        kind,
        nullable: resolved && key == "time",
    })
}

async fn list(pool: &PgPool, req: List) -> Result<Value, Error> {
    let resolved = match (&req.hour, req.state.as_deref()) {
        (Some(hour), None) if req.scope.is_none() => {
            matches!(hour.kind, Transition::Resolved)
        }
        (Some(_), _) => {
            return Err(Error::bad(
                "An incident hour cannot be combined with state or scope.",
            ));
        }
        (None, None | Some("current")) => false,
        (None, Some("resolved")) => true,
        _ => return Err(Error::bad("Invalid incident state.")),
    };
    let n = page::limit(req.limit)?;
    let sort = req.sort.unwrap_or_else(|| Sort::descending("time"));
    let by = field(&sort.id, resolved)?;
    let mut q = page::query();
    q.push(COLUMNS)
        .push(",")
        .push(by.sql)
        .push(" AS __key FROM operational_incidents WHERE ");
    if let Some(hour) = req.hour {
        // Match incident_activity.sql before pagination, preserving subsecond boundaries.
        let end = hour
            .start
            .checked_add_signed(Duration::hours(1))
            .ok_or_else(|| Error::bad("Invalid incident hour."))?;
        if resolved {
            q.push("state='resolved' AND ");
        }
        let column = field("time", resolved)?.sql;
        q.push(column)
            .push(" >= ")
            .push_bind(hour.start)
            .push(" AND ")
            .push(column)
            .push(" < ")
            .push_bind(end);
    } else {
        q.push(if resolved {
            "state='resolved'"
        } else {
            "state!='resolved'"
        });
    }
    if let Some(scope) = req.scope {
        if resolved || !matches!(scope.as_str(), "active" | "suppressed") {
            return Err(Error::bad("Invalid current incident filter."));
        }
        q.push(" AND state=").push_bind(scope);
    }
    if let Some(search) = req.search {
        if search.chars().count() > 120 || search.contains('\0') {
            return Err(Error::bad("Invalid incident search."));
        }
        // The UI inserts spaces into compact rule names. Keep wildcards literal.
        let needle = search.trim().replace(' ', "");
        if !needle.is_empty() {
            q.push(" AND strpos(lower(replace(concat_ws(' ',name,host,service),' ','')),lower(")
                .push_bind(needle)
                .push(")) > 0");
        }
    }
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let (incidents, next) =
        page::fetch::<Value>(&mut *tx, q, by, sort, req.cursor.as_ref(), n).await?;
    let freshness:Option<(String,bool)>=sqlx::query_as("SELECT captured_at::text,captured_at<now()-interval '3 minutes' FROM operation_snapshots WHERE key='alerts'").fetch_optional(&mut *tx).await?;
    let counts:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('state',state,'count',count(*)) FROM operational_incidents GROUP BY state").fetch_all(&mut *tx).await?;
    let activity = if req.activity == Some(true) && req.cursor.is_none() {
        Some(
            sqlx::query_scalar::<_, Value>(include_str!("incident_activity.sql"))
                .fetch_all(&mut *tx)
                .await?,
        )
    } else {
        None
    };
    tx.commit().await?;
    let (captured, stale) = freshness.map_or((None, true), |(t, s)| (Some(t), s));
    Ok(
        json!({"configured":configured("HOMELAB_DASHBOARD_ALERTMANAGER_URL"),"capturedAt":captured,"stale":stale,"counts":counts,"activity":activity,"incidents":incidents,"nextCursor":next}),
    )
}

pub(super) async fn call(
    pool: &PgPool,
    actor: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    if op == "ops_alerts_list" {
        return list(pool, serde_json::from_value(input)?).await;
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Occurrence {
        id: Uuid,
        kind: String,
    }
    let Occurrence { id, kind } = serde_json::from_value(input)?;
    let filter = match kind.as_str() {
        "incident" => "i.id=",
        "notification" => {
            if !crate::has_grant("notifications:read") {
                return Err(Error::forbidden(
                    "Reading a notification requires notification read access.",
                ));
            }
            "i.source_key=(SELECT regexp_replace(n.source_key,':(opened|resolved)$','') FROM dashboard_notifications n WHERE n.id="
        }
        _ => return Err(Error::bad("Invalid incident selection.")),
    };
    let mut q = QueryBuilder::<Postgres>::new(
        r#"SELECT jsonb_build_object('id',i.id,'name',i.name,'host',i.host,'service',i.service,'severity',i.severity,'state',i.state,'startedAt',i.started_at::text,'resolvedAt',i.resolved_at::text) FROM operational_incidents i WHERE "#,
    );
    q.push(filter).push_bind(id);
    if kind == "notification" {
        q.push(" AND n.source='alerts' AND n.destination='alerts' AND n.source_key ~ ':(opened|resolved)$' AND (n.recipient IS NULL OR n.recipient=").push_bind(actor.to_owned()).push("))");
    }
    Ok(q.build_query_scalar()
        .fetch_optional(pool)
        .await?
        .unwrap_or(Value::Null))
}
