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
    let (conversation, task, preparation) = sqlx::query_as::<_, (Uuid, Option<Uuid>, Option<Uuid>)>("SELECT r.conversation_id,t.id,t.preparation_key FROM mira_runs r
        JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
        LEFT JOIN mira_tasks t ON t.id=r.task_id AND t.owner=r.owner
        WHERE r.id=$1 AND r.lease_token=$2 AND r.owner=$3 AND r.lease_expires_at>clock_timestamp()
        AND r.state='running' AND NOT r.cancel_requested AND r.manual AND r.automation_id IS NULL
        AND c.archived_at IS NULL AND c.deleted_at IS NULL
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
        preparation: task.and_then(|task| {
            let selection =
                preparation.or_else(|| (task.get_version_num() == 8).then_some(task))?;
            Some(Preparation { task, selection })
        }),
        control,
    })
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
