use super::{authority::RunPrincipal, *};

pub(crate) fn change(op: &str) -> bool {
    record_delete::action(op).is_some()
        || integration_records::mail::chat::handles(op)
        || integration_records::actions::handles(op)
        || matches!(
            op,
            "mira_reports_create"
                | "mira_improvement_submit"
                | "mira_workspace_show"
                | "mira_agents_delegate"
                | "mira_agents_pass"
                | "mira_code_workspace_snapshot"
                | "mira_file_create"
                | "tasks.create"
                | "tasks.update"
                | "tasks.addProgress"
                | "tasks.changeProgress"
                | "calendar.create"
                | "calendar.update"
                | "calendar.delete"
                | knowledge::CONTRIBUTE
                | "mira_memory_create"
                | "mira_memory_update"
                | "mira_memory_delete"
        )
}

/// Keep the tool call's authority, product change and Activity receipt together.
pub(crate) async fn write(
    pool: &PgPool,
    run: &RunPrincipal,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let mut reservations = crate::attachments::Reservations::new(pool);
    let result = write_reviewed(pool, run, op, input, &mut reservations).await;
    reservations.finish(result).await
}

async fn write_reviewed(
    pool: &PgPool,
    run: &RunPrincipal,
    op: &str,
    input: Value,
    reservations: &mut crate::attachments::Reservations<'_>,
) -> Result<Value, Error> {
    let receipt = super::RECEIPT
        .try_with(|id| *id)
        .map_err(|_| Error::forbidden("An active tool call is required."))?;
    let owner = run.owner();
    if !change(op) {
        return Err(Error::forbidden("Unknown product change."));
    }
    let decision = review::before(pool, run, op, &input).await?;
    let mail = if integration_records::mail::chat::handles(op) {
        Some(
            integration_records::mail::chat::Prepared::load(pool, run, op, &input)
                .await?,
        )
    } else {
        None
    };
    let imported = if let Some(mail) = &mail {
        mail.reserve(reservations, run).await?
    } else {
        None
    };
    let prepared = if op == "mira_code_workspace_snapshot" {
        let (body, paths, commit) =
            super::runtime::workspace::capture(run, &input).await?;
        super::flows::verify_snapshot(pool, run, &body, &commit).await?;
        Some((body, json!({"paths":paths,"commit":commit})))
    } else {
        None
    };
    let pending = if let Some((body, _)) = &prepared {
        Some(
            reservations
                .prepare(
                    owner,
                    crate::attachments::FileIdentity::Generated(run.id()),
                    "edits.json".to_owned(),
                    body,
                )
                .await?,
        )
    } else if op == "mira_file_create" {
        Some(files::prepare_generated(reservations, run, &input).await?)
    } else {
        None
    };
    let handoff = if op == "mira_agents_delegate" {
        Some(agents::prepare(pool, run, &input).await?)
    } else {
        None
    };
    let mut tx = pool.begin().await?;
    automations::controls(&mut tx, owner).await?;
    proposals::lock_owner(&mut tx, owner).await?;
    if let Some(decision) = &decision {
        decision.lock(&mut tx, run).await?;
    }
    sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_conversations WHERE owner=$1 AND id=$2 AND deleted_at IS NULL AND archived_at IS NULL FOR UPDATE")
        .bind(owner).bind(run.chat()).fetch_optional(&mut *tx).await?
        .ok_or_else(||Error::conflict("The conversation is no longer active."))?;
    if !super::executor::leases::dispatch_allowed(&mut tx, run.id()).await?
        || ((op == knowledge::CONTRIBUTE
            || op.starts_with("mira_memory_")
            || run.reviewing_knowledge())
            && !run.recheck(&mut tx).await?.allows(op))
    {
        return Err(Error::conflict(
            "This run no longer has permission to change the record.",
        ));
    }
    let source = sqlx::query_as::<_,(Option<String>,Option<Uuid>)>("SELECT r.automation_kind,r.task_id FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id
        JOIN mira_tool_receipts t ON t.run_id=r.id AND t.id=$4 AND t.state='running' AND t.tool=$5
        WHERE r.id=$1 AND r.lease_token=$2 AND r.owner=$3 AND r.conversation_id=$7 AND ((r.manual AND r.automation_id IS NULL) OR
           ($5='mira_improvement_submit' AND r.automation_kind='improvement' AND r.task_id IS NULL AND EXISTS(SELECT FROM mira_automations a WHERE a.id=r.automation_id AND a.owner=r.owner AND a.kind='improvement' AND a.deleted_at IS NULL)) OR
           (r.automation_kind='memory' AND r.task_id IS NULL AND ($6 OR $5='mira_reports_create')
                AND EXISTS(SELECT FROM mira_automations a WHERE a.id=r.automation_id AND a.owner=r.owner AND a.kind='memory'
                    AND a.deleted_at IS NULL AND a.settings->>'useMemory' IS DISTINCT FROM 'false')
                AND r.settings->>'useMemory' IS DISTINCT FROM 'false' AND c.settings->>'useMemory' IS DISTINCT FROM 'false') OR
           ($5='mira_reports_create' AND r.automation_id IS NOT NULL AND ((r.task_id IS NULL AND r.automation_kind IN ('brief','summary','custom','improvement')) OR EXISTS(
                SELECT 1 FROM mira_event_deliveries d JOIN mira_events e ON e.id=d.event_id AND e.owner=r.owner
                WHERE d.run_id=r.id AND d.automation_id=r.automation_id AND e.task_id=r.task_id AND e.kind IN ('task_changed','task_due')))))
        AND r.state='running'
        AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp()
        AND NOT EXISTS(SELECT FROM mira_tasks task WHERE task.id=r.task_id AND task.owner=r.owner AND (task.deleted_at IS NOT NULL OR task.work_stopped_at>=r.created_at))
        AND NOT EXISTS(SELECT FROM mira_tool_receipts other WHERE other.run_id=r.id AND other.state='unknown')
        AND (NOT r.task_resumed OR NOT EXISTS(SELECT FROM mira_switches s WHERE s.owner=r.owner AND s.key='autonomy' AND NOT s.enabled))
        AND (NOT $6 OR $5='mira_knowledge_contribute' OR
            (r.settings->>'useMemory' IS DISTINCT FROM 'false' AND c.settings->>'useMemory' IS DISTINCT FROM 'false'))
        FOR UPDATE OF r,t")
        .bind(run.id()).bind(run.lease()).bind(owner).bind(receipt).bind(op.replace('.',"_"))
        .bind(op.starts_with("mira_memory_") || op==knowledge::CONTRIBUTE).bind(run.chat()).fetch_optional(&mut *tx).await?;
    let Some((kind, task)) = source else {
        return Err(Error::conflict(
            "This run no longer has permission to change the record.",
        ));
    };
    if op == "tasks.addProgress"
        && let Some(task) = task
        && input["taskId"]
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok())
            == Some(task)
        && input["work"].is_null()
    {
        return Err(Error::bad(
            "For your active task, include work with its current version and status: in_progress, blocked, or done.",
        ));
    }
    let result = if let Some(delete) = record_delete::action(op) {
        if decision.is_none() {
            return Err(Error::forbidden("Deletion requires a reviewed request."));
        }
        delete.apply(&mut tx, run, op, input.clone()).await?
    } else if let Some(mail) = mail.as_ref() {
        mail.apply(&mut tx, run, imported).await?
    } else if let Some(pending) = pending {
        let delivered = files::deliver(&mut tx, run, pending).await?;
        if let Some((_, mut detail)) = prepared {
            detail["editsId"] = delivered["file"]["id"].clone();
            detail
        } else {
            delivered
        }
    } else if integration_records::actions::handles(op) {
        integration_records::actions::apply(&mut tx, run, receipt, task, op, &input)
            .await?
    } else if op == knowledge::CONTRIBUTE {
        knowledge::contribute(&mut tx, owner, input.clone(), Some(run.id())).await?
    } else if op == "mira_improvement_submit" {
        improvements::automatic::submit(&mut tx, run, input.clone()).await?
    } else if let Some(handoff) = handoff {
        agents::delegate(&mut tx, run, handoff).await?
    } else if op == "mira_agents_pass" {
        agents::pass(&mut tx, run, input.clone()).await?
    } else if op == "mira_workspace_show" {
        conversations::show(&mut tx, run, receipt, input.clone()).await?
    } else if op == "mira_reports_create" {
        let report = report_input(kind.as_deref(), input.clone())?;
        if kind.is_some()
            && let Some(task) = task
            && !super::executor::task::trigger_current(&mut tx, owner, task, run.id())
                .await?
        {
            return Err(Error::conflict(
                "The task changed before the report was saved.",
            ));
        }
        reports::create_in(&mut tx, owner, report, Some(run.id())).await?
    } else {
        let result = apply(&mut tx, owner, op, input.clone()).await?;
        if matches!(op, "mira_memory_create" | "mira_memory_update") {
            // Records which run saved the memory, so the operator can trace it.
            sqlx::query(
                "UPDATE mira_memory SET source_run=$2,editor='agent' WHERE id=($1->>'id')::uuid",
            )
            .bind(&result)
            .bind(run.id())
            .execute(&mut *tx)
            .await?;
        }
        result
    };
    let activity = run.manual_activity().then(|| {
        super::activity::evidence::summarize(&op.replace('.', "_"), &input, &result)
    });
    let snapshot = (op == "mira_code_workspace_snapshot").then_some(&result);
    let saved=sqlx::query("UPDATE mira_tool_receipts t SET state='succeeded',command_record=$2,file_change=$3,finished_at=clock_timestamp()
        FROM mira_runs r WHERE t.id=$1 AND r.id=t.run_id AND r.lease_expires_at>clock_timestamp()")
        .bind(receipt).bind(activity).bind(snapshot).execute(&mut *tx).await?;
    if saved.rows_affected() != 1 {
        return Err(Error::conflict(
            "The tool lease expired before the change was saved.",
        ));
    }
    tx.commit().await?;
    if op == "mira_agents_delegate"
        && let Some(flow) = result.get("flow").and_then(Value::as_str)
    {
        super::flows::notify(
            Uuid::parse_str(flow)
                .map_err(|_| Error::conflict("Invalid assignment identifier."))?,
        )?;
    }
    Ok(result)
}

fn report_input(automation: Option<&str>, mut input: Value) -> Result<Value, Error> {
    match automation {
        Some("memory") => {
            if !input["taskId"].is_null() {
                return Err(Error::bad("Omit taskId when reporting memory changes."));
            }
            // Existing schedules ask for a summary. Keep it out of scheduled summaries.
            match input["kind"].as_str() {
                Some("other" | "summary") => input["kind"] = json!("other"),
                _ => return Err(Error::bad("Use kind=other for a memory report.")),
            }
        }
        Some(kind @ ("brief" | "summary"))
            if input["kind"] != kind || !input["taskId"].is_null() =>
        {
            return Err(Error::bad("Save this automation's own scheduled report."));
        }
        _ => {}
    }
    Ok(input)
}

async fn apply(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "tasks.create"
        | "tasks.update"
        | "tasks.addProgress"
        | "tasks.changeProgress" => {
            if input.get("autoStart").is_some() {
                return Err(Error::bad(
                    "Automatic task start can only be changed in the dashboard.",
                ));
            }
            if input.get("fallbackModels").is_some() {
                return Err(Error::bad(
                    "The fallback model can only be changed in the dashboard.",
                ));
            }
            crate::tasks::write_in(tx, owner, op, input).await
        }
        "calendar.create" | "calendar.update" | "calendar.delete" => {
            crate::calendar::write_in(tx, owner, op, input, true).await
        }
        "mira_memory_create" | "mira_memory_update" | "mira_memory_delete" => {
            memory::write_in(tx, owner, op, input).await
        }
        _ => Err(Error::forbidden("This change is unavailable.")),
    }
}
