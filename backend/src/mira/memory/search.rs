//! Finds the saved memories that match a request, by word and by meaning.
use super::*;

/// Most memories marked general that are read for one run, most recently changed first.
const GENERAL: i64 = 50;
/// Characters the memories marked general share in one run. They do not count against
/// `BUDGET`, so standing preferences never take room from the matches.
const STANDING: usize = 3000;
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
/// Largest cosine distance at which a passage counts as a match by meaning. Unrelated
/// text sits well above this with the embedding model in use.
const DISTANCE: f64 = 0.7;
/// Most memories one search by Mira returns.
const FOUND: i64 = 10;

// Ranks each memory by its best passage. `$1` is the owner, `$2` the request, `$3` its
// embedding as a pgvector literal or NULL, and `$4` the largest distance that counts.
// Words are matched as written (host names, PR numbers, commands) and by their
// Norwegian and English stems, with a title match weighing more than a content match.
// The two rankings are combined by reciprocal rank, so a memory found both ways comes
// first and neither score has to be scaled to the other.
macro_rules! ranked {
    () => {
        r#"
WITH terms AS (
    SELECT string_agg(lexeme, ' ') AS words FROM (
        SELECT lexeme FROM unnest(to_tsvector('simple', $2))
        WHERE length(lexeme) >= 2
            AND length(to_tsvector('norwegian', lexeme)) > 0
            AND length(to_tsvector('english', lexeme)) > 0
        ORDER BY lexeme LIMIT 80
    ) kept
), ask AS (
    SELECT NULLIF(concat_ws(' | ',
        NULLIF(replace(plainto_tsquery('simple', words)::text, '&', '|'), ''),
        NULLIF(replace(plainto_tsquery('norwegian', words)::text, '&', '|'), ''),
        NULLIF(replace(plainto_tsquery('english', words)::text, '&', '|'), '')
    ), '')::tsquery AS query
    FROM terms
), worded AS (
    SELECT DISTINCT ON (c.memory_id) c.memory_id, c.ordinal,
        ts_rank(c.words, a.query, 1) AS rank
    FROM mira_memory_chunks c CROSS JOIN ask a
    WHERE c.owner = $1 AND c.words @@ a.query
    ORDER BY c.memory_id, rank DESC, c.ordinal
), near AS (
    SELECT DISTINCT ON (memory_id) memory_id, ordinal, distance FROM (
        SELECT c.memory_id, c.ordinal,
            c.embedding OPERATOR(vectors.<=>) $3::text::vectors.halfvec AS distance
        FROM mira_memory_chunks c
        WHERE c.owner = $1 AND c.embedding IS NOT NULL AND $3::text IS NOT NULL
        ORDER BY distance LIMIT 60
    ) nearest WHERE distance <= $4
    ORDER BY memory_id, distance
), ranked AS (
    SELECT memory_id, COALESCE(n.ordinal, w.ordinal) AS ordinal,
        COALESCE(1.0 / (60 + w.place), 0) + COALESCE(1.0 / (60 + n.place), 0) AS fused
    FROM (SELECT *, row_number() OVER (ORDER BY rank DESC, memory_id) AS place
            FROM worded) w
    FULL JOIN (SELECT *, row_number() OVER (ORDER BY distance, memory_id) AS place
            FROM near) n USING (memory_id)
), scored AS (
    SELECT m.id, m.title, m.updated_at, m.general, count(*) OVER () AS total,
        m.content AS whole, COALESCE(c.content, m.content) AS passage,
        COALESCE(r.fused, 0) * (1 + 0.3 * exp(-GREATEST(
            extract(epoch FROM now() - m.updated_at), 0) / 7776000.0)) AS score
    FROM mira_memory m
    LEFT JOIN ranked r ON r.memory_id = m.id
    LEFT JOIN mira_memory_chunks c ON c.memory_id = m.id AND c.ordinal = r.ordinal
        AND c.version = m.version
    WHERE m.owner = $1 AND m.deleted_at IS NULL
)"#
    };
}

// A memory changed in the last months scores up to 30 % higher than an old one.
const CONTEXT: &str = concat!(
    ranked!(),
    r#", general AS (
    SELECT * FROM scored WHERE general ORDER BY updated_at DESC, id DESC LIMIT $8
), relevant AS (
    SELECT * FROM scored WHERE score > 0 AND id NOT IN (SELECT id FROM general)
    ORDER BY score DESC, updated_at DESC, id DESC LIMIT $6
), recent AS (
    SELECT * FROM scored
    WHERE id NOT IN (SELECT id FROM general) AND id NOT IN (SELECT id FROM relevant)
    ORDER BY updated_at DESC, id DESC
    LIMIT GREATEST($7 - (SELECT count(*) FROM general), 0)
)
SELECT id, title, CASE WHEN kind = 0 THEN left(whole, $9) ELSE left(passage, $5) END
        AS excerpt, total, kind FROM (
    SELECT *, 0 AS kind FROM general
    UNION ALL SELECT *, 1 AS kind FROM relevant
    UNION ALL SELECT *, 2 AS kind FROM recent
) chosen ORDER BY kind, CASE WHEN kind = 1 THEN score END DESC NULLS LAST,
    updated_at DESC, id DESC"#
);

