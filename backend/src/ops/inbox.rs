use super::object;
use crate::Error;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

const SEVERITIES: &[&str] = &["info", "success", "warning", "error"];
const DESTINATIONS: &[&str] = &[
    "alerts",
    "jobs",
    "applications",
    "infrastructure",
    "mira",
    "reports",
    "calendar",
];

pub(super) fn schema(op: &str) -> Value {
    let severity = json!({"enum": SEVERITIES});
    let cursor = json!({"type":"string","pattern":"^[1-9][0-9]{0,18}$"});
    match op {
        "ops_notifications_phone" => object(json!({}), &[]),
        "ops_notifications_setPhone" => {
            crate::mcp::input_schema::<super::delivery::Change>()
        }
        "ops_notifications_list" => object(
            json!({"state":{"enum":["all","unread","read"]},"severity":severity,"before":cursor,"limit":{"type":"integer","description":"Use 0 to return counts without notification content.","minimum":0,"maximum":100,"default":30}}),
            &[],
        ),
        "ops_notifications_publish" => object(
            json!({"key":{"type":"string","minLength":1,"maxLength":160},"title":{"type":"string","minLength":1,"maxLength":160},"message":{"type":"string","minLength":1,"maxLength":2000},"severity":severity,"destination":{"enum":DESTINATIONS}}),
            &["key", "title", "message", "severity"],
        ),
        "ops_notifications_acknowledge" => object(
            json!({"id":{"type":"string","format":"uuid"},"action":{"enum":["read","unread","dismiss"]}}),
            &["id", "action"],
        ),
        "ops_notifications_acknowledgeBatch" => object(
            json!({"through":cursor,"action":{"enum":["read","dismissRead"]},"severity":severity}),
            &["through", "action"],
        ),
        _ => unreachable!(),
    }
}

fn publication_order(cursor: &str) -> Result<i64, Error> {
    let parsed = cursor
        .parse::<i64>()
        .ok()
        .filter(|n| *n > 0 && n.to_string() == cursor);
    parsed.ok_or_else(|| Error::bad("Invalid notification cursor."))
}

fn validate_severity(value: Option<&str>) -> Result<(), Error> {
    if value.is_some_and(|v| !SEVERITIES.contains(&v)) {
        return Err(Error::bad("Invalid notification severity."));
    }
    Ok(())
}

fn target_id(
    source: &str,
    key: &str,
    severity: &str,
    destination: Option<&str>,
) -> Option<(&'static str, Uuid)> {
    let (field, raw) = match (source, destination) {
        ("maintenance", Some("jobs")) if severity == "warning" => {
            ("restartBatchId", key.strip_prefix("restart-batch:")?)
        }
        ("calendar", Some("calendar")) => ("calendarEventId", key.split(':').next()?),
        ("mira", Some("mira")) if severity == "warning" => ("agentRunId", key),
        ("jobs", Some("jobs")) => ("jobRunId", key),
        ("updates", Some("jobs")) => {
            let mut parts = key.split(':');
            if !matches!(parts.next(), Some("reboot" | "observation-failed")) {
                return None;
            }
            ("jobRunId", parts.next()?)
        }
        _ => return None,
    };
    let id = Uuid::parse_str(raw).ok()?;
    (raw.len() == 36).then_some((field, id))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    state: Option<String>,
    severity: Option<String>,
    before: Option<String>,
    limit: Option<i32>,
}

