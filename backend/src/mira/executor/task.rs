use super::leases::Claim;
use crate::{Error, event_as};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

type Tx<'a> = Transaction<'a, Postgres>;

/// Called while the claimant holds the operator controls lock and the task admission lock.
pub(super) async fn start(
    tx: &mut Tx<'_>,
    owner: &str,
    task: Uuid,
    run: Uuid,
) -> Result<bool, Error> {
    let current = sqlx::query_scalar::<_, String>(
        "SELECT t.status FROM mira_tasks t JOIN mira_runs r ON r.task_id=t.id AND r.owner=t.owner
         WHERE t.id=$1 AND t.owner=$2 AND r.id=$3 AND t.deleted_at IS NULL AND t.assignee='mira'
         AND t.status NOT IN ('blocked','done')
         AND (t.work_stopped_at IS NULL OR t.work_stopped_at<r.created_at)
         AND (NOT r.task_auto_started OR (t.auto_start AND
             (t.auto_start_revoked_at IS NULL OR t.auto_start_revoked_at<r.created_at))) FOR UPDATE OF t"
    ).bind(task).bind(owner).bind(run).fetch_optional(&mut **tx).await?;
    let Some(status) = current else {
        return Ok(false);
    };
    if status == "todo" {
        sqlx::query("UPDATE mira_tasks SET status='in_progress',version=version+1,updated_at=clock_timestamp() WHERE id=$1")
            .bind(task).execute(&mut **tx).await?;
        event_as(
            tx,
            owner,
            &format!("mira:{run}"),
            "task.started",
            &task.to_string(),
        )
        .await?;
    }
    sqlx::query("UPDATE mira_runs SET task_change_id=(SELECT id FROM mira_audit WHERE owner=$2 AND target=$3 AND actor='human:'||owner AND action IN ('task.created','task.updated','task.progress_added') ORDER BY id DESC LIMIT 1) WHERE id=$1")
        .bind(run).bind(owner).bind(task.to_string()).execute(&mut **tx).await?;
    Ok(true)
}

/// The scheduler may have queued this run before the operator changed the due date or task.
pub(in crate::mira) async fn trigger_current(
    tx: &mut Tx<'_>,
    owner: &str,
    task: Uuid,
    run: Uuid,
) -> Result<bool, Error> {
    let event=sqlx::query_scalar::<_,Uuid>(
        "SELECT e.id FROM mira_runs r JOIN mira_event_deliveries d ON d.run_id=r.id AND d.automation_id=r.automation_id
         JOIN mira_events e ON e.id=d.event_id AND e.owner=r.owner AND e.task_id=r.task_id
         JOIN mira_automations a ON a.id=d.automation_id AND a.owner=r.owner AND a.schedule->>'kind'='event' AND a.schedule->>'event'=e.kind
         JOIN mira_tasks t ON t.id=e.task_id AND t.owner=e.owner
         WHERE r.id=$1 AND r.owner=$2 AND r.task_id=$3 AND d.state='dispatched' FOR SHARE OF t"
    ).bind(run).bind(owner).bind(task).fetch_optional(&mut **tx).await?;
    let Some(event) = event else { return Ok(false) };
    let now = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&mut **tx)
        .await?;
    crate::mira::automations::events::current_task_event(tx, owner, task, event, now)
        .await
}

impl Claim {
    pub(in crate::mira) async fn next_edit(
        &self,
        pool: &PgPool,
        turn: &str,
    ) -> Result<Option<(Uuid, Option<String>)>, Error> {
        Ok(sqlx::query_as("SELECT a.id,p.content FROM mira_runs r JOIN mira_tasks t ON t.id=r.task_id AND t.owner=r.owner
            CROSS JOIN LATERAL (SELECT id FROM mira_audit WHERE owner=r.owner AND target=t.id::text AND actor='human:'||owner
                AND action IN ('task.created','task.updated','task.progress_added') AND (r.task_change_id IS NULL OR id>r.task_change_id)
                ORDER BY id DESC LIMIT 1) a
            LEFT JOIN mira_progress p ON p.id=a.id AND p.task_id=t.id AND p.actor='human:'||t.owner
            WHERE r.id=$1 AND r.lease_token=$2 AND r.provider_turn=$3 AND r.manual AND r.automation_id IS NULL AND r.state='running'
            AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp()
            AND t.deleted_at IS NULL AND t.assignee='mira' AND t.status NOT IN ('blocked','done')
            AND (t.work_stopped_at IS NULL OR t.work_stopped_at<r.created_at)
            AND NOT EXISTS(SELECT 1 FROM mira_chat_inputs i WHERE i.owner=r.owner AND i.conversation_id=r.conversation_id AND i.state IN ('pending','sending') AND NOT i.handoff AND i.id<a.id)")
            .bind(self.id).bind(self.token).bind(turn).fetch_optional(pool).await?)
    }

    pub(in crate::mira) async fn ack_edit(
        &self,
        pool: &PgPool,
        turn: &str,
        edit: Uuid,
    ) -> Result<(), Error> {
        let updated=sqlx::query("UPDATE mira_runs SET task_change_id=$3 WHERE id=$1 AND lease_token=$2 AND provider_turn=$4 AND state='running' AND NOT cancel_requested AND lease_expires_at>clock_timestamp() AND (task_change_id IS NULL OR task_change_id<$3)")
            .bind(self.id).bind(self.token).bind(edit).bind(turn).execute(pool).await?;
        if updated.rows_affected() != 1 {
            return Err(Error::conflict(
                "The task run changed before steering was acknowledged.",
            ));
        }
        Ok(())
    }
}
