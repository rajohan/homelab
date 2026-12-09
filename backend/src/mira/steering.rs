use super::settings::Settings;
use super::turns::{self, LinkedTask, Turn, Tx};
use super::*;
use axum::http::StatusCode;
use serde::Serialize;
use sqlx::{Acquire, Row};
use std::collections::HashSet;

pub(super) const OPS: &[Operation] = &[Operation::operator::<Send>(
    "mira_chat_send",
    "Send a verified operator message or steer their active chat.",
)];

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Send {
    conversation_id: Uuid,
    request_id: Uuid,
    #[schemars(length(min = 1, max = 32000))]
    text: String,
    #[serde(default)]
    #[schemars(length(max = 8))]
    attachment_ids: Vec<Uuid>,
    source_computer: Option<String>,
    initial_settings: Option<Settings>,
    /// The channel a new conversation is a thread of. Its leader answers a message
    /// that names no one.
    channel_id: Option<Uuid>,
    /// The folder a new conversation is filed in.
    folder_id: Option<Uuid>,
}

// Existing queued requests use the JSON field order of the original product wire format.
// Device routing is deliberately excluded from the idempotency key.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MessageHash<'a> {
    conversation_id: Uuid,
    request_id: Uuid,
    text: &'a str,
    attachment_ids: &'a [Uuid],
}
fn hash(chat: Uuid, request: Uuid, text: &str, ids: &[Uuid]) -> Result<String, Error> {
    turns::fingerprint(&MessageHash {
        conversation_id: chat,
        request_id: request,
        text,
        attachment_ids: ids,
    })
}

