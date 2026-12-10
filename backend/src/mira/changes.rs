//! Tell an open chat when its conversation changed, so the dashboard reads it at once
//! instead of on a timer. Only the fact of a change is sent. The chat then reads the
//! conversation through the same operation as before, and keeps a slow timer for when
//! this connection is not available.
use crate::Caller;
use axum::{
    Router,
    extract::{
        Extension, Query, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use tokio::{sync::watch, time::timeout};
use uuid::Uuid;

pub(crate) const PATH: &str = "/api/mira/chat/changes";
const PROTOCOL: &str = "homelab-mira-chat";
/// How often a conversation with a queued or running run is looked at.
const ACTIVE: Duration = Duration::from_millis(200);
/// How often a conversation at rest is looked at.
const IDLE: Duration = Duration::from_secs(1);
/// A ping keeps a quiet connection open through proxies.
const HEARTBEAT: Duration = Duration::from_secs(20);
/// A browser that takes this long to accept a message has gone away.
const SEND: Duration = Duration::from_secs(10);
/// How often the operator's session is checked again, without extending it. A sign-out
/// or revocation ends the notices within this time.
const RECHECK: Duration = Duration::from_secs(15);
/// The connection is closed after this long. The chat connects again, which checks the
/// operator's session again.
const LIFETIME: Duration = Duration::from_secs(600);

/// Conversations one operator may have watched at a time.
const CONVERSATIONS: usize = 16;
/// Connections that may follow one conversation.
const FOLLOWERS: usize = 32;

/// What marks the conversation's visible state: its version, the latest messages with
/// a digest of their text and parts, its reactions by number and latest, and the latest
/// runs. The second column says whether a run is queued or running. No row means the
/// operator has no such conversation.
const MARK: &str = "SELECT md5(concat_ws('|',c.version::text,c.updated_at::text,
        (SELECT string_agg(concat_ws(':',m.id::text,m.state,md5(m.content),
                md5(m.parts::text)),',')
            FROM (SELECT id,state,content,parts FROM mira_messages
                WHERE conversation_id=c.id ORDER BY id DESC LIMIT 4) m),
        (SELECT concat_ws(':',count(*)::text,max(created_at)::text)
            FROM mira_message_reactions WHERE conversation_id=c.id),
        (SELECT string_agg(concat_ws(':',r.id::text,r.state,r.message,
                r.cancel_requested::text),',')
            FROM (SELECT id,state,message,cancel_requested FROM mira_runs
                WHERE conversation_id=c.id ORDER BY id DESC LIMIT 2) r))),
        EXISTS(SELECT 1 FROM mira_runs WHERE conversation_id=c.id
            AND state IN ('queued','running'))
    FROM mira_conversations c WHERE c.id=$1 AND c.owner=$2 AND c.deleted_at IS NULL";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ChatWatched {
    /// The conversation to follow.
    id: Uuid,
}

#[derive(Serialize, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ChatNotice {
    /// The conversation changed since the last notice.
    Changed,
}

pub(crate) fn router(pool: PgPool) -> Router {
    Router::new().route(PATH, get(open)).layer(Extension(pool))
}

pub(crate) fn transport() -> Value {
    let mut settings =
        schemars::generate::SchemaSettings::draft2020_12().for_deserialize();
    settings.inline_subschemas = true;
    settings.meta_schema = None;
    let query = json!(
        settings
            .into_generator()
            .into_root_schema_for::<ChatWatched>()
    );
    json!({"name":"miraChatChanges","method":"GET","path":PATH,"transport":"websocket",
        "querySchema":query,"subprotocol":PROTOCOL,"payloadProtocol":"json",
        "serverSchema":crate::mcp::serialized_schema::<ChatNotice>()})
}

/// What a conversation's watcher last saw.
#[derive(Clone, PartialEq)]
enum Seen {
    /// Nothing yet.
    Unread,
    Mark(String),
    /// The operator has no such conversation, or it could not be read.
    Gone,
}

type Key = (String, Uuid);
/// One watcher per conversation, shared by every connection that follows it, so the
/// number of open chats and tabs does not multiply the reads.
static WATCHERS: LazyLock<Mutex<HashMap<Key, watch::Sender<Seen>>>> =
    LazyLock::new(Mutex::default);

