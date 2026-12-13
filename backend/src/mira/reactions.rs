//! Emoji reactions to the messages of a conversation, as in a chat app: the operator's,
//! and those the running agent, or Mira, gives. A reaction is shown under the message it
//! is given to, and never starts a turn.
use super::*;
use sqlx::{Postgres, Transaction};
use unicode_properties::{EmojiStatus, UnicodeEmoji, emoji::is_zwj};

pub(in crate::mira) const TOOL: &str = "mira_message_react";
/// The operator's own reactions, given in the dashboard.
pub(super) const OPERATOR: &str = "mira_conversations_react";

pub(super) const OPS: &[Operation] = &[
    Operation::operator::<React>(
        TOOL,
        "React with one emoji to a message in this conversation, the operator's or another agent's, as in a chat app. The reaction is shown under the message, with your name, to the operator and the agents. Leave out messageId to react to the message your turn answers; mira_conversation_history gives the others. Reacting again with the same emoji changes nothing, and remove takes your reaction away. You can give one message at most three.",
    ),
    Operation::operator::<Mark>(
        OPERATOR,
        "Give or take away the operator's emoji reaction to a message of a live conversation. Giving one again changes nothing; the operator gives one message at most three.",
    ),
];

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

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Mark {
    /// The conversation.
    id: Uuid,
    /// The message, as the transcript lists it.
    message_id: Uuid,
    /// One emoji, such as 👍.
    #[schemars(length(min = 1, max = 16))]
    emoji: String,
    /// Take the reaction with this emoji away instead of giving it.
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

/// Emoji one reactor may give one message.
const EACH: i64 = 3;
/// Code points one emoji holds at most: enough for a couple with two skin tones or a
/// subdivision's flag.
const LENGTH: usize = 16;

/// Who gives a reaction.
#[derive(Clone, Copy)]
enum Reactor {
    Operator,
    Mira,
    Agent(Uuid),
}

impl Reactor {
    /// The reactor as the reactions table records it.
    fn kind(self) -> &'static str {
        match self {
            Self::Operator => "operator",
            Self::Mira => "mira",
            Self::Agent(_) => "agent",
        }
    }
    fn agent(self) -> Option<Uuid> {
        match self {
            Self::Agent(id) => Some(id),
            Self::Operator | Self::Mira => None,
        }
    }
}

/// A reply of a conversation a reaction is given to, with the message it is part of.
struct Target {
    reply: Uuid,
    message: Uuid,
    /// The agent that wrote it, or Mira; none for the operator.
    writer: Option<String>,
}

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
    let emoji = valid(&q.emoji)?;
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
    let target = target(&mut tx, who.chat(), q.message_id.unwrap_or(request))
        .await?
        .ok_or_else(|| {
            Error::missing(
                "This conversation has no such message. Read mira_conversation_history.",
            )
        })?;
    if target
        .writer
        .as_ref()
        .is_some_and(|writer| writer.eq_ignore_ascii_case(&name))
    {
        return Err(Error::bad(
            "That message is your own. React to the operator's or another agent's.",
        ));
    }
    let reactor = agent.map_or(Reactor::Mira, Reactor::Agent);
    let actor = format!("mira:{}", who.id());
    let reacted = give(
        &mut tx,
        (who.owner(), &actor),
        who.chat(),
        &target,
        reactor,
        &emoji,
        q.remove,
    )
    .await?;
    tx.commit().await?;
    Ok(json!(reacted))
}

/// Give or take away the operator's reaction to a message of a live conversation they own.
///
/// @param pool Database the conversation lives in.
/// @param owner The operator.
/// @param input The conversation, the message, the emoji and whether to remove it.
pub(super) async fn mark(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let q: Mark = serde_json::from_value(input)?;
    let emoji = valid(&q.emoji)?;
    let mut tx = pool.begin().await?;
    sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM mira_conversations WHERE id=$1 AND owner=$2
             AND archived_at IS NULL AND deleted_at IS NULL FOR SHARE",
    )
    .bind(q.id)
    .bind(owner)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| Error::missing("Conversation not found, or archived."))?;
    let target = target(&mut tx, q.id, q.message_id)
        .await?
        .ok_or_else(|| Error::missing("This conversation has no such message."))?;
    let actor = crate::actor(owner);
    let reacted = give(
        &mut tx,
        (owner, &actor),
        q.id,
        &target,
        Reactor::Operator,
        &emoji,
        q.remove,
    )
    .await?;
    tx.commit().await?;
    Ok(json!(reacted))
}

/// `text` as one emoji, or why it is not one.
fn valid(text: &str) -> Result<String, Error> {
    emoji(text)
        .ok_or_else(|| Error::bad("Give one emoji, such as 👍, without text around it."))
}

