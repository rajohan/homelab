use super::{
    Error, bounded_text,
    model::{
        Added, Edit, MAX_CRITERIA, MAX_DESCRIPTION, MAX_LABEL, MAX_LABELS, MAX_PROGRESS,
        MAX_TITLE, NewProgress, Revision, Saved,
    },
};
use crate::mira::Fallbacks;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

type Tx<'a> = Transaction<'a, Postgres>;

impl Edit {
    fn validate(&mut self) -> Result<(), Error> {
        if self.labels.len() > MAX_LABELS {
            return Err(Error::bad(
                "Invalid task status, assignment, priority or labels.",
            ));
        }
        self.title = bounded_text(&self.title, 1, MAX_TITLE)?.to_owned();
        self.description =
            bounded_text(&self.description, 0, MAX_DESCRIPTION)?.to_owned();
        self.completion_criteria =
            bounded_text(&self.completion_criteria, 0, MAX_CRITERIA)?.to_owned();
        for label in &mut self.labels {
            label.0 = bounded_text(&label.0, 1, MAX_LABEL)?.to_owned();
        }
        if self.start_settings.is_some()
            && (crate::is_external()
                || self.conversation_id.is_some()
                || self.assignee.as_str() != "mira")
        {
            return Err(Error::forbidden(
                "Only the operator can choose settings for a new agent task chat.",
            ));
        }
        if crate::is_machine()
            && (self.assignee.as_str() != "operator"
                || self.auto_start == Some(true)
                || self
                    .fallback_models
                    .as_ref()
                    .is_some_and(|list| !list.is_empty())
                || self.conversation_id.is_some())
        {
            return Err(external_work());
        }
        Ok(())
    }
}

fn external_work() -> Error {
    Error::forbidden("Use the dashboard to change a task connected to Mira work.")
}

// The task row is locked by the caller. Chat admission takes a share lock on the
// same row, so feedback is either accepted before closure or rejected at send.
async fn require_task_outcome(
    tx: &mut Tx<'_>,
    owner: &str,
    task: Uuid,
    status: &str,
) -> Result<(), Error> {
    let (job, answers, feedback) =
        sqlx::query_as::<_, (bool, bool, bool)>(include_str!("outstanding.sql"))
            .bind(owner)
            .bind(task)
            .bind(status == "done")
            .fetch_one(&mut **tx)
            .await?;
    if job {
        return Err(Error::conflict(
            "A job or restart decision is pending. Leave the task in progress and check the result before marking it done.",
        ));
    }
    if answers {
        return Err(Error::conflict(
            "Collect outstanding assignments with mira_wait and let queued recipients answer before closing the task.",
        ));
    }
    if feedback {
        return Err(Error::conflict(
            "Process the operator's pending task or chat feedback before closing the task.",
        ));
    }
    Ok(())
}

// The key may name the task itself or a source update selection being
// reserved for that task. Keep both forms in the same lock namespace.
fn admission_key(owner: &str, id: Uuid) -> String {
    format!("mira:task:{owner}:{id}")
}

/// Serialize explicit starts and source update reservations for one task.
pub(crate) async fn lock(tx: &mut Tx<'_>, owner: &str, id: Uuid) -> Result<(), Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(admission_key(owner, id))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Pollers and callers already holding row locks must defer or report a conflict.
pub(crate) async fn try_lock(
    tx: &mut Tx<'_>,
    owner: &str,
    id: Uuid,
) -> Result<bool, Error> {
    Ok(
        sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1,0))")
            .bind(admission_key(owner, id))
            .fetch_one(&mut **tx)
            .await?,
    )
}

async fn require_task_lock(tx: &mut Tx<'_>, owner: &str, id: Uuid) -> Result<(), Error> {
    if !try_lock(tx, owner, id).await? {
        return Err(Error::conflict(
            "Task admission is busy. Retry after the current task action finishes.",
        ));
    }
    Ok(())
}

