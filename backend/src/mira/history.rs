mod output;
use super::{authority::RunPrincipal, *};
pub(super) use output::output_schema;
use sqlx::types::Json;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Browse {
    before_message_id: Option<Uuid>,
    #[schemars(length(min = 2, max = 160))]
    query: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Search {
    #[schemars(length(min = 2, max = 160))]
    query: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Read {
    message_id: Uuid,
    #[serde(default)]
    #[schemars(range(min = 0, max = 256000))]
    offset: i32,
}
pub(super) const OPS: &[Operation] = &[
    Operation::operator::<Browse>(
        "mira_conversation_history",
        "Read earlier replies in the current conversation. Page with nextBeforeMessageId or search for words.",
    ),
    Operation::operator::<Search>(
        "mira_history_search",
        "Search completed replies in other conversations enabled for recall. Cite their source links.",
    ),
    Operation::operator::<Read>(
        "mira_history_read",
        "Read a historical reply in chunks, with neighboring excerpts and a link to its conversation.",
    ),
];

macro_rules! scoped {
    ($query:literal) => {
        concat!(include_str!("history_scope.sql"), " ", $query)
    };
}

pub(super) async fn excerpts(
    pool: &PgPool,
    principal: &RunPrincipal,
    before: Option<Uuid>,
    search: Option<String>,
    after: Option<Uuid>,
    limit: i64,
    len: i32,
) -> Result<Vec<output::Excerpt>, Error> {
    Ok(sqlx::query_scalar::<_, Json<output::Excerpt>>(scoped!(r#"SELECT jsonb_build_object('messageId',id,'sourceMessageId',source_id,'partId',id,'role',role,'author',author,'state',state,'createdAt',created_at,'truncated',length(body)>$6,'excerpt',left(body,$6),'attachmentIds',files,'reactions',reactions)
        FROM reply WHERE current_chat AND ($3::uuid IS NULL OR id<$3) AND ($7::uuid IS NULL OR id>$7) AND ($4::text IS NULL OR to_tsvector('simple',body) @@ websearch_to_tsquery('simple',$4)) ORDER BY id DESC LIMIT $5"#))
        .bind(principal.id()).bind(principal.lease()).bind(before).bind(search).bind(limit).bind(len).bind(after).fetch_all(pool).await?.into_iter().map(|Json(row)|row).collect())
}
/// Replies of the current conversation from the oldest on, strictly between two replies
/// when those are given.
pub(super) async fn oldest(
    pool: &PgPool,
    principal: &RunPrincipal,
    after: Option<Uuid>,
    before: Option<Uuid>,
    limit: i64,
    len: i32,
) -> Result<Vec<output::Excerpt>, Error> {
    Ok(sqlx::query_scalar::<_, Json<output::Excerpt>>(scoped!(r#"SELECT jsonb_build_object('messageId',id,'sourceMessageId',source_id,'partId',id,'role',role,'author',author,'state',state,'createdAt',created_at,'truncated',length(body)>$6,'excerpt',left(body,$6),'attachmentIds',files,'reactions',reactions)
        FROM reply WHERE current_chat AND ($3::uuid IS NULL OR id>$3) AND ($4::uuid IS NULL OR id<$4) ORDER BY id LIMIT $5"#))
        .bind(principal.id()).bind(principal.lease()).bind(after).bind(before).bind(limit).bind(len).fetch_all(pool).await?.into_iter().map(|Json(row)|row).collect())
}
pub(super) async fn call(pool: &PgPool, op: &str, input: Value) -> Result<Value, Error> {
    let principal = super::active_run()?;
    match op {
        "mira_conversation_history" => {
            let q: Browse = serde_json::from_value(input)?;
            let search = q
                .query
                .as_deref()
                .map(|s| bounded(s, 2, 160))
                .transpose()?
                .map(str::to_owned);
            let mut rows =
                excerpts(pool, &principal, q.before_message_id, search, None, 9, 2400)
                    .await?;
            let more = rows.len() > 8;
            rows.truncate(8);
            let next = if more {
                rows.last().map(|v| v.message_id)
            } else {
                None
            };
            Ok(json!(output::BrowsePage {
                conversation_id: principal.chat(),
                source: format!("/mira/{}", principal.chat()),
                rows,
                next_before_message_id: next
            }))
        }
        "mira_history_search" => {
            let q: Search = serde_json::from_value(input)?;
            let mut rows=sqlx::query_scalar::<_,Json<output::Hit>>(scoped!(r#"SELECT jsonb_build_object('conversationId',chat,'title',title,'messageId',id,'role',role,'author',author,'createdAt',created_at,'excerpt',left(ts_headline('simple',body,q,'StartSel="",StopSel="",MaxWords=90,MinWords=30,MaxFragments=2'),2400),'source','/mira/'||chat::text) FROM reply CROSS JOIN websearch_to_tsquery('simple',$3) q
                WHERE NOT current_chat AND to_tsvector('simple',source_body) @@ q AND to_tsvector('simple',body) @@ q ORDER BY ts_rank_cd(to_tsvector('simple',body),q) DESC,id DESC LIMIT 9"#))
                .bind(principal.id()).bind(principal.lease()).bind(bounded(&q.query,2,160)?).fetch_all(pool).await?;
            let more = rows.len() > 8;
            rows.truncate(8);
            Ok(json!(output::SearchPage {
                rows: rows.into_iter().map(|Json(r)| r).collect(),
                more_available: more
            }))
        }
        "mira_history_read" => {
            let q: Read = serde_json::from_value(input)?;
            if !(0..=256000).contains(&q.offset) {
                return Err(Error::bad("Invalid message offset."));
            }
            let Json(message)=sqlx::query_scalar::<_,Json<output::Chunk>>(scoped!(r#"SELECT jsonb_build_object('conversationId',chat,'title',title,'messageId',id,'role',role,'author',author,'state',state,'createdAt',created_at,'content',substring(body FROM $4+1 FOR 6000),'nextOffset',CASE WHEN $4+6000<length(body) THEN $4+6000 END,'source','/mira/'||chat::text) FROM reply WHERE id=$3 OR (source_id=$3 AND reply.offset=0) ORDER BY id LIMIT 1"#))
                .bind(principal.id()).bind(principal.lease()).bind(q.message_id).bind(q.offset).fetch_optional(pool).await?.ok_or_else(||Error::missing("Historical message not found."))?;
            let (chat, id) = message.position();
            let context=sqlx::query_scalar::<_,Json<output::Neighbor>>(scoped!(r#", neighbors AS (
                (SELECT id,role,author,state,created_at,left(body,1200) AS excerpt FROM reply WHERE chat=$3 AND id<$4 ORDER BY id DESC LIMIT 2)
                UNION ALL (SELECT id,role,author,state,created_at,left(body,1200) FROM reply WHERE chat=$3 AND id>$4 ORDER BY id LIMIT 2))
                SELECT jsonb_build_object('messageId',id,'role',role,'author',author,'state',state,'createdAt',created_at,'excerpt',excerpt) FROM neighbors ORDER BY id"#))
                .bind(principal.id()).bind(principal.lease()).bind(chat).bind(id).fetch_all(pool).await?.into_iter().map(|Json(r)|r).collect();
            Ok(json!(output::Detail { message, context }))
        }
        _ => Err(Error::missing("Unknown conversation history operation.")),
    }
}
