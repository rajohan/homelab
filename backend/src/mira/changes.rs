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
use std::time::{Duration, Instant};
use tokio::time::timeout;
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
/// The connection is closed after this long. The chat connects again, which checks the
/// operator's session again.
const LIFETIME: Duration = Duration::from_secs(600);

/// What marks the conversation's visible state: its version, the latest messages with
/// the length of their text, and the latest runs. The second column says whether a run
/// is queued or running. No row means the operator has no such conversation.
const MARK: &str = "SELECT md5(concat_ws('|',c.version::text,c.updated_at::text,
        (SELECT string_agg(concat_ws(':',m.id::text,m.state,length(m.content)::text,
                jsonb_array_length(m.parts)::text),',')
            FROM (SELECT id,state,content,parts FROM mira_messages
                WHERE conversation_id=c.id ORDER BY id DESC LIMIT 4) m),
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

async fn open(
    Extension(caller): Extension<Caller>,
    Extension(pool): Extension<PgPool>,
    Query(watched): Query<ChatWatched>,
    ws: WebSocketUpgrade,
) -> Response {
    let Caller::Browser(who) = caller else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let owner = who.owner.clone();
    ws.protocols([PROTOCOL])
        .max_message_size(1024)
        .max_frame_size(1024)
        .on_upgrade(move |ws| follow(ws, pool, owner, watched.id))
}

/// Look at the conversation until the browser leaves, the conversation is gone or the
/// connection has lived its time, and send a notice each time its mark differs.
async fn follow(mut ws: WebSocket, pool: PgPool, owner: String, id: Uuid) {
    let opened = Instant::now();
    let mut pinged = Instant::now();
    let mut last: Option<String> = None;
    while opened.elapsed() < LIFETIME {
        let row = sqlx::query_as::<_, (String, bool)>(MARK)
            .bind(id)
            .bind(&owner)
            .fetch_optional(&pool)
            .await;
        let Ok(Some((mark, active))) = row else {
            break;
        };
        if last.as_ref().is_some_and(|seen| *seen != mark) {
            let Ok(text) = serde_json::to_string(&ChatNotice::Changed) else {
                break;
            };
            if !sent(&mut ws, Message::Text(text.into())).await {
                return;
            }
        }
        last = Some(mark);
        if pinged.elapsed() >= HEARTBEAT {
            pinged = Instant::now();
            if !sent(&mut ws, Message::Ping(Default::default())).await {
                return;
            }
        }
        // The wait also notices the browser leaving. The chat sends nothing itself.
        match timeout(if active { ACTIVE } else { IDLE }, ws.recv()).await {
            Err(_) | Ok(Some(Ok(Message::Pong(_) | Message::Ping(_)))) => {}
            Ok(_) => return,
        }
    }
    let _ = timeout(SEND, ws.send(Message::Close(None))).await;
}

async fn sent(ws: &mut WebSocket, message: Message) -> bool {
    matches!(timeout(SEND, ws.send(message)).await, Ok(Ok(())))
}