// Internal writers coordinate through task-row locks. Validate the current association while that
// lock is held so an external edit cannot unlink or silently steer previously approved Mira work.
async fn require_external_editable(
    tx: &mut Tx<'_>,
    owner: &str,
    id: Uuid,
) -> Result<(), Error> {
    if crate::is_machine() {
        let allowed: bool = sqlx::query_scalar(
            "SELECT t.assignee='operator' AND NOT t.auto_start AND t.conversation_id IS NULL
            AND t.preparation_key IS NULL AND t.preparation_updates IS NULL
            AND NOT EXISTS (SELECT 1 FROM mira_runs r WHERE r.task_id=t.id AND r.owner=t.owner)
            AND NOT EXISTS (SELECT 1 FROM mira_code_jobs j WHERE j.task_id=t.id AND j.owner=t.owner)
            FROM mira_tasks t WHERE t.id=$1 AND t.owner=$2 AND t.deleted_at IS NULL FOR UPDATE"
        ).bind(id).bind(owner).fetch_optional(&mut **tx).await?.ok_or_else(|| Error::missing("Task not found."))?;
        if !allowed {
            return Err(external_work());
        }
    }
    Ok(())
}

async fn link_conversation(
    tx: &mut Tx<'_>,
    owner: &str,
    id: Uuid,
    conversation: Uuid,
) -> Result<(), Error> {
    let assignment = sqlx::query_scalar::<_,bool>(
        "SELECT parent_run_id IS NOT NULL AND NOT EXISTS(
            SELECT FROM mira_tasks WHERE id=$3 AND owner=$2 AND conversation_id=$1)
         FROM mira_conversations WHERE id=$1 AND owner=$2 AND deleted_at IS NULL FOR UPDATE")
        .bind(conversation).bind(owner).bind(id).fetch_optional(&mut **tx).await?.ok_or_else(|| Error::missing("Conversation not found."))?;
    if assignment {
        return Err(Error::conflict(
            "Link the task to the conversation that requested the assignment.",
        ));
    }
    let conflict: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM mira_tasks t WHERE t.owner=$1 AND t.id<>$2
        AND ((t.deleted_at IS NULL AND t.conversation_id=$3) OR EXISTS
        (SELECT 1 FROM mira_runs r WHERE r.owner=$1 AND r.conversation_id=$3 AND r.task_id=t.id)))"
    ).bind(owner).bind(id).bind(conversation).fetch_one(&mut **tx).await?;
    if conflict {
        return Err(Error::conflict(
            "This conversation already belongs to another task. Choose a separate conversation.",
        ));
    }
    let multiple: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM mira_runs WHERE owner=$1 AND state IN ('queued','running')
        AND (task_id=$2 OR (conversation_id=$3 AND task_id IS NULL)) OFFSET 1)"
    ).bind(owner).bind(id).bind(conversation).fetch_one(&mut **tx).await?;
    if multiple {
        return Err(Error::conflict(
            "Stop or finish active work before linking these conversations to the same task.",
        ));
    }
    Ok(())
}

struct Previous {
    status: String,
    assignee: String,
    auto_start: bool,
    fallbacks: Fallbacks,
    work_changed: bool,
}

async fn previous(
    tx: &mut Tx<'_>,
    owner: &str,
    id: Uuid,
    edit: &Edit,
    version: i32,
) -> Result<Previous, Error> {
    let row = sqlx::query(
        "SELECT status, assignee, auto_start, fallback_models, NOT (title=$4 AND description=$5 AND status=$6
         AND assignee=$7 AND priority=$8 AND labels=$9 AND due_at IS NOT DISTINCT FROM $10::timestamptz
         AND completion_criteria=$11 AND conversation_id IS NOT DISTINCT FROM $12::uuid) AS changed
         FROM mira_tasks WHERE id=$1 AND owner=$2 AND version=$3 AND deleted_at IS NULL FOR UPDATE"
    ).bind(id).bind(owner).bind(version).bind(&edit.title).bind(&edit.description).bind(edit.status.as_str())
     .bind(edit.assignee.as_str()).bind(edit.priority.as_str()).bind(json!(edit.labels)).bind(edit.due_at)
     .bind(&edit.completion_criteria).bind(edit.conversation_id)
     .fetch_optional(&mut **tx).await?.ok_or_else(|| Error::conflict("The task changed. Refresh before saving."))?;
    Ok(Previous {
        status: row.try_get("status")?,
        assignee: row.try_get("assignee")?,
        auto_start: row.try_get("auto_start")?,
        fallbacks: serde_json::from_value(row.try_get("fallback_models")?)
            .unwrap_or_default(),
        work_changed: row.try_get("changed")?,
    })
}

fn ready(assignee: &str, status: &str) -> bool {
    assignee == "mira" && !matches!(status, "blocked" | "done")
}