async fn stop_input(tx: &mut Tx<'_>, owner: &str, id: Uuid) -> Result<(), Error> {
    sqlx::query("UPDATE mira_chat_inputs SET state='stopped',lease_token=NULL WHERE id=$1 AND owner=$2")
        .bind(id).bind(owner).execute(&mut **tx).await?;
    sqlx::query("UPDATE mira_messages SET state='interrupted' WHERE id=$1")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn continue_input(
    tx: &mut Tx<'_>,
    owner: &str,
    chat: Uuid,
    id: Uuid,
) -> Result<Option<Uuid>, Error> {
    let row=sqlx::query("SELECT m.content,i.source_computer,i.handoff,
        m.attachment_ids,i.state AS input_state,r.state AS run_state,r.cancel_requested,(r.approval_revoked_at IS NULL AND c.deleted_at IS NULL AND c.archived_at IS NULL) AS available
        FROM mira_chat_inputs i JOIN mira_messages m ON m.id=i.id JOIN mira_runs r ON r.id=i.run_id AND r.owner=i.owner
        JOIN mira_conversations c ON c.id=i.conversation_id AND c.owner=i.owner WHERE i.id=$1 AND i.owner=$2 AND c.id=$3 AND i.state IN ('pending','sending')
        AND i.id=(SELECT id FROM mira_chat_inputs older WHERE older.owner=i.owner AND older.conversation_id=i.conversation_id AND older.state IN ('pending','sending') ORDER BY id LIMIT 1) FOR UPDATE OF i")
        .bind(id).bind(owner).bind(chat).fetch_optional(&mut **tx).await?;
    let Some(row) = row else { return Ok(None) };
    let state: String = row.try_get("run_state")?;
    if matches!(state.as_str(), "queued" | "running") {
        return Ok(None);
    }
    // Pending messages have never been sent to Codex. A sending message may already
    // have been delivered when the earlier run lost its acknowledgement.
    if !row.try_get::<bool, _>("available")?
        || row.try_get::<bool, _>("cancel_requested")?
        || !matches!(state.as_str(), "completed" | "failed" | "needs_attention")
        || row.try_get::<String, _>("input_state")? == "sending"
    {
        stop_input(tx, owner, id).await?;
        return Ok(None);
    }
    let files: Vec<Uuid> = serde_json::from_value(row.try_get("attachment_ids")?)?;
    let text: String = row.try_get("content")?;
    let device: Option<String> = row.try_get("source_computer")?;
    let hash = hash(chat, id, &text, &files)?;
    let mut save = tx.begin().await?;
    let queued = turns::enqueue(
        &mut save,
        owner,
        &format!("human:{owner}"),
        Turn {
            chat,
            request: id,
            text: &text,
            hash: &hash,
            files: &files,
            device: device.as_deref(),
            manual: true,
            task: None,
            existing_message: Some(turns::ExistingMessage::Queued(id)),
            // What one agent passes to another is for that agent alone.
            to: if row.try_get::<bool, _>("handoff")? {
                turns::To::Leading
            } else {
                turns::To::Mentions
            },
        },
    )
    .await;
    match queued {
        Ok(run) => {
            sqlx::query("UPDATE mira_chat_inputs SET state='continued',run_id=$2 WHERE id=$1 AND owner=$3")
            .bind(id).bind(run).bind(owner).execute(&mut *save).await?;
            save.commit().await?;
            Ok(Some(run))
        }
        Err(e) => {
            save.rollback().await?;
            let permanently_blocked = matches!(
                e.0,
                StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND | StatusCode::FORBIDDEN
            ) || (matches!(
                e.0,
                StatusCode::CONFLICT | StatusCode::PRECONDITION_FAILED
            ) && matches!(
                turns::linked_task(tx, owner, chat).await?,
                LinkedTask::Obsolete(_)
            ));
            if !permanently_blocked {
                return Err(e);
            }
            stop_input(tx, owner, id).await?;
            Ok(None)
        }
    }
}
/// Start the turn of the next agent a message addresses, when the turn before it has
/// ended. The caller holds the conversation row and has found no active run in it.
///
/// @param tx The caller's transaction.
/// @param owner Owner of the conversation.
/// @param chat The conversation.
async fn next_addressee(
    tx: &mut Tx<'_>,
    owner: &str,
    chat: Uuid,
) -> Result<Option<Uuid>, Error> {
    // A stopped or revoked turn ends the round: the others were asked the same thing.
    let carries_on = sqlx::query_scalar::<_, bool>(
        "SELECT state IN ('completed','failed','needs_attention') AND NOT cancel_requested
             AND approval_revoked_at IS NULL
         FROM mira_runs WHERE owner=$1 AND conversation_id=$2 ORDER BY id DESC LIMIT 1",
    )
    .bind(owner)
    .bind(chat)
    .fetch_optional(&mut **tx)
    .await?
    .unwrap_or(false);
    // Addressees that cannot answer are passed over, so the next one answers before
    // anything the operator sent meanwhile.
    loop {
        // Each turn keeps the computer the message came from, as its first turn did:
        // guidance sent meanwhile from elsewhere moves only the running turn.
        let row = sqlx::query_as::<_, (Uuid, Uuid, Option<Uuid>, String, Value, Option<String>)>(
            "SELECT q.id,q.message_id,q.agent,m.content,m.attachment_ids,q.source_computer
             FROM mira_addressees q
             JOIN mira_messages m ON m.id=q.message_id AND m.conversation_id=q.conversation_id
             WHERE q.owner=$1 AND q.conversation_id=$2 AND q.state='pending'
             ORDER BY q.message_id,q.position LIMIT 1 FOR UPDATE OF q",
        )
        .bind(owner)
        .bind(chat)
        .fetch_optional(&mut **tx)
        .await?;
        let Some((id, message, agent, text, files, computer)) = row else {
            return Ok(None);
        };
        if !carries_on {
            stop_addressees(tx, owner, chat).await?;
            return Ok(None);
        }
        let files: Vec<Uuid> = serde_json::from_value(files)?;
        let hash = hash(chat, id, &text, &files)?;
        let mut save = tx.begin().await?;
        let queued = turns::enqueue(
            &mut save,
            owner,
            &format!("human:{owner}"),
            Turn {
                chat,
                request: id,
                text: &text,
                hash: &hash,
                files: &files,
                device: computer.as_deref(),
                manual: true,
                task: None,
                existing_message: Some(turns::ExistingMessage::Confirmed(message)),
                to: turns::To::Agent(agent),
            },
        )
        .await;
        match queued {
            Ok(run) => {
                sqlx::query(
                    "UPDATE mira_addressees SET state='started',run_id=$2 WHERE id=$1 AND owner=$3",
                )
                .bind(id)
                .bind(run)
                .bind(owner)
                .execute(&mut *save)
                .await?;
                save.commit().await?;
                return Ok(Some(run));
            }
            Err(e) => {
                save.rollback().await?;
                // A task that can no longer take turns ends the round, as it stops
                // queued messages.
                if matches!(e.0, StatusCode::CONFLICT | StatusCode::PRECONDITION_FAILED)
                    && matches!(
                        turns::linked_task(tx, owner, chat).await?,
                        LinkedTask::Obsolete(_)
                    )
                {
                    stop_addressees(tx, owner, chat).await?;
                    return Ok(None);
                }
                if !matches!(
                    e.0,
                    StatusCode::BAD_REQUEST
                        | StatusCode::NOT_FOUND
                        | StatusCode::FORBIDDEN
                ) {
                    return Err(e);
                }
                // This addressee cannot answer, such as a deleted agent.
                sqlx::query(
                    "UPDATE mira_addressees SET state='stopped' WHERE id=$1 AND owner=$2",
                )
                .bind(id)
                .bind(owner)
                .execute(&mut **tx)
                .await?;
            }
        }
    }
}

/// Drop the turns still queued for a message's other addressees.
///
/// @param tx The caller's transaction.
/// @param owner Owner of the conversation.
/// @param chat The conversation.
pub(super) async fn stop_addressees(
    tx: &mut Tx<'_>,
    owner: &str,
    chat: Uuid,
) -> Result<(), Error> {
    sqlx::query(
        "UPDATE mira_addressees SET state='stopped' WHERE owner=$1 AND conversation_id=$2 AND state='pending'",
    )
    .bind(owner)
    .bind(chat)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

fn valid_source(input: &str) -> bool {
    input == "unavailable"
        || Uuid::parse_str(input)
            .is_ok_and(|id| id.to_string().eq_ignore_ascii_case(input))
}
async fn request_lock(tx: &mut Tx<'_>, owner: &str, id: Uuid) -> Result<bool, Error> {
    Ok(
        sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!("mira:request:{owner}:{id}"))
            .fetch_one(&mut **tx)
            .await?,
    )
}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let q: Send = serde_json::from_value(input)?;
    let mut tx = pool.begin().await?;
    let result = send(&mut tx, owner, q).await?;
    tx.commit().await?;
    Ok(result)
}

/// Deliver an operator's response under the same transaction as the decision receipt.
pub(super) async fn send_response(
    tx: &mut Tx<'_>,
    owner: &str,
    conversation_id: Uuid,
    request_id: Uuid,
    text: String,
) -> Result<Value, Error> {
    send(
        tx,
        owner,
        Send {
            conversation_id,
            request_id,
            text,
            attachment_ids: vec![],
            source_computer: None,
            initial_settings: None,
            channel_id: None,
            folder_id: None,
        },
    )
    .await
}

/// Queue a message one agent wrote to another in the conversation of a running turn.
/// It becomes the next turn once that one has ended, like a message the operator sent
/// meanwhile, and is never delivered into the running turn.
///
/// @param tx The caller's transaction, which already holds the conversation row.
/// @param owner Owner of the conversation.
/// @param chat The conversation.
/// @param run The running turn that passes the conversation on.
/// @param text The message, opening with the agent it addresses.
/// @param sender The name of the agent that wrote it.
pub(super) async fn pass(
    tx: &mut Tx<'_>,
    owner: &str,
    chat: Uuid,
    run: Uuid,
    text: &str,
    sender: &str,
) -> Result<Uuid, Error> {
    let count = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM mira_chat_inputs WHERE conversation_id=$1 AND state IN ('pending','sending')",
    )
    .bind(chat)
    .fetch_one(&mut **tx)
    .await?;
    if count >= 20 {
        return Err(Error::precondition(
            "There are already 20 pending messages.",
        ));
    }
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO mira_messages(id,conversation_id,role,content,state,sender) VALUES($1,$2,'user',$3,'queued',$4)",
    )
    .bind(id)
    .bind(chat)
    .bind(text)
    .bind(sender)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        // The next turn keeps the computer the request came from.
        "INSERT INTO mira_chat_inputs(id,owner,conversation_id,run_id,request_key,request_hash,handoff,source_computer)
         SELECT $1,$2,$3,$4,$5,$6,true,source_computer FROM mira_runs WHERE id=$4 AND owner=$2",
    )
    .bind(id)
    .bind(owner)
    .bind(chat)
    .bind(run)
    .bind(format!("{owner}:{id}"))
    .bind(hash(chat, id, text, &[])?)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE mira_conversations SET version=version+1,updated_at=clock_timestamp() WHERE id=$1",
    )
    .bind(chat)
    .execute(&mut **tx)
    .await?;
    crate::event(tx, owner, "chat.guidance_queued", &id.to_string()).await?;
    Ok(id)
}

