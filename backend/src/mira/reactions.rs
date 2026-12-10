//! Emoji reactions the running agent, or Mira, gives the messages of its conversation, as
//! in a chat app. A reaction is shown under the message it is given to.
use super::*;
use unicode_properties::{
    EmojiStatus, UnicodeEmoji,
    emoji::{is_regional_indicator, is_zwj},
};

pub(in crate::mira) const TOOL: &str = "mira_message_react";

pub(super) const OPS: &[Operation] = &[Operation::operator::<React>(
    TOOL,
    "React with one emoji to a message in this conversation, the operator's or another agent's, as in a chat app. The reaction is shown under the message, with your name, to the operator and the agents. Leave out messageId to react to the message your turn answers; mira_conversation_history gives the others. Reacting again with the same emoji changes nothing, and remove takes your reaction away. You can give one message at most three.",
)];

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct React {
    /// One emoji, such as 👍.
    #[schemars(length(min = 1, max = 16))]
    emoji: String,
    /// The message, as mira_conversation_history gives its messageId. Leave out for the
    /// message your turn answers.
    message_id: Option<Uuid>,
    /// Take your reaction with this emoji away instead of giving it.
    #[serde(default)]
    remove: bool,
}

#[derive(serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Reacted {
    /// The message reacted to.
    message_id: Uuid,
    /// The emoji, as the message shows it.
    emoji: String,
    /// Whether your reaction with it is on the message now.
    reacted: bool,
}

/// Emoji one agent, or Mira, may give one message.
const EACH: i64 = 3;
/// Code points one emoji holds at most: enough for a couple with two skin tones or a
/// subdivision's flag.
const LENGTH: usize = 16;

