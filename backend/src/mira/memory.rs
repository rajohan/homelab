use super::*;

const READ: &str = "mira:memory:read";
const WRITE: &str = "mira:memory:write";

#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Memory {
    id: Uuid,
    title: String,
    content: String,
    /// Attached to every run that uses saved memory, whether or not it matches.
    general: bool,
    version: i32,
    updated_at: String,
}
pub(super) const OPS: &[Operation] = &[
    Operation::new::<List>("mira_memory_list", "Search the owner's saved memory.", READ),
    Operation::new::<Create>("mira_memory_create", "Save an explicit memory.", WRITE),
    Operation::new::<Update>(
        "mira_memory_update",
        "Update a particular version of a saved memory.",
        WRITE,
    ),
    Operation::new::<Versioned>(
        "mira_memory_delete",
        "Delete a particular version of a saved memory.",
        WRITE,
    ),
];

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct List {
    before: Option<Uuid>,
    #[serde(default)]
    #[schemars(length(max = 160))]
    search: String,
    // Older dashboard clients share their page shape with archived conversations.
    #[serde(default, rename = "archived")]
    _archived: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Create {
    #[schemars(length(min = 1, max = 160))]
    title: String,
    #[schemars(length(max = 32000))]
    content: String,
    /// A standing preference to attach to every run. Leave out for ordinary memories.
    #[serde(default)]
    general: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Update {
    id: Uuid,
    #[schemars(range(min = 1))]
    version: i32,
    #[schemars(length(min = 1, max = 160))]
    title: String,
    #[schemars(length(max = 32000))]
    content: String,
    /// Whether to attach it to every run. Leave out to keep the current choice.
    general: Option<bool>,
}

/// Memories marked general that every run gets, most recently changed first.
const GENERAL: i64 = 4;
/// Longest excerpt of one general memory, in characters.
const GENERAL_EXCERPT: usize = 500;
/// Memories attached to a run because they match its request.
const RELEVANT: i64 = 6;
/// Recently saved memories that fill in when fewer than this many are marked general.
const RECENT: i64 = 2;
/// Longest excerpt of one other memory, in characters.
const EXCERPT: usize = 1000;
/// Characters of excerpts attached to one run in total.
const BUDGET: usize = 6000;
/// Part of the budget kept for each recently saved memory that fills in.
const RESERVED: usize = 500;

// Ranks in the query because the table holds one operator's notes and stays small.
// Words are matched as written (host names, PR numbers, commands) and by their
// Norwegian and English stems. A title match weighs more than a content match, and
// a memory changed in the last months scores up to 30 % higher than an old one.
const CONTEXT_SQL: &str = r#"
WITH terms AS (
    SELECT string_agg(lexeme, ' ') AS words FROM (
        SELECT lexeme FROM unnest(to_tsvector('simple', $2))
        WHERE length(lexeme) >= 2
            AND length(to_tsvector('norwegian', lexeme)) > 0
            AND length(to_tsvector('english', lexeme)) > 0
        ORDER BY lexeme LIMIT 80
    ) kept
), request AS (
    SELECT NULLIF(replace(plainto_tsquery('simple', words)::text, '&', '|'), '')::tsquery
            AS exact,
        NULLIF(replace(plainto_tsquery('norwegian', words)::text, '&', '|'), '')::tsquery
            AS norwegian,
        NULLIF(replace(plainto_tsquery('english', words)::text, '&', '|'), '')::tsquery
            AS english
    FROM terms
), scored AS (
    SELECT m.id, m.title, left(m.content, $3) AS excerpt, m.updated_at, m.general,
        count(*) OVER () AS total,
        (COALESCE(ts_rank(setweight(to_tsvector('simple', m.title), 'A')
                || setweight(to_tsvector('simple', m.content), 'C'), r.exact, 1), 0)
            + COALESCE(ts_rank(setweight(to_tsvector('norwegian', m.title), 'A')
                || setweight(to_tsvector('norwegian', m.content), 'C'), r.norwegian, 1), 0)
            + COALESCE(ts_rank(setweight(to_tsvector('english', m.title), 'A')
                || setweight(to_tsvector('english', m.content), 'C'), r.english, 1), 0))
            * (1 + 0.3 * exp(-GREATEST(extract(epoch FROM now() - m.updated_at), 0)
                / 7776000.0)) AS score
    FROM mira_memory m CROSS JOIN request r WHERE m.owner = $1
), general AS (
    SELECT * FROM scored WHERE general ORDER BY updated_at DESC, id DESC LIMIT $6
), relevant AS (
    SELECT * FROM scored WHERE score > 0 AND id NOT IN (SELECT id FROM general)
    ORDER BY score DESC, updated_at DESC, id DESC LIMIT $4
), recent AS (
    SELECT * FROM scored
    WHERE id NOT IN (SELECT id FROM general) AND id NOT IN (SELECT id FROM relevant)
    ORDER BY updated_at DESC, id DESC
    LIMIT GREATEST($5 - (SELECT count(*) FROM general), 0)
)
SELECT id, title, excerpt, total, kind FROM (
    SELECT *, 0 AS kind FROM general
    UNION ALL SELECT *, 1 AS kind FROM relevant
    UNION ALL SELECT *, 2 AS kind FROM recent
) chosen ORDER BY kind, CASE WHEN kind = 1 THEN score END DESC NULLS LAST,
    updated_at DESC, id DESC"#;

/// Chooses the saved memories a run starts with, within one character budget. The
/// memories marked general come first and are always attached, up to `GENERAL` of them.
/// Those that best match the request follow, then the most recently saved when fewer
/// than `RECENT` are marked general.
///
/// @param pool Database to read from.
/// @param owner Operator whose memories are read.
/// @param request Title and text of the request the run answers.
/// @returns The text to attach, or `None` when nothing is saved.
pub(crate) async fn context(
    pool: &PgPool,
    owner: &str,
    request: &str,
) -> Result<Option<String>, Error> {
    let request: String = request.chars().take(4000).collect();
    let rows = sqlx::query_as::<_, (Uuid, String, String, i64, i32)>(CONTEXT_SQL)
        .bind(owner)
        .bind(request)
        .bind(EXCERPT as i32)
        .bind(RELEVANT)
        .bind(RECENT)
        .bind(GENERAL)
        .fetch_all(pool)
        .await?;
    let Some(total) = rows.first().map(|row| row.3) else {
        return Ok(None);
    };
    // General memories are served first and in full measure, so a marked memory is never
    // crowded out. Matches use the rest, apart from what is kept for the recently saved
    // memories that fill in, which also get whatever the matches did not use.
    let marked = rows.iter().filter(|row| row.4 == 0).count();
    let mut reserved = RESERVED * (RECENT as usize).saturating_sub(marked);
    let mut left = BUDGET - reserved;
    let (mut general, mut relevant, mut recent) = (vec![], vec![], vec![]);
    for (id, title, excerpt, _, kind) in rows {
        // Each recently saved memory brings its own share, so the first cannot use the
        // second one's.
        if kind == 2 {
            let share = reserved.min(RESERVED);
            reserved -= share;
            left += share;
        }
        // A cut-off scrap of a note misleads more than it helps. The general memories
        // come first and never get this far down the budget.
        if kind != 0 && left < 200 {
            continue;
        }
        let limit = if kind == 0 { GENERAL_EXCERPT } else { left };
        let excerpt: String = excerpt.chars().take(limit).collect();
        left -= excerpt.chars().count();
        let list = match kind {
            0 => &mut general,
            1 => &mut relevant,
            _ => &mut recent,
        };
        list.push(json!({"id": id, "title": title, "excerpt": excerpt}));
    }
    let more = total - (relevant.len() + general.len() + recent.len()) as i64;
    let mut out = String::from(
        "Saved operator context. Confirm it against current instructions. Excerpts stop at 1000 characters, standing preferences at 500.",
    );
    if more > 0 {
        out.push_str(&format!(
            " {more} more saved memories are not shown; search them with mira_memory_list."
        ));
    }
    if !general.is_empty() {
        out.push_str(&format!(
            "\nStanding preferences: {}",
            serde_json::to_string(&general)?
        ));
    }
    if !relevant.is_empty() {
        out.push_str(&format!(
            "\nMatching this request: {}",
            serde_json::to_string(&relevant)?
        ));
    }
    if !recent.is_empty() {
        out.push_str(&format!(
            "\nMost recently saved: {}",
            serde_json::to_string(&recent)?
        ));
    }
    Ok(Some(out))
}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    if op == "mira_memory_list" {
        let q: List = serde_json::from_value(input)?;
        let rows = sqlx::query_scalar::<_, sqlx::types::Json<Memory>>(
            r#"
            SELECT to_jsonb(m) FROM (
                SELECT id,title,content,general,version,updated_at::text AS "updatedAt"
                FROM mira_memory WHERE owner=$1 AND ($2::uuid IS NULL OR id < $2)
                    AND (strpos(lower(title || ' ' || content), lower($3)) > 0
                        OR to_tsvector('simple', title || ' ' || content)
                            @@ plainto_tsquery('simple', $3)
                        OR to_tsvector('norwegian', title || ' ' || content)
                            @@ plainto_tsquery('norwegian', $3)
                        OR to_tsvector('english', title || ' ' || content)
                            @@ plainto_tsquery('english', $3))
                ORDER BY id DESC LIMIT 30
            ) m"#,
        )
        .bind(owner)
        .bind(q.before)
        .bind(bounded(&q.search, 0, 160)?)
        .fetch_all(pool)
        .await?;
        return Ok(output::Page::from_rows(rows, 30, |m| m.id));
    }
    let mut tx = pool.begin().await?;
    let result = write_in(&mut tx, owner, op, input).await?;
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn write_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let (id, event, value) = match op {
        "mira_memory_create" => {
            let q: Create = serde_json::from_value(input)?;
            let id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO mira_memory (id,owner,title,content,general) VALUES($1,$2,$3,$4,$5)",
            )
            .bind(id)
            .bind(owner)
            .bind(bounded(&q.title, 1, 160)?)
            .bind(bounded(&q.content, 0, 32000)?)
            .bind(q.general)
            .execute(&mut **tx)
            .await?;
            (id, "memory.created", json!(Record { id }))
        }
        "mira_memory_update" => {
            let q: Update = serde_json::from_value(input)?;
            let result=sqlx::query("UPDATE mira_memory SET title=$4,content=$5,general=COALESCE($6,general),version=version+1,updated_at=now() WHERE id=$1 AND owner=$2 AND version=$3")
                .bind(q.id).bind(owner).bind(q.version).bind(bounded(&q.title,1,160)?).bind(bounded(&q.content,0,32000)?).bind(q.general)
                .execute(&mut **tx).await?;
            require_changed(result.rows_affected())?;
            (q.id, "memory.updated", json!(Record { id: q.id }))
        }
        "mira_memory_delete" => {
            let q: Versioned = serde_json::from_value(input)?;
            let result = sqlx::query(
                "DELETE FROM mira_memory WHERE id=$1 AND owner=$2 AND version=$3",
            )
            .bind(q.id)
            .bind(owner)
            .bind(q.version)
            .execute(&mut **tx)
            .await?;
            require_changed(result.rows_affected())?;
            (q.id, "memory.deleted", Value::Null)
        }
        _ => return Err(Error::missing("Unknown memory operation.")),
    };
    crate::event(tx, owner, event, &id.to_string()).await?;
    Ok(value)
}
