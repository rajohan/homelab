use super::{
    object,
    page::{self, Cursor, Field, Kind, Sort},
    snapshots::configured,
};
use crate::Error;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, QueryBuilder, Row};
use uuid::Uuid;

const FIELDS: &[&str] = &["name", "host", "state", "time"];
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
            args["before"] = object(
                json!({"id":id,"resolvedAt":{"type":"string","format":"date-time"}}),
                &["id"],
            );
            object(args, &[])
        }
        _ => unreachable!(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    state: Option<String>,
    sort: Option<Sort>,
    cursor: Option<Cursor>,
    before: Option<Before>,
    limit: Option<i32>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Before {
    id: Uuid,
    resolved_at: Option<DateTime<Utc>>,
}

fn field(key: &str, resolved: bool) -> Result<Field, Error> {
    let (sql, kind) = match key {
        "name" => ("lower(name)", Kind::Text),
        "host" => ("lower(concat_ws(' ',host,service))", Kind::Text),
        "state" => ("state", Kind::Text),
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
    let resolved = match req.state.as_deref().unwrap_or("current") {
        "current" => false,
        "resolved" => true,
        _ => return Err(Error::bad("Invalid incident state.")),
    };
    if req
        .before
        .as_ref()
        .is_some_and(|c| c.resolved_at.is_some() != resolved)
    {
        return Err(Error::bad(
            "Incident cursor must match the selected history.",
        ));
    }
    let n = page::limit(req.limit)?;
    let selection = req
        .sort
        .as_ref()
        .map(|s| field(&s.id, resolved))
        .transpose()?;
    let key = selection
        .as_ref()
        .map_or(if resolved { "resolved_at" } else { "id" }, |f| f.sql);
    let mut q = QueryBuilder::<Postgres>::new(
        "SELECT to_jsonb(r)-'__key' AS data,to_jsonb(r.__key) AS key FROM (SELECT ",
    );
    q.push(COLUMNS)
        .push(",")
        .push(key)
        .push(" AS __key FROM operational_incidents WHERE ")
        .push(if resolved {
            "state='resolved'"
        } else {
            "state!='resolved'"
        });
    if let (Some(sort), Some(f)) = (&req.sort, &selection) {
        page::seek(&mut q, sort, req.cursor.as_ref(), f)?;
        page::order(&mut q, sort, f);
    } else {
        if let Some(before) = req.before {
            if let Some(time) = before.resolved_at {
                q.push(" AND (resolved_at,id)<(")
                    .push_bind(time)
                    .push(",")
                    .push_bind(before.id)
                    .push(")");
            } else {
                q.push(" AND id<").push_bind(before.id);
            }
        }
        q.push(if resolved {
            " ORDER BY resolved_at DESC,id DESC"
        } else {
            " ORDER BY id DESC"
        });
    }
    let direction = req
        .sort
        .as_ref()
        .map_or("DESC", |sort| sort.direction.sql());
    q.push(" LIMIT ")
        .push_bind(n + 1)
        .push(") r ORDER BY r.__key ")
        .push(direction);
    if selection.as_ref().is_some_and(|f| f.nullable) {
        q.push(" NULLS LAST");
    }
    q.push(",r.id ").push(direction);
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let rows = q.build().fetch_all(&mut *tx).await?;
    let freshness:Option<(String,bool)>=sqlx::query_as("SELECT captured_at::text,captured_at<now()-interval '3 minutes' FROM operation_snapshots WHERE key='alerts'").fetch_optional(&mut *tx).await?;
    let counts:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('state',state,'count',count(*)) FROM operational_incidents GROUP BY state").fetch_all(&mut *tx).await?;
    tx.commit().await?;
    let mut next = Value::Null;
    let mut sort_next = Value::Null;
    let mut incidents = Vec::new();
    for row in rows.iter().take(n as usize) {
        let record: Value = row.try_get("data")?;
        if incidents.len() + 1 == n as usize && rows.len() > n as usize {
            if let Some(s) = &req.sort {
                let value: Option<Value> = row.try_get("key")?;
                sort_next = json!({"id":record["id"],"sort":s,"value":value});
            } else {
                next = json!({"id":record["id"]});
                if resolved && !record["resolvedAt"].is_null() {
                    next["resolvedAt"] = record["resolvedAt"].clone();
                }
            }
        }
        incidents.push(record);
    }
    let (captured, stale) = freshness.map_or((None, true), |(t, s)| (Some(t), s));
    Ok(
        json!({"configured":configured("HOMELAB_DASHBOARD_ALERTMANAGER_URL"),"capturedAt":captured,"stale":stale,"counts":counts,"incidents":incidents,"nextSortCursor":sort_next,"nextCursor":next}),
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
