use crate::{Error, mira::executor::leases::Claim};
use serde_json::{Value, json};
use sqlx::PgPool;

/// The dashboard journals the public summary when its activity row changes.
/// Raw provider reasoning and tool inputs never enter that row.
pub(super) struct Progress {
    phase: &'static str,
    tool: Option<String>,
    section: String,
    summary: String,
    chars: usize,
    offset: i32,
    dirty: bool,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            phase: "working",
            tool: None,
            section: String::new(),
            summary: String::new(),
            chars: 0,
            offset: 0,
            dirty: false,
        }
    }
}

impl Progress {
    pub(super) fn stage(&mut self, phase: &'static str, tool: Option<&str>) {
        if self.phase != phase || self.tool.as_deref() != tool {
            self.phase = phase;
            self.tool = tool.map(str::to_owned);
            self.dirty = true;
        }
    }
    pub(super) async fn observe(
        &mut self,
        pool: &PgPool,
        claim: &Claim,
        turn: &str,
        method: &str,
        params: &Value,
    ) -> Result<(), Error> {
        match method {
            "item/started" => match params["item"]["type"].as_str() {
                Some("reasoning") => self.stage("thinking", None),
                Some("agentMessage") => self.stage("replying", None),
                Some("contextCompaction") => self.stage("compacting", None),
                Some("webSearch") => self.stage("tool", Some("web_search")),
                Some("commandExecution") => self.stage("tool", Some("command_execution")),
                Some("fileChange") => self.stage("tool", Some("apply_patch")),
                Some("imageGeneration") => self.stage("tool", Some("image_generation")),
                Some("sleep") => self.stage("working", Some("clock.sleep")),
                _ => {}
            },
            "item/agentMessage/delta" => self.stage("replying", None),
            // Sub-agent threads report their own usage under their own turns.
            "thread/tokenUsage/updated" if params["turnId"] == turn => {
                let usage = &params["tokenUsage"];
                let count = |value: &Value| value.as_i64().filter(|tokens| *tokens >= 0);
                let (Some(context), Some(thread)) = (
                    count(&usage["last"]["totalTokens"]),
                    count(&usage["total"]["totalTokens"]),
                ) else {
                    return Ok(());
                };
                let usage = json!({
                    "contextTokens": context,
                    "contextWindow": count(&usage["modelContextWindow"]),
                    "threadTokens": thread,
                });
                sqlx::query(
                    "UPDATE mira_runs SET usage=$1 WHERE id=$2 AND owner=$3 AND lease_token=$4
                     AND state='running'",
                )
                .bind(usage)
                .bind(claim.id)
                .bind(&claim.owner)
                .bind(claim.token)
                .execute(pool)
                .await?;
            }
            "item/completed" if params["item"]["type"] == "contextCompaction" => {
                self.stage("working", None)
            }
            "item/reasoning/summaryTextDelta" => {
                let Some(id) = params["itemId"]
                    .as_str()
                    .filter(|id| !id.is_empty() && id.len() <= 256)
                else {
                    return Ok(());
                };
                let Some(delta) = params["delta"].as_str().filter(|s| !s.is_empty())
                else {
                    return Ok(());
                };
                let index = match params.get("summaryIndex") {
                    None => 0,
                    Some(i) => match i.as_u64() {
                        Some(n) => n,
                        None => return Ok(()),
                    },
                };
                let section = format!("{turn}:{id}:{index}");
                if self.section != section {
                    self.flush(pool, claim, turn).await?;
                    self.section = section;
                    self.summary.clear();
                    self.chars = 0;
                    self.offset = 0;
                }
                self.stage("thinking", None);
                self.summary.push_str(delta);
                self.chars += delta.chars().count();
                let excess = self.chars.saturating_sub(32_000);
                if excess > 0 {
                    let cut = self
                        .summary
                        .char_indices()
                        .nth(excess)
                        .expect("tail remains")
                        .0;
                    self.summary.drain(..cut);
                    self.chars -= excess;
                    self.offset =
                        self.offset.checked_add(excess as i32).ok_or_else(|| {
                            Error::bad("The summary exceeds the supported size.")
                        })?;
                }
                self.dirty = true;
            }
            _ => {}
        }
        Ok(())
    }
    pub(super) async fn flush(
        &mut self,
        pool: &PgPool,
        claim: &Claim,
        turn: &str,
    ) -> Result<(), Error> {
        if !self.dirty {
            return Ok(());
        }
        let mut state = json!({"phase":self.phase,"tool":self.tool});
        if !self.summary.is_empty() {
            state["thinking"] = json!(self.summary);
            state["thinkingId"] = json!(self.section);
            state["thinkingOffset"] = json!(self.offset);
        }
        let saved=sqlx::query("UPDATE mira_runs SET activity=$1 WHERE id=$2 AND owner=$3 AND lease_token=$4 AND provider_turn=$5
            AND state='running' AND NOT cancel_requested AND lease_expires_at>clock_timestamp()")
           .bind(state).bind(claim.id).bind(&claim.owner).bind(claim.token).bind(turn).execute(pool).await?;
        if saved.rows_affected() != 1 {
            return Err(Error::conflict(
                "The run changed before its activity was saved.",
            ));
        }
        self.dirty = false;
        Ok(())
    }
}
