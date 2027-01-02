//! Resolve the source from the persisted delivery. A model-supplied message,
//! thread or cursor must never redirect an event read to another conversation.
use super::*;
use crate::mira::authority::RunPrincipal;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Source {
    inbox_id: String,
    message_id: String,
}

fn source(p: &Provider, run: &RunPrincipal) -> Result<String, Error> {
    let event: Source = serde_json::from_str(run.mail_reference().ok_or_else(paused)?)
        .map_err(|_| paused())?;
    if !run.mail_scope().event_only()
        || event.inbox_id != p.inbox
        || !mail::valid_id(&event.message_id)
    {
        return Err(paused());
    }
    Ok(event.message_id)
}

pub(super) async fn list(
    p: &Provider,
    run: &RunPrincipal,
    w: Window,
) -> Result<Value, Error> {
    let now = Utc::now();
    let (after, before) = w.bounds(now)?;
    let start = w.after.unwrap_or(now - Duration::days(1));
    let end = w.before.unwrap_or(now);
    let anchor = Detail::get(p, &source(p, run)?).await?;
    let (details, next_page_token) = if run.mail_scope() == MailScope::Thread {
        let page = client::thread_page(p, &anchor.message.thread_id, &w.cursor).await?;
        (page.messages, page.next_page_token)
    } else if w.cursor.is_none() {
        (vec![anchor], None)
    } else {
        return Err(paused());
    };
    let messages = details
        .into_iter()
        .map(|d| d.message)
        .filter(|m| m.timestamp >= start && m.timestamp <= end && !m.has("sent"))
        .collect();
    Ok(envelopes(
        p,
        after,
        before,
        Messages {
            count: None,
            messages,
            next_page_token,
        },
        false,
    ))
}

pub(super) async fn read(
    p: &Provider,
    run: &RunPrincipal,
    query: &ById,
) -> Result<Detail, Error> {
    let original = source(p, run)?;
    if query.message_id == original {
        return Detail::get(p, &original).await;
    }
    if run.mail_scope() != MailScope::Thread {
        return Err(paused());
    }
    // Do not request a guessed message ID even to check membership. Only the
    // trigger and the page of its provider-verified thread may be fetched.
    let anchor = Detail::get(p, &original).await?;
    let page =
        client::thread_page(p, &anchor.message.thread_id, &query.thread_cursor).await?;
    page.messages
        .into_iter()
        .find(|d| {
            d.message.message_id == query.message_id
                && d.message.eligible()
                && !d.message.has("sent")
        })
        .ok_or_else(paused)
}
