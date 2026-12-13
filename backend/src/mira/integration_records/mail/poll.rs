use super::*;
use crate::{mail, ops::http::failed};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::{StreamExt, TryStreamExt, stream};
use provider::Provider;
use serde::Serialize;
use std::time::Duration;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Pending {
    message_id: String,
    released: bool,
    first_seen_at: DateTime<Utc>,
}
struct Window {
    token: Uuid,
    version: i32,
    after: DateTime<Utc>,
    cursor: Option<String>,
    anchor: Option<String>,
    head: Option<String>,
    pending: Vec<Pending>,
}

async fn claim(pool: &PgPool, p: &Provider) -> Result<Option<Window>, Error> {
    let mut tx = pool.begin().await?;
    if !automations::try_controls(&mut tx, &p.owner).await? {
        return Ok(None);
    }
    let control:Option<(i32,DateTime<Utc>)>=sqlx::query_as("SELECT version,coalesce(binding_activated_at,changed_at) FROM mira_switches WHERE owner=$1 AND key='integration:agentmail' AND binding_hash=$2 AND enabled")
        .bind(&p.owner).bind(&p.hash).fetch_optional(&mut *tx).await?;
    let Some((version, start)) = control else {
        return Ok(None);
    };
    if !outbox::receiver_matches(&mut tx, &p.hash).await? {
        return Ok(None);
    }
    sqlx::query("INSERT INTO mira_integration_state(owner,key,binding,control_version,started_at,completed_through,next_attempt_at) VALUES($1,'agentmail',$2,$3,$4,$4,now())
       ON CONFLICT(owner,key) DO UPDATE SET binding=excluded.binding,control_version=excluded.control_version,started_at=$4,completed_through=$4,window_end=NULL,cursor=NULL,event_anchor=NULL,window_head=NULL,pending_scans='[]',lease_token=NULL,lease_expires_at=NULL,next_attempt_at=now(),last_success_at=NULL,message=NULL,heartbeat_at=now()
       WHERE mira_integration_state.binding<>excluded.binding").bind(&p.owner).bind(&p.inbox).bind(version).bind(start).execute(&mut *tx).await?;
    sqlx::query("UPDATE mira_integration_state SET control_version=$2,cursor=NULL,window_head=NULL,lease_token=NULL,lease_expires_at=NULL,next_attempt_at=now(),message=NULL WHERE owner=$1 AND key='agentmail' AND control_version<>$2")
        .bind(&p.owner).bind(version).execute(&mut *tx).await?;
    let token = Uuid::now_v7();
    let row=sqlx::query("UPDATE mira_integration_state SET lease_token=$2,lease_expires_at=now()+interval '45 seconds',window_end=coalesce(window_end,now()),heartbeat_at=now()
        WHERE owner=$1 AND key='agentmail' AND next_attempt_at<=now() AND (lease_expires_at IS NULL OR lease_expires_at<=now())
        RETURNING greatest(started_at,window_end-interval '24 hours') AS since,cursor,event_anchor,window_head,pending_scans")
        .bind(&p.owner).bind(token).fetch_optional(&mut *tx).await?;
    let result = row
        .map(|r| {
            Ok::<_, Error>(Window {
                token,
                version,
                after: r.try_get("since")?,
                cursor: r.try_get("cursor")?,
                anchor: r.try_get("event_anchor")?,
                head: r.try_get("window_head")?,
                pending: serde_json::from_value(r.try_get("pending_scans")?)?,
            })
        })
        .transpose()?;
    tx.commit().await?;
    Ok(result)
}

#[derive(Deserialize)]
struct Event {
    event_id: String,
    inbox_id: String,
    message_id: String,
    event_type: String,
    label: String,
    event_at: DateTime<Utc>,
}
#[derive(Deserialize)]
struct Feed {
    events: Vec<Event>,
    next_page_token: Option<String>,
}
#[derive(Deserialize)]
struct Message {
    inbox_id: String,
    message_id: String,
    created_at: DateTime<Utc>,
    labels: Vec<String>,
    agent_armor: Option<mail::Armor>,
}
struct Recovered {
    messages: Vec<(String, DateTime<Utc>, DateTime<Utc>)>,
    pending: Vec<Pending>,
    next: Option<String>,
    head: Option<String>,
}

// Rotate up to ten deferred scans. A fresh event can select a message
// anywhere in the backlog. Keep its original age and release evidence.
fn batch(
    pending: &mut Vec<Pending>,
    events: Vec<Event>,
    now: DateTime<Utc>,
) -> Vec<Pending> {
    pending.retain(|m| m.first_seen_at > now - TimeDelta::days(1));
    let mut selected: Vec<_> = pending.drain(..pending.len().min(10)).collect();
    for event in events {
        let released = event.event_type == "label.removed";
        if let Some(item) = selected
            .iter_mut()
            .find(|m| m.message_id == event.message_id)
        {
            item.released |= released;
            continue;
        }
        let mut item = match pending
            .iter()
            .position(|m| m.message_id == event.message_id)
        {
            Some(index) => pending.remove(index),
            None => Pending {
                message_id: event.message_id,
                first_seen_at: now,
                released: false,
            },
        };
        item.released |= released;
        selected.push(item);
    }
    selected
}
async fn fetch_page(p: &Provider, w: &mut Window) -> Result<Recovered, Error> {
    let mut params = vec![("limit", "25"), ("ascending", "false")];
    if let Some(cursor) = &w.cursor {
        params.push(("page_token", cursor))
    }
    let mut feed: Feed = p
        .get(&["events"], &params, false)
        .await?
        .ok_or_else(failed)?;
    if feed.events.len() > 25
        || feed.events.iter().any(|e| {
            e.inbox_id != p.inbox
                || !mail::valid_id(&e.event_id)
                || !mail::valid_id(&e.message_id)
                || e.label.encode_utf16().count() > 100
                || e.event_type.len() > 100
        })
        || feed
            .next_page_token
            .as_ref()
            .is_some_and(|s| s.is_empty() || s.len() > 4096)
    {
        return Err(failed());
    }
    let head = feed.events.first().map(|e| e.event_id.clone());
    if let Some(i) = feed
        .events
        .iter()
        .position(|e| Some(&e.event_id) == w.anchor.as_ref())
    {
        feed.events.truncate(i);
        feed.next_page_token = None;
    }
    if feed.next_page_token.is_some() && feed.next_page_token == w.cursor {
        return Err(failed());
    }
    feed.events.retain(|e| {
        e.event_at >= w.after
            && matches!(
                (e.event_type.as_str(), e.label.as_str()),
                ("label.added", "received") | ("label.removed", "agent-armor-held")
            )
    });
    let now = Utc::now();
    let mut pending = std::mem::take(&mut w.pending);
    let selected = batch(&mut pending, feed.events, now);
    let fetch = |item: Pending| async move {
        let id = &item.message_id;
        let msg: Option<Message> = p.get(&["messages", id], &[], true).await?;
        if let Some(m) = &msg
            && (m.inbox_id != p.inbox
                || m.message_id != *id
                || !mail::valid_id(id)
                || m.labels.len() > 100
                || m.labels.iter().any(|s| s.encode_utf16().count() > 100))
        {
            return Err(failed());
        }
        Ok::<_, Error>((item, msg))
    };
    let results: Vec<_> = stream::iter(selected.into_iter().map(fetch))
        .buffered(5)
        .try_collect()
        .await?;
    let mut messages = Vec::new();
    for (item, msg) in results {
        let Some(msg) = msg else { continue };
        if msg.agent_armor.as_ref().is_some_and(mail::Armor::pending) {
            pending.push(item);
            continue;
        }
        let available = if item.released {
            let Some(at) = msg.agent_armor.as_ref().and_then(mail::Armor::released_at)
            else {
                continue;
            };
            at
        } else {
            msg.created_at
        };
        if mail::eligible(&msg.labels, msg.agent_armor.as_ref()) {
            if available > now + TimeDelta::minutes(5)
                || msg.created_at > now + TimeDelta::minutes(5)
            {
                return Err(failed());
            }
            messages.push((msg.message_id, msg.created_at, available));
        }
    }
    pending.truncate(1000);
    Ok(Recovered {
        messages,
        pending,
        head: if w.cursor.is_some() {
            w.head.clone()
        } else {
            head
        },
        next: feed.next_page_token,
    })
}
async fn commit(
    pool: &PgPool,
    p: &Provider,
    w: &Window,
    page: Recovered,
) -> Result<bool, Error> {
    let mut tx = pool.begin().await?;
    automations::controls(&mut tx, &p.owner).await?;
    let owned=sqlx::query_scalar::<_,String>("SELECT s.owner FROM mira_integration_state s JOIN mira_switches c ON c.owner=s.owner AND c.key='integration:agentmail'
      WHERE s.owner=$1 AND s.key='agentmail' AND s.binding=$2 AND s.lease_token=$3 AND s.lease_expires_at>clock_timestamp() AND c.enabled AND c.version=$4 AND c.binding_hash=$5 FOR UPDATE OF s")
      .bind(&p.owner).bind(&p.inbox).bind(w.token).bind(w.version).bind(&p.hash).fetch_optional(&mut *tx).await?;
    if owned.is_none() || !outbox::receiver_matches(&mut tx, &p.hash).await? {
        return Ok(false);
    }
    for (id, received, available) in page.messages {
        mail::record(&mut tx, &p.owner, &p.inbox, &id, received, available).await?;
    }
    sqlx::query("UPDATE mira_integration_state SET pending_scans=$3,cursor=$4,event_anchor=CASE WHEN $4::text IS NULL THEN coalesce($5,event_anchor) ELSE event_anchor END,
      window_head=CASE WHEN $4::text IS NULL THEN NULL ELSE $5 END,completed_through=CASE WHEN $4::text IS NULL THEN window_end ELSE completed_through END,window_end=CASE WHEN $4::text IS NULL THEN NULL ELSE window_end END,
      next_attempt_at=now()+CASE WHEN $4::text IS NULL THEN interval '1 minute' ELSE interval '0' END,lease_token=NULL,lease_expires_at=NULL,last_success_at=now(),heartbeat_at=now(),message=NULL WHERE owner=$1 AND key='agentmail' AND lease_token=$2")
        .bind(&p.owner).bind(w.token).bind(json!(page.pending)).bind(page.next).bind(page.head).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(true)
}
pub(in crate::mira) async fn run(pool: &PgPool, p: &Provider) -> Result<bool, Error> {
    let Some(mut w) = claim(pool, p).await? else {
        return Ok(false);
    };
    let result = async {
        let page = tokio::time::timeout(Duration::from_secs(30), fetch_page(p, &mut w))
            .await
            .map_err(|_| failed())??;
        commit(pool, p, &w, page).await
    }
    .await;
    if result.is_err() {
        sqlx::query("UPDATE mira_integration_state SET lease_token=NULL,lease_expires_at=NULL,next_attempt_at=now()+interval '30 seconds',heartbeat_at=now(),cursor=NULL,window_head=NULL,message='AgentMail recovery could not complete. The saved window will be retried without duplicating accepted messages.' WHERE owner=$1 AND key='agentmail' AND lease_token=$2")
          .bind(&p.owner).bind(w.token).execute(pool).await?;
        return Ok(false);
    }
    result
}
