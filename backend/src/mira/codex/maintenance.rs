//! Rotate the provider history only after the replacement is durable and the run still owns the chat.
use super::{
    Connection,
    history::{History, invalid},
    threads::Spec,
};
use crate::{Error, mira::executor::leases::Claim};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{path::Path, time::Duration};

pub(super) async fn compact(rpc: &mut Connection, thread: &str) -> Result<(), Error> {
    let id = rpc
        .begin("thread/compact/start", json!({"threadId":thread}))
        .await?;
    tokio::time::timeout(
        Duration::from_secs(180),
        wait_for_checkpoint(rpc, thread, id),
    )
    .await
    .map_err(|_| invalid())?
}

async fn wait_for_checkpoint(
    rpc: &mut Connection,
    thread: &str,
    id: u64,
) -> Result<(), Error> {
    let mut acknowledged = false;
    let mut turn = None;
    let mut compacted = false;
    let mut completed = false;
    while !acknowledged || !completed {
        let frame = rpc.receive().await?;
        let Some(method) = frame.get("method") else {
            if acknowledged {
                return Err(invalid());
            }
            rpc.result(id, frame)?;
            acknowledged = true;
            continue;
        };
        if let Some(request) = frame.get("id") {
            rpc.send(json!({"id":request,"error":{"code":-32601,"message":"No tools during context maintenance."}})).await?;
            continue;
        }
        let p = &frame["params"];
        if p["threadId"] != thread {
            continue;
        }
        match method.as_str() {
            Some("item/started") if p["item"]["type"] == "contextCompaction" => {
                if turn.is_some() {
                    return Err(invalid());
                }
                turn = Some(
                    p["turnId"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .ok_or_else(invalid)?
                        .to_owned(),
                );
            }
            Some("item/completed") if p["item"]["type"] == "contextCompaction" => {
                if turn.is_none() || p["turnId"].as_str() != turn.as_deref() {
                    return Err(invalid());
                }
                compacted = true;
            }
            Some("turn/completed") => {
                if !compacted
                    || p["turn"]["status"] != "completed"
                    || p["turn"]["id"].as_str() != turn.as_deref()
                {
                    return Err(invalid());
                }
                completed = true;
            }
            _ => {}
        }
    }
    Ok(())
}

async fn inject(rpc: &mut Connection, id: &str, batch: Vec<Value>) -> Result<(), Error> {
    let mut params = json!({"threadId":id});
    params["items"] = Value::Array(batch);
    rpc.request("thread/inject_items", params).await?;
    Ok(())
}

async fn import(
    rpc: &mut Connection,
    id: &str,
    items: Vec<(Value, usize)>,
) -> Result<(), Error> {
    const FRAME: usize = 3 * 1024 * 1024;
    let mut batch = vec![];
    let mut size = 0;
    for (item, bytes) in items {
        let n = bytes + 1;
        if n > FRAME {
            return Err(invalid());
        }
        if size + n > FRAME {
            inject(rpc, id, std::mem::take(&mut batch)).await?;
            size = 0;
        }
        batch.push(item);
        size += n;
    }
    if !batch.is_empty() {
        inject(rpc, id, batch).await?;
    }
    Ok(())
}

pub(super) async fn maintain(
    rpc: &mut Connection,
    pool: &PgPool,
    claim: &Claim,
    spec: &Spec<'_>,
    home: &Path,
    prior: &str,
    required: bool,
) -> Result<Option<String>, Error> {
    let Some(mut source) = History::read(rpc, home, prior).await? else {
        return if required { Err(invalid()) } else { Ok(None) };
    };
    if !required && !source.needs_replacement() {
        return Ok(None);
    }
    if !source.oversized_images() {
        let previous = source.checkpoint;
        compact(rpc, prior).await?;
        source = History::read(rpc, home, prior).await?.ok_or_else(invalid)?;
        if source.checkpoint <= previous {
            return Err(invalid());
        }
    }
    let replacement = spec.start(rpc, false).await?;
    if replacement == prior {
        return Err(invalid());
    }
    // If cancellation races the import, the normal deletion worker can retire the candidate.
    let tracked=sqlx::query("UPDATE mira_conversations SET provider_retired_threads=provider_retired_threads||to_jsonb($3::text),provider_purge_retry_at=NULL
        WHERE id=$1 AND owner=$2 AND provider_thread IS DISTINCT FROM $3 AND NOT provider_retired_threads ? $3")
        .bind(claim.chat).bind(&claim.owner).bind(&replacement).execute(pool).await?;
    if tracked.rows_affected() != 1 {
        return Err(invalid());
    }
    let mut last = 0;
    loop {
        let items = source.next_batch().await?;
        if items.is_empty() {
            break;
        }
        let allowed:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM mira_conversations c JOIN mira_runs r ON r.conversation_id=c.id AND r.owner=c.owner
           WHERE c.id=$1 AND c.owner=$2 AND c.provider_thread=$3 AND c.deleted_at IS NULL AND c.archived_at IS NULL
           AND r.id=$4 AND r.lease_token=$5 AND r.state='running' AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp())")
            .bind(claim.chat).bind(&claim.owner).bind(prior).bind(claim.id).bind(claim.token).fetch_one(pool).await?;
        if !allowed {
            return Err(invalid());
        }
        import(rpc, &replacement, items).await?;
        compact(rpc, &replacement).await?;
        let verified = History::read(rpc, home, &replacement)
            .await?
            .ok_or_else(invalid)?;
        if !verified.verified_checkpoint(last) {
            return Err(invalid());
        }
        last = verified.checkpoint;
    }
    if last == 0 {
        return Err(invalid());
    }
    let promoted=sqlx::query("UPDATE mira_conversations c SET provider_thread=$4,
        provider_retired_threads=(provider_retired_threads-$4::text)||to_jsonb($3::text),provider_context_ready=false
        WHERE c.id=$1 AND c.owner=$2 AND c.provider_thread=$3 AND c.provider_retired_threads ? $4
        AND c.deleted_at IS NULL AND c.archived_at IS NULL AND EXISTS(SELECT FROM mira_runs r WHERE r.id=$5
           AND r.lease_token=$6 AND r.conversation_id=c.id AND r.owner=c.owner AND r.state='running'
           AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp())")
        .bind(claim.chat).bind(&claim.owner).bind(prior).bind(&replacement).bind(claim.id).bind(claim.token).execute(pool).await?;
    if promoted.rows_affected() != 1 {
        return Err(invalid());
    }
    Ok(Some(replacement))
}
