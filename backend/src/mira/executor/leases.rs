use super::{fallback, notifications};
use crate::{Error, calendar::automatic::Work};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Row, Transaction};
use std::time::Duration;
use uuid::Uuid;

#[derive(Clone)]
pub(in crate::mira) struct Claim {
    pub id: Uuid,
    pub token: Uuid,
    pub owner: String,
    pub chat: Uuid,
    pub task: Option<Uuid>,
    pub assistant: Uuid,
    pub prompt: String,
    pub context: Option<crate::mira::flows::Context>,
    pub files: Vec<Uuid>,
    pub images: bool,
    pub model: String,
    /// Account selected along with the model for this attempt.
    pub provider: String,
    pub settings: Value,
    /// The share of the model's context window, in percent, the conversation may fill
    /// before it is compacted, when its settings chose one. Without one, a rebuilt thread
    /// restores a fifth of the window and the provider compacts its own thread at its own
    /// threshold.
    pub context_limit: Option<u8>,
    /// The specialist agent the conversation runs as, when it has one.
    pub persona: Option<crate::mira::agents::Persona>,
    /// Another run delegated this one's request and waits for its answer.
    pub delegated: bool,
    /// The agent that wrote the request, when another agent's turn passed it here.
    pub sender: Option<String>,
    /// What the run is told about the channel its conversation is a thread of.
    pub channel: Option<String>,
    pub title: String,
    pub kind: String,
    /// Set only on the fresh, isolated second invocation of daily upkeep.
    pub knowledge_review: bool,
    /// A private partner call borrows the lease and checkout, never the public turn.
    pub peer: Option<std::sync::Arc<super::collaboration::Peer>>,
    /// Evidence for a new lead after a provider interruption in the same lease.
    pub handoff: Option<String>,
    pub(super) maintenance: bool,
    /// The models the work falls back to when its model cannot run it.
    pub(super) fallback: fallback::Fallback,
}
pub(in crate::mira) enum Outcome {
    NeedsAttention(String),
    Completed,
    TimedOut,
    Stopped,
    Unknown,
    Failed,
    /// No model could run the work. The text says which were tried and why.
    Unavailable(String),
}