const FIND: &str = concat!(
    ranked!(),
    r#"
SELECT to_jsonb(found) FROM (
    SELECT id, title, left(passage, $5) AS excerpt, general,
        updated_at::text AS "updatedAt"
    FROM scored WHERE score > 0 ORDER BY score DESC, updated_at DESC, id DESC LIMIT $6
) found"#
);

/// One memory found by a search, with the passage that matched best.
#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::mira) struct Hit {
    id: Uuid,
    title: String,
    /// The best matching passage, cut at 1000 characters.
    excerpt: String,
    general: bool,
    updated_at: String,
}

#[derive(serde::Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in crate::mira) struct Found {
    /// Best match first.
    rows: Vec<Hit>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Find {
    /// What to look for, in ordinary words. Matches by meaning as well as by word.
    #[schemars(length(min = 1, max = 1000))]
    query: String,
}

/// Searches the owner's memories for one request and returns the best matches.
pub(super) async fn find(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let q: Find = serde_json::from_value(input)?;
    let query = bounded(&q.query, 1, 1000)?;
    let rows = sqlx::query_scalar::<_, sqlx::types::Json<Hit>>(FIND)
        .bind(owner)
        .bind(query)
        .bind(embed::query(query).await)
        .bind(DISTANCE)
        .bind(EXCERPT as i32)
        .bind(FOUND)
        .fetch_all(pool)
        .await?;
    let rows: Vec<Hit> = rows.into_iter().map(|row| row.0).collect();
    used(pool, rows.iter().map(|row| row.id).collect()).await?;
    Ok(json!(Found { rows }))
}

/// Records that memories were given to a run, so upkeep can tell which are never used.
async fn used(pool: &PgPool, ids: Vec<Uuid>) -> Result<(), Error> {
    sqlx::query("UPDATE mira_memory SET used_at=now() WHERE id = ANY($1)")
        .bind(ids)
        .execute(pool)
        .await?;
    Ok(())
}

/// Chooses the saved memories a run starts with. The memories marked general come first
/// and share `STANDING` characters, most recently changed first. Those that best match
/// the request follow within `BUDGET`, then the most recently saved when fewer than
/// `RECENT` are marked general.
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
    let vector = embed::query(&request).await;
    let rows = sqlx::query_as::<_, (Uuid, String, String, i64, i32)>(CONTEXT)
        .bind(owner)
        .bind(request)
        .bind(vector)
        .bind(DISTANCE)
        .bind(EXCERPT as i32)
        .bind(RELEVANT)
        .bind(RECENT)
        .bind(GENERAL)
        .bind(STANDING as i32)
        .fetch_all(pool)
        .await?;
    let Some(total) = rows.first().map(|row| row.3) else {
        return Ok(None);
    };
    used(pool, rows.iter().map(|row| row.0).collect()).await?;
    // General memories have their own allowance, so a marked memory is never crowded out
    // by a match. Matches use the budget, apart from what is kept for the recently saved
    // memories that fill in, which also get whatever the matches did not use.
    let filling = rows.iter().filter(|row| row.4 == 2).count();
    let mut reserved = RESERVED * filling;
    let mut left = BUDGET - reserved;
    let mut standing = STANDING;
    let (mut general, mut relevant, mut recent) = (vec![], vec![], vec![]);
    for (id, title, excerpt, _, kind) in rows {
        // Each recently saved memory brings its own share, so the first cannot use the
        // second one's.
        if kind == 2 {
            let share = reserved.min(RESERVED);
            reserved -= share;
            left += share;
        }
        let room = if kind == 0 { &mut standing } else { &mut left };
        // A cut-off scrap of a note misleads more than it helps. A standing preference
        // is attached whole or left out, apart from one longer than the whole allowance.
        let whole = excerpt.chars().count() <= *room || *room == STANDING;
        if (kind == 0 && !whole) || (kind != 0 && *room < 200) {
            continue;
        }
        let excerpt: String = excerpt.chars().take(*room).collect();
        *room -= excerpt.chars().count();
        let list = match kind {
            0 => &mut general,
            1 => &mut relevant,
            _ => &mut recent,
        };
        list.push(json!({"id": id, "title": title, "excerpt": excerpt}));
    }
    let more = total - (relevant.len() + general.len() + recent.len()) as i64;
    let mut out = String::from(
        "Saved operator context. Confirm it against current instructions. An excerpt is the passage that matches best and stops at 1000 characters. Standing preferences share 3000 characters, most recently changed first.",
    );
    if more > 0 {
        out.push_str(&format!(
            " {more} more saved memories are not shown; search them with mira_memory_search."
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
