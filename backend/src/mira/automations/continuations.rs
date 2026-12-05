use super::{DateTime, Error, Row, Turn, Tx, Utc, Uuid, events, turns};

const CANDIDATES: &str = include_str!("continuations.sql");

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
        let task: Uuid = row.get("task_id");
        let edit: Uuid = row.get("id");
        let conversation: Option<Uuid> = row.get("conversation_id");
        if !super::try_controls(tx, &owner).await?
            || !events::lock_task(tx, &owner, task).await?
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
        if sqlx::query_scalar::<_, Uuid>(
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
        if busy
            || !turns::uncertain(tx, &owner, task).await?.is_empty()
            || !turns::queue_space(tx, &owner, false).await?
        {
            continue;
        }
        let number: i32 = current.get("task_number");
        let chat = conversation.unwrap_or_else(Uuid::now_v7);
        if conversation.is_none() {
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
        let action = current.get::<String, _>("action");
        let automatic = action == "task.auto_start_requested";
        let reason = match action.as_str() {
            "task.auto_start_requested" => "The operator enabled automatic start.",
            "task.resume_requested" => {
                "The operator moved the task from Blocked to In progress."
            }
            "task.progress_added" => "The operator added a progress note.",
            _ => "The operator edited the task while the previous run was finishing.",
        };
        let mut text = format!(
            "Continue task #{number}. {reason} Read the current task and progress. Reconcile existing results before continuing. Existing approvals still apply."
        );
        if let Some(note) = current.get::<Option<String>, _>("note") {
            text.push_str("\n\nLatest operator progress note:\n");
            text.push_str(&note);
        }
        let hash = turns::fingerprint(&(chat, edit, &text))?;
        let run = turns::enqueue(
            tx,
            &owner,
            &format!("human:{owner}"),
            Turn {
                chat,
                request: edit,
                hash: &hash,
                text: &text,
                files: &[],
                device: None,
                manual: true,
                task: Some(task),
                existing_message: None,
            },
        )
        .await?;
        sqlx::query("UPDATE mira_runs SET task_resumed=true,task_auto_started=$2,priority=0,created_at=clock_timestamp(),budget_seconds=$3 WHERE id=$1")
            .bind(run).bind(automatic).bind(current.get::<i32,_>("budget")).execute(&mut **tx).await?;
        if automatic {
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
