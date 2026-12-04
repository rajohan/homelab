use super::*;
use crate::mira::authority::RunPrincipal;
use tokio::time::{Duration, Instant, sleep};

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Wait {
    #[schemars(range(max = 60))]
    wait_seconds: Option<u64>,
}

pub(super) async fn wait(
    pool: &PgPool,
    run: &RunPrincipal,
    receipt: Uuid,
    request: Wait,
) -> Result<Value, Error> {
    let seconds = request.wait_seconds.unwrap_or(60);
    if seconds > 60 {
        return Err(Error::bad("Wait at most 60 seconds."));
    }
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        let status = read(pool, run, receipt).await?;
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero()
            || !matches!(status["state"].as_str(), Some("waiting" | "human"))
        {
            return Ok(status);
        }
        sleep(left.min(Duration::from_millis(250))).await;
    }
}

async fn read(pool: &PgPool, run: &RunPrincipal, receipt: Uuid) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let current = sqlx::query_as::<_, (bool, Option<Uuid>)>("SELECT coalesce(b.enabled,false) AND coalesce(a.enabled,true),
        (SELECT g.id FROM mira_browser_access g WHERE g.owner=r.owner AND g.conversation_id=c.id AND g.run_id=r.id AND g.run_lease=r.lease_token
            ORDER BY g.created_at DESC,g.id DESC LIMIT 1)
        FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
        JOIN mira_tool_receipts t ON t.id=$5 AND t.run_id=r.id AND t.tool='mira_browser_wait' AND t.state='running'
        LEFT JOIN mira_switches b ON b.owner=r.owner AND b.key='computer:browser'
        LEFT JOIN mira_switches a ON a.owner=r.owner AND a.key='autonomy'
        WHERE r.id=$1 AND r.owner=$2 AND r.lease_token=$3 AND c.id=$4 AND c.archived_at IS NULL AND c.deleted_at IS NULL
            AND r.manual AND r.task_id IS NULL AND r.automation_id IS NULL AND r.state='running' AND NOT r.cancel_requested
            AND r.lease_expires_at>clock_timestamp() AND (r.budget_seconds=0 OR r.started_at+r.budget_seconds*interval '1 second'>clock_timestamp())")
        .bind(run.id()).bind(run.owner()).bind(run.lease()).bind(run.chat()).bind(receipt).fetch_optional(&mut *tx).await?;
    let status = match current {
        None => json!({"state":"unavailable"}),
        Some((false, _)) => json!({"state":"disabled"}),
        Some((true, None)) => json!({"state":"waiting"}),
        Some((true, Some(id))) => {
            let access = grants::get(&mut tx, run.owner(), id)
                .await?
                .ok_or_else(|| Error::missing("Browser unavailable."))?;
            status(&mut tx, run, access).await?
        }
    };
    tx.commit().await?;
    Ok(status)
}

async fn status(
    db: &mut PgConnection,
    run: &RunPrincipal,
    access: PgRow,
) -> Result<Value, Error> {
    if access.try_get::<bool, _>("slept")? {
        return Ok(json!({"state":"sleeping"}));
    }
    if !access.try_get::<bool, _>("available")? {
        return Ok(json!({"state":"stopped"}));
    }
    let host: Option<String> = access.try_get("placement")?;
    if host.is_none() || access.try_get::<String, _>("state")? != "active" {
        return Ok(json!({"state":"waiting"}));
    }
    if access.try_get::<String, _>("controller")? == "human" {
        return Ok(json!({"state":"human","placement":host}));
    }
    let policy: Value = access.try_get("policy")?;
    let mut ready = json!({"state":"ready","placement":host,"mode":access.try_get::<String,_>("mode")?,
        "downloadOrigin":access.try_get::<Option<String>,_>("download_origin")?,"origins":policy["origins"],"initialUrl":policy["initialUrl"]});
    let files:Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('id',f.id,'name',f.name,'mediaType',f.media_type,'bytes',f.bytes)
        FROM mira_runs r JOIN mira_messages m ON m.id=r.assistant_message_id AND m.conversation_id=r.conversation_id
        JOIN mira_attachments f ON f.owner=r.owner AND m.attachment_ids @> jsonb_build_array(f.id::text)
        WHERE r.id=$1 AND r.owner=$2 AND f.ready_at IS NOT NULL AND f.deleted_at IS NULL ORDER BY f.created_at,f.id LIMIT 100")
        .bind(run.id()).bind(run.owner()).fetch_all(db).await?;
    if !files.is_empty() {
        ready["attachments"] = json!(files);
    }
    Ok(ready)
}
