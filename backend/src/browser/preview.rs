//! A chat can show Mira's last accepted visual observation without requesting a
//! new capture. Pixels stay in the receiving process, never in an activity event.
use super::*;
use axum::{
    Json,
    body::Bytes,
    extract::{Extension, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Serialize;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{sync::OnceCell, time::Instant};

pub(super) const REVISION: &str = "x-observation-revision";

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Source {
    Browser,
    Computer,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Request {
    source: Source,
    access_id: Uuid,
    run_id: Uuid,
    conversation_id: Uuid,
    known: Option<Uuid>,
    expanded: Option<bool>,
}

// The web process derives every field from the signed-in owner's live grant.
// Process and epoch are connection and target on Windows.
#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Binding {
    pub owner: String,
    pub access: Uuid,
    pub process: Uuid,
    pub epoch: Uuid,
    pub command: Uuid,
}
struct Frame {
    key: Binding,
    original: Bytes,
    small: OnceCell<Option<Bytes>>,
    deadline: Instant,
}

static FRAMES: Mutex<VecDeque<Arc<Frame>>> = Mutex::new(VecDeque::new());

/// Save only validated pixels after the device transaction succeeds. A frame
/// expires even with no readers. The timer holds neither the pixels nor a key.
pub(crate) fn remember(key: Binding, image: &Value) {
    let Some(data) = image["data"].as_str() else {
        return;
    };
    let Ok(bytes) = STANDARD.decode(data) else {
        return;
    };
    if bytes.len() > 2 << 20
        || !matches!(
            crate::attachments::media(&bytes),
            Ok("image/jpeg" | "image/png")
        )
    {
        return;
    }
    let Ok(mut frames) = FRAMES.lock() else {
        return;
    };
    frames.retain(|f| f.key.access != key.access);
    if frames.len() >= 8 {
        frames.pop_front();
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    frames.push_back(Arc::new(Frame {
        key,
        original: bytes.into(),
        small: OnceCell::new(),
        deadline,
    }));
    tokio::spawn(async move {
        tokio::time::sleep_until(deadline).await;
        if let Ok(mut frames) = FRAMES.lock() {
            frames.retain(|f| f.deadline > Instant::now());
        }
    });
}

async fn picture(key: &Binding, expanded: bool) -> Option<Bytes> {
    let frame = FRAMES
        .lock()
        .ok()?
        .iter()
        .find(|f| f.key == *key && f.deadline > Instant::now())?
        .clone();
    let bytes = if expanded {
        frame.original.clone()
    } else {
        frame
            .small
            .get_or_init(|| async {
                crate::attachments::thumbnail::transient(&frame.original)
                    .await
                    .map(Into::into)
            })
            .await
            .clone()?
    };
    (frame.deadline > Instant::now()).then_some(bytes)
}

/// Only the small rendition crosses the browser host's private Unix socket.
/// Check the active lease on the host too before decoding a private frame.
#[cfg(unix)]
pub(crate) async fn from_host(pool: &PgPool, host: Uuid, key: Binding) -> Response {
    let empty = || StatusCode::NO_CONTENT.into_response();
    let Ok(Some((run_id, conversation_id))) = sqlx::query_as(
        "SELECT c.run_id,r.conversation_id FROM mira_browser_commands c
         JOIN mira_runs r ON r.id=c.run_id AND r.owner=c.owner
         WHERE c.id=$1 AND c.owner=$2 AND c.access_id=$3 AND c.process_id=$4",
    )
    .bind(key.command)
    .bind(&key.owner)
    .bind(key.access)
    .bind(key.process)
    .fetch_optional(pool)
    .await
    else {
        return empty();
    };
    let request = Request {
        source: Source::Browser,
        access_id: key.access,
        run_id,
        conversation_id,
        known: None,
        expanded: None,
    };
    let current = async || matches!(authorize(pool,&key.owner,&request).await, Ok(Some((binding,Some(id)))) if binding==key && id==host);
    if !current().await {
        return empty();
    }
    match picture(&key, false).await {
        Some(data) if current().await => data.into_response(),
        _ => empty(),
    }
}

// Only observations actually consumed by this run are visible. A failed tool,
// changed lease or subsequent observation cannot resurrect an older picture.
const COMPUTER: &str = "SELECT c.id FROM mira_computer_commands c
    JOIN mira_tool_receipts t ON t.id=c.id AND t.run_id=c.run_id
    JOIN mira_runs r ON r.owner=c.owner AND r.id=c.run_id AND r.lease_token=c.run_lease
    WHERE c.owner=$1 AND c.access_id=$2 AND c.run_id=$3 AND r.conversation_id=$4
    AND r.state='running' AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp()
    AND c.state='consumed' AND t.state='succeeded'
    AND (c.action='observe' OR c.observation_id IS NOT NULL)
    AND c.finished_at>clock_timestamp()-interval '25 seconds'
    ORDER BY c.finished_at DESC,c.id DESC LIMIT 1";
const BROWSER: &str = "SELECT c.id FROM mira_browser_commands c
    JOIN mira_tool_receipts t ON t.id=c.id AND t.run_id=c.run_id
    JOIN mira_runs r ON r.owner=c.owner AND r.id=c.run_id AND r.lease_token=c.run_lease
    WHERE c.owner=$1 AND c.access_id=$2 AND c.run_id=$3 AND r.conversation_id=$4
    AND r.state='running' AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp()
    AND c.state='consumed' AND t.state='succeeded' AND c.method IN ('observe','tabs')
    AND c.finished_at>clock_timestamp()-interval '25 seconds'
    ORDER BY c.finished_at DESC,c.id DESC LIMIT 1";

async fn authorize(
    pool: &PgPool,
    owner: &str,
    q: &Request,
) -> Result<Option<(Binding, Option<Uuid>)>, Error> {
    let mut db = pool.acquire().await?;
    let access = q.access_id;
    let (sql, process, epoch, host) = match q.source {
        Source::Computer => {
            let Some(row) = crate::companion::read_grant(&mut db, owner, access).await?
            else {
                return Ok(None);
            };
            if row.try_get::<&str, _>("state")? != "active"
                || !row.try_get::<bool, _>("available")?
                || row.try_get::<Uuid, _>("conversationId")? != q.conversation_id
            {
                return Ok(None);
            }
            (
                COMPUTER,
                row.try_get("connectionId")?,
                row.try_get("targetId")?,
                None,
            )
        }
        Source::Browser => {
            let Some(row) = grants::get(&mut db, owner, access).await? else {
                return Ok(None);
            };
            if row.try_get::<&str, _>("state")? != "active"
                || !row.try_get::<bool, _>("available")?
                || row.try_get::<&str, _>("controller")? != "mira"
                || row.try_get::<bool, _>("retained")?
                || row.try_get::<Option<Uuid>, _>("run_id")? != Some(q.run_id)
                || row.try_get::<Uuid, _>("conversation_id")? != q.conversation_id
                || windows::verifying(access)
            {
                return Ok(None);
            }
            let (Some(process), Some(epoch), Some(host)) = (
                row.try_get("process_id")?,
                row.try_get("epoch")?,
                row.try_get("host_id")?,
            ) else {
                return Ok(None);
            };
            (BROWSER, process, epoch, Some(host))
        }
    };
    let id = sqlx::query_scalar(sql)
        .bind(owner)
        .bind(access)
        .bind(q.run_id)
        .bind(q.conversation_id)
        .fetch_optional(&mut *db)
        .await?;
    Ok(id.map(|command| {
        (
            Binding {
                owner: owner.into(),
                access,
                process,
                epoch,
                command,
            },
            host,
        )
    }))
}

async fn read(pool: &PgPool, caller: Caller, q: Request) -> Result<Response, Error> {
    let Caller::Browser(who) = caller else {
        return Err(Error::forbidden("Sign in to open this chat."));
    };
    let empty = || StatusCode::NO_CONTENT.into_response();
    let Some((key, host)) = authorize(pool, &who.owner, &q).await? else {
        return Ok(empty());
    };
    let expanded = q.expanded.unwrap_or(false);
    if q.known == Some(key.command) {
        return Ok(StatusCode::ACCEPTED.into_response());
    }
    let bytes = if let Some(host) = host {
        if expanded {
            return Ok(empty());
        }
        let (_, bytes) = host_http::request(
            host,
            "/observation",
            json!(key),
            2 << 20,
            Duration::from_secs(3),
        )
        .await?;
        bytes
    } else {
        let Some(bytes) = picture(&key, expanded).await else {
            return Ok(empty());
        };
        bytes
    };
    let Ok(media @ ("image/jpeg" | "image/png")) = crate::attachments::media(&bytes)
    else {
        return Ok(empty());
    };
    who.revalidate(false).await?;
    let revision = key.command.to_string();
    if authorize(pool, &who.owner, &q).await? != Some((key, host)) {
        return Ok(empty());
    }
    Ok((
        [
            (header::CONTENT_TYPE.as_str(), media),
            (REVISION, &revision),
        ],
        bytes,
    )
        .into_response())
}

pub(super) async fn show(
    State(pool): State<PgPool>,
    Extension(caller): Extension<Caller>,
    Json(q): Json<Request>,
) -> Response {
    let result = read(&pool, caller, q)
        .await
        .unwrap_or_else(|e| e.0.into_response());
    viewer::private(result)
}