/// The reply of conversation `chat` that `id` names, as the transcript shows it: the
/// reply itself, or a message's first in the message's own voice. A message that answers
/// questions holds each question before its answer, so its first answer is the operator's.
async fn target(
    tx: &mut Transaction<'_, Postgres>,
    chat: Uuid,
    id: Uuid,
) -> Result<Option<Target>, Error> {
    // A question an agent asked is that agent's, and one without an agent is Mira's.
    let found = sqlx::query_as::<_, (Uuid, Uuid, Option<String>)>(
        "SELECT p.id,p.message_id,
             CASE WHEN coalesce(part.value->>'role',m.role)='user' THEN m.sender
                  ELSE coalesce((SELECT a.name FROM mira_agents a
                      JOIN mira_conversations c ON c.owner=a.owner
                      WHERE c.id=m.conversation_id AND a.id::text=part.value->>'agent'),
                      (SELECT a.name FROM mira_runs w JOIN mira_agents a
                      ON a.owner=w.owner AND a.id::text=w.settings->>'agent'
                      WHERE w.assistant_message_id=m.id),'Mira') END
         FROM mira_message_replies p
         JOIN mira_messages m ON m.id=p.message_id AND m.conversation_id=p.conversation_id
         LEFT JOIN LATERAL (SELECT value FROM jsonb_array_elements(m.parts)
             WHERE value->>'id'=p.id::text LIMIT 1) part ON true
         WHERE p.conversation_id=$1 AND (p.id=$2 OR p.message_id=$2)
         ORDER BY p.id=$2 DESC,coalesce(part.value->>'role',m.role)=m.role DESC,p.offset
         LIMIT 1",
    )
    .bind(chat)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(found.map(|(reply, message, writer)| Target {
        reply,
        message,
        writer,
    }))
}

/// Give `reactor`'s reaction with `emoji` to `target` in conversation `chat`, or take it
/// away, and tell the operator's views as `actor` when that changed anything.
async fn give(
    tx: &mut Transaction<'_, Postgres>,
    (owner, actor): (&str, &str),
    chat: Uuid,
    target: &Target,
    reactor: Reactor,
    emoji: &str,
    remove: bool,
) -> Result<Reacted, Error> {
    let event = if remove {
        let removed = sqlx::query(
            "DELETE FROM mira_message_reactions WHERE message_id=$1 AND reply_id=$2
                 AND reactor=$3 AND agent_id IS NOT DISTINCT FROM $4 AND emoji=$5",
        )
        .bind(target.message)
        .bind(target.reply)
        .bind(reactor.kind())
        .bind(reactor.agent())
        .bind(emoji)
        .execute(&mut **tx)
        .await?;
        (removed.rows_affected() > 0).then_some("conversation.reaction_removed")
    } else {
        // Two additions by the same reactor at once must not both count the reactions
        // before either adds its own, or together they pass the limit.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!(
                "mira:reactions:{}:{}:{}",
                target.reply,
                reactor.kind(),
                reactor.agent().map(|id| id.to_string()).unwrap_or_default()
            ))
            .execute(&mut **tx)
            .await?;
        let others = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM mira_message_reactions WHERE message_id=$1 AND reply_id=$2
                 AND reactor=$3 AND agent_id IS NOT DISTINCT FROM $4 AND emoji<>$5",
        )
        .bind(target.message)
        .bind(target.reply)
        .bind(reactor.kind())
        .bind(reactor.agent())
        .bind(emoji)
        .fetch_one(&mut **tx)
        .await?;
        if others >= EACH {
            return Err(Error::precondition(
                "This message already has three of your reactions. Remove one before you give another.",
            ));
        }
        let added = sqlx::query(
            "INSERT INTO mira_message_reactions(id,conversation_id,message_id,reply_id,reactor,agent_id,emoji)
             VALUES($1,$2,$3,$4,$5,$6,$7)
             ON CONFLICT(message_id,reply_id,reactor,agent_id,emoji) DO NOTHING",
        )
        .bind(Uuid::now_v7())
        .bind(chat)
        .bind(target.message)
        .bind(target.reply)
        .bind(reactor.kind())
        .bind(reactor.agent())
        .bind(emoji)
        .execute(&mut **tx)
        .await?;
        (added.rows_affected() > 0).then_some("conversation.reacted")
    };
    if let Some(kind) = event {
        crate::event_as(tx, owner, actor, kind, &chat.to_string()).await?;
    }
    Ok(Reacted {
        message_id: target.reply,
        emoji: emoji.to_owned(),
        reacted: !remove,
    })
}

/// The regions whose flags Unicode recommends, by their letters: the countries and
/// territories of ISO 3166, the codes it reserves for flags such as EU and UN, and Kosovo.
const REGIONS: &str = "AC AD AE AF AG AI AL AM AO AQ AR AS AT AU AW AX AZ BA BB BD BE BF BG BH \
    BI BJ BL BM BN BO BQ BR BS BT BV BW BY BZ CA CC CD CF CG CH CI CK CL CM CN CO CP CQ CR CU \
    CV CW CX CY CZ DE DG DJ DK DM DO DZ EA EC EE EG EH ER ES ET EU FI FJ FK FM FO FR GA GB GD \
    GE GF GG GH GI GL GM GN GP GQ GR GS GT GU GW GY HK HM HN HR HT HU IC ID IE IL IM IN IO IQ \
    IR IS IT JE JM JO JP KE KG KH KI KM KN KP KR KW KY KZ LA LB LC LI LK LR LS LT LU LV LY MA \
    MC MD ME MF MG MH MK ML MM MN MO MP MQ MR MS MT MU MV MW MX MY MZ NA NC NE NF NG NI NL NO \
    NP NR NU NZ OM PA PE PF PG PH PK PL PM PN PR PS PT PW PY QA RE RO RS RU RW SA SB SC SD SE \
    SG SH SI SJ SK SL SM SN SO SR SS ST SV SX SY SZ TA TC TD TF TG TH TJ TK TL TM TN TO TR TT \
    TV TW TZ UA UG UM UN US UY UZ VA VC VE VG VI VN VU WF WS XK YE YT ZA ZM ZW";