fn watchers() -> std::sync::MutexGuard<'static, HashMap<Key, watch::Sender<Seen>>> {
    WATCHERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Follow the conversation's watcher, starting it for the first connection. `None` when
/// the operator already watches as much as one operator may.
fn subscribe(pool: &PgPool, key: Key) -> Option<watch::Receiver<Seen>> {
    let mut all = watchers();
    if let Some(sender) = all.get(&key) {
        return (sender.receiver_count() < FOLLOWERS).then(|| sender.subscribe());
    }
    if all.keys().filter(|(owner, _)| *owner == key.0).count() >= CONVERSATIONS {
        return None;
    }
    let (sender, receiver) = watch::channel(Seen::Unread);
    all.insert(key.clone(), sender.clone());
    tokio::spawn(observe(pool.clone(), key, sender));
    Some(receiver)
}

/// Read the conversation's mark until no connection follows it or it is gone.
async fn observe(pool: PgPool, key: Key, sender: watch::Sender<Seen>) {
    loop {
        let row = sqlx::query_as::<_, (String, bool)>(MARK)
            .bind(key.1)
            .bind(&key.0)
            .fetch_optional(&pool)
            .await;
        let active = match row {
            Ok(Some((mark, active))) => {
                sender.send_if_modified(|seen| {
                    let changed = *seen != Seen::Mark(mark.clone());
                    if changed {
                        *seen = Seen::Mark(mark);
                    }
                    changed
                });
                active
            }
            _ => {
                watchers().remove(&key);
                let _ = sender.send(Seen::Gone);
                return;
            }
        };
        tokio::time::sleep(if active { ACTIVE } else { IDLE }).await;
        // Decided under the lock that `subscribe` takes, so no connection joins a watcher
        // that is about to stop.
        let mut all = watchers();
        if sender.receiver_count() == 0 {
            all.remove(&key);
            return;
        }
    }
}

async fn open(
    Extension(caller): Extension<Caller>,
    Extension(pool): Extension<PgPool>,
    Query(watched): Query<ChatWatched>,
    ws: WebSocketUpgrade,
) -> Response {
    let Caller::Browser(who) = caller else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let Some(seen) = subscribe(&pool, (who.owner.clone(), watched.id)) else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    ws.protocols([PROTOCOL])
        .max_message_size(1024)
        .max_frame_size(1024)
        .on_upgrade(move |ws| follow(ws, seen, who))
}

/// Send a notice each time the watcher sees a change, until the browser leaves, the
/// conversation is gone or the connection has lived its time.
async fn follow(
    mut ws: WebSocket,
    mut seen: watch::Receiver<Seen>,
    who: crate::web::Browser,
) {
    let opened = Instant::now();
    let mut heartbeat = tokio::time::interval(HEARTBEAT);
    let mut recheck = tokio::time::interval(RECHECK);
    recheck.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // What the watcher has already seen is not a change for this connection.
    let mut known = seen.borrow_and_update().clone() != Seen::Unread;
    while opened.elapsed() < LIFETIME {
        tokio::select! {
            changed = seen.changed() => {
                if changed.is_err() || *seen.borrow_and_update() == Seen::Gone {
                    break;
                }
                // The first mark only says what the conversation looks like now.
                if !std::mem::replace(&mut known, true) {
                    continue;
                }
                let Ok(text) = serde_json::to_string(&ChatNotice::Changed) else {
                    break;
                };
                if !sent(&mut ws, Message::Text(text.into())).await {
                    return;
                }
            }
            _ = heartbeat.tick() => {
                if !sent(&mut ws, Message::Ping(Default::default())).await {
                    return;
                }
            }
            _ = recheck.tick() => {
                // Only a refusal ends the connection. An Auth outage does not.
                if let Ok(Err(error)) = timeout(SEND, who.revalidate(false)).await
                    && matches!(error.0, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN)
                {
                    break;
                }
            }
            // The chat sends nothing itself, so anything but a pong means it left.
            received = ws.recv() => {
                if !matches!(received, Some(Ok(Message::Pong(_) | Message::Ping(_)))) {
                    return;
                }
            }
        }
    }
    let _ = timeout(SEND, ws.send(Message::Close(None))).await;
}

async fn sent(ws: &mut WebSocket, message: Message) -> bool {
    matches!(timeout(SEND, ws.send(message)).await, Ok(Ok(())))
}
