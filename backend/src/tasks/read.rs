use super::{ASSIGNEES, Error, MAX_REFERENCE, ProgressPage, STATUSES, bounded_text};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

macro_rules! task_fields {
    () => {
        r#"id, task_number AS number, title, description, status, assignee,
 priority, labels, auto_start AS "autoStart", due_at AS "dueAt",
 completion_criteria AS "completionCriteria", completed_at AS "completedAt",
 conversation_id AS "conversationId", version, created_at AS "createdAt",
 updated_at AS "updatedAt""#
    };
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(super) enum Lookup {
    Id { id: Uuid },
    Number { number: i64 },
}

pub(super) async fn read(
    pool: &PgPool,
    owner: &str,
    key: Lookup,
) -> Result<Value, Error> {
    let (lookup_id, lookup_number) = match key {
        Lookup::Id { id } => (Some(id), None),
        Lookup::Number { number } if (1..=MAX_REFERENCE).contains(&number) => {
            (None, Some(number))
        }
        _ => return Err(Error::bad("Invalid task number.")),
    };
    let query = concat!(
        "SELECT to_jsonb(t) FROM (SELECT ",
        task_fields!(),
        " FROM mira_tasks WHERE owner=$1
         AND deleted_at IS NULL AND (id=$2 OR task_number=$3::bigint)) t"
    );
    sqlx::query_scalar(query)
        .bind(owner)
        .bind(lookup_id)
        .bind(lookup_number)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| Error::missing("Task not found."))
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(super) enum References {
    Raw(Vec<i64>),
    Object { numbers: Vec<i64> },
}

pub(super) async fn references(
    pool: &PgPool,
    owner: &str,
    input: References,
) -> Result<Value, Error> {
    let numbers = match input {
        References::Raw(numbers) | References::Object { numbers } => numbers,
    };
    if !(1..=100).contains(&numbers.len())
        || numbers.iter().any(|n| !(1..=MAX_REFERENCE).contains(n))
    {
        return Err(Error::bad("Provide one to 100 valid task numbers."));
    }
    let found: Vec<i32> = sqlx::query_scalar(
        "SELECT task_number FROM mira_tasks
        WHERE owner=$1 AND deleted_at IS NULL AND task_number = ANY($2::bigint[])
        ORDER BY task_number",
    )
    .bind(owner)
    .bind(&numbers)
    .fetch_all(pool)
    .await?;
    Ok(json!(found))
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Cursor {
    Id(Uuid),
    Board {
        id: Uuid,
        rank: i32,
        at: DateTime<Utc>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Filters {
    #[serde(default)]
    search: String,
    status: Option<String>,
    assignee: Option<String>,
    before: Option<Cursor>,
    #[serde(default)]
    due: bool,
    // The shared Mira page contract accepts this field. Deleted tasks are always excluded.
    #[serde(rename = "archived", default)]
    _archived: bool,
}

pub(super) async fn list(pool: &PgPool, owner: &str, f: Filters) -> Result<Value, Error> {
    let search = bounded_text(&f.search, 0, 160)?;
    let status = f.status.as_deref();
    let assignee = f.assignee.as_deref();
    if status.is_some_and(|s| !STATUSES.contains(&s))
        || assignee.is_some_and(|s| !ASSIGNEES.contains(&s))
    {
        return Err(Error::bad("Invalid task filter."));
    }

    let by_column = status.is_some() && !matches!(&f.before, Some(Cursor::Id(_)));
    let (id, rank, at) = match f.before {
        None => (None, None, None),
        Some(Cursor::Id(id)) => (Some(id), None, None),
        Some(Cursor::Board { id, rank, at }) if by_column && (0..=3).contains(&rank) => {
            (Some(id), Some(rank), Some(at))
        }
        _ => return Err(Error::bad("Invalid board cursor for this task list.")),
    };
    macro_rules! list_query {
        ($rank:literal,$date:literal,$continuation:literal) => { concat!(
            "SELECT to_jsonb(t)-'sort_rank'-'sort_at' AS body, sort_rank, sort_at FROM (
            SELECT ", task_fields!(), ", ", $rank, " AS sort_rank, ", $date, " AS sort_at
            FROM mira_tasks WHERE owner=$1 AND deleted_at IS NULL
            AND CASE WHEN $2::text ~ '^#[0-9]+$' THEN task_number = substring($2 from 2)::numeric
                ELSE strpos(lower(title || ' ' || description || ' ' || labels::text), lower($2)) > 0 END
            AND ($3::text IS NULL OR status=$3) AND ($4::text IS NULL OR assignee=$4)
            AND (NOT $5::boolean OR (status <> 'done' AND due_at <= now()))
         ) t WHERE ", $continuation, " LIMIT 31"
        )};
    }
    macro_rules! column_query {
        ($rank:literal, $date:literal) => { list_query!($rank, $date,
            "($6::uuid IS NULL OR (sort_rank,sort_at,id)<($7,$8,$6)) ORDER BY sort_rank DESC,sort_at DESC,id DESC") };
    }
    let query = match (by_column, status) {
        (true, Some("done")) => column_query!("0", "completed_at"),
        (true, _) => column_query!(
            "array_position(ARRAY['low','normal','high','urgent'],priority)-1",
            "created_at"
        ),
        (false, _) => list_query!(
            "0",
            "created_at",
            "($6::uuid IS NULL OR id<$6) ORDER BY id DESC"
        ),
    };
    let mut q = sqlx::query(query)
        .bind(owner)
        .bind(search)
        .bind(status)
        .bind(assignee)
        .bind(f.due)
        .bind(id);
    if by_column {
        q = q.bind(rank).bind(at);
    }
    let records = q.fetch_all(pool).await?;
    let mut rows = Vec::with_capacity(records.len().min(30));
    let mut next_cursor = Value::Null;
    for (index, record) in records.iter().take(30).enumerate() {
        let row: Value = record.try_get("body")?;
        if index == 29 && records.len() > 30 {
            next_cursor = if by_column {
                json!({"id": row["id"], "rank": record.try_get::<i32, _>("sort_rank")?,
                    "at": record.try_get::<DateTime<Utc>, _>("sort_at")?})
            } else {
                row["id"].clone()
            };
        }
        rows.push(row);
    }
    Ok(json!({"rows":rows, "nextCursor":next_cursor}))
}

pub(super) async fn progress(
    pool: &PgPool,
    owner: &str,
    input: ProgressPage,
) -> Result<Value, Error> {
    // This single snapshot verifies ownership and paginates progress for the same live task.
    let page: Option<Value> = sqlx::query_scalar(r#"
        SELECT coalesce((SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id DESC) FROM
            (SELECT id, actor, content, created_at AS "createdAt" FROM mira_progress
            WHERE task_id=t.id AND ($3::uuid IS NULL OR id<$3) ORDER BY id DESC LIMIT 31) p),
            '[]'::jsonb)
        FROM mira_tasks t WHERE t.id=$1 AND t.owner=$2 AND t.deleted_at IS NULL"#)
        .bind(input.id).bind(owner).bind(input.before).fetch_optional(pool).await?;
    let mut page = page.ok_or_else(|| Error::missing("Task not found."))?;
    let rows = page.as_array_mut().expect("jsonb_agg result is an array");
    let next = if rows.len() > 30 {
        rows.truncate(30);
        rows[29]["id"].clone()
    } else {
        Value::Null
    };
    Ok(json!({"rows": rows, "nextCursor": next}))
}
