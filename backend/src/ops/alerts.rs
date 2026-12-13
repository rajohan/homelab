use super::{
    object,
    page::{self, Cursor, Field, Kind, Sort},
    snapshots::configured,
};
use crate::Error;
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
    let resolved = match req.state.as_deref().unwrap_or("current") {
        "current" => false,
        "resolved" => true,
        _ => return Err(Error::bad("Invalid incident state.")),
    };
    let n = page::limit(req.limit)?;
    let sort = req.sort.unwrap_or_else(|| Sort::descending("time"));
    let by = field(&sort.id, resolved)?;
    let mut q = page::query();
    q.push(COLUMNS)
        .push(",")
        .push(by.sql)
        .push(" AS __key FROM operational_incidents WHERE ")
        .push(if resolved {
            "state='resolved'"
        } else {
            "state!='resolved'"
        });
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let (incidents, next) =
        page::fetch::<Value>(&mut *tx, q, by, sort, req.cursor.as_ref(), n).await?;
    let freshness:Option<(String,bool)>=sqlx::query_as("SELECT captured_at::text,captured_at<now()-interval '3 minutes' FROM operation_snapshots WHERE key='alerts'").fetch_optional(&mut *tx).await?;
    let counts:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('state',state,'count',count(*)) FROM operational_incidents GROUP BY state").fetch_all(&mut *tx).await?;
    tx.commit().await?;
    let (captured, stale) = freshness.map_or((None, true), |(t, s)| (Some(t), s));
    Ok(
        json!({"configured":configured("HOMELAB_DASHBOARD_ALERTMANAGER_URL"),"capturedAt":captured,"stale":stale,"counts":counts,"incidents":incidents,"nextCursor":next}),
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