async fn list(pool: &PgPool, actor: &str, req: Page) -> Result<Value, Error> {
    let before = req.before.as_deref().map(publication_order).transpose()?;
    let limit = req.limit.unwrap_or(30);
    let state = req.state.as_deref().unwrap_or("all");
    if !(0..=100).contains(&limit) || !["all", "read", "unread"].contains(&state) {
        return Err(Error::bad("Invalid notification filter."));
    }
    validate_severity(req.severity.as_deref())?;
    const COUNTS: &str = r#"SELECT jsonb_build_object(
        'unreadCount',count(*) FILTER(WHERE r.read_at IS NULL),'readCount',count(*) FILTER(WHERE r.read_at IS NOT NULL),
        'notifications','[]'::jsonb,'nextCursor',NULL,'through',max(n.publication_order)::text) FROM dashboard_notifications n
        LEFT JOIN notification_receipts r ON r.notification_id=n.id AND r.actor=$1
        WHERE (n.recipient IS NULL OR n.recipient=$1) AND r.dismissed_at IS NULL AND ($2::text IS NULL OR n.severity=$2)"#;
    if limit == 0 {
        return Ok(sqlx::query_scalar(COUNTS)
            .bind(actor)
            .bind(req.severity)
            .fetch_one(pool)
            .await?);
    }
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    // Page before joining. The run notice and its automatic code change have
    // separate delivery keys. Resolve the last report visible at publication
    // so a later archive or deletion preserves the original link.
    let rows = sqlx::query(
        r#"WITH page AS (
    SELECT n.publication_order,n.source_key,n.created_at,
           CASE WHEN n.source='mira' AND n.destination='reports' AND n.recipient=$1
                THEN n.source_key END AS report_key,
           jsonb_build_object('id',n.id,'source',n.source,'title',n.title,'message',n.message,
               'severity',n.severity,'destination',n.destination,'createdAt',n.created_at::text,'readAt',r.read_at::text) AS record
    FROM dashboard_notifications n
    LEFT JOIN notification_receipts r ON r.notification_id=n.id AND r.actor=$1
    WHERE (n.recipient IS NULL OR n.recipient=$1) AND r.dismissed_at IS NULL
      AND ($2::bigint IS NULL OR n.publication_order<$2)
      AND ($3::text IS NULL OR n.severity=$3)
      AND ($4='all' OR ($4='read' AND r.read_at IS NOT NULL) OR ($4='unread' AND r.read_at IS NULL))
    ORDER BY n.publication_order DESC LIMIT $5
), targets AS (
    SELECT DISTINCT ON (n.publication_order) n.publication_order,p.id
    FROM mira_reports p
    LEFT JOIN mira_improvements i ON i.report_id=p.id AND i.owner=p.owner
    JOIN page n ON n.report_key=COALESCE('improvement:' || i.id, p.run_id::text)
    WHERE n.report_key IS NOT NULL AND p.owner=$6
      AND p.created_at<=n.created_at AND (p.deleted_at IS NULL OR p.deleted_at>=n.created_at)
    ORDER BY n.publication_order,p.created_at DESC,p.id DESC
)
SELECT n.publication_order::text AS cursor,n.source_key,n.record,t.id AS report_id
FROM page n LEFT JOIN targets t USING (publication_order)
ORDER BY n.publication_order DESC"#,
    )
    .bind(actor)
    .bind(before)
    .bind(&req.severity)
    .bind(state)
    .bind(limit + 1)
    .bind(actor.strip_prefix("human:"))
    .fetch_all(&mut *tx)
    .await?;
    let mut output: Value = sqlx::query_scalar(COUNTS)
        .bind(actor)
        .bind(req.severity)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    let limit = limit as usize;
    let next: Option<String> = if rows.len() > limit {
        Some(rows[limit - 1].try_get("cursor")?)
    } else {
        None
    };
    let mut records = Vec::with_capacity(rows.len().min(limit));
    for row in rows.into_iter().take(limit) {
        let mut record: Value = row.try_get("record")?;
        if let Some((field, id)) = target_id(
            record["source"].as_str().unwrap_or_default(),
            row.try_get("source_key")?,
            record["severity"].as_str().unwrap_or_default(),
            record["destination"].as_str(),
        ) {
            record[field] = json!(id);
        }
        if let Some(report) = row.try_get::<Option<Uuid>, _>("report_id")? {
            record["reportId"] = json!(report);
        }
        records.push(record);
    }
    output["notifications"] = json!(records);
    output["nextCursor"] = json!(next);
    Ok(output)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Publication {
    pub key: String,
    pub title: String,
    pub message: String,
    pub severity: String,
    pub destination: Option<String>,
}

async fn publish(pool: &PgPool, actor: &str, req: Publication) -> Result<Value, Error> {
    if !crate::is_external() {
        return Err(Error::forbidden(
            "Only an authorized automation account can publish external notifications.",
        ));
    }
    let mut tx = pool.begin().await?;
    let id = publish_notification(&mut tx, actor, &req, None).await?;
    tx.commit().await?;
    Ok(crate::ops::responses::id(id))
}