async fn cancel_queued_starts(
    tx: &mut Tx<'_>,
    owner: &str,
    task_id: Uuid,
) -> Result<(), Error> {
    let revoked: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "UPDATE mira_runs SET state='interrupted', cancel_requested=true,
         message='Automatic task start was disabled before execution.', finished_at=now()
         WHERE owner=$1 AND task_id=$2 AND task_auto_started AND state='queued'
         RETURNING id, assistant_message_id",
    )
    .bind(owner)
    .bind(task_id)
    .fetch_all(&mut **tx)
    .await?;
    for (run, message) in revoked {
        sqlx::query("UPDATE mira_messages SET state='interrupted' WHERE id=$1")
            .bind(message)
            .execute(&mut **tx)
            .await?;
        crate::event(tx, owner, "run.cancel_requested", &run.to_string()).await?;
    }
    Ok(())
}

pub(crate) async fn prepare_source(
    mut tx: Tx<'_>,
    owner: &str,
    key: Uuid,
    updates: Value,
    input: Value,
) -> Result<Value, Error> {
    let result = save_in(
        &mut tx,
        owner,
        serde_json::from_value(input)?,
        None,
        Some((key, updates)),
    )
    .await?;
    tx.commit().await?;
    Ok(json!(result))
}

pub(super) async fn save_in(
    tx: &mut Tx<'_>,
    owner: &str,
    mut edit: Edit,
    revision: Option<Revision>,
    selection: Option<(Uuid, Value)>,
) -> Result<Saved, Error> {
    if revision.is_some_and(|r| r.version < 1) {
        return Err(Error::bad(
            "Provide an ID and current version only when updating a task.",
        ));
    }
    edit.validate()?;
    if let Some((key, _)) = &selection {
        lock(tx, owner, *key).await?;
        if let Some((id, number)) = sqlx::query_as::<_, (Uuid, i32)>(
            "SELECT id, task_number FROM mira_tasks
             WHERE owner=$1 AND preparation_key=$2 AND deleted_at IS NULL FOR SHARE",
        )
        .bind(owner)
        .bind(key)
        .fetch_optional(&mut **tx)
        .await?
        {
            return Ok(Saved {
                id,
                number,
                created: false,
            });
        }
    }
    let id = revision.map(|r| r.id).unwrap_or_else(Uuid::now_v7);
    require_task_lock(tx, owner, id).await?;
    // Create the chat only after the preparation key has been checked. Retrying an
    // existing request must not create an empty chat or reassign another agent's work.
    if let Some(settings) = edit.start_settings.take() {
        if revision.is_some() && sqlx::query_scalar::<_,bool>(
            "SELECT EXISTS(SELECT FROM mira_tasks WHERE owner=$1 AND id=$2 AND conversation_id IS NOT NULL)"
        ).bind(owner).bind(id).fetch_one(&mut **tx).await? {
            return Err(Error::conflict("Change the agent or model in the linked conversation."));
        }
        let settings = settings.for_work(tx, owner).await?;
        let chat = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO mira_conversations(id,owner,title,settings) VALUES($1,$2,$3,$4)",
        )
        .bind(chat)
        .bind(owner)
        .bind(&edit.title)
        .bind(settings)
        .execute(&mut **tx)
        .await?;
        edit.conversation_id = Some(chat);
    }
    if let Some(conversation) = edit.conversation_id {
        link_conversation(tx, owner, id, conversation).await?;
    }
    let old = if let Some(r) = revision {
        let old = previous(tx, owner, id, &edit, r.version).await?;
        require_external_editable(tx, owner, id).await?;
        if old.status != edit.status.as_str()
            && matches!(edit.status.as_str(), "blocked" | "done")
            && crate::CALLER.with(|caller| matches!(caller, crate::Caller::MiraRun(_)))
        {
            require_task_outcome(tx, owner, id, edit.status.as_str()).await?;
        }
        Some(old)
    } else {
        None
    };
    if let Some(list) = &edit.fallback_models {
        list.validate(tx, old.as_ref().map(|p| &p.fallbacks))
            .await?;
    }
    let fallbacks = edit.fallback_models.as_ref().map(|list| json!(list));
    let old_auto = old.as_ref().is_some_and(|p| p.auto_start);
    let auto_start = edit.auto_start.unwrap_or(old_auto);
    let revoke = old_auto && !auto_start;
    if revoke {
        let acquired: bool = sqlx::query_scalar(
            "SELECT pg_try_advisory_xact_lock(hashtextextended('homelab:mira:claim',0))",
        )
        .fetch_one(&mut **tx)
        .await?;
        if !acquired {
            return Err(Error::conflict(
                "Task admission is busy. Retry after the current task action finishes.",
            ));
        }
    }

    let was_ready = old.as_ref().is_some_and(|p| ready(&p.assignee, &p.status));
    let now_ready = ready(edit.assignee.as_str(), edit.status.as_str());
    let mut request_start =
        !crate::is_external() && auto_start && now_ready && (!old_auto || !was_ready);
    if request_start && was_ready {
        let active: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM mira_runs WHERE owner=$1 AND task_id=$2 AND manual
             AND state IN ('queued','running') AND NOT cancel_requested AND (state='running' OR NOT task_auto_started OR $3))"
        ).bind(owner).bind(id).bind(old_auto).fetch_one(&mut **tx).await?;
        request_start = !active;
    }
    let number: i32 = if let Some(r) = revision {
        sqlx::query_scalar(
            "UPDATE mira_tasks SET title=$4, description=$5, status=$6, assignee=$7, priority=$8,
             labels=$9, due_at=$10, completion_criteria=$11, conversation_id=$12, auto_start=$13,
             auto_start_revoked_at=CASE WHEN $14 THEN clock_timestamp() ELSE auto_start_revoked_at END,
             work_stopped_at=CASE WHEN $15 THEN clock_timestamp() ELSE work_stopped_at END,
             fallback_models=COALESCE($16,fallback_models),
             version=version+1, updated_at=now() WHERE id=$1 AND owner=$2 AND version=$3 AND deleted_at IS NULL RETURNING task_number"
        ).bind(id).bind(owner).bind(r.version).bind(&edit.title).bind(&edit.description)
        .bind(edit.status.as_str()).bind(edit.assignee.as_str()).bind(edit.priority.as_str()).bind(json!(edit.labels))
        .bind(edit.due_at).bind(&edit.completion_criteria).bind(edit.conversation_id)
        .bind(auto_start).bind(revoke).bind(!crate::is_external() && !now_ready).bind(fallbacks).fetch_one(&mut **tx).await?
    } else {
        sqlx::query_scalar(
            "INSERT INTO mira_tasks (id,owner,title,description,status,assignee,priority,labels,
             due_at,completion_criteria,conversation_id,auto_start,preparation_key,preparation_updates,fallback_models) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,COALESCE($15,'[]'::jsonb))
             RETURNING task_number"
        ).bind(id).bind(owner).bind(&edit.title).bind(&edit.description).bind(edit.status.as_str())
        .bind(edit.assignee.as_str()).bind(edit.priority.as_str()).bind(json!(edit.labels)).bind(edit.due_at)
        .bind(&edit.completion_criteria).bind(edit.conversation_id).bind(auto_start)
        .bind(selection.as_ref().map(|(key,_)|key)).bind(selection.as_ref().map(|(_,rows)|rows)).bind(fallbacks).fetch_one(&mut **tx).await?
    };
    if let Some(conversation) = edit.conversation_id {
        if old.as_ref().is_some_and(|p| p.status == "done")
            && edit.status.as_str() != "done"
        {
            crate::mira::reopen_task_chat(tx, owner, conversation, id).await?;
        }
        sqlx::query("UPDATE mira_runs SET task_id=$1 WHERE owner=$2 AND conversation_id=$3 AND task_id IS NULL")
            .bind(id).bind(owner).bind(conversation).execute(&mut **tx).await?;
    }
    if revoke {
        cancel_queued_starts(tx, owner, id).await?;
    }
    let change = match old.as_ref() {
        None => "task.created",
        Some(p) if p.work_changed => "task.updated",
        Some(p) if p.auto_start != auto_start => "task.start_mode_changed",
        _ => "task.saved",
    };
    let target = id.to_string();
    crate::event(tx, owner, change, &target).await?;
    if request_start {
        crate::event(tx, owner, "task.auto_start_requested", &target).await?;
    } else if !crate::is_external()
        && old.as_ref().is_some_and(|p| p.status == "blocked")
        && edit.status.as_str() == "in_progress"
        && edit.assignee.as_str() == "mira"
    {
        crate::event(tx, owner, "task.resume_requested", &target).await?;
    }
    Ok(Saved {
        id,
        number,
        created: revision.is_none(),
    })
}