/// The final answer an automation gives when its instructions call for staying quiet and
/// there is nothing to report. A run needs a final answer to complete, so quiet is said, not
/// inferred from an empty reply.
pub(in crate::mira) const QUIET: &str = "Nothing to report.";
/// Settles the actions a finished run left open. A read that did not complete failed. So
/// did a Main workspace that did not open: the workspace belongs to the run and closes with
/// it, so stopping the run there leaves nothing to review. Any other action's outcome is
/// unknown. Returns whether one is.
async fn settle_receipts(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
) -> Result<bool, Error> {
    sqlx::query("UPDATE mira_tool_receipts SET state=CASE WHEN read_only OR tool=$2 THEN 'failed' ELSE 'unknown' END,
      message=CASE WHEN read_only THEN 'The read did not complete.' WHEN tool=$2 THEN 'The workspace did not open. It closed with the run.' ELSE 'Mira could not confirm the outcome of this action.' END,finished_at=clock_timestamp() WHERE run_id=$1 AND state='running'").bind(id).bind("mira_code_workspace_open").execute(&mut **tx).await?;
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM mira_tool_receipts WHERE run_id=$1 AND state='unknown')").bind(id).fetch_one(&mut **tx).await?)
}
/// Return a claimed run whose turn never started to the queue. The caller holds the owner's
/// controls lock and the run's row. A pause or removal that committed while the run was
/// claimed saw it running and left it alone, so a run that may no longer be dispatched is
/// interrupted here, as a running one is when it finishes under the same conditions.
/// Most such runs would otherwise never be claimed from the queue.
async fn requeue(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    owner: &str,
    assistant: Uuid,
) -> Result<(), Error> {
    sqlx::query("UPDATE mira_runs SET state='queued',worker_id=NULL,lease_token=NULL,lease_expires_at=NULL,started_at=NULL WHERE id=$1")
        .bind(id).execute(&mut **tx).await?;
    let queued = dispatch_allowed(tx, id).await?;
    if !queued {
        sqlx::query("UPDATE mira_runs SET state='interrupted',cancel_requested=cancel_requested OR manual,message='This run was paused or stopped before execution.',finished_at=clock_timestamp() WHERE id=$1")
            .bind(id).execute(&mut **tx).await?;
    }
    sqlx::query("UPDATE mira_messages SET state=$2 WHERE id=$1")
        .bind(assistant)
        .bind(if queued { "queued" } else { "interrupted" })
        .execute(&mut **tx)
        .await?;
    // Clients read the run again when the event stream advances past `run.started`.
    crate::event_as(
        tx,
        owner,
        "mira:executor",
        if queued {
            "run.queued"
        } else {
            "run.interrupted"
        },
        &id.to_string(),
    )
    .await
}
/// Settle runs whose lease expired. `started_at` is written as the last step before the turn
/// starts, so an expired run without it never reached the provider and goes back to the
/// queue. Any other expired run has an unknown outcome and needs attention.
pub(super) async fn reconcile(pool: &PgPool) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    // Runs that started come first: the controls locks taken for the others are then held
    // only for statements that do not wait on another lock.
    let expired=sqlx::query("SELECT id,owner,assistant_message_id,conversation_id,started_at IS NULL AS unstarted FROM mira_runs WHERE state='running' AND lease_expires_at<=clock_timestamp() ORDER BY started_at IS NULL,id LIMIT 100 FOR UPDATE SKIP LOCKED").fetch_all(&mut *tx).await?;
    for r in expired {
        let id: Uuid = r.get("id");
        let owner: String = r.get("owner");
        if r.get("unstarted") {
            // A control change in progress defers the run to the next pass.
            if crate::mira::automations::try_controls(&mut tx, &owner).await? {
                requeue(&mut tx, id, &owner, r.get("assistant_message_id")).await?;
            }
            continue;
        }
        sqlx::query("UPDATE mira_runs SET state='needs_attention',lease_expires_at=NULL,finished_at=clock_timestamp(),message='Mira disconnected before the run finished.' WHERE id=$1")
            .bind(id).execute(&mut *tx).await?;
        crate::browser::grants::hand_back(&mut tx, &owner, id).await?;
        settle_receipts(&mut tx, id).await?;
        crate::mira::automations::request_continuation(&mut tx, id).await?;
        sqlx::query("UPDATE mira_messages SET state='failed' WHERE id=$1")
            .bind(r.get::<Uuid, _>("assistant_message_id"))
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE mira_conversations SET provider_context_ready=false WHERE id=$1 AND owner=$2")
            .bind(r.get::<Uuid,_>("conversation_id")).bind(&owner).execute(&mut *tx).await?;
        Work::Automation(id).finish(&mut tx).await?;
        notifications::notify(&mut tx, id).await?;
        crate::event_as(
            &mut tx,
            &owner,
            "mira:executor",
            "run.needs_attention",
            &id.to_string(),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// A delegated assignment is claimed only in the lane of its depth: `delegated` admits
/// eight, `delegated:2` and `delegated:3` four each, beside the other lanes. A run that
/// waits for its assignments holds its own slot meanwhile, so an assignment that needed a
/// slot in the same lane could never start once the lane was full of runs waiting this way.
///
/// Select only the modality that this dispatcher can execute. Freeze settings and fence writes
/// inside the same transaction. In particular, a disabled automation does not acquire a lease.
/// A run starts only while the account that runs its model is connected; a model an
/// account kept from its last check waits with it. Work whose model cannot run starts on
/// the first of its fallback models that can: the automation's or the task's own, else
/// the conversation's, else those of the agent it runs as, else those chosen in Mira's
/// settings.
pub(super) async fn claim(
    pool: &PgPool,
    worker: Uuid,
    lane: &str,
) -> Result<Option<Claim>, Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('homelab:mira:claim',0))")
        .execute(&mut *tx)
        .await?;
    let r=sqlx::query(concat!("SELECT r.id,r.owner,r.conversation_id,r.task_id,r.manual,r.assistant_message_id,r.maintenance_version IS NOT NULL AS planned,a.delivery,COALESCE(a.title,e.title,c.title) AS title,COALESCE(a.kind,CASE WHEN e.id IS NOT NULL THEN 'reminder' WHEN r.task_id IS NOT NULL THEN 'task' ELSE 'chat' END) AS kind,
      ",assignment_prompt!()," AS content,m.attachment_ids,m.work_context,f.fallbacks,
      coalesce(c.parent_run_id,r.id) AS origin,
      (r.automation_id IS NOT NULL AND c.parent_run_id IS NULL AND
          (a.flow IS DISTINCT FROM m.work_context->'investigation'
           OR NOT ", crate::mira::automations::current_flow!(), ")) AS flow_changed,
      (r.settings->>'useMemory' IS DISTINCT FROM 'false' AND c.settings->>'useMemory' IS DISTINCT FROM 'false' AND a.settings->>'useMemory' IS DISTINCT FROM 'false') AS memory_enabled,
      ", resolved_model!("COALESCE(r.settings->>'model',s.model)"), " AS model,r.settings,c.parent_run_id IS NOT NULL AS delegated,m.sender,
      CASE WHEN s.model=", resolved_model!("s.chosen_model"), " THEN s.chosen_effort END AS default_effort FROM mira_runs r
      LEFT JOIN mira_calendar_events e ON e.mira_reminder_run_id=r.id AND e.owner=r.owner
      JOIN mira_messages m ON m.id=r.user_message_id AND m.conversation_id=r.conversation_id AND m.role='user'
      JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner AND c.archived_at IS NULL AND c.deleted_at IS NULL
      JOIN mira_runtime_status s ON s.id=1 AND s.worker_id=$1 AND s.ready AND ", recent_db_time!("s.heartbeat_at", "30 seconds"), "
      ", run_model_sources!(), "
      WHERE r.state='queued' AND NOT r.cancel_requested
      AND NOT EXISTS(SELECT FROM mira_chatgpt_login l WHERE l.invalidated_at>=s.heartbeat_at
        OR (l.action<>'login' AND l.state IN ('requested','starting')))
      AND ((a.id IS NOT NULL AND (r.task_id IS NULL OR (NOT r.manual AND a.schedule->>'event' IN ('task_changed','task_due'))))
        OR (r.automation_id IS NULL AND ((e.id IS NOT NULL AND NOT r.manual AND r.task_id IS NULL) OR (r.manual AND e.id IS NULL))))
      AND (SELECT count(*) FROM mira_runs WHERE state='running' AND lane=$2)<CASE WHEN $2='delegated' THEN 8 ELSE 4 END
      AND CASE c.depth WHEN 0 THEN $2 IN ('foreground','general') WHEN 1 THEN $2='delegated' ELSE $2='delegated:'||c.depth END
      AND ($2<>'foreground' OR (r.manual AND NOT r.task_resumed)) AND ($2<>'general' OR NOT r.manual OR r.task_resumed OR (SELECT count(*) FROM mira_runs WHERE state='running' AND manual AND NOT task_resumed AND lane='general')<2)
      AND NOT EXISTS(SELECT 1 FROM release_deployments WHERE finished_at IS NULL)
      AND NOT EXISTS(SELECT 1 FROM operation_snapshots WHERE key='maintenance.proxmox.active')
      AND (c.parent_run_id IS NULL OR EXISTS(SELECT 1 FROM mira_runs p JOIN mira_conversations pc ON pc.id=p.conversation_id AND pc.owner=p.owner
        WHERE p.id=c.parent_run_id AND p.owner=r.owner AND NOT p.cancel_requested AND p.approval_revoked_at IS NULL AND pc.deleted_at IS NULL AND pc.archived_at IS NULL
        AND (p.state='running' OR (pc.depth=0 AND p.state IN ('completed','failed','needs_attention')))))
      AND ", connected_model!("COALESCE(r.settings->>'model',s.model)", "f.fallbacks"), "
      AND ((r.manual AND NOT r.task_resumed) OR ((a.id IS NULL OR EXISTS(SELECT 1 FROM mira_switches x WHERE x.owner=r.owner AND x.key='automation:'||a.id::text AND x.enabled))
      AND NOT EXISTS(SELECT 1 FROM mira_switches x WHERE x.owner=r.owner AND x.key='autonomy' AND NOT x.enabled)))
      AND (a.schedule->>'event' IS DISTINCT FROM 'agentmail' OR EXISTS(SELECT 1 FROM mira_switches x WHERE x.owner=r.owner AND x.key='integration:agentmail' AND x.enabled))
      ORDER BY r.priority DESC,r.id LIMIT 1 FOR UPDATE OF r SKIP LOCKED"))
      .bind(worker).bind(lane).fetch_optional(&mut *tx).await?;
    let Some(r) = r else { return Ok(None) };
    let owner: String = r.get("owner");
    if !crate::mira::automations::try_controls(&mut tx, &owner).await? {
        return Ok(None);
    }
    // A concurrent pause, edit or access revocation may have committed before the controls lock.
    let id: Uuid = r.get("id");
    let task: Option<Uuid> = r.get("task_id");
    let kind: String = r.get("kind");
    let mut interrupted = None;
    let prompt = r.get::<Option<String>, _>("content");
    if r.get::<bool, _>("flow_changed") {
        interrupted = Some("The automation flow changed before this run started.");
    }
    if prompt.is_none() {
        interrupted = Some("The scheduled assignment is no longer active.");
    }
    if r.get::<bool, _>("delegated") && !dispatch_allowed(&mut tx, id).await? {
        interrupted = Some("The run that delegated this assignment stopped.");
    }
    // Read before the claim is committed: a failure after it would leave a claimed run that
    // recovery returns to the queue, only to fail the same way again.
    let context = r
        .get::<Option<Value>, _>("work_context")
        .map(serde_json::from_value)
        .transpose()
        .unwrap_or_else(|_| {
            interrupted = Some("The context for this work could not be read.");
            None
        });
    let files: Vec<Uuid> = serde_json::from_value(r.get("attachment_ids"))
        .unwrap_or_else(|_| {
            interrupted = Some("The attachments of this run could not be read.");
            Vec::new()
        });
    if kind == "memory" && !r.get::<bool, _>("memory_enabled") {
        interrupted = Some("Saved memory is disabled for this automation.");
    }
    // A conversation review was queued with the conversation's messages. The operator
    // may have deleted that conversation or turned its memory or history off since.
    if kind == "memory"
        && sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM mira_event_deliveries d
                 JOIN mira_events e ON e.id=d.event_id AND e.owner=$2 AND e.kind='chat_idle'
                 WHERE d.run_id=$1 AND NOT EXISTS(SELECT 1 FROM mira_conversations c
                     WHERE c.owner=e.owner AND c.id=(e.reference::jsonb->>'conversationId')::uuid
                     AND c.deleted_at IS NULL
                     AND c.settings->>'useMemory' IS DISTINCT FROM 'false'
                     AND c.settings->>'useHistory' IS DISTINCT FROM 'false'))",
        )
        .bind(r.get::<Uuid, _>("origin"))
        .bind(&owner)
        .fetch_one(&mut *tx)
        .await?
    {
        // The copied messages go as well, so nothing of the conversation stays behind.
        sqlx::query(
            "UPDATE mira_messages m SET content='The reviewed conversation is no longer available.'
             FROM mira_runs r WHERE r.id=$1 AND m.id=r.user_message_id",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        interrupted = Some("The reviewed conversation is no longer available for memory.");
    }
    if kind == "reminder" {
        let fresh = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM mira_calendar_events WHERE mira_reminder_run_id=$1 AND owner=$2 AND mira_reminder_until>clock_timestamp() FOR SHARE"
        ).bind(id).bind(&owner).fetch_optional(&mut *tx).await?;
        if fresh.is_none() {
            interrupted = Some("The calendar reminder expired before execution.");
        }
    }
    if let Some(task) = task {
        if !crate::tasks::try_lock(&mut tx, &owner, task).await? {
            return Ok(None);
        }
        if r.get::<bool, _>("manual") {
            if !super::task::start(&mut tx, &owner, task, id).await? {
                interrupted = Some("Task work was paused or stopped before execution.");
            }
        } else if !super::task::trigger_current(&mut tx, &owner, task, id).await? {
            interrupted = Some("The task trigger changed or expired before execution.");
        }
    }
    if let Some(message) = interrupted {
        sqlx::query("UPDATE mira_runs SET state='interrupted',cancel_requested=$3,message=$2,finished_at=clock_timestamp() WHERE id=$1")
            .bind(id).bind(message).bind(r.get::<bool,_>("manual")).execute(&mut *tx).await?;
        sqlx::query("UPDATE mira_messages SET state='interrupted' WHERE id=$1")
            .bind(r.get::<Uuid, _>("assistant_message_id"))
            .execute(&mut *tx)
            .await?;
        crate::event_as(
            &mut tx,
            &owner,
            "mira:executor",
            "run.interrupted",
            &id.to_string(),
        )
        .await?;
        tx.commit().await?;
        return Ok(None);
    }
    if !dispatch_allowed(&mut tx, id).await? {
        return Ok(None);
    }
    let token = Uuid::now_v7();
    // The work's own model, or the default model. A run that falls back keeps it, so it
    // tries that model first again if it returns to the queue.
    let primary: Option<String> = r.get("model");
    // Only the changes policy compares observations. Avoid reading inventories
    // under the claim lock for conversations, silent checks and every-report delivery.
    let evidence = if !r.get::<bool, _>("delegated")
        && r.get::<Option<&str>, _>("delivery") == Some("changes")
    {
        Some(notifications::fingerprint(&mut tx, &owner, id).await?)
    } else {
        None
    };
    let mut settings: Value = r.get("settings");
    // Work that chose neither a model nor a thinking level runs on the operator's
    // default model with the thinking level chosen for it.
    let inherited = (settings["model"].is_null() && settings["effort"].is_null())
        .then(|| r.get::<Option<String>, _>("default_effort"))
        .flatten();
    if let Some(effort) = &inherited {
        settings["effort"] = json!(effort);
    }
    let fallbacks: Vec<String> =
        serde_json::from_value(r.get("fallbacks")).unwrap_or_default();
    // The account may have dropped the model since the run was selected.
    let Some(choice) =
        fallback::choose(&mut tx, id, primary.as_deref(), &fallbacks, &settings).await?
    else {
        return Ok(None);
    };
    let mut persona = crate::mira::agents::persona(&mut tx, &owner, &settings).await?;
    // A profile removed before dispatch leaves this turn to Mira or a helper.
    // Keep the conversation's delegation limits and earlier turns untouched.
    if persona.is_none()
        && let Some(fields) = settings.as_object_mut()
    {
        fields.remove("agent");
    }
    // Keep the primary model and inherited thinking level for a return to the queue.
    // A fallback changes only the effective settings of the current attempt.
    let mut requested = settings.clone();
    if let Some(primary) = primary {
        requested["model"] = Value::String(primary);
    }
    settings["effort"] = json!(choice.effort);
    settings["serviceTier"] = json!(choice.tier);
    let model = choice.model;
    crate::mira::agents::ceiling(&mut tx, &owner, r.get("conversation_id"), &mut persona)
        .await?;
    let channel =
        crate::mira::channels::brief(&mut tx, &owner, r.get("conversation_id")).await?;
    let effective = choice.fallback.effective(
        &model,
        &choice.provider,
        settings["effort"].as_str(),
        settings["serviceTier"].as_str(),
    );
    sqlx::query("UPDATE mira_runs SET state='running',message=NULL,worker_id=$2,lease_token=$3,lease_expires_at=clock_timestamp()+interval '30 seconds',lane=$4,started_at=NULL,observation_hash=$5,settings=$6,effective_settings=$7 WHERE id=$1")
      .bind(id).bind(worker).bind(token).bind(lane).bind(evidence).bind(requested).bind(effective).execute(&mut *tx).await?;
    let assistant: Uuid = r.get("assistant_message_id");
    sqlx::query("UPDATE mira_messages SET state='streaming' WHERE id=$1")
        .bind(assistant)
        .execute(&mut *tx)
        .await?;
    crate::event_as(
        &mut tx,
        &owner,
        &format!("mira:{id}"),
        "run.started",
        &id.to_string(),
    )
    .await?;
    tx.commit().await?;
    Ok(Some(Claim {
        id,
        token,
        owner,
        model,
        assistant,
        chat: r.get("conversation_id"),
        task,
        title: r.get("title"),
        maintenance: r.get("planned"),
        kind,
        knowledge_review: false,
        peer: None,
        handoff: None,
        prompt: prompt.unwrap_or_default(),
        context,
        files,
        images: choice.images,
        provider: choice.provider,
        context_limit: crate::mira::settings::context_limit(&settings),
        settings,
        persona,
        delegated: r.get("delegated"),
        sender: r.get("sender"),
        channel,
        fallback: choice.fallback,
    }))
}
pub(in crate::mira) async fn dispatch_allowed(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar(concat!(
        delegation_chain!(),
        include_str!("dispatch_allowed.sql")
    ))
    .bind(id)
    .fetch_one(&mut **tx)
    .await?)
}
impl Claim {
    pub(in crate::mira) fn needs_title(&self) -> bool {
        self.kind == "chat"
            && !self.delegated
            && self.sender.is_none()
            && self.title == "New conversation"
    }

