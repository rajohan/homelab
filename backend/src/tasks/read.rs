use super::{Error, bounded_text, model::*};
use sqlx::{PgPool, Row, types::Json};
use uuid::Uuid;

macro_rules! task_fields {
    () => {
        r#"id, task_number AS number, title, description, status, assignee,
 CASE WHEN assignee='mira' THEN (
    SELECT a.name FROM mira_conversations c
    JOIN mira_agents a ON a.owner=c.owner AND a.id::text=c.settings->>'agent'
    WHERE c.id=mira_tasks.conversation_id AND c.owner=mira_tasks.owner AND c.deleted_at IS NULL
 ) END AS "agentName",
 priority, labels, auto_start AS "autoStart", fallback_models AS "fallbackModels", due_at AS "dueAt",
 completion_criteria AS "completionCriteria", completed_at AS "completedAt",
 conversation_id AS "conversationId", version, created_at AS "createdAt",
 updated_at AS "updatedAt""#
    };
}

pub(super) async fn read(pool: &PgPool, owner: &str, key: Lookup) -> Result<Task, Error> {
    let (lookup_id, lookup_number) = match key {
        Lookup::Id { id } => (Some(id), None),
        Lookup::Number {
            number: Number(number),
        } if (1..=MAX_REFERENCE).contains(&number) => (None, Some(number)),
        _ => return Err(Error::bad("Invalid task number.")),
    };
    let query = concat!(
        "SELECT to_jsonb(t) FROM (SELECT ",
        task_fields!(),
        // Text is the operator's own when nobody else is recorded as having created
        // or changed the task. A change the operator approved is recorded as theirs.
        // The predicate matches the partial index mira_audit_task_other_authors.
        r#", NOT EXISTS(SELECT 1 FROM mira_audit a WHERE a.owner=mira_tasks.owner
            AND a.target=mira_tasks.id::text AND a.action IN ('task.created','task.updated')
            AND a.actor<>'human:'||a.owner) AS "operatorAuthored""#,
        " FROM mira_tasks WHERE owner=$1
         AND deleted_at IS NULL AND (id=$2 OR task_number=$3::bigint)) t"
    );
    sqlx::query_scalar::<_, Json<Task>>(query)
        .bind(owner)
        .bind(lookup_id)
        .bind(lookup_number)
        .fetch_optional(pool)
        .await?
        .map(|Json(task)| task)
        .ok_or_else(|| Error::missing("Task not found."))
}

pub(super) async fn references(
    pool: &PgPool,
    owner: &str,
    input: References,
) -> Result<Vec<Number>, Error> {
    let numbers = input.numbers.into_iter().map(|n| n.0).collect::<Vec<_>>();
    if !(1..=MAX_REFERENCES).contains(&numbers.len())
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
    Ok(found.into_iter().map(|n| Number(i64::from(n))).collect())
}

pub(super) async fn list(
    pool: &PgPool,
    owner: &str,
    f: Filters,
) -> Result<Page<Task, Cursor>, Error> {
    let search = bounded_text(&f.search, 0, MAX_SEARCH)?;
    let status = f.status.map(Status::as_str);
    let assignee = f.assignee.map(Assignee::as_str);
    let (id, rank, at) = match (status, f.before) {
        (_, None) => (None, None, None),
        (None, Some(Cursor::Id(id))) => (Some(id), None, None),
        (Some(column), Some(Cursor::Board { id, rank, at }))
            if (0..=3).contains(&rank) && (column != "done" || rank == 0) =>
        {
            (Some(id), Some(rank), Some(at))
        }
        _ => {
            return Err(Error::bad(
                "Invalid task cursor. Restart the list with the same filters.",
            ));
        }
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
    let query = match status {
        Some("done") => column_query!("0", "completed_at"),
        Some(_) => column_query!(
            "array_position(ARRAY['low','normal','high','urgent'],priority)-1",
            "created_at"
        ),
        None => list_query!(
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
    if status.is_some() {
        q = q.bind(rank).bind(at);
    }
    let records = q.fetch_all(pool).await?;
    let mut rows = Vec::with_capacity(records.len().min(30));
    let mut next_cursor = None;
    for (index, record) in records.iter().take(30).enumerate() {
        let Json(row): Json<Task> = record.try_get("body")?;
        if index == 29 && records.len() > 30 {
            next_cursor = Some(if status.is_some() {
                Cursor::Board {
                    id: row.id,
                    rank: record.try_get("sort_rank")?,
                    at: record.try_get("sort_at")?,
                }
            } else {
                Cursor::Id(row.id)
            });
        }
        rows.push(row);
    }
    Ok(Page { rows, next_cursor })
}

pub(super) async fn progress(
    pool: &PgPool,
    owner: &str,
    input: ProgressPage,
) -> Result<Page<Progress, Uuid>, Error> {
    // This single snapshot verifies ownership and paginates progress for the same live task.
    let query = concat!(
        r#"SELECT coalesce((SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id DESC) FROM
            (SELECT n.id, n.actor, n.content, n.created_at AS "createdAt", n.edited_at AS "editedAt",
                CASE WHEN "#,
        include_str!("editable.sql"),
        r#" THEN n.revision END AS revision,
                n.actor='human:'||t.owner AS "operatorAuthored",
                (SELECT "#,
        crate::mira::run_agent_name!(),
        r#"
                 FROM mira_runs r JOIN mira_conversations c
                    ON c.id=r.conversation_id AND c.owner=r.owner AND c.deleted_at IS NULL
                 WHERE r.owner=t.owner AND r.id=CASE WHEN n.actor LIKE 'mira:%'
                    AND pg_input_is_valid(substr(n.actor,6),'uuid') THEN substr(n.actor,6)::uuid END
                ) AS agent
             FROM mira_progress n WHERE n.task_id=t.id AND ($3::uuid IS NULL OR n.id<$3)
             ORDER BY n.id DESC LIMIT 31) p), '[]'::jsonb)
        FROM mira_tasks t WHERE t.id=$1 AND t.owner=$2 AND t.deleted_at IS NULL"#
    );
    let (actor, run) = super::write::editor();
    let page: Option<Json<Vec<Progress>>> = sqlx::query_scalar(query)
        .bind(input.id)
        .bind(owner)
        .bind(input.before)
        .bind(actor)
        .bind(run)
        .fetch_optional(pool)
        .await?;
    let Json(mut rows) = page.ok_or_else(|| Error::missing("Task not found."))?;
    let next_cursor = if rows.len() > 30 {
        rows.truncate(30);
        Some(rows[29].id)
    } else {
        None
    };
    Ok(Page { rows, next_cursor })
}
