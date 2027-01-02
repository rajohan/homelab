use super::*;
use serde::Serialize;
use sqlx::{Postgres, Transaction};

pub(super) type Tx<'a> = Transaction<'a, Postgres>;

pub(super) fn fingerprint(value: &impl Serialize) -> Result<String, Error> {
    Ok(crate::ops::sha256(&serde_json::to_vec(value)?))
}

pub(super) async fn queue_space(
    tx: &mut Tx<'_>,
    owner: &str,
    manual: bool,
) -> Result<bool, Error> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('homelab:mira:queue-capacity',0))",
    )
    .execute(&mut **tx)
    .await?;
    let (total,owned)=sqlx::query_as::<_,(i64,i64)>("SELECT count(*),count(*) FILTER(WHERE owner=$1) FROM mira_runs WHERE state IN ('queued','running')")
        .bind(owner).fetch_one(&mut **tx).await?;
    Ok(if manual {
        total < 128 && owned < 32
    } else {
        total < 120 && owned < 28
    })
}

pub(super) async fn require_files(
    tx: &mut Tx<'_>,
    owner: &str,
    ids: &[Uuid],
) -> Result<(), Error> {
    if ids.is_empty() {
        return Ok(());
    }
    let owned = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM mira_attachments WHERE owner=$1 AND id=ANY($2)
         AND deleted_at IS NULL AND ready_at IS NOT NULL ORDER BY id FOR SHARE",
    )
    .bind(owner)
    .bind(ids)
    .fetch_all(&mut **tx)
    .await?;
    if ids.iter().any(|id| !owned.contains(id)) {
        return Err(Error::missing("An attachment is no longer available."));
    }
    Ok(())
}

pub(super) enum LinkedTask {
    Ready(Option<Uuid>),
    Obsolete(Error),
}
pub(super) async fn linked_task(
    tx: &mut Tx<'_>,
    owner: &str,
    chat: Uuid,
) -> Result<LinkedTask, Error> {
    let tasks=sqlx::query_as::<_,(Uuid,String,String,bool)>("WITH linked AS (
        (SELECT id FROM mira_tasks WHERE owner=$1 AND conversation_id=$2 AND deleted_at IS NULL ORDER BY id LIMIT 2) UNION
        (SELECT DISTINCT task_id FROM mira_runs WHERE owner=$1 AND conversation_id=$2 AND task_id IS NOT NULL ORDER BY task_id LIMIT 2))
        SELECT t.id,t.assignee,t.status,t.deleted_at IS NOT NULL FROM linked l JOIN mira_tasks t ON t.id=l.id AND t.owner=$1 ORDER BY t.id LIMIT 2 FOR SHARE OF t")
        .bind(owner).bind(chat).fetch_all(&mut **tx).await?;
    if tasks.len() > 1 {
        return Ok(LinkedTask::Obsolete(Error::conflict(
            "This conversation is linked to multiple tasks.",
        )));
    }
    let Some((id, assignee, status, deleted)) = tasks.first() else {
        return Ok(LinkedTask::Ready(None));
    };
    if *deleted {
        return Ok(LinkedTask::Obsolete(Error::precondition(
            "The linked task was deleted.",
        )));
    }
    if !crate::tasks::try_lock(tx, owner, *id).await? {
        return Err(Error::conflict("Task admission is busy. Retry shortly."));
    }
    if matches!(status.as_str(), "done" | "blocked") {
        return Ok(LinkedTask::Obsolete(Error::precondition(
            "Reopen the linked task before continuing this conversation.",
        )));
    }
    if assignee != "mira" {
        return Ok(LinkedTask::Obsolete(Error::precondition(
            "Assign the linked unfinished task to Mira before continuing.",
        )));
    }
    Ok(LinkedTask::Ready(Some(*id)))
}

#[derive(Clone, Copy)]
pub(super) enum ExistingMessage {
    Queued(Uuid),
    Confirmed(Uuid),
}

/// Who a turn's message is for.
#[derive(Clone, Copy)]
pub(super) enum To {
    /// Use the chat's selected model and agent. Speech cannot address other agents.
    Conversation,
    /// Everyone the message names. The first answers in this turn and the others are
    /// queued to answer the same message after it.
    Mentions,
    /// The agent the message opens with, and no other it names.
    Leading,
    /// A queued channel reply. Recheck membership before admitting the turn.
    Member(Option<Uuid>),
    /// The agent or Mira whose question the operator answered.
    Agent(Option<Uuid>),
}

pub(super) struct Turn<'a> {
    pub chat: Uuid,
    pub request: Uuid,
    pub hash: &'a str,
    pub text: &'a str,
    pub files: &'a [Uuid],
    pub device: Option<&'a str>,
    pub manual: bool,
    pub task: Option<Uuid>,
    pub existing_message: Option<ExistingMessage>,
    pub to: To,
    /// The assignment whose permissions bound the turn, when an answer that is not the
    /// operator's starts it.
    pub ceiling: Option<Uuid>,
}