/// Publish once in commit order within the producer's transaction.
pub(crate) async fn publish_notification(
    tx: &mut Transaction<'_, Postgres>,
    source: &str,
    req: &Publication,
    recipient: Option<&str>,
) -> Result<Uuid, Error> {
    if source.is_empty()
        || source.len() > 160
        || !source
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b":._-".contains(&c))
    {
        return Err(Error::bad("Invalid notification producer."));
    }
    if recipient.is_some_and(|s| {
        !s.starts_with("human:") || s.len() == 6 || s.encode_utf16().count() > 1000
    }) {
        return Err(Error::bad("Invalid notification recipient."));
    }
    validate_severity(Some(&req.severity))?;
    if req
        .destination
        .as_deref()
        .is_some_and(|s| !DESTINATIONS.contains(&s))
    {
        return Err(Error::bad("Invalid notification destination."));
    }
    let (key, title, message) = (req.key.trim(), req.title.trim(), req.message.trim());
    if [(key, 160), (title, 160), (message, 2000)]
        .iter()
        .any(|(s, n)| s.is_empty() || s.encode_utf16().count() > *n)
    {
        return Err(Error::bad("Invalid notification content."));
    }
    sqlx::query("SELECT pg_advisory_xact_lock(1869440354,2)")
        .execute(&mut **tx)
        .await?;
    let new_id = Uuid::now_v7();
    let inserted=sqlx::query("INSERT INTO dashboard_notifications(id,source,source_key,title,message,severity,destination,recipient) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(source,source_key) DO NOTHING")
        .bind(new_id).bind(source).bind(key).bind(title).bind(message).bind(&req.severity).bind(&req.destination).bind(recipient).execute(&mut **tx).await?;
    let id = if inserted.rows_affected() == 1 {
        let (owner, kind) = match recipient {
            Some(person) => (person, "inbox.published"),
            None => ("system:operations", "notifications.published"),
        };
        crate::events::append(tx, owner, kind, &new_id.to_string()).await?;
        new_id
    } else {
        sqlx::query_scalar("SELECT id FROM dashboard_notifications WHERE source=$1 AND source_key=$2 AND title=$3 AND message=$4 AND severity=$5 AND destination IS NOT DISTINCT FROM $6 AND recipient IS NOT DISTINCT FROM $7")
            .bind(source).bind(key).bind(title).bind(message).bind(&req.severity).bind(&req.destination).bind(recipient).fetch_optional(&mut **tx).await?
            .ok_or_else(||Error::conflict("This notification key already identifies different content."))?
    };
    Ok(id)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Acknowledge {
    id: Uuid,
    action: String,
}

// A notification row lock cannot refresh a receipt already read by a
// waiting join. Serialize this operator's writes before selecting a batch.
async fn receipt_write(
    pool: &PgPool,
    actor: &str,
) -> Result<Transaction<'static, Postgres>, Error> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('inbox:receipts:'||$1,0))",
    )
    .bind(actor)
    .execute(&mut *tx)
    .await?;
    Ok(tx)
}

