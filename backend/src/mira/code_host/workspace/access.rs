use super::*;
use axum::http::{HeaderMap, header};
use tokio::time::{Instant, timeout_at};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Key {
    pub run: Uuid,
    token: Uuid,
}
impl Key {
    pub fn read(headers: &HeaderMap) -> Result<Self, StatusCode> {
        let get = |name: &str| {
            let mut values = headers.get_all(name).iter();
            let first = values.next()?.to_str().ok()?;
            values.next().is_none().then_some(first)
        };
        let run = get("x-mira-run").and_then(|s| s.parse().ok());
        let token = get(header::AUTHORIZATION.as_str())
            .and_then(|s| s.strip_prefix("Bearer "))
            .and_then(|s| s.parse().ok());
        Ok(Self {
            run: run.ok_or(StatusCode::FORBIDDEN)?,
            token: token.ok_or(StatusCode::FORBIDDEN)?,
        })
    }
}
#[derive(Clone, Eq, PartialEq)]
pub(super) struct Grant {
    pub conversation: Uuid,
    /// The root run and lease that opened the workspace. Delegated runs
    /// can use it, but only that exact lease can open, snapshot or close it.
    pub workspace: Key,
    pub preparation: Option<Preparation>,
    control: i32,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) struct Preparation {
    pub task: Uuid,
    // Rotating the reviewed versions revokes the old grant, even on the same task.
    selection: Uuid,
}