/// Admit a turn inside its caller's transaction. Request- and task-specific locks precede the chat row.
pub(super) async fn enqueue(
    tx: &mut Tx<'_>,
    owner: &str,
    actor: &str,
    turn: Turn<'_>,
) -> Result<Uuid, Error> {
    enqueue_for(tx, owner, actor, turn, None).await
}
pub(super) async fn enqueue_for(
    tx: &mut Tx<'_>,
    owner: &str,
    actor: &str,
    turn: Turn<'_>,
    automation: Option<(Uuid, &str, i32)>,
) -> Result<Uuid, Error> {
    let request_key = format!("{owner}:{}", turn.request);
    let (settings, assignment)=sqlx::query_as::<_,(Value,bool)>("SELECT settings,parent_run_id IS NOT NULL FROM mira_conversations WHERE owner=$1 AND id=$2 AND archived_at IS NULL AND deleted_at IS NULL FOR UPDATE")
        .bind(owner).bind(turn.chat).fetch_optional(&mut **tx).await?.ok_or_else(||Error::missing("Open an active conversation before sending."))?;
    let mut settings = settings;
    let mut others = Vec::new();
    if assignment {
        // An assignment is one turn, and its answer goes to the conversation that gave it,
        // so a later message here would never be answered.
        let taken = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM mira_runs WHERE owner=$1 AND conversation_id=$2)",
        )
        .bind(owner)
        .bind(turn.chat)
        .fetch_one(&mut **tx)
        .await?;
        if taken {
            return Err(Error::conflict(
                "This conversation holds an agent's assignment and takes no further messages.",
            ));
        }
    } else if turn.manual && automation.is_none() {
        match turn.to {
            To::Conversation => {}
            To::Mentions => {
                let mut all =
                    super::agents::mentioned(tx, owner, turn.chat, turn.text).await?;
                if !all.is_empty() {
                    all.remove(0).apply(tx, owner, &mut settings).await?;
                    // A recovered turn answers a message whose others are already queued.
                    if !matches!(
                        turn.existing_message,
                        Some(ExistingMessage::Confirmed(_))
                    ) {
                        others = all;
                    }
                }
            }
            To::Leading => {
                if let Some(first) = super::agents::named(tx, owner, turn.text).await? {
                    first.apply(tx, owner, &mut settings).await?;
                }
            }
            To::Member(agent) => {
                super::agents::voices(tx, owner, turn.chat)
                    .await?
                    .into_iter()
                    .find(|(_, voice)| voice.agent == agent)
                    .ok_or_else(|| {
                        Error::missing("The recipient is no longer in this thread.")
                    })?
                    .1
                    .apply(tx, owner, &mut settings)
                    .await?
            }
            To::Agent(agent) => {
                super::agents::addressee(tx, owner, agent)
                    .await?
                    .ok_or_else(|| Error::missing("The addressed agent was deleted."))?
                    .apply(tx, owner, &mut settings)
                    .await?
            }
        }
    }
    super::agents::defaults(tx, owner, &mut settings).await?;
    let task = if let Some(task) = turn.task {
        let other=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM mira_tasks t WHERE t.owner=$1 AND t.id<>$2 AND ((t.deleted_at IS NULL AND t.conversation_id=$3)
            OR EXISTS(SELECT 1 FROM mira_runs r WHERE r.conversation_id=$3 AND r.owner=$1 AND r.task_id=t.id)))")
            .bind(owner).bind(task).bind(turn.chat).fetch_one(&mut **tx).await?;
        if other {
            return Err(Error::conflict(
                "This conversation is linked to multiple tasks.",
            ));
        }
        Some(task)
    } else {
        match linked_task(tx, owner, turn.chat).await? {
            LinkedTask::Ready(task) => task,
            LinkedTask::Obsolete(err) => return Err(err),
        }
    };
    let busy=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM mira_runs WHERE owner=$1 AND (conversation_id=$2 OR task_id=$3) AND state IN ('queued','running'))")
        .bind(owner).bind(turn.chat).bind(task).fetch_one(&mut **tx).await?;
    if busy {
        return Err(Error::conflict(
            "Stop or finish the current run before starting another.",
        ));
    }
    require_files(tx, owner, turn.files).await?;
    if !queue_space(tx, owner, turn.manual).await? {
        return Err(Error::precondition("Mira's queue is full."));
    }

    // Resolve the same first Windows PC as Chat settings, including an
    // offline one. Persist it with this turn so pairing or reconnecting a
    // different PC cannot silently redirect a conversation.
    let mut computer = None;
    if !assignment
        && turn.manual
        && turn.ceiling.is_none()
        && automation.is_none()
        && task.is_none()
        && settings.get("computer").is_none()
    {
        computer = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM mira_computers WHERE owner=$1 AND platform='win32'
             AND state='paired' AND expires_at>clock_timestamp() ORDER BY created_at DESC,id DESC LIMIT 1",
        ).bind(owner).fetch_optional(&mut **tx).await?;
        if let Some(id) = computer {
            settings["computer"] = serde_json::json!(id);
        }
    }
    let id = Uuid::now_v7();
    let user = match turn.existing_message {
        Some(ExistingMessage::Queued(id) | ExistingMessage::Confirmed(id)) => id,
        None => Uuid::now_v7(),
    };
    let assistant = Uuid::now_v7();
    if matches!(turn.existing_message, Some(ExistingMessage::Queued(_))) {
        let changed=sqlx::query("UPDATE mira_messages SET state='completed' WHERE id=$1 AND conversation_id=$2 AND role='user' AND state='queued' AND content=$3 AND attachment_ids=$4")
            .bind(user).bind(turn.chat).bind(turn.text).bind(json!(turn.files)).execute(&mut **tx).await?;
        require_changed(changed.rows_affected())?;
    } else if matches!(turn.existing_message, Some(ExistingMessage::Confirmed(_))) {
        let found = sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_messages WHERE id=$1 AND conversation_id=$2 AND role='user' AND state='completed' AND content=$3 AND attachment_ids=$4 FOR SHARE")
            .bind(user).bind(turn.chat).bind(turn.text).bind(json!(turn.files)).fetch_optional(&mut **tx).await?;
        if found.is_none() {
            return Err(Error::conflict(
                "The original message is no longer available.",
            ));
        }
    } else {
        sqlx::query("INSERT INTO mira_messages(id,conversation_id,role,content,state,attachment_ids) VALUES($1,$2,'user',$3,'completed',$4)")
            .bind(user).bind(turn.chat).bind(turn.text).bind(json!(turn.files)).execute(&mut **tx).await?;
    }
    sqlx::query("INSERT INTO mira_messages(id,conversation_id,role,content,state) VALUES($1,$2,'assistant','','queued')")
        .bind(assistant).bind(turn.chat).execute(&mut **tx).await?;
    let budget = if let Some((_, _, budget)) = automation {
        budget
    } else if turn.manual {
        0
    } else {
        300
    };
    sqlx::query("INSERT INTO mira_runs(id,owner,request_key,request_hash,conversation_id,user_message_id,assistant_message_id,task_id,state,priority,budget_seconds,manual,settings,source_computer,automation_id,automation_kind,ceiling_conversation_id,mail_scope)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,'queued',$9,$10,$11,$12,$13,$14,$15,$16,
            (SELECT mail_scope FROM mira_automations WHERE id=$14 AND owner=$2 AND kind=$15))")
        .bind(id).bind(owner).bind(request_key).bind(turn.hash).bind(turn.chat).bind(user).bind(assistant).bind(task)
        .bind(if turn.manual {100} else {0}).bind(budget).bind(turn.manual).bind(settings).bind(turn.device).bind(automation.map(|a|a.0)).bind(automation.map(|a|a.1))
        .bind(turn.ceiling)
        .execute(&mut **tx).await?;
    // Capture the operator's revision once for every entry point. Assignments
    // inherit the same automation ceiling without recursively starting its flow.
    if !assignment
        && let Some((definition, kind, _)) = automation
        && let Some(pin) = sqlx::query_scalar::<_, sqlx::types::Json<Versioned>>(
            "SELECT flow FROM mira_automations
         WHERE owner=$1 AND id=$2 AND kind=$3 AND deleted_at IS NULL AND flow IS NOT NULL FOR SHARE",
        )
        .bind(owner)
        .bind(definition)
        .bind(kind)
        .fetch_optional(&mut **tx)
        .await?
    {
        let mut context = flows::Context::default();
        context.scheduled_flow = Some(pin.0);
        context.attach(tx, owner, id, turn.text).await?;
    }
    for (position, other) in others.iter().enumerate() {
        sqlx::query(
            "INSERT INTO mira_addressees(id,owner,conversation_id,message_id,agent,position,source_computer) VALUES($1,$2,$3,$4,$5,$6,$7)",
        )
        .bind(Uuid::now_v7())
        .bind(owner)
        .bind(turn.chat)
        .bind(user)
        .bind(other.agent)
        .bind(position as i32)
        .bind(turn.device)
        .execute(&mut **tx)
        .await?;
    }
    sqlx::query("UPDATE mira_conversations SET version=version+1,updated_at=now(),
        settings=CASE WHEN $3::uuid IS NULL THEN settings ELSE jsonb_set(settings,'{computer}',to_jsonb($3::uuid)) END
        WHERE owner=$1 AND id=$2")
        .bind(owner).bind(turn.chat).bind(computer).execute(&mut **tx).await?;
    // A direct chat message can pick up a linked task (including /goal) above.
    // Give only a newly authored message its own audit receipt. Task launches
    // supply a generated prompt, and reused messages already have a receipt.
    let receipt = if turn.manual
        && turn.task.is_none()
        && turn.existing_message.is_none()
        && automation.is_none()
        && !assignment
    {
        user
    } else {
        Uuid::now_v7()
    };
    crate::event_with_id(tx, owner, actor, "run.queued", &id.to_string(), receipt)
        .await?;
    Ok(id)
}