async fn send(tx: &mut Tx<'_>, owner: &str, q: Send) -> Result<Value, Error> {
    let text = bounded(&q.text, 1, 32000)?;
    let files = &q.attachment_ids;
    if files.len() > 8 || files.iter().collect::<HashSet<_>>().len() != files.len() {
        return Err(Error::bad("Attach at most eight distinct files."));
    }
    if q.source_computer
        .as_deref()
        .is_some_and(|d| !valid_source(d))
    {
        return Err(Error::bad("Invalid source computer."));
    }
    let key = format!("{owner}:{}", q.request_id);
    let hash = hash(q.conversation_id, q.request_id, text, files)?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("mira:request:{key}"))
        .execute(&mut **tx)
        .await?;
    if let Some((run,existing))=sqlx::query_as::<_,(Uuid,String)>("SELECT run_id,request_hash FROM mira_chat_inputs WHERE request_key=$1 AND owner=$2
        UNION ALL SELECT id,request_hash FROM mira_runs WHERE request_key=$1 AND owner=$2").bind(&key).bind(owner).fetch_optional(&mut **tx).await?{
        if existing!=hash{return Err(Error::conflict("This request identifier already belongs to another message."));}
        return Ok(json!(Record {id:run}));
    }
    let actor = crate::actor(owner);
    let turn = Turn {
        chat: q.conversation_id,
        request: q.request_id,
        hash: &hash,
        text,
        files,
        device: q.source_computer.as_deref(),
        manual: true,
        task: None,
        existing_message: None,
        to: turns::To::Mentions,
    };
    if let Some(settings) = q.initial_settings {
        let mut options = super::settings::validate(tx, &settings, false).await?;
        if let Some(channel) = q.channel_id {
            let leader = sqlx::query_scalar::<_, Option<Uuid>>(
                "SELECT leader FROM mira_channels WHERE owner=$1 AND id=$2",
            )
            .bind(owner)
            .bind(channel)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or_else(|| Error::missing("Channel not found."))?;
            // A thread is the leader's conversation, so the leader answers a message
            // that names no one.
            if let Some(fields) = options.as_object_mut() {
                match leader {
                    Some(leader) => fields.insert("agent".into(), json!(leader)),
                    None => fields.remove("agent"),
                };
            }
        }
        if let Some(folder) = q.folder_id
            && !sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM mira_folders WHERE id=$1 AND owner=$2)",
            )
            .bind(folder)
            .bind(owner)
            .fetch_one(&mut **tx)
            .await?
        {
            return Err(Error::missing("Folder not found."));
        }
        let created=sqlx::query("INSERT INTO mira_conversations(id,owner,title,settings,channel_id,folder_id) VALUES($1,$2,'New conversation',$3,$4,$5) ON CONFLICT(id) DO NOTHING")
            .bind(q.conversation_id).bind(owner).bind(&options).bind(q.channel_id).bind(q.folder_id).execute(&mut **tx).await?;
        if created.rows_affected() == 1 {
            crate::event(
                tx,
                owner,
                "conversation.created",
                &q.conversation_id.to_string(),
            )
            .await?;
        } else {
            sqlx::query(
                "SELECT id FROM mira_conversations WHERE owner=$1 AND id=$2 FOR UPDATE",
            )
            .bind(owner)
            .bind(q.conversation_id)
            .fetch_optional(&mut **tx)
            .await?;
            let draft=sqlx::query("UPDATE mira_conversations c SET settings=$3,channel_id=$4,folder_id=$5 WHERE c.owner=$1 AND c.id=$2 AND c.archived_at IS NULL AND c.deleted_at IS NULL
                AND NOT EXISTS(SELECT 1 FROM mira_runs WHERE conversation_id=c.id) AND EXISTS(SELECT 1 FROM mira_browser_access WHERE conversation_id=c.id AND owner=c.owner)")
                .bind(owner).bind(q.conversation_id).bind(options).bind(q.channel_id).bind(q.folder_id).execute(&mut **tx).await?;
            if draft.rows_affected() != 1 {
                return Err(Error::conflict(
                    "This chat already exists. Open it from history.",
                ));
            }
        }
        let id = turns::enqueue(tx, owner, &actor, turn).await?;
        return Ok(json!(Record { id }));
    }
    if q.channel_id.is_some() || q.folder_id.is_some() {
        return Err(Error::bad(
            "Choose the channel and folder when the conversation starts.",
        ));
    }
    sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_conversations WHERE owner=$1 AND id=$2 AND archived_at IS NULL AND deleted_at IS NULL FOR UPDATE")
        .bind(owner).bind(q.conversation_id).fetch_optional(&mut **tx).await?.ok_or_else(||Error::missing("Open an active conversation before sending."))?;
    let mut active=sqlx::query_as::<_,(Uuid,bool)>("SELECT id,(manual AND automation_id IS NULL AND NOT cancel_requested) FROM mira_runs
        WHERE conversation_id=$1 AND owner=$2 AND state IN ('queued','running') FOR UPDATE")
        .bind(q.conversation_id).bind(owner).fetch_optional(&mut **tx).await?;
    // An agent the last message addressed answers before anything sent since.
    if active.is_none()
        && let Some(run) = next_addressee(tx, owner, q.conversation_id).await?
    {
        active = Some((run, true));
    }
    if active.is_none() {
        let pending=sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_chat_inputs WHERE owner=$1 AND conversation_id=$2 AND state IN ('pending','sending') ORDER BY id")
            .bind(owner).bind(q.conversation_id).fetch_all(&mut **tx).await?;
        for input in pending {
            if !request_lock(tx, owner, input).await? {
                return Err(Error::conflict(
                    "An earlier message is being queued. Retry shortly.",
                ));
            }
            if let Some(run) = continue_input(tx, owner, q.conversation_id, input).await?
            {
                active = Some((run, true));
                break;
            }
        }
    }
    let Some((run, can_steer)) = active else {
        let id = turns::enqueue(tx, owner, &actor, turn).await?;
        return Ok(json!(Record { id }));
    };
    if !can_steer {
        return Err(Error::conflict(
            "Wait for the stopped or automatic run to finish before sending.",
        ));
    }
    if let LinkedTask::Obsolete(reason) =
        turns::linked_task(tx, owner, q.conversation_id).await?
    {
        return Err(reason);
    }
    // A message sent during a run is guidance for that run, which cannot change agent.
    if !super::agents::mentioned(tx, owner, q.conversation_id, text)
        .await?
        .is_empty()
    {
        return Err(Error::conflict(
            "Wait for the current reply to finish before addressing an agent.",
        ));
    }
    let count=sqlx::query_scalar::<_,i64>("SELECT count(*) FROM mira_chat_inputs WHERE conversation_id=$1 AND state IN ('pending','sending')").bind(q.conversation_id).fetch_one(&mut **tx).await?;
    if count >= 20 {
        return Err(Error::precondition(
            "There are already 20 pending messages.",
        ));
    }
    turns::require_files(tx, owner, files).await?;
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO mira_messages(id,conversation_id,role,content,state,attachment_ids) VALUES($1,$2,'user',$3,'queued',$4)")
        .bind(id).bind(q.conversation_id).bind(text).bind(json!(files)).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO mira_chat_inputs(id,owner,conversation_id,run_id,request_key,request_hash,source_computer) VALUES($1,$2,$3,$4,$5,$6,$7)")
        .bind(id).bind(owner).bind(q.conversation_id).bind(run).bind(&key).bind(hash).bind(q.source_computer).execute(&mut **tx).await?;
    sqlx::query("UPDATE mira_conversations SET version=version+1,updated_at=clock_timestamp() WHERE id=$1").bind(q.conversation_id).execute(&mut **tx).await?;
    crate::event(tx, owner, "chat.guidance_queued", &id.to_string()).await?;

    Ok(json!(Record { id: run }))
}

