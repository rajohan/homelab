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

/// A reference to an agent's public plan, separate from the operator's own words.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct StepReference {
    /// Position in the plan the operator saw, starting at one.
    #[schemars(range(min = 1, max = 32))]
    pub number: i16,
    #[schemars(length(min = 1, max = 240))]
    pub label: String,
}

impl StepReference {
    /// Both callers hold the run lock. A rename, move or completion invalidates the
    /// reference. A step can start while the operator is typing.
    pub(super) async fn current(
        &self,
        tx: &mut Tx<'_>,
        owner: &str,
        run: Uuid,
    ) -> Result<bool, Error> {
        Ok(sqlx::query_scalar(
            "SELECT COALESCE(step->>'step'=$4 AND step->>'status' IN ('pending','inProgress'),false)
             FROM (SELECT activity->'plan'->($3::smallint - 1) AS step
                   FROM mira_runs WHERE id=$1 AND owner=$2 AND state='running' AND manual
                   AND automation_id IS NULL AND NOT cancel_requested AND $3 BETWEEN 1 AND 32) target"
        ).bind(run).bind(owner).bind(self.number).bind(&self.label)
            .fetch_optional(&mut **tx).await?.unwrap_or(false))
    }
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct StepTarget {
    run_id: Uuid,
    step: StepReference,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Send {
    /// Optional guidance scoped to one unfinished step of the current manual run.
    target: Option<StepTarget>,
    /// Point to a stopped flow from the last turn. The server supplies its public findings.
    follow_up: Option<flows::FollowUp>,
    conversation_id: Uuid,
    request_id: Uuid,
    #[schemars(length(min = 1, max = 32000))]
    text: String,
    /// A caller's transcribed request. It can only start a new chat turn.
    #[serde(default)]
    from_call: bool,
    /// Start a task in the same transaction as its first operator message.
    #[serde(default)]
    start_goal: bool,
    #[serde(default)]
    #[schemars(length(max = crate::attachments::MAX_PER_MESSAGE))]
    attachment_ids: Vec<Uuid>,
    source_computer: Option<String>,
    initial_settings: Option<Settings>,
    /// The channel a new conversation is a thread of. Its leader answers a message
    /// that names no one.
    channel_id: Option<Uuid>,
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
pub(super) fn hash(
    chat: Uuid,
    request: Uuid,
    text: &str,
    ids: &[Uuid],
) -> Result<String, Error> {
    turns::fingerprint(&MessageHash {
        conversation_id: chat,
        request_id: request,
        text,
        attachment_ids: ids,
    })
}

pub(super) async fn stop_input(
    tx: &mut Tx<'_>,
    owner: &str,
    id: Uuid,
) -> Result<(), Error> {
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
    // A message that holds questions is the operator's answer to them, and its question
    // parts name the agent that asked, none for Mira.
    let row=sqlx::query("SELECT m.content,i.source_computer,i.handoff,i.ceiling_conversation_id,i.step_number IS NOT NULL AS targeted,
        m.attachment_ids,i.state AS input_state,r.state AS run_state,r.cancel_requested,(r.approval_revoked_at IS NULL AND c.deleted_at IS NULL AND c.archived_at IS NULL
            AND NOT EXISTS(SELECT FROM mira_tasks t WHERE t.owner=r.owner AND t.id=r.task_id
                AND (t.deleted_at IS NOT NULL OR t.work_stopped_at>=r.created_at))) AS available,
        EXISTS(SELECT 1 FROM jsonb_array_elements(m.parts) part WHERE part->>'role'='assistant') AS answers,
        (SELECT a.id FROM jsonb_array_elements(m.parts) part JOIN mira_agents a ON a.owner=i.owner AND a.id::text=part->>'agent'
            WHERE part->>'role'='assistant' LIMIT 1) AS asker
        FROM mira_chat_inputs i JOIN mira_messages m ON m.id=i.id JOIN mira_runs r ON r.id=i.run_id AND r.owner=i.owner
        JOIN mira_conversations c ON c.id=i.conversation_id AND c.owner=i.owner WHERE i.id=$1 AND i.owner=$2 AND c.id=$3 AND i.state IN ('pending','sending')
        AND i.id=(SELECT id FROM mira_chat_inputs older WHERE older.owner=i.owner AND older.conversation_id=i.conversation_id AND older.state IN ('pending','sending') ORDER BY id LIMIT 1) FOR UPDATE OF i")
        .bind(id).bind(owner).bind(chat).fetch_optional(&mut **tx).await?;
    let Some(row) = row else { return Ok(None) };
    let state: String = row.try_get("run_state")?;
    if matches!(state.as_str(), "queued" | "running") {
        return Ok(None);
    }
    // Pending messages have never been sent to a provider. A sending message may already
    // have been delivered when the earlier run lost its acknowledgement.
    // Advice scoped to an earlier plan must never start a new turn.
    if row.try_get::<bool, _>("targeted")?
        || !row.try_get::<bool, _>("available")?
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
            // Answers go back to the agent that asked, or to Mira when it was deleted
            // since, and what one agent passes to another is for that agent alone.
            to: if row.try_get::<bool, _>("answers")? {
                turns::To::Agent(row.try_get("asker")?)
            } else if row.try_get::<bool, _>("handoff")? {
                turns::To::Leading
            } else {
                turns::To::Mentions
            },
            ceiling: row.try_get("ceiling_conversation_id")?,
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
        "SELECT state IN ('completed','failed','needs_attention') AND NOT cancel_requested AND approval_revoked_at IS NULL
             AND NOT EXISTS(SELECT FROM mira_tasks t WHERE t.owner=r.owner AND t.id=r.task_id
                 AND (t.deleted_at IS NOT NULL OR t.work_stopped_at>=r.created_at))
         FROM mira_runs r WHERE owner=$1 AND conversation_id=$2 ORDER BY id DESC LIMIT 1",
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
                ceiling: None,
                to: turns::To::Member(agent),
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
                // The specialist may have left the channel or been deleted.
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
    let result = send(&mut tx, owner, q, None).await?;
    tx.commit().await?;
    Ok(result)
}

/// The turn whose questions a response answers.
pub(super) struct Asker {
    /// The run that asked.
    pub run: Uuid,
    /// The agent that asked, or none for Mira.
    pub agent: Option<Uuid>,
}

/// Deliver an operator's response under the same transaction as the decision receipt.
/// Answers to questions go back to the turn that asked: they guide it while it runs,
/// and otherwise become a turn of the agent that asked, in which names address no one.
///
/// @param tx The caller's transaction.
/// @param owner Owner of the conversation.
/// @param conversation_id The conversation.
/// @param request_id The receipt the response answers, which keeps it idempotent.
/// @param text The response.
/// @param asker The turn whose questions it answers, or none for any other response.
pub(super) async fn send_response(
    tx: &mut Tx<'_>,
    owner: &str,
    conversation_id: Uuid,
    request_id: Uuid,
    text: String,
    asker: Option<&Asker>,
) -> Result<Value, Error> {
    send(
        tx,
        owner,
        Send {
            target: None,
            follow_up: None,
            conversation_id,
            request_id,
            text,
            from_call: false,
            start_goal: false,
            attachment_ids: vec![],
            source_computer: None,
            initial_settings: None,
            channel_id: None,
        },
        asker,
    )
    .await
}

/// Queue a message one agent wrote to another in a conversation: one a running turn passes
/// on, or the answer to an assignment. It becomes the next turn once `run` has ended, like
/// a message the operator sent meanwhile, and is never delivered into a running turn.
///
/// @param tx The caller's transaction, which already holds the conversation row.
/// @param owner Owner of the conversation.
/// @param chat The conversation.
/// @param run The turn the message follows.
/// @param text The message, opening with the agent it addresses.
/// @param sender The name of the agent that wrote it.
pub(super) async fn pass(
    tx: &mut Tx<'_>,
    owner: &str,
    chat: Uuid,
    run: Uuid,
    text: &str,
    sender: &str,
    ceiling: Option<Uuid>,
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
        // The next turn keeps the computer the request came from, and stays within the
        // permissions of the turn that passes it on.
        "INSERT INTO mira_chat_inputs(id,owner,conversation_id,run_id,request_key,request_hash,handoff,source_computer,ceiling_conversation_id)
         SELECT $1,$2,$3,$4,$5,$6,true,source_computer,COALESCE($7,ceiling_conversation_id) FROM mira_runs WHERE id=$4 AND owner=$2",
    )
    .bind(id)
    .bind(owner)
    .bind(chat)
    .bind(run)
    .bind(format!("{owner}:{id}"))
    .bind(hash(chat, id, text, &[])?)
    .bind(ceiling)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE mira_conversations SET version=version+1,updated_at=clock_timestamp() WHERE id=$1",
    )
    .bind(chat)
    .execute(&mut **tx)
    .await?;
    // A late assignment answer comes from the worker, outside any request.
    // Direct handoffs still use the agent run that requested them.
    let actor = if ceiling.is_some() {
        "mira:scheduler".to_owned()
    } else {
        format!("mira:{run}")
    };
    crate::event_as(tx, owner, &actor, "chat.guidance_queued", &id.to_string()).await?;
    Ok(id)
}

/// Queue an operator's message and mark the conversation read through it: the operator
/// has seen what they answer.
async fn send(
    tx: &mut Tx<'_>,
    owner: &str,
    q: Send,
    asker: Option<&Asker>,
) -> Result<Value, Error> {
    let chat = q.conversation_id;
    let sent = queue(tx, owner, q, asker).await?;
    super::conversations::unread::sent(tx, owner, chat).await?;
    Ok(sent)
}

async fn queue(
    tx: &mut Tx<'_>,
    owner: &str,
    q: Send,
    asker: Option<&Asker>,
) -> Result<Value, Error> {
    let text = bounded(&q.text, 1, 32000)?;
    let files = &q.attachment_ids;
    if files.len() > crate::attachments::MAX_PER_MESSAGE
        || files.iter().collect::<HashSet<_>>().len() != files.len()
    {
        return Err(Error::bad(&format!(
            "Attach at most {} distinct files.",
            crate::attachments::MAX_PER_MESSAGE
        )));
    }
    if q.source_computer
        .as_deref()
        .is_some_and(|d| !valid_source(d))
    {
        return Err(Error::bad("Invalid source computer."));
    }
    let key = format!("{owner}:{}", q.request_id);
    let mut hash = hash(q.conversation_id, q.request_id, text, files)?;
    if q.from_call {
        if q.start_goal
            || q.initial_settings.is_some()
            || q.target.is_some()
            || q.follow_up.is_some()
            || q.channel_id.is_some()
            || !files.is_empty()
            || asker.is_some()
        {
            return Err(Error::bad("Send only the spoken request from a call."));
        }
        hash = turns::fingerprint(&("call", &hash))?;
    }
    if let Some(target) = &q.target {
        if q.start_goal
            || q.initial_settings.is_some()
            || !files.is_empty()
            || asker.is_some()
        {
            return Err(Error::bad("Send a plain message to this plan step."));
        }
        hash = turns::fingerprint(&("step", &hash, target))?;
    }
    if let Some(reference) = &q.follow_up {
        if q.start_goal
            || q.target.is_some()
            || q.initial_settings.is_some()
            || asker.is_some()
        {
            return Err(Error::bad(
                "Send a review follow-up as a new message in its conversation.",
            ));
        }
        hash = turns::fingerprint(&("review", &hash, reference))?;
    }
    if q.start_goal {
        hash = turns::fingerprint(&("goal", &hash))?;
    }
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
        to: if q.from_call {
            turns::To::Conversation
        } else {
            asker.map_or(turns::To::Mentions, |asker| turns::To::Agent(asker.agent))
        },
        ceiling: None,
    };
    if let Some(settings) = q.initial_settings {
        settings.validate_flow(tx, owner).await?;
        let mut options = super::settings::validate(tx, &settings, false).await?;
        settings.fallbacks().validate(tx, None).await?;
        if let Some(channel) = q.channel_id {
            super::channels::lead(tx, owner, channel, &mut options).await?;
        }
        let created=sqlx::query("INSERT INTO mira_conversations(id,owner,title,settings,channel_id) VALUES($1,$2,'New conversation',$3,$4) ON CONFLICT(id) DO NOTHING")
            .bind(q.conversation_id).bind(owner).bind(&options).bind(q.channel_id).execute(&mut **tx).await?;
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
            let draft=sqlx::query("UPDATE mira_conversations c SET settings=$3,channel_id=$4 WHERE c.owner=$1 AND c.id=$2 AND c.archived_at IS NULL AND c.deleted_at IS NULL
                AND NOT EXISTS(SELECT 1 FROM mira_runs WHERE conversation_id=c.id) AND EXISTS(SELECT 1 FROM mira_browser_access WHERE conversation_id=c.id AND owner=c.owner)")
                .bind(owner).bind(q.conversation_id).bind(options).bind(q.channel_id).execute(&mut **tx).await?;
            if draft.rows_affected() != 1 {
                return Err(Error::conflict(
                    "This chat already exists. Open it from history.",
                ));
            }
        }
        if q.start_goal {
            crate::tasks::start_goal(tx, owner, q.conversation_id, text).await?;
        }
        let id = turns::enqueue(tx, owner, &actor, turn).await?;
        return Ok(json!(Record { id }));
    }
    if q.channel_id.is_some() {
        return Err(Error::bad(
            "Choose the channel when the conversation starts.",
        ));
    }
    sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_conversations WHERE owner=$1 AND id=$2 AND archived_at IS NULL AND deleted_at IS NULL
           AND (NOT $3 OR parent_run_id IS NULL) FOR UPDATE")
        .bind(owner).bind(q.conversation_id).bind(q.from_call).fetch_optional(&mut **tx).await?.ok_or_else(||Error::missing("Open an active conversation before sending."))?;
    let mut active=sqlx::query_as::<_,(Uuid,bool)>("SELECT id,(manual AND automation_id IS NULL AND NOT cancel_requested) FROM mira_runs
        WHERE conversation_id=$1 AND owner=$2 AND state IN ('queued','running') FOR UPDATE")
        .bind(q.conversation_id).bind(owner).fetch_optional(&mut **tx).await?;
    if let Some(target) = &q.target
        && (active != Some((target.run_id, true))
            || !target.step.current(tx, owner, target.run_id).await?)
    {
        return Err(Error::conflict(
            "This step is no longer active. Check the plan before sending.",
        ));
    }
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
        if q.start_goal {
            crate::tasks::start_goal(tx, owner, q.conversation_id, text).await?;
        }
        let context = match &q.follow_up {
            Some(reference) => {
                Some(reference.resolve(tx, owner, q.conversation_id).await?)
            }
            None => None,
        };
        let mut turn = turn;
        if q.from_call {
            let (message, _) = super::voice::transcript::record(
                tx,
                q.conversation_id,
                q.request_id,
                "user",
                text,
                None,
            )
            .await?;
            turn.existing_message = Some(turns::ExistingMessage::Confirmed(message));
        }
        let id = turns::enqueue(tx, owner, &actor, turn).await?;
        if let Some(context) = context {
            context.attach(tx, owner, id, text).await?;
        } else if !q.start_goal
            && asker.is_none()
            && files.is_empty()
            && super::executor::computer::shortcut(text)
        {
            crate::companion::expedite(tx, q.conversation_id).await?;
        }
        return Ok(json!(Record { id }));
    };
    if q.from_call {
        return Err(Error::conflict(
            "Wait for the current chat request before sending another from the call.",
        ));
    }
    if q.follow_up.is_some() {
        return Err(Error::conflict(
            "A newer run has started. Check the latest findings before sending.",
        ));
    }
    if q.start_goal {
        return Err(Error::conflict(
            "Finish or stop the current run before starting a goal.",
        ));
    }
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
    // Names in an answer address no one.
    if asker.is_none()
        && !super::agents::mentioned(tx, owner, q.conversation_id, text)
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
    // Answers guide only the turn that asked. While another turn runs they wait apart
    // from its guidance, after the turn that asked, and then become a turn of the asker.
    let (follows, apart) = match asker {
        Some(asker) if asker.run != run => (asker.run, true),
        _ => (run, false),
    };
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO mira_messages(id,conversation_id,role,content,state,attachment_ids) VALUES($1,$2,'user',$3,'queued',$4)")
        .bind(id).bind(q.conversation_id).bind(text).bind(json!(files)).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO mira_chat_inputs(id,owner,conversation_id,run_id,request_key,request_hash,source_computer,handoff,step_number,step_label) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)")
        .bind(id).bind(owner).bind(q.conversation_id).bind(follows).bind(&key).bind(hash).bind(q.source_computer).bind(apart)
        .bind(q.target.as_ref().map(|t|t.step.number))
        .bind(q.target.as_ref().map(|t| &t.step.label)).execute(&mut **tx).await?;
    sqlx::query("UPDATE mira_conversations SET version=version+1,updated_at=clock_timestamp() WHERE id=$1").bind(q.conversation_id).execute(&mut **tx).await?;
    // Keep the original operator receipt if this message later starts a turn.
    crate::event_with_id(
        tx,
        owner,
        &actor,
        "chat.guidance_queued",
        &id.to_string(),
        id,
    )
    .await?;

    Ok(json!(Record { id: run }))
}

/// Resume the oldest eligible queued follow-up per chat without replaying ambiguous deliveries.
pub(crate) async fn schedule(pool: &PgPool) -> Result<usize, Error> {
    // Finalize durable job receipts even when the model provider is unavailable.
    if let Err(error) = super::follow::settle(pool).await {
        tracing::error!(error = %error.1, "Could not settle dashboard job receipts");
    }
    // Delegated work comes first: what no one waits for any more stops, and a finished
    // answer becomes a pending message, which the steps below make the next turn. A
    // failure there does not hold up the operator's messages.
    let delegated = async {
        super::agents::recall(pool).await?;
        super::agents::report(pool).await
    };
    if let Err(error) = delegated.await {
        tracing::error!(error = %error.1, "Delegated work could not be recalled or reported");
    }
    let ready = sqlx::query_scalar::<_, bool>(concat!(
        "SELECT EXISTS(SELECT 1 FROM mira_runtime_status WHERE id=1 AND ready AND ",
        fresh_heartbeat!("heartbeat_at"),
        ")"
    ))
    .fetch_one(pool)
    .await?;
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
