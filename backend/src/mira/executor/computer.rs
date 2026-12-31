//! A short path for an operator addressing the PC explicitly. These are still
//! ordinary computer tools in the operator's run. Never interpret model text,
//! partial voice transcripts or the result of an observation as a shortcut.
use super::leases::{Claim, Outcome};
use crate::{
    Error,
    mira::{
        authority::RunPrincipal,
        runtime::{
            Reply,
            tools::{self, Content, Invocation},
        },
        steering, turns,
    },
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Clone, Copy)]
struct Page {
    down: bool,
    norwegian: bool,
}

impl Page {
    fn parse(text: &str) -> Option<Self> {
        if text.len() > 96 || text.chars().any(char::is_control) {
            return None;
        }
        let text = text.trim().to_lowercase();
        let text = text.strip_suffix(['.', '!']).unwrap_or(&text);
        let text = text.strip_prefix("mira, ").unwrap_or(text);
        let text = text
            .strip_prefix("pc: ")
            .or_else(|| text.strip_prefix("på pc-en, "))
            .or_else(|| text.strip_prefix("on my pc, "))
            .or_else(|| text.strip_suffix(" på pc-en"))
            .or_else(|| text.strip_suffix(" on my pc"))?;
        let down = match text {
            "trykk page down"
            | "page down"
            | "press page down"
            | "bla ned en side"
            | "scroll down one page" => true,
            "trykk page up" | "page up" | "press page up" | "bla opp en side"
            | "scroll up one page" => false,
            _ => return None,
        };
        Some(Self {
            down,
            norwegian: text.starts_with("trykk ") || text.starts_with("bla "),
        })
    }

    fn reply(self, sent: bool) -> String {
        let key = if self.down { "Page Down" } else { "Page Up" };
        match (sent, self.norwegian) {
            (true, true) => format!("Sendte {key} til PC-en."),
            (false, true) => format!(
                "Jeg sendte ikke {key}. Sjekk delingen og hvilket vindu som er aktivt."
            ),
            (true, false) => format!("Sent {key} to the PC."),
            (false, false) => {
                format!("I didn't send {key}. Check sharing and the active window.")
            }
        }
    }
}

pub(in crate::mira) fn shortcut(text: &str) -> bool {
    Page::parse(text).is_some()
}

/// Match an original, fresh manual chat send, including a completed caller
/// utterance. Exclude continuations, answers, steering, and shared browsers.
/// Check again after observing: no delayed presses or switching the grant.
async fn eligible(
    pool: &PgPool,
    claim: &Claim,
    principal: &RunPrincipal,
    turn: Option<&str>,
) -> Result<Option<Uuid>, Error> {
    let row = sqlx::query_as::<_,(Uuid,String,String)>(
        "SELECT g.id,r.request_key,r.request_hash FROM mira_runs r
            JOIN mira_messages m ON m.id=r.user_message_id AND m.conversation_id=r.conversation_id
            JOIN mira_computer_access g ON g.owner=r.owner
            JOIN mira_runs previous ON previous.id=g.run_id AND previous.owner=r.owner AND previous.conversation_id=r.conversation_id
        WHERE r.id=$1 AND r.owner=$2 AND r.lease_token=$3 AND r.provider_turn IS NOT DISTINCT FROM $4::text
            AND r.manual AND r.state='running' AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp()
            AND r.created_at>clock_timestamp()-interval '3 seconds' AND m.role='user' AND m.state='completed'
            AND m.content=$5 AND m.attachment_ids='[]'::jsonb
            AND ((NOT $6 AND m.speech_id IS NULL AND m.created_at=r.created_at)
                OR ($6 AND r.request_key=r.owner||':'||m.speech_id::text AND m.created_at>clock_timestamp()-interval '3 seconds'))
            AND g.state='active' AND g.keep_open AND g.expires_at>clock_timestamp() AND g.accepted_at<=m.created_at
            AND g.mode='control' AND g.scope='displays' AND (r.source_computer IS NULL OR r.source_computer=g.computer_id::text)
            AND EXISTS(SELECT FROM mira_computer_commands c WHERE c.access_id=g.id AND c.state='consumed'
                AND c.finished_at BETWEEN r.created_at-interval '60 seconds' AND r.created_at)
            AND NOT EXISTS(SELECT FROM mira_chat_inputs WHERE run_id=r.id OR id=m.id)
            AND NOT EXISTS(SELECT FROM mira_browser_access b WHERE b.conversation_id=r.conversation_id AND b.state IN ('pending','active'))"
    ).bind(claim.id).bind(&claim.owner).bind(claim.token).bind(turn).bind(&claim.prompt).bind(principal.from_call).fetch_optional(pool).await?;
    let Some((access, key, hash)) = row else {
        return Ok(None);
    };
    let Some(request) = key
        .strip_prefix(&claim.owner)
        .and_then(|s| s.strip_prefix(':'))
        .and_then(|s| Uuid::parse_str(s).ok())
    else {
        return Ok(None);
    };
    let mut expected = steering::hash(claim.chat, request, &claim.prompt, &[])?;
    if principal.from_call {
        expected = turns::fingerprint(&("call", &expected))?;
    }
    Ok((expected == hash).then_some(access))
}