async fn acknowledge(
    pool: &PgPool,
    actor: &str,
    req: Acknowledge,
) -> Result<Value, Error> {
    if !["read", "unread", "dismiss"].contains(&req.action.as_str()) {
        return Err(Error::bad("Invalid acknowledgement."));
    }
    let mut tx = receipt_write(pool, actor).await?;
    let visible: Option<Uuid>=sqlx::query_scalar("SELECT id FROM dashboard_notifications WHERE id=$1 AND (recipient IS NULL OR recipient=$2) FOR UPDATE")
        .bind(req.id).bind(actor).fetch_optional(&mut *tx).await?;
    if visible.is_none() {
        return Err(Error::missing("This notification no longer exists."));
    }
    let changed=sqlx::query(r#"INSERT INTO notification_receipts(notification_id,actor,read_at,dismissed_at)
        SELECT $1,$2,CASE WHEN $3='read' THEN now() END,CASE WHEN $3='dismiss' THEN now() END
        WHERE $3!='unread' OR EXISTS(SELECT 1 FROM notification_receipts WHERE notification_id=$1 AND actor=$2 AND read_at IS NOT NULL)
        ON CONFLICT(notification_id,actor) DO UPDATE SET read_at=CASE WHEN $3='read' THEN now() WHEN $3='unread' THEN NULL ELSE notification_receipts.read_at END,
            dismissed_at=CASE WHEN $3='dismiss' THEN now() ELSE notification_receipts.dismissed_at END
        WHERE ($3='read' AND notification_receipts.read_at IS NULL) OR ($3='unread' AND notification_receipts.read_at IS NOT NULL)
           OR ($3='dismiss' AND notification_receipts.dismissed_at IS NULL)"#)
        .bind(req.id).bind(actor).bind(&req.action).execute(&mut *tx).await?;
    if changed.rows_affected() > 0 {
        crate::events::append(&mut tx, actor, "inbox.acknowledged", &req.id.to_string())
            .await?;
    }
    tx.commit().await?;
    Ok(crate::ops::responses::ok())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bulk {
    through: String,
    action: String,
    severity: Option<String>,
}

async fn batch(pool: &PgPool, actor: &str, req: Bulk) -> Result<Value, Error> {
    if !matches!(req.action.as_str(), "read" | "dismissRead") {
        return Err(Error::bad("Invalid acknowledgement."));
    }
    let through = publication_order(&req.through)?;
    validate_severity(req.severity.as_deref())?;
    let mut tx = receipt_write(pool, actor).await?;
    let ids:Vec<Uuid>=sqlx::query_scalar(r#"SELECT n.id FROM dashboard_notifications n LEFT JOIN notification_receipts r ON r.notification_id=n.id AND r.actor=$1
        WHERE (n.recipient IS NULL OR n.recipient=$1) AND n.publication_order<=$2 AND r.dismissed_at IS NULL AND ($3::text IS NULL OR n.severity=$3)
        AND (($4='read' AND r.read_at IS NULL) OR ($4='dismissRead' AND r.read_at IS NOT NULL)) ORDER BY n.publication_order DESC LIMIT 101 FOR UPDATE OF n"#)
        .bind(actor).bind(through).bind(req.severity).bind(&req.action).fetch_all(&mut *tx).await?;
    let affected = ids.len().min(100);
    sqlx::query(r#"INSERT INTO notification_receipts(notification_id,actor,read_at,dismissed_at)
        SELECT id,$2,now(),CASE WHEN $3='dismissRead' THEN now() END FROM unnest($1::uuid[]) id
        ON CONFLICT(notification_id,actor) DO UPDATE SET read_at=COALESCE(notification_receipts.read_at,now()),
        dismissed_at=CASE WHEN $3='dismissRead' THEN now() ELSE notification_receipts.dismissed_at END"#)
        .bind(&ids[..affected]).bind(actor).bind(req.action).execute(&mut *tx).await?;
    if affected > 0 {
        crate::events::append(&mut tx, actor, "inbox.acknowledged_batch", &req.through)
            .await?;
    }
    tx.commit().await?;
    Ok(json!(crate::ops::responses::Acknowledged {
        affected,
        remaining: ids.len() > affected
    }))
}

pub(super) async fn call(
    pool: &PgPool,
    actor: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "ops_notifications_phone" | "ops_notifications_setPhone" => {
            super::delivery::preference(pool, actor, op, input).await
        }
        "ops_notifications_list" => {
            list(pool, actor, serde_json::from_value(input)?).await
        }
        "ops_notifications_publish" => {
            publish(pool, actor, serde_json::from_value(input)?).await
        }
        "ops_notifications_acknowledge" | "ops_notifications_acknowledgeBatch"
            if crate::is_external() =>
        {
            Err(Error::forbidden(
                "Only a signed-in operator can acknowledge notifications.",
            ))
        }
        "ops_notifications_acknowledge" => {
            acknowledge(pool, actor, serde_json::from_value(input)?).await
        }
        "ops_notifications_acknowledgeBatch" => {
            batch(pool, actor, serde_json::from_value(input)?).await
        }
        _ => Err(Error::missing("Unknown notification operation.")),
    }
}
