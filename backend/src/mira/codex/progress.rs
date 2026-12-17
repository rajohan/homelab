use crate::{
    Error,
    mira::{executor::leases::Claim, runtime::progress::Progress},
};
use serde_json::Value;
use sqlx::PgPool;

/// Show one app-server notification of the run's own turn in the run's activity.
pub(super) async fn observe(
    progress: &mut Progress,
    pool: &PgPool,
    claim: &Claim,
    turn: &str,
    method: &str,
    params: &Value,
    compact_at: Option<u64>,
) -> Result<(), Error> {
    match method {
        "turn/plan/updated" => {
            // The report loop already scoped this notification to the live thread and turn.
            // A future app-server shape must not interrupt the operator's run.
            if progress.plan(params).is_ok() {
                progress.flush(pool, claim, turn).await?;
            }
        }
        "item/started" => match params["item"]["type"].as_str() {
            Some("reasoning") => progress.stage("thinking", None),
            Some("agentMessage") => progress.stage("replying", None),
            Some("contextCompaction") => progress.stage("compacting", None),
            Some("webSearch") => progress.stage(
                "tool",
                Some(crate::mira::runtime::search::operation(&params["item"])),
            ),
            Some("imageView") => progress.stage("tool", Some("image_view")),
            Some("commandExecution") => progress.stage("tool", Some("command_execution")),
            Some("fileChange") => progress.stage("tool", Some("apply_patch")),
            Some("imageGeneration") => progress.stage("tool", Some("image_generation")),
            Some("sleep") => progress.stage("working", Some("clock.sleep")),
            _ => {}
        },
        "item/agentMessage/delta" => progress.stage("replying", None),
        // Sub-agent threads report their own usage under their own turns.
        "thread/tokenUsage/updated" if params["turnId"] == turn => {
            let usage = &params["tokenUsage"];
            let count = |value: &Value| value.as_i64().filter(|tokens| *tokens >= 0);
            let (Some(context), Some(thread), Some(id)) = (
                count(&usage["last"]["totalTokens"]),
                count(&usage["total"]["totalTokens"]),
                params["threadId"].as_str().filter(|v| !v.is_empty()),
            ) else {
                return Ok(());
            };
            let last = &usage["last"];
            crate::mira::runtime::Usage {
                total: context,
                input: count(&last["inputTokens"]),
                output: count(&last["outputTokens"]),
                cached: count(&last["cachedInputTokens"]),
            }
            .save(
                pool,
                claim,
                turn,
                count(&usage["modelContextWindow"]),
                crate::mira::runtime::Counter::Thread(id, thread),
                compact_at,
            )
            .await?;
        }
        "item/completed" if params["item"]["type"] == "contextCompaction" => {
            progress.compacted();
            progress.flush(pool, claim, turn).await?;
        }
        "item/reasoning/summaryTextDelta" => {
            let Some(id) = params["itemId"]
                .as_str()
                .filter(|id| !id.is_empty() && id.len() <= 256)
            else {
                return Ok(());
            };
            let Some(delta) = params["delta"].as_str().filter(|s| !s.is_empty()) else {
                return Ok(());
            };
            let index = match params.get("summaryIndex") {
                None => 0,
                Some(i) => match i.as_u64() {
                    Some(n) => n,
                    None => return Ok(()),
                },
            };
            progress
                .think(pool, claim, turn, format!("{turn}:{id}:{index}"), delta)
                .await?;
        }
        _ => {}
    }
    Ok(())
}