fn metadata(content: Vec<Content>) -> Result<Value, Error> {
    let Some(Content::Text(text)) = content.first() else {
        return Err(Error::bad("Missing computer observation."));
    };
    Ok(serde_json::from_str::<Value>(text)?["result"].take())
}

pub(super) async fn navigate(
    pool: &PgPool,
    claim: &Claim,
    principal: &RunPrincipal,
    reply: &mut Reply,
) -> Result<Option<Outcome>, Error> {
    let Some(page) = Page::parse(&claim.prompt) else {
        return Ok(None);
    };
    if !principal.direct_chat()
        || !principal.allows("mira_computer_observe")
        || !principal.allows("mira_computer_input")
        || !claim.images
        || claim.kind != "chat"
        || claim.task.is_some()
        || !claim.files.is_empty()
        || claim.delegated
        || claim.sender.is_some()
        || claim.channel.is_some()
        || claim.persona.is_some()
        || claim.settings["collaborationModel"].is_string()
        || claim.peer.is_some()
        || claim.handoff.is_some()
        || claim.maintenance
        || claim.context.is_some()
    {
        return Ok(None);
    }
    let Some(grant) = eligible(pool, claim, principal, None).await? else {
        return Ok(None);
    };
    let turn = format!("computer:{}", claim.id);
    claim.started(pool, &turn).await?;
    let read = Invocation {
        id: "page:read",
        tool: "mira_computer_observe",
        arguments: &json!({"compact":true}),
    };
    let observation = Box::pin(tools::call(pool, claim, principal, &turn, read))
        .await
        .and_then(metadata);
    let sent = if let Ok(frame) = observation
        && frame["coordinateInput"] == true
        && frame["observationId"].is_string()
        && eligible(pool, claim, principal, Some(&turn)).await? == Some(grant)
    {
        let press = Invocation {
            id: "page:press",
            tool: "mira_computer_input",
            arguments: &json!({"observationId":frame["observationId"],"action":"press",
                "key": if page.down {"page_down"} else {"page_up"}}),
        };
        let result =
            metadata(Box::pin(tools::call(pool, claim, principal, &turn, press)).await?)?;
        // A successful SendInput is not proof of what the app displayed.
        match result["effect"].as_str() {
            Some("confirmed" | "unverified") => true,
            Some("refused") => false,
            _ => return Ok(Some(Outcome::Unknown)),
        }
    } else {
        false
    };
    reply.update(&turn, &page.reply(sent), true)?;
    reply.local_turn = true;
    Ok(Some(Outcome::Completed))
}
