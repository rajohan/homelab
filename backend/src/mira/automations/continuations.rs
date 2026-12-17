use super::{DateTime, Error, Row, Turn, Tx, Utc, Uuid, turns};

const CANDIDATES: &str = include_str!("continuations.sql");

/// Continue interrupted operator work or deliver the result of a check the task started.
pub(in crate::mira) async fn request_continuation(
    tx: &mut Tx<'_>,
    run: Uuid,
) -> Result<(), Error> {
    // The assistant message identifies the terminal event. The run itself identifies
    // an automatic continuation. Both keys are stable across retries.
    sqlx::query("INSERT INTO mira_audit(id,owner,actor,action,target,created_at)
        SELECT r.assistant_message_id,r.owner,'mira:executor',
            CASE WHEN r.state='completed' THEN 'run.check_pending'
                 WHEN previous.id IS NULL THEN 'run.recovery_requested' ELSE 'run.recovery_exhausted' END,r.id::text,clock_timestamp()
        FROM mira_runs r
        JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner AND c.parent_run_id IS NULL
        LEFT JOIN mira_audit previous ON previous.id=r.id AND previous.owner=r.owner
            AND previous.action='run.recovery_queued' AND previous.actor='mira:scheduler'
        WHERE r.id=$1 AND r.manual AND r.automation_id IS NULL AND r.provider_turn IS NOT NULL
        AND NOT r.cancel_requested AND r.approval_revoked_at IS NULL
        -- A blocked review needs the operator's decision. It is distinct from
        -- an interrupted provider turn that can safely be recovered automatically.
        AND NOT EXISTS(SELECT FROM mira_flow_runs f WHERE f.parent_run_id=r.id AND f.owner=r.owner AND f.state='blocked')
        AND ((r.state='needs_attention' AND (previous.id IS NULL OR r.task_id IS NOT NULL))
             OR (r.state='completed' AND r.task_id IS NOT NULL AND (
                EXISTS (SELECT FROM mira_code_jobs j JOIN mira_tool_receipts t ON t.id=j.source_receipt_id AND t.run_id=r.id
                    WHERE j.owner=r.owner AND j.conversation_id=r.conversation_id AND j.task_id=r.task_id)
                OR (previous.id IS NULL AND (
                    EXISTS (SELECT FROM mira_tool_receipts t WHERE t.run_id=r.id AND
                        (t.proposal ? 'follow' OR (t.tool IN ('mira_service_restart_propose','mira_backup_propose','mira_mail_organize_propose') AND t.state='awaiting_approval')))
                    OR EXISTS (SELECT FROM mira_progress p WHERE p.task_id=r.task_id AND p.actor='system:jobs:'||r.id::text)
                )))))
        ON CONFLICT (id) DO NOTHING")
        .bind(run).execute(&mut **tx).await?;
    Ok(())
}

/// The scheduler's transaction owns the cursor. Re-read the triggering edit after acquiring
/// its owner, conversation and task locks. A full queue or a paused owner consumes no edit.
pub(super) async fn dispatch(
    tx: &mut Tx<'_>,
    now: DateTime<Utc>,
) -> Result<usize, Error> {
    let rows = sqlx::query(CANDIDATES)
        .bind(now)
        .bind(None::<Uuid>)
        .fetch_all(&mut **tx)
        .await?;
    let last = rows.last().map(|r| r.get::<Uuid, _>("id"));
    let mut queued = 0;
    for row in rows {
        let owner: String = row.get("owner");
        let task: Option<Uuid> = row.get("task_id");
        let edit: Uuid = row.get("id");
        let conversation: Option<Uuid> = row.get("conversation_id");
        if !super::try_controls(tx, &owner).await? {
            continue;
        }
        if let Some(task) = task
            && !crate::tasks::try_lock(tx, &owner, task).await?
        {
            continue;
        }
        let enabled=sqlx::query_scalar::<_,bool>("SELECT NOT EXISTS(SELECT 1 FROM mira_switches WHERE owner=$1 AND key='autonomy' AND NOT enabled)")
            .bind(&owner).fetch_one(&mut **tx).await?;
        if !enabled {
            continue;
        }
        if let Some(chat)=conversation &&
            sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_conversations WHERE id=$1 AND owner=$2 AND archived_at IS NULL AND deleted_at IS NULL FOR UPDATE SKIP LOCKED")
                .bind(chat).bind(&owner).fetch_optional(&mut **tx).await?.is_none() { continue }
        if let Some(task) = task && sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM mira_tasks WHERE id=$1 AND owner=$2 FOR UPDATE SKIP LOCKED",
        )
        .bind(task)
        .bind(&owner)
        .fetch_optional(&mut **tx)
        .await?
        .is_none()
        {
            continue;
        }
        let Some(current) = sqlx::query(CANDIDATES)
            .bind(now)
            .bind(edit)
            .fetch_optional(&mut **tx)
            .await?
        else {
            continue;
        };
        if current.get::<Option<Uuid>, _>("conversation_id") != conversation
            || current.get::<Option<Uuid>, _>("run_id")
                != row.get::<Option<Uuid>, _>("run_id")
        {
            continue;
        }
        let busy=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM mira_runs WHERE owner=$1 AND (task_id=$2 OR conversation_id=$3) AND state IN ('queued','running'))")
            .bind(&owner).bind(task).bind(conversation).fetch_one(&mut **tx).await?;
        if busy {
            continue;
        }
        let action = current.get::<String, _>("action");
        if action == "run.recovery_exhausted" {
            let task = current.get::<Uuid, _>("task_id");
            sqlx::query("UPDATE mira_tasks SET status='blocked',work_stopped_at=clock_timestamp(),version=version+1,updated_at=clock_timestamp() WHERE id=$1")
                .bind(task).execute(&mut **tx).await?;
            sqlx::query("INSERT INTO mira_progress(id,task_id,actor,content) VALUES($1,$2,'mira:scheduler','Mira lost contact again while confirming the result. The task is paused.')")
                .bind(edit).bind(task).execute(&mut **tx).await?;
            crate::event_as(
                tx,
                &owner,
                "mira:scheduler",
                "task.updated",
                &task.to_string(),
            )
            .await?;
            continue;
        }
        if !turns::queue_space(tx, &owner, false).await? {
            continue;
        }
        let chat = conversation.unwrap_or_else(Uuid::now_v7);
        if conversation.is_none() {
            let number: i32 = current.get("task_number");
            sqlx::query(
                "INSERT INTO mira_conversations(id,owner,title) VALUES($1,$2,$3)",
            )
            .bind(chat)
            .bind(&owner)
            .bind(format!("Task #{number}"))
            .execute(&mut **tx)
            .await?;
            sqlx::query("UPDATE mira_tasks SET conversation_id=$2,version=version+1,updated_at=clock_timestamp() WHERE id=$1")
                .bind(task).bind(chat).execute(&mut **tx).await?;
        }
        let automatic = action == "task.auto_start_requested";
        let original: Option<Uuid> = current.get("original_message");
        let (text, files) = if let Some(message) = original {
            if !matches!(turns::linked_task(tx,&owner,chat).await?, turns::LinkedTask::Ready(linked) if linked==task)
            {
                continue;
            }
            let (text,files):(String,sqlx::types::Json<Vec<Uuid>>)=sqlx::query_as(
                "SELECT content,attachment_ids FROM mira_messages WHERE id=$1 AND conversation_id=$2 AND role='user' AND state='completed' FOR SHARE")
                .bind(message).bind(chat).fetch_one(&mut **tx).await?;
            (text, files.0)
        } else {
            let number: i32 = current.get("task_number");
            let reason = match action.as_str() {
                "task.auto_start_requested" => "The operator enabled automatic start.",
                "task.resume_requested" => {
                    "The operator moved the task from Blocked to In progress."
                }
                "task.progress_added" => "The operator added a progress note.",
                "task.progress_edited" => {
                    "The operator corrected a progress note. Use the latest version."
                }
                "task.progress_deleted" => {
                    "The operator removed a progress note during the last turn. Disregard the removed comment."
                }
                _ => "The operator edited the task while the previous run was finishing.",
            };
            // The note may change again between enqueue and lease acquisition.
            // Read it from the task instead of copying stale text into chat.
            let text = format!(
                "Continue task #{number}. {reason} Read the current task and progress. Reconcile existing results before continuing. Existing approvals still apply."
            );
            (text, Vec::new())
        };
        let hash = turns::fingerprint(&(chat, edit, &text))?;
        let actor = if original.is_some() {
            "mira:scheduler".to_owned()
        } else {
            format!("human:{owner}")
        };
        let run = turns::enqueue(
            tx,
            &owner,
            &actor,
            Turn {
                chat,
                request: edit,
                hash: &hash,
                text: &text,
                files: &files,
                device: None,
                manual: true,
                task,
                existing_message: original.map(turns::ExistingMessage::Confirmed),
                to: turns::To::Mentions,
                ceiling: None,
            },
        )
        .await?;
        // A recovered turn answers the same message, so it keeps the limits of the turn it
        // continues, also those of an assignment whose answer started that turn.
        sqlx::query("UPDATE mira_runs SET task_resumed=true,task_auto_started=$2,priority=0,created_at=clock_timestamp(),
            settings=coalesce((SELECT settings FROM mira_runs WHERE id=$3),settings),
            ceiling_conversation_id=(SELECT ceiling_conversation_id FROM mira_runs WHERE id=$3) WHERE id=$1")
            .bind(run).bind(automatic || current.get::<bool,_>("inherit_auto"))
            .bind(original.and(current.get::<Option<Uuid>,_>("run_id"))).execute(&mut **tx).await?;
        if original.is_some() {
            crate::event_with_id(
                tx,
                &owner,
                "mira:scheduler",
                "run.recovery_queued",
                &run.to_string(),
                run,
            )
            .await?;
        }
        if automatic {
            let task = current.get::<Uuid, _>("task_id");
            crate::event_as(
                tx,
                &owner,
                "mira:scheduler",
                "task.auto_started",
                &task.to_string(),
            )
            .await?;
            sqlx::query("INSERT INTO mira_progress(id,task_id,actor,content) VALUES($1,$2,'mira:scheduler','Started work using the automatic start selected by the operator.')")
                .bind(Uuid::now_v7()).bind(task).execute(&mut **tx).await?;
        }
        queued += 1;
    }
    if let Some(id) = last {
        sqlx::query("INSERT INTO mira_task_continuation_cursor(id,after_id) VALUES(1,$1) ON CONFLICT(id) DO UPDATE SET after_id=EXCLUDED.after_id")
            .bind(id).execute(&mut **tx).await?;
    }
    Ok(queued)
}
