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
    /// The operator's run this one's assignment came from, through any runs that passed
    /// it on. Such a run works in the workspace that run has open, on that run's
    /// conversation, and never opens, saves or closes one.
    pub host: Option<Uuid>,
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
    let (conversation, task, preparation, host) = sqlx::query_as::<_, (Uuid, Option<Uuid>, Option<Uuid>, Option<Uuid>)>("WITH RECURSIVE chain AS (
            SELECT r.id AS run,r.conversation_id,c.parent_run_id,0 AS level,
                c.parent_run_id IS NULL OR EXISTS(SELECT FROM mira_agents g WHERE g.owner=c.owner AND g.id::text=c.settings->>'agent' AND g.may_edit_code) AS coding
            FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
            WHERE r.id=$1 AND r.owner=$3
            UNION ALL
            SELECT p.id,p.conversation_id,pc.parent_run_id,chain.level+1,
                pc.parent_run_id IS NULL OR EXISTS(SELECT FROM mira_agents g WHERE g.owner=pc.owner AND g.id::text=pc.settings->>'agent' AND g.may_edit_code)
            FROM chain JOIN mira_runs p ON p.id=chain.parent_run_id AND p.owner=$3 AND p.state='running' AND NOT p.cancel_requested
            JOIN mira_conversations pc ON pc.id=p.conversation_id AND pc.owner=p.owner AND pc.archived_at IS NULL AND pc.deleted_at IS NULL
            WHERE chain.level<3)
        SELECT root.conversation_id,t.id,t.preparation_key,CASE WHEN root.level>0 THEN root.run END FROM mira_runs r
        JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
        JOIN chain root ON root.parent_run_id IS NULL
        LEFT JOIN mira_tasks t ON t.id=r.task_id AND t.owner=r.owner
        WHERE r.id=$1 AND r.lease_token=$2 AND r.owner=$3 AND r.lease_expires_at>clock_timestamp()
        AND r.state='running' AND NOT r.cancel_requested AND r.manual AND r.automation_id IS NULL
        AND c.archived_at IS NULL AND c.deleted_at IS NULL
        AND NOT EXISTS(SELECT FROM chain WHERE NOT chain.coding)
        AND NOT EXISTS(SELECT FROM mira_calendar_events e WHERE e.mira_reminder_run_id=r.id)
        AND (r.task_id IS NULL OR (t.id IS NOT NULL AND t.deleted_at IS NULL AND t.assignee='mira' AND t.status NOT IN ('blocked','done')
        AND (t.work_stopped_at IS NULL OR t.work_stopped_at<r.created_at)
        AND (NOT r.task_auto_started OR (t.auto_start AND (t.auto_start_revoked_at IS NULL OR t.auto_start_revoked_at<r.created_at)))))")
        .bind(key.run).bind(key.token).bind(&ctx.target.owner).fetch_optional(&mut *connection).await.map_err(|_|UNAVAILABLE)?.ok_or(StatusCode::FORBIDDEN)?;
    let control = main_binding::permission(&mut connection, &ctx.target.owner, &ctx.hash)
        .await
        .map_err(|_| UNAVAILABLE)?
        .ok_or(StatusCode::FORBIDDEN)?;
    Ok(Grant {
        conversation,
        host,
        preparation: task.and_then(|task| {
            let selection =
                preparation.or_else(|| (task.get_version_num() == 8).then_some(task))?;
            Some(Preparation { task, selection })
        }),
        control,
    })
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