/// The subdivisions whose flags Unicode recommends: England, Scotland and Wales.
const SUBDIVISIONS: [&str; 3] = ["gbeng", "gbsct", "gbwls"];
/// How far a regional indicator lies above its letter.
const INDICATOR: u32 = 0x1F1E6 - 0x41;
/// How far a tag lies above its character.
const TAG: u32 = 0xE0000;

/// `text` as one emoji, the way a reaction keeps it: in each of its parts, a character
/// shown as text by default takes the emoji presentation selector, and one shown as an
/// emoji does without it. `None` when `text` is not one emoji: a recommended flag, a
/// keycap, or emoji that stand on their own, joined into one. A skin tone, hair, a regional
/// indicator or a joiner, selector or tag is none on its own.
fn emoji(text: &str) -> Option<String> {
    let chars: Vec<char> = text.trim().chars().take(LENGTH + 1).collect();
    if chars.len() > LENGTH {
        return None;
    }
    let parts: Vec<&[char]> = chars.split(|&c| is_zwj(c)).collect();
    let one = match parts.as_slice() {
        [single] => element(single) || keycap(single) || flag(single),
        [first, middle @ .., last] => {
            element(first)
                && middle.iter().all(|part| element(part))
                && (element(last) || hair(last))
        }
        [] => false,
    };
    if !one {
        return None;
    }
    let mut normalized = String::new();
    for part in parts {
        if !normalized.is_empty() {
            normalized.push('\u{200D}');
        }
        match part {
            [single] | [single, '\u{FE0F}'] => {
                normalized.push(*single);
                if !presented(*single) {
                    normalized.push('\u{FE0F}');
                }
            }
            _ => normalized.extend(part),
        }
    }
    // Presentation selectors can make a short input exceed the stored limit.
    (normalized.chars().count() <= LENGTH).then_some(normalized)
}

/// Whether `part` is a flag Unicode recommends: a region's pair of regional indicators,
/// or a black flag with a subdivision's tags.
fn flag(part: &[char]) -> bool {
    match part {
        ['\u{1F3F4}', tags @ .., '\u{E007F}'] => {
            SUBDIVISIONS.iter().any(|code| spells(tags, code, TAG))
        }
        [_, _] => REGIONS
            .split_whitespace()
            .any(|code| spells(part, code, INDICATOR)),
        _ => false,
    }
}

/// Whether `part` is `code` with each of its characters moved `offset` above it.
fn spells(part: &[char], code: &str, offset: u32) -> bool {
    code.chars()
        .map(|c| char::from_u32(u32::from(c) + offset))
        .eq(part.iter().map(|&c| Some(c)))
}

/// Whether `part` is a keycap: a digit, `#` or `*`, the emoji presentation selector and
/// the enclosing keycap.
fn keycap(part: &[char]) -> bool {
    matches!(part, ['0'..='9' | '#' | '*', '\u{FE0F}', '\u{20E3}'])
}

/// Whether `part` is an emoji that stands on its own: an emoji character that is no
/// component, with the emoji presentation selector or, when it takes one, a skin tone.
fn element(part: &[char]) -> bool {
    match part {
        [base] | [base, '\u{FE0F}'] => matches!(
            base.emoji_status(),
            EmojiStatus::EmojiPresentation
                | EmojiStatus::EmojiModifierBase
                | EmojiStatus::EmojiPresentationAndModifierBase
                | EmojiStatus::EmojiOther
        ),
        [base, tone] => {
            matches!(
                base.emoji_status(),
                EmojiStatus::EmojiModifierBase
                    | EmojiStatus::EmojiPresentationAndModifierBase
            ) && tone.emoji_status()
                == EmojiStatus::EmojiPresentationAndModifierAndEmojiComponent
        }
        _ => false,
    }
}

/// Whether `part` is a hair component, which only ends a person's joined sequence.
fn hair(part: &[char]) -> bool {
    matches!(part, ['\u{1F9B0}'..='\u{1F9B3}'])
}

/// Whether `c` is shown as an emoji without the presentation selector, as hair is too.
fn presented(c: char) -> bool {
    matches!(
        c.emoji_status(),
        EmojiStatus::EmojiPresentation
            | EmojiStatus::EmojiPresentationAndModifierBase
            | EmojiStatus::EmojiPresentationAndEmojiComponent
    )
}