async fn lock_progress(tx: &mut Tx<'_>, owner: &str, task_id: Uuid) -> Result<(), Error> {
    let task = sqlx::query("SELECT id FROM mira_tasks WHERE id=$1 AND owner=$2 AND deleted_at IS NULL FOR UPDATE")
        .bind(task_id).bind(owner).fetch_optional(&mut **tx).await?;
    if task.is_none() {
        return Err(Error::missing("Task not found."));
    }
    require_external_editable(tx, owner, task_id).await?;
    Ok(())
}

pub(super) async fn add_progress(
    tx: &mut Tx<'_>,
    owner: &str,
    input: NewProgress,
) -> Result<Added, Error> {
    let text = bounded_text(&input.text, 1, MAX_PROGRESS)?;
    lock_progress(tx, owner, input.task_id).await?;
    let editable = !crate::is_machine()
        && input
            .work
            .as_ref()
            .is_none_or(|w| w.status.as_str() == "in_progress");
    if let Some(work) = input.work {
        let run = crate::CALLER
            .with(|caller| match caller {
                crate::Caller::MiraRun(run) => Some(run.id()),
                _ => None,
            })
            .ok_or_else(|| {
                Error::forbidden(
                    "Only the active Mira task run can record a work outcome.",
                )
            })?;
        if work.status.as_str() != "in_progress" {
            require_task_outcome(tx, owner, input.task_id, work.status.as_str()).await?;
        }
        let updated = sqlx::query("UPDATE mira_tasks t SET status=$4,
            version=version+CASE WHEN status<>$4 THEN 1 ELSE 0 END,updated_at=clock_timestamp()
            WHERE t.id=$1 AND t.owner=$2 AND t.version=$3 AND t.status='in_progress' AND t.assignee='mira'
            AND EXISTS (SELECT FROM mira_runs r WHERE r.id=$5 AND r.owner=t.owner AND r.task_id=t.id
                AND r.conversation_id=t.conversation_id AND r.manual AND r.automation_id IS NULL AND r.state='running')")
            .bind(input.task_id).bind(owner).bind(work.version).bind(work.status.as_str()).bind(run)
            .execute(&mut **tx).await?;
        if updated.rows_affected() != 1 {
            return Err(Error::conflict(
                "Task work changed. Read the current task before recording its outcome.",
            ));
        }
        if work.status.as_str() != "in_progress" {
            crate::event(tx, owner, "task.updated", &input.task_id.to_string()).await?;
        }
    }
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO mira_progress (id,task_id,actor,content,revision) VALUES ($1,$2,$3,$4,$5)",
    )
    .bind(id)
    .bind(input.task_id)
    .bind(crate::actor(owner))
    .bind(text)
    .bind(editable.then_some(id))
    .execute(&mut **tx)
    .await?;
    crate::event_with_id(
        tx,
        owner,
        &crate::actor(owner),
        "task.progress_added",
        &input.task_id.to_string(),
        id,
    )
    .await?;
    Ok(Added { id })
}