/// Resume the oldest eligible queued follow-up per chat without replaying ambiguous deliveries.
pub(crate) async fn schedule(pool: &PgPool) -> Result<usize, Error> {
    let ready=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM mira_runtime_status WHERE id=1 AND ready AND heartbeat_at>clock_timestamp()-interval '45 seconds')")
        .fetch_one(pool).await?;
    if !ready {
        return Ok(0);
    }
    let mut resumed = 0;
    let addressed = sqlx::query_as::<_, (String, Uuid)>(
        "SELECT DISTINCT q.owner,q.conversation_id FROM mira_addressees q WHERE q.state='pending'
             AND NOT EXISTS(SELECT 1 FROM mira_runs active WHERE active.conversation_id=q.conversation_id
                 AND active.state IN ('queued','running')) LIMIT 20",
    )
    .fetch_all(pool)
    .await?;
    for (owner, chat) in addressed {
        let mut tx = pool.begin().await?;
        sqlx::query(
            "SELECT id FROM mira_conversations WHERE id=$1 AND owner=$2 FOR UPDATE",
        )
        .bind(chat)
        .bind(&owner)
        .fetch_optional(&mut *tx)
        .await?;
        let busy=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM mira_runs WHERE owner=$1 AND conversation_id=$2 AND state IN ('queued','running'))")
            .bind(&owner).bind(chat).fetch_one(&mut *tx).await?;
        if !busy {
            match next_addressee(&mut tx, &owner, chat).await {
                Ok(Some(_)) => resumed += 1,
                // A full queue or a busy task is tried again at the next tick.
                Ok(None) => (),
                Err(err) if err.0.is_client_error() => (),
                Err(err) => return Err(err),
            }
        }
        tx.commit().await?;
    }
    let pending=sqlx::query_as::<_,(Uuid,String,Uuid)>("SELECT i.id,i.owner,i.conversation_id FROM mira_chat_inputs i JOIN mira_runs r ON r.id=i.run_id AND r.owner=i.owner
        WHERE i.state IN ('pending','sending') AND i.next_attempt_at<=clock_timestamp()
        AND NOT EXISTS(SELECT 1 FROM mira_addressees q WHERE q.conversation_id=i.conversation_id AND q.state='pending') AND NOT EXISTS(
            SELECT 1 FROM mira_chat_inputs older WHERE older.conversation_id=i.conversation_id AND older.owner=i.owner AND older.state IN ('pending','sending') AND older.id<i.id)
        AND r.state NOT IN ('queued','running') AND NOT EXISTS(SELECT 1 FROM mira_runs active WHERE active.conversation_id=i.conversation_id AND active.state IN ('queued','running')) ORDER BY i.id LIMIT 20")
        .fetch_all(pool).await?;
    for (id, owner, chat) in pending {
        let mut tx = pool.begin().await?;
        if !request_lock(&mut tx, &owner, id).await? {
            tx.commit().await?;
            continue;
        }
        sqlx::query(
            "SELECT id FROM mira_conversations WHERE id=$1 AND owner=$2 FOR UPDATE",
        )
        .bind(chat)
        .bind(&owner)
        .fetch_optional(&mut *tx)
        .await?;
        let busy=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM mira_runs WHERE owner=$1 AND conversation_id=$2 AND state IN ('queued','running'))")
            .bind(&owner).bind(chat).fetch_one(&mut *tx).await?;
        if !busy {
            match continue_input(&mut tx, &owner, chat, id).await {
                Ok(Some(_)) => resumed += 1,
                Ok(None) => (),
                Err(err) if err.0.is_client_error() => {
                    sqlx::query("UPDATE mira_chat_inputs SET next_attempt_at=clock_timestamp()+interval '30 seconds' WHERE id=$1 AND owner=$2 AND state IN ('pending','sending')")
                        .bind(id).bind(&owner).execute(&mut *tx).await?;
                }
                Err(err) => return Err(err),
            }
        }
        tx.commit().await?;
    }
    Ok(resumed)
}