    /// Return a run whose turn never started to the queue at once, instead of waiting for
    /// its lease to expire. Nothing reached the provider, so there is no outcome to record.
    /// A cancelled or already lost run is left to `finish`. If this fails, `reconcile` does
    /// the same once the lease has expired.
    pub(super) async fn release(&self, pool: &PgPool) -> Result<bool, Error> {
        let mut tx = pool.begin().await?;
        crate::mira::automations::controls(&mut tx, &self.owner).await?;
        let held=sqlx::query("SELECT 1 FROM mira_runs WHERE id=$1 AND lease_token=$2 AND state='running' AND NOT cancel_requested FOR UPDATE")
            .bind(self.id).bind(self.token).fetch_optional(&mut *tx).await?.is_some();
        if held {
            requeue(&mut tx, self.id, &self.owner, self.assistant).await?;
        }
        tx.commit().await?;
        Ok(held)
    }
    /// Start the clock on confirmation. Scheduled assignments share the lead's
    /// deadline, including time spent in the queue and waiting for this lock.
    pub(super) async fn begin(
        &self,
        pool: &PgPool,
        budget: &mut Option<Duration>,
    ) -> Result<bool, Error> {
        let remaining = sqlx::query_scalar::<_, Option<i64>>(
            "UPDATE mira_runs r SET started_at=clock_timestamp(),
                lease_expires_at=clock_timestamp()+interval '30 seconds'
             FROM mira_conversations c LEFT JOIN mira_runs p ON p.id=c.parent_run_id AND p.owner=c.owner
             WHERE r.id=$1 AND r.lease_token=$2 AND r.state='running' AND NOT r.cancel_requested
                AND r.lease_expires_at>clock_timestamp() AND c.id=r.conversation_id AND c.owner=r.owner
             RETURNING CASE WHEN r.automation_id IS NOT NULL AND c.parent_run_id IS NOT NULL THEN
                greatest(0, floor(extract(epoch FROM
                    p.started_at+make_interval(secs=>p.budget_seconds)-r.started_at)*1000))::bigint
                ELSE nullif(r.budget_seconds,0)::bigint*1000 END",
        )
        .bind(self.id)
        .bind(self.token)
        .fetch_optional(pool)
        .await?;
        let Some(ms) = remaining else {
            return Ok(false);
        };
        *budget = ms.map(|ms| Duration::from_millis(ms.clamp(0, 3_600_000) as u64));
        Ok(true)
    }
    /// Start the saved window once, after lease confirmation and before the
    /// first provider attempt. Fallback uses the same run and time budget.
    pub(super) async fn start_maintenance(
        &self,
        pool: &PgPool,
    ) -> Result<Option<Outcome>, Error> {
        use crate::calendar::maintenance::Scope;
        use sqlx::types::Json;
        let mut tx = pool.begin().await?;
        crate::mira::automations::controls(&mut tx, &self.owner).await?;
        if !dispatch_allowed(&mut tx, self.id).await? {
            return Ok(Some(Outcome::Stopped));
        }
        let saved=sqlx::query_as::<_,(String,Json<Scope>,i32)>(
            "SELECT a.title,a.maintenance,r.budget_seconds FROM mira_runs r
             JOIN mira_automations a ON a.id=r.automation_id AND a.owner=r.owner
                AND a.kind=r.automation_kind AND a.version=r.maintenance_version
             WHERE r.id=$1 AND r.owner=$2 AND r.lease_token=$3 AND r.state='running'
               AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp()
               AND r.started_at+make_interval(secs=>r.budget_seconds)>clock_timestamp()
               AND r.task_id IS NULL AND a.deleted_at IS NULL AND a.maintenance IS NOT NULL
               AND a.kind='custom' AND a.schedule->>'kind'<>'event' FOR UPDATE OF r"
        ).bind(self.id).bind(&self.owner).bind(self.token).fetch_optional(&mut *tx).await?;
        let Some((title, Json(mut scope), seconds)) = saved else {
            return Ok(Some(Outcome::NeedsAttention(
                "The maintenance plan changed or expired before work started.".into(),
            )));
        };
        scope.validate()?;
        if let Err(error) = scope.check_inventory(&mut tx).await {
            if error.0 == axum::http::StatusCode::PRECONDITION_FAILED {
                return Ok(Some(Outcome::NeedsAttention(error.1)));
            }
            return Err(error);
        }
        Work::scheduled(&mut tx, self.id, &self.owner, title, scope, seconds).await?;
        tx.commit().await?;
        Ok(None)
    }

