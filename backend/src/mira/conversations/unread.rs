//! What the operator has not read. Each conversation keeps a read marker: the newest
//! message, as the transcript shows it, that its owner has seen. Completed messages from
//! Mira or an agent after it are unread; the operator's own messages never are. Marking
//! changes neither the conversation's version nor its place in the list.
use super::*;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Totals {}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct MarkRead {
    id: Uuid,
    /// The newest message read, as the transcript lists it. Leave out for the
    /// conversation's newest message.
    through: Option<Uuid>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct MarkUnread {
    id: Uuid,
    /// The first message to show unread, as the transcript lists it. Leave out for the
    /// newest completed message from Mira or an agent.
    from: Option<Uuid>,
}

/// The unread messages in the operator's active conversations, in all and by channel,
/// agent and Mira, as the sidebar groups the conversations.
pub(super) async fn totals(pool: &PgPool, owner: &str) -> Result<Value, Error> {
    let totals = sqlx::query_scalar::<_, Json<output::Unread>>(concat!(
        "WITH counted AS MATERIALIZED (
            SELECT c.channel_id AS channel,",
        agent_of!(),
        " AS agent,",
        unread_count!(),
        " AS unread FROM mira_conversations c WHERE ",
        listed!(),
        ")
        SELECT jsonb_build_object('total',coalesce(sum(unread),0)::bigint,
            'working',ARRAY(SELECT DISTINCT r.conversation_id FROM mira_runs r
                JOIN mira_conversations active ON active.id=r.conversation_id AND active.owner=r.owner
                WHERE r.owner=$1 AND r.state IN ('queued','running') AND NOT r.cancel_requested
                  AND active.deleted_at IS NULL AND active.archived_at IS NULL AND r.manual),
            'waiting',ARRAY(SELECT DISTINCT r.conversation_id ",
        crate::mira::questions::pending_requests!(),
        "),
            'mira',coalesce(sum(unread) FILTER (WHERE channel IS NULL AND agent IS NULL),0)::bigint,
            'channels',coalesce((SELECT jsonb_agg(jsonb_build_object('id',channel,'unread',n) ORDER BY channel)
                FROM (SELECT channel,sum(unread)::bigint AS n FROM counted WHERE channel IS NOT NULL
                    GROUP BY channel HAVING sum(unread)>0) g),'[]'::jsonb),
            'agents',coalesce((SELECT jsonb_agg(jsonb_build_object('id',agent,'unread',n) ORDER BY agent)
                FROM (SELECT agent,sum(unread)::bigint AS n FROM counted
                    WHERE channel IS NULL AND agent IS NOT NULL
                    GROUP BY agent HAVING sum(unread)>0) g),'[]'::jsonb))
        FROM counted"
    ))
    .bind(owner)
    .bind(false)
    .bind("")
    .fetch_one(pool)
    .await?;
    Ok(json!(totals.0))
}

/// Mark a conversation read through a message, or through its newest. The marker only
/// moves forward, and never past the conversation's newest message.
pub(super) async fn mark_read(
    pool: &PgPool,
    owner: &str,
    q: MarkRead,
) -> Result<Value, Error> {
    let unread = sqlx::query_scalar::<_, i64>(concat!(
        "UPDATE mira_conversations c SET read_through=GREATEST(c.read_through,
            (SELECT p.id FROM mira_message_replies p WHERE p.conversation_id=c.id
                AND ($3::uuid IS NULL OR p.id<=$3) ORDER BY p.id DESC LIMIT 1))
         WHERE c.owner=$1 AND c.id=$2 AND c.deleted_at IS NULL RETURNING ",
        unread_count!()
    ))
    .bind(owner)
    .bind(q.id)
    .bind(q.through)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| Error::missing("Conversation not found."))?;
    Ok(json!(output::Marked { unread }))
}

/// Mark a conversation unread from a message, or from its newest completed message from
/// Mira or an agent. The marker only moves back.
pub(super) async fn mark_unread(
    pool: &PgPool,
    owner: &str,
    q: MarkUnread,
) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    let marker = sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT read_through FROM mira_conversations
         WHERE owner=$1 AND id=$2 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(owner)
    .bind(q.id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| Error::missing("Conversation not found."))?;
    let from = match q.from {
        Some(from) => from,
        None => sqlx::query_scalar::<_, Uuid>(concat!(
            "SELECT p.id FROM mira_conversations c,",
            countable!(),
            " AND c.id=$1 ORDER BY p.id DESC LIMIT 1"
        ))
        .bind(q.id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| {
            Error::conflict("This conversation has no message from Mira or an agent.")
        })?,
    };
    let before = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM mira_message_replies WHERE conversation_id=$1 AND id<$2
         ORDER BY id DESC LIMIT 1",
    )
    .bind(q.id)
    .bind(from)
    .fetch_optional(&mut *tx)
    .await?;
    // Nothing read, or nothing before the message: the whole conversation is unread.
    let marker = marker
        .zip(before)
        .map(|(marker, before)| marker.min(before));
    let unread = sqlx::query_scalar::<_, i64>(concat!(
        "UPDATE mira_conversations c SET read_through=$2 WHERE c.id=$1 RETURNING ",
        unread_count!()
    ))
    .bind(q.id)
    .bind(marker)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(json!(output::Marked { unread }))
}

/// Mark what the operator wrote read, with everything before it: sending a message reads
/// the conversation.
///
/// @param db The transaction that stored the operator's message.
/// @param owner Owner of the conversation.
/// @param chat The conversation.
pub(in crate::mira) async fn sent(
    db: &mut sqlx::PgConnection,
    owner: &str,
    chat: Uuid,
) -> Result<(), Error> {
    sqlx::query(
        "UPDATE mira_conversations c SET read_through=GREATEST(c.read_through,
            (SELECT p.id FROM mira_message_replies p JOIN mira_messages m ON m.id=p.message_id
                WHERE p.conversation_id=c.id AND m.role='user' AND m.sender IS NULL
                ORDER BY p.id DESC LIMIT 1))
         WHERE c.id=$1 AND c.owner=$2",
    )
    .bind(chat)
    .bind(owner)
    .execute(db)
    .await?;
    Ok(())
}