/// Only return a revision to an author allowed to change the note.
/// Never trust a caller-provided agent name or actor string.
pub(super) fn editor() -> (Option<String>, Option<Uuid>) {
    crate::CALLER.with(|caller| {
        if !caller.allows("tasks.changeProgress") {
            return (None, None);
        }
        let run = match caller {
            crate::Caller::Browser(_) => None,
            crate::Caller::MiraRun(run) => Some(run.id()),
            crate::Caller::Automation(_) => return (None, None),
        };
        (Some(caller.actor_id()), run)
    })
}

pub(super) async fn change_progress(
    tx: &mut Tx<'_>,
    owner: &str,
    input: super::model::ChangeProgress,
) -> Result<Added, Error> {
    use super::model::Correction;
    let (actor, run) = editor();
    let actor = actor
        .ok_or_else(|| Error::forbidden("Only the comment author can change it."))?;
    lock_progress(tx, owner, input.task_id).await?;
    // Read and write under the task lock, shared with admission and closing.
    // A stale form fails even when another edit restored the old text.
    let query=concat!("SELECT n.revision,n.content FROM mira_progress n JOIN mira_tasks t ON t.id=n.task_id
        WHERE t.id=$1 AND t.owner=$2 AND t.deleted_at IS NULL AND n.id=$3 AND ",
        include_str!("editable.sql")," FOR UPDATE OF n");
    let (current, old) = sqlx::query_as::<_, (Uuid, String)>(query)
        .bind(input.task_id)
        .bind(owner)
        .bind(input.id)
        .bind(&actor)
        .bind(run)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| Error::missing("Editable comment not found."))?;
    if current != input.revision {
        return Err(Error::conflict(
            "The comment changed. Read its latest version first.",
        ));
    }
    let edit = Uuid::now_v7();
    let event = match input.change {
        Correction::Edit { text } => {
            let text = bounded_text(&text, 1, MAX_PROGRESS)?;
            if text == old {
                return Ok(Added { id: input.id });
            }
            sqlx::query("UPDATE mira_progress SET content=$2,revision=$3,edited_at=clock_timestamp() WHERE id=$1")
                .bind(input.id).bind(text).bind(edit).execute(&mut **tx).await?;
            "task.progress_edited"
        }
        Correction::Delete => {
            sqlx::query("DELETE FROM mira_progress WHERE id=$1")
                .bind(input.id)
                .execute(&mut **tx)
                .await?;
            "task.progress_deleted"
        }
    };
    crate::event_with_id(tx, owner, &actor, event, &input.task_id.to_string(), edit)
        .await?;
    Ok(Added { id: input.id })
}