pub(super) async fn grant(ctx: &Context, key: Key) -> Result<Grant, StatusCode> {
    let mut connection = ctx.pool.acquire().await.map_err(|_| UNAVAILABLE)?;
    // A delegated run works in the workspace of the operator's run its assignment came
    // from, through every run that passed it on. Each of those runs is still working, and
    // each assignment on the way went to an agent the operator lets edit code.
    // Check the whole chain at the same instant. A late answer can resume a
    // conversation but can never acquire a workspace.
    let (conversation, task, preparation, run, token) = sqlx::query_as::<_, (Uuid, Option<Uuid>, Option<Uuid>, Uuid, Uuid)>(concat!("WITH RECURSIVE eligible AS NOT MATERIALIZED (
            SELECT r.id AS run,r.conversation_id,c.parent_run_id,r.lease_token,t.id AS task,t.preparation_key
            FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
            LEFT JOIN mira_tasks t ON t.id=r.task_id AND t.owner=r.owner
            WHERE r.owner=$3 AND r.state='running' AND NOT r.cancel_requested
            AND r.lease_token IS NOT NULL AND r.lease_expires_at>statement_timestamp()
            AND r.manual AND r.automation_id IS NULL AND r.ceiling_conversation_id IS NULL
            AND c.archived_at IS NULL AND c.deleted_at IS NULL
            AND (c.parent_run_id IS NULL OR ", assigned_editor!(), ")
            AND NOT EXISTS(SELECT FROM mira_calendar_events e WHERE e.mira_reminder_run_id=r.id)
            AND (r.task_id IS NULL OR (t.id IS NOT NULL AND t.deleted_at IS NULL AND t.assignee='mira' AND t.status NOT IN ('blocked','done')
                AND (t.work_stopped_at IS NULL OR t.work_stopped_at<r.created_at)
                AND (NOT r.task_auto_started OR (t.auto_start AND (t.auto_start_revoked_at IS NULL OR t.auto_start_revoked_at<r.created_at)))))),
        chain AS (
            SELECT e.*,0 AS level FROM eligible e WHERE e.run=$1 AND e.lease_token=$2
            UNION ALL
            SELECT p.*,c.level+1 FROM chain c JOIN eligible p ON p.run=c.parent_run_id WHERE c.level<3)
        SELECT root.conversation_id,root.task,root.preparation_key,root.run,root.lease_token
        FROM chain root WHERE root.parent_run_id IS NULL"))
        .bind(key.run).bind(key.token).bind(&ctx.target.owner).fetch_optional(&mut *connection).await.map_err(|_|UNAVAILABLE)?.ok_or(StatusCode::FORBIDDEN)?;
    let control = main_binding::permission(&mut connection, &ctx.target.owner, &ctx.hash)
        .await
        .map_err(|_| UNAVAILABLE)?
        .ok_or(StatusCode::FORBIDDEN)?;
    Ok(Grant {
        conversation,
        workspace: Key { run, token },
        preparation: task
            .zip(preparation)
            .map(|(task, selection)| Preparation { task, selection }),
        control,
    })
}
/// Claim the authorization once. A request from another run, a changed command
/// or conversation and a replay on the private socket must all fail closed.
pub(super) async fn consume(
    ctx: &Context,
    key: Key,
    call: &homelab_workspace::broker::Network,
) -> Result<(), StatusCode> {
    let hash =
        crate::mira::turns::fingerprint(&serde_json::json!({"command":call.command}))
            .map_err(|_| UNAVAILABLE)?;
    let mut tx = ctx.pool.begin().await.map_err(|_| UNAVAILABLE)?;
    let claimed=sqlx::query("WITH approved AS (
         SELECT t.id FROM mira_tool_receipts t
         JOIN mira_runs r ON r.id=t.run_id JOIN mira_conversations c ON r.conversation_id=c.id AND c.owner=r.owner
         WHERE t.id=$1 AND t.tool=$2 AND t.input_hash=$3 AND t.state='running' AND t.command_record IS NULL
         AND r.id=$4 AND r.lease_token=$5 AND r.owner=$6 AND r.manual AND r.automation_id IS NULL AND r.task_id IS NULL
         AND r.state='running' AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp()
         AND r.approval_revoked_at::text IS NOT DISTINCT FROM t.proposal->>'permissionEpoch'
         AND c.archived_at IS NULL AND c.deleted_at IS NULL AND c.parent_run_id IS NULL
         AND t.proposal->>'publicCommand'=c.version::text
         AND (t.proposal->>'expires' IS NULL OR clock_timestamp()<to_timestamp((t.proposal->>'expires')::double precision))
         AND NOT EXISTS(SELECT FROM mira_chat_inputs i WHERE i.conversation_id=c.id AND i.state IN ('pending','sending'))
         FOR UPDATE OF c,r,t)
         UPDATE mira_tool_receipts t SET proposal=NULL FROM approved WHERE t.id=approved.id")
        .bind(call.receipt).bind(crate::mira::runtime::workspace::NETWORK)
        .bind(hash).bind(key.run).bind(key.token).bind(&ctx.target.owner).execute(&mut *tx).await.map_err(|_|UNAVAILABLE)?;
    if claimed.rows_affected() != 1 {
        return Err(StatusCode::FORBIDDEN);
    }
    tx.commit().await.map_err(|_| UNAVAILABLE)
}

/// The stop signal for a delegated run's channel: the workspace's own, or the run's
/// grant ending, whichever comes first.
pub(super) fn guest_stop(
    ctx: &Context,
    key: Key,
    grant: Grant,
    mut host: watch::Receiver<bool>,
) -> watch::Receiver<bool> {
    let (stop, stopped) = watch::channel(false);
    let ctx = ctx.clone();
    tokio::spawn(async move {
        tokio::select! {
            _ = stop.closed() => return,
            _ = async { let _ = host.wait_for(|s| *s).await; } => (),
            _ = until_revoked(&ctx, key, &grant, None) => (),
        }
        stop.send_replace(true);
    });
    stopped
}

/// Bound how long an already admitted process can run after its lease or environment changes.
pub(super) async fn until_revoked(
    ctx: &Context,
    key: Key,
    expected: &Grant,
    guest: Option<&Guest>,
) {
    let lifetime = Instant::now() + Duration::from_secs(7000);
    let mut confirmed = Instant::now();
    loop {
        let check = async {
            time::sleep(Duration::from_secs(2)).await;
            if grant(ctx, key).await.as_ref() != Ok(expected) {
                return false;
            }
            match guest {
                Some(g) => g.offline().await.is_ok(),
                None => true,
            }
        };
        if !timeout_at(lifetime.min(confirmed + Duration::from_secs(12)), check)
            .await
            .unwrap_or(false)
        {
            return;
        }
        confirmed = Instant::now();
    }
}