/// Give or take away the running turn's reaction to a message of its conversation.
///
/// @param pool Database the conversation lives in.
/// @param who The running turn that reacts: Mira's, or its agent's.
/// @param input The emoji, the message and whether to remove the reaction.
pub(super) async fn react(
    pool: &PgPool,
    who: &authority::RunPrincipal,
    input: Value,
) -> Result<Value, Error> {
    let q: React = serde_json::from_value(input)?;
    let emoji = emoji(&q.emoji).ok_or_else(|| {
        Error::bad("Give one emoji, such as 👍, without text around it.")
    })?;
    let mut tx = pool.begin().await?;
    // Who reacts, the agent's id and name or Mira, and the message the turn answers.
    let (agent, name, request) = sqlx::query_as::<_, (Option<Uuid>, String, Uuid)>(
        "SELECT a.id,coalesce(a.name,'Mira'),r.user_message_id
         FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
         LEFT JOIN mira_agents a ON a.owner=r.owner AND a.id::text=r.settings->>'agent'
         WHERE r.owner=$1 AND r.id=$2 AND r.lease_token=$3 AND r.state='running'
             AND NOT r.cancel_requested AND c.parent_run_id IS NULL
             AND c.archived_at IS NULL AND c.deleted_at IS NULL
         FOR SHARE OF c",
    )
    .bind(who.owner())
    .bind(who.id())
    .bind(who.lease())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| Error::forbidden("This run can no longer react to messages."))?;
    // A message is reacted to on the reply the transcript shows: the one named, or a
    // message's first. Its writer is the agent that sent it, or none for the operator.
    let (reply, message, writer) = sqlx::query_as::<_, (Uuid, Uuid, Option<String>)>(
        "SELECT p.id,p.message_id,
             CASE WHEN coalesce(part.value->>'role',m.role)='user' THEN m.sender
                  ELSE coalesce((SELECT a.name FROM mira_runs w JOIN mira_agents a
                      ON a.owner=w.owner AND a.id::text=w.settings->>'agent'
                      WHERE w.assistant_message_id=m.id),'Mira') END
         FROM mira_message_replies p
         JOIN mira_messages m ON m.id=p.message_id AND m.conversation_id=p.conversation_id
         LEFT JOIN LATERAL (SELECT value FROM jsonb_array_elements(m.parts)
             WHERE value->>'id'=p.id::text LIMIT 1) part ON true
         WHERE p.conversation_id=$1 AND (p.id=$2 OR (p.message_id=$2 AND p.offset=0))
         ORDER BY p.id LIMIT 1",
    )
    .bind(who.chat())
    .bind(q.message_id.unwrap_or(request))
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| {
        Error::missing(
            "This conversation has no such message. Read mira_conversation_history.",
        )
    })?;
    if writer.is_some_and(|writer| writer.eq_ignore_ascii_case(&name)) {
        return Err(Error::bad(
            "That message is your own. React to the operator's or another agent's.",
        ));
    }
    let event = if q.remove {
        let removed = sqlx::query(
            "DELETE FROM mira_message_reactions WHERE message_id=$1 AND reply_id=$2
                 AND agent_id IS NOT DISTINCT FROM $3 AND emoji=$4",
        )
        .bind(message)
        .bind(reply)
        .bind(agent)
        .bind(&emoji)
        .execute(&mut *tx)
        .await?;
        (removed.rows_affected() > 0).then_some("conversation.reaction_removed")
    } else {
        let others = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM mira_message_reactions WHERE message_id=$1 AND reply_id=$2
                 AND agent_id IS NOT DISTINCT FROM $3 AND emoji<>$4",
        )
        .bind(message)
        .bind(reply)
        .bind(agent)
        .bind(&emoji)
        .fetch_one(&mut *tx)
        .await?;
        if others >= EACH {
            return Err(Error::precondition(
                "You have given this message three reactions. Remove one before you give another.",
            ));
        }
        let added = sqlx::query(
            "INSERT INTO mira_message_reactions(id,conversation_id,message_id,reply_id,agent_id,emoji)
             VALUES($1,$2,$3,$4,$5,$6)
             ON CONFLICT(message_id,reply_id,agent_id,emoji) DO NOTHING",
        )
        .bind(Uuid::now_v7())
        .bind(who.chat())
        .bind(message)
        .bind(reply)
        .bind(agent)
        .bind(&emoji)
        .execute(&mut *tx)
        .await?;
        (added.rows_affected() > 0).then_some("conversation.reacted")
    };
    if let Some(kind) = event {
        crate::event_as(
            &mut tx,
            who.owner(),
            &format!("mira:{}", who.id()),
            kind,
            &who.chat().to_string(),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(json!(Reacted {
        message_id: reply,
        emoji,
        reacted: !q.remove,
    }))
}

/// `text` as one emoji, the way a reaction keeps it: a character shown as text by default
/// takes the emoji presentation selector, and one shown as an emoji does without it.
/// `None` when `text` is not one emoji as Unicode's emoji sequences compose it.
fn emoji(text: &str) -> Option<String> {
    let chars: Vec<char> = text.trim().chars().collect();
    if chars.is_empty()
        || chars.len() > LENGTH
        || !chars.split(|&c| is_zwj(c)).all(element)
    {
        return None;
    }
    Some(match chars.as_slice() {
        [single] if !presented(*single) => format!("{single}\u{FE0F}"),
        [single, '\u{FE0F}'] if presented(*single) => single.to_string(),
        _ => chars.into_iter().collect(),
    })
}

/// Whether `part` is one element of an emoji's joined sequence: a flag, or an emoji
/// character with at most one modification: a skin tone, the emoji presentation selector
/// with an optional keycap, or a tag sequence. A digit, `#` or `*` is one only as a keycap.
fn element(part: &[char]) -> bool {
    let flag = |c: &char| is_regional_indicator(*c);
    let tag = |c: &char| ('\u{E0020}'..='\u{E007E}').contains(c);
    match part {
        [first, second] if flag(first) && flag(second) => true,
        [base, '\u{FE0F}', '\u{20E3}'] => base.is_ascii() && base.is_emoji_char(),
        [base, rest @ ..] if base.is_emoji_char() && !base.is_ascii() => match rest {
            [] | ['\u{FE0F}'] => true,
            [modifier] => matches!(
                modifier.emoji_status(),
                EmojiStatus::EmojiPresentationAndModifierAndEmojiComponent
            ),
            [tags @ .., '\u{E007F}'] => !tags.is_empty() && tags.iter().all(tag),
            _ => false,
        },
        _ => false,
    }
}

/// Whether `c` is shown as an emoji without the presentation selector.
fn presented(c: char) -> bool {
    matches!(
        c.emoji_status(),
        EmojiStatus::EmojiPresentation
            | EmojiStatus::EmojiPresentationAndModifierBase
            | EmojiStatus::EmojiPresentationAndEmojiComponent
            | EmojiStatus::EmojiPresentationAndModifierAndEmojiComponent
    )
}