pub(super) async fn delete(
    pool: &PgPool,
    owner: &str,
    input: Revision,
) -> Result<(), Error> {
    if input.version < 1 {
        return Err(Error::bad("Invalid task revision."));
    }
    let mut tx = pool.begin().await?;
    for scope in ["controls", "proposals"] {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!("mira:{scope}:{owner}"))
            .execute(&mut *tx)
            .await?;
    }
    let id = input.id;
    let task = sqlx::query("SELECT id FROM mira_tasks WHERE id=$1 AND owner=$2 AND version=$3 AND deleted_at IS NULL FOR UPDATE")
        .bind(id).bind(owner).bind(input.version).fetch_optional(&mut *tx).await?;
    if task.is_none() {
        return Err(Error::conflict(
            "The task changed. Refresh before deleting.",
        ));
    }
    require_external_editable(&mut tx, owner, id).await?;
    let (active_job,running):(bool,bool)=sqlx::query_as("SELECT
        EXISTS(SELECT 1 FROM mira_code_jobs WHERE task_id=$1 AND owner=$2 AND (state IN ('queued','running') OR cleanup='pending')),
        EXISTS(SELECT 1 FROM mira_runs WHERE task_id=$1 AND owner=$2 AND state IN ('queued','running'))")
        .bind(id).bind(owner).fetch_one(&mut *tx).await?;
    if active_job {
        return Err(Error::conflict(
            "Cancel or finish the code jobs before deleting this task.",
        ));
    }
    if running {
        return Err(Error::conflict(
            "Stop or finish task work before deleting the task.",
        ));
    }
    sqlx::query(
        "UPDATE mira_tasks SET deleted_at=now(), title='Deleted task',
        description='', completion_criteria='', labels='[]'::jsonb, version=version+1
        WHERE id=$1 AND owner=$2",
    )
    .bind(id)
    .bind(owner)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE mira_tool_receipts t SET proposal=NULL,
        state=CASE WHEN t.state='awaiting_approval' THEN 'rejected' ELSE t.state END,
        message='The referenced task was deleted.', finished_at=now() FROM mira_runs r
        WHERE r.id=t.run_id AND r.owner=$1 AND t.proposal IS NOT NULL
        AND ((t.tool='mira_task_update' AND t.proposal->>'id'=$2)
          OR (t.tool='mira_task_progress' AND t.proposal->>'taskId'=$2))",
    )
    .bind(owner)
    .bind(id.to_string())
    .execute(&mut *tx)
    .await?;
    sqlx::query(r#"UPDATE mira_code_jobs SET
        content='{"title":"Deleted job","command":"true","inputs":[],"outputs":[]}'::jsonb,
        content_hash='', stdout='', stderr='', output='', files='[]'::jsonb, message=NULL,
        state=CASE WHEN state='draft' THEN 'cancelled' ELSE state END, version=version+1
        WHERE owner=$1 AND task_id=$2"#)
        .bind(owner).bind(id).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM mira_git_links WHERE owner=$1 AND task_id=$2")
        .bind(owner)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM mira_progress WHERE task_id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE mira_tool_receipts t SET command_record=NULL FROM mira_runs r
        WHERE t.run_id=r.id AND r.owner=$1 AND t.command_record IS NOT NULL
        AND (r.task_id=$2 OR EXISTS(SELECT 1 FROM mira_code_jobs j
            WHERE j.owner=r.owner AND j.task_id=$2 AND j.source_receipt_id=t.id
            AND j.conversation_id=r.conversation_id))",
    )
    .bind(owner)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    crate::event(&mut tx, owner, "task.deleted", &id.to_string()).await?;
    tx.commit().await?;
    Ok(())
}