    pub(in crate::mira) async fn renew(&self, pool: &PgPool) -> Result<bool, Error> {
        Ok(sqlx::query_scalar::<_,bool>("UPDATE mira_runs SET lease_expires_at=clock_timestamp()+interval '30 seconds' WHERE id=$1 AND lease_token=$2 AND state='running' AND lease_expires_at>clock_timestamp() RETURNING NOT cancel_requested")
            .bind(self.id).bind(self.token).fetch_optional(pool).await?.unwrap_or(false))
    }
    pub(in crate::mira) async fn started(
        &self,
        pool: &PgPool,
        turn: &str,
    ) -> Result<(), Error> {
        if self.peer.is_some() {
            return crate::mira::authority::RunPrincipal::check_lease(
                pool, self.id, self.token,
            )
            .await;
        }
        let changed=sqlx::query("UPDATE mira_runs SET provider_turn=$3 WHERE id=$1 AND lease_token=$2 AND state='running' AND NOT cancel_requested AND lease_expires_at>clock_timestamp()")
            .bind(self.id).bind(self.token).bind(turn).execute(pool).await?;
        if changed.rows_affected() == 0 {
            return Err(Error::conflict("This run lost its lease."));
        }
        Ok(())
    }
    pub(in crate::mira) async fn checkpoint(
        &self,
        pool: &PgPool,
        text: &str,
        parts: &Value,
    ) -> Result<(), Error> {
        // Only the combined final answer may replace the personal checkpoint.
        if self.knowledge_review || self.peer.is_some() {
            return Ok(());
        }
        let changed=sqlx::query("UPDATE mira_messages SET content=$3,parts=$4 WHERE id=$5 AND EXISTS(SELECT 1 FROM mira_runs WHERE id=$1 AND lease_token=$2 AND state='running' AND NOT cancel_requested AND lease_expires_at>clock_timestamp())")
            .bind(self.id).bind(self.token).bind(text).bind(parts).bind(self.assistant).execute(pool).await?;
        if changed.rows_affected() == 0 {
            return Err(Error::conflict("This run lost its lease."));
        }
        Ok(())
    }
    pub(super) async fn finish(
        &self,
        pool: &PgPool,
        outcome: Outcome,
        answer: &crate::mira::runtime::Reply,
    ) -> Result<(), Error> {
        let (reply, parts) = answer.snapshot();
        let published = answer.published_text();
        let mut tx = pool.begin().await?;
        crate::mira::automations::controls(&mut tx, &self.owner).await?;
        sqlx::query(
            "SELECT id FROM mira_conversations WHERE id=$1 AND owner=$2 FOR UPDATE",
        )
        .bind(self.chat)
        .bind(&self.owner)
        .execute(&mut *tx)
        .await?;
        if let Some(task) = self.task {
            sqlx::query("SELECT id FROM mira_tasks WHERE id=$1 AND owner=$2 FOR SHARE")
                .bind(task)
                .bind(&self.owner)
                .execute(&mut *tx)
                .await?;
        }
        let owned=sqlx::query_as::<_,(bool,Option<Value>)>("SELECT cancel_requested,effective_settings FROM mira_runs WHERE id=$1 AND lease_token=$2 AND state='running' AND lease_expires_at>clock_timestamp() FOR UPDATE")
            .bind(self.id).bind(self.token).fetch_optional(&mut *tx).await?;
        let Some((cancelled, effective)) = owned else {
            return Ok(());
        };
        // Background work that completed on a fallback model says so. A chat reply says so
        // beside its text instead.
        let ran = effective
            .as_ref()
            .filter(|_| self.kind != "chat")
            .and_then(fallback::ran);
        let uncertain = settle_receipts(&mut tx, self.id).await?;
        let (state, message) = if uncertain {
            (
                "needs_attention",
                Some("One or more actions have an unknown outcome."),
            )
        } else if cancelled || !dispatch_allowed(&mut tx, self.id).await? {
            ("interrupted", None)
        } else {
            // The quiet answer says nothing happened. It cannot stand for an automation whose
            // write failed, unless the same call, with the same input, succeeded afterwards.
            let unreported = (published.trim() == QUIET || answer.quiet_upkeep.is_some())
                && matches!(self.kind.as_str(), "custom" | "memory" | "improvement")
                && sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM mira_tool_receipts f WHERE f.run_id=$1 AND f.state='failed' AND NOT f.read_only
                    AND ($2::text IS NULL OR starts_with(f.call_id,$2))
                    AND NOT EXISTS(SELECT 1 FROM mira_tool_receipts s WHERE s.run_id=f.run_id AND s.tool=f.tool AND s.input_hash=f.input_hash
                        AND s.state='succeeded' AND s.created_at>f.created_at
                        AND (NOT $3 OR starts_with(s.call_id,'knowledge:')=starts_with(f.call_id,'knowledge:'))))")
                    .bind(self.id).bind(answer.quiet_upkeep).bind(self.kind=="memory").fetch_one(&mut *tx).await?;
            // A reaction can say all a turn in the operator's conversation has to say, so a
            // turn that reacted completes without a reply.
            let answered = !published.trim().is_empty()
                || sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM mira_tool_receipts WHERE run_id=$1
                         AND tool=$2 AND state='succeeded')",
                )
                .bind(self.id)
                .bind(crate::mira::reactions::TOOL)
                .fetch_one(&mut *tx)
                .await?;
            match &outcome {
                Outcome::Completed if unreported => (
                    "failed",
                    Some("An action failed and Mira reported nothing."),
                ),
                Outcome::Completed if answered => ("completed", ran.as_deref()),
                Outcome::Completed => {
                    ("failed", Some("Mira returned an empty response."))
                }
                Outcome::Failed => {
                    ("failed", Some("Mira could not complete the request."))
                }
                Outcome::TimedOut => {
                    ("failed", Some("The run reached its configured time limit."))
                }
                Outcome::Stopped | Outcome::Unknown => (
                    "needs_attention",
                    Some("Mira could not confirm the final reply."),
                ),
                Outcome::NeedsAttention(message) => {
                    ("needs_attention", Some(message.as_str()))
                }
                Outcome::Unavailable(message) => ("failed", Some(message.as_str())),
            }
        };
        // Only the lead publishes a report, even in a multi-step flow.
        if !self.delegated && state == "completed" && matches!(self.kind.as_str(), "brief" | "summary")
            && !sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM mira_reports WHERE run_id=$1 AND owner=$2 AND deleted_at IS NULL)")
                .bind(self.id).bind(&self.owner).fetch_one(&mut *tx).await? {
            let id = Uuid::now_v7();
            sqlx::query("INSERT INTO mira_reports(id,owner,title,kind,markdown,run_id) VALUES($1,$2,$3,$4,$5,$6)")
             .bind(id).bind(&self.owner).bind(&self.title).bind(&self.kind).bind(&published).bind(self.id).execute(&mut *tx).await?;
            crate::event_as(
                &mut tx,
                &self.owner,
                &format!("mira:{}", self.id),
                "report.created",
                &id.to_string(),
            )
            .await?;
        }
        sqlx::query("UPDATE mira_runs SET state=$3,message=$4,finished_at=clock_timestamp(),lease_expires_at=NULL WHERE id=$1 AND lease_token=$2").bind(self.id).bind(self.token).bind(state).bind(message).execute(&mut *tx).await?;
        crate::browser::grants::hand_back(&mut tx, &self.owner, self.id).await?;
        // Only the operator's own conversation offers what to send next. An automation, a
        // task's turn and a delegated assignment answer no one who writes back.
        let suggestion = answer
            .suggestion()
            .filter(|_| state == "completed" && self.kind == "chat" && !self.delegated);
        sqlx::query(
            "UPDATE mira_messages SET state=$2,content=$3,parts=$4,suggestion=$5 WHERE id=$1",
        )
        .bind(self.assistant)
        .bind(if state == "needs_attention" {
            "failed"
        } else {
            state
        })
        .bind(reply)
        .bind(parts)
        .bind(suggestion)
        .execute(&mut *tx)
        .await?;
        // A completed reply is distinct from typing, a reaction, a read marker
        // or a delegated result that only goes back to its parent.
        if state == "completed"
            && matches!(self.kind.as_str(), "chat" | "task")
            && !self.delegated
            && !published.trim().is_empty()
        {
            crate::events::append(
                &mut tx,
                &self.owner,
                "reply.completed",
                &self.chat.to_string(),
            )
            .await?;
        }
        // An operator may have renamed the chat while the answer was streaming.
        let title = answer
            .title()
            .filter(|_| state == "completed" && self.needs_title());
        sqlx::query(
            "UPDATE mira_conversations SET updated_at=clock_timestamp(),
             provider_context_ready=(provider_thread IS NOT NULL AND $2),
             title=CASE WHEN title='New conversation' THEN COALESCE($4,title) ELSE title END,
             version=version+CASE WHEN title='New conversation' AND $4::text IS NOT NULL THEN 1 ELSE 0 END
             WHERE id=$1 AND owner=$3",
        )
        .bind(self.chat)
        .bind(state=="completed" && !answer.local_turn)
        .bind(&self.owner)
        .bind(title)
        .execute(&mut *tx)
        .await?;
        if self.maintenance {
            Work::Automation(self.id).finish(&mut tx).await?;
        }
        notifications::notify(&mut tx, self.id).await?;
        if state == "completed" && self.task.is_some() || state == "needs_attention" {
            crate::mira::automations::request_continuation(&mut tx, self.id).await?;
        }
        crate::event_as(
            &mut tx,
            &self.owner,
            &format!("mira:{}", self.id),
            &format!("run.{state}"),
            &self.id.to_string(),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
}
