//! What an interactive run is doing, as the dashboard shows it while the run works.
use crate::{
    Error,
    mira::{authority::RunPrincipal, executor::leases::Claim},
};
use chrono::Utc;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;

/// The most characters of one thinking summary the run's activity row holds. The start
/// of a longer one is dropped, and the offset says how much.
const SUMMARY: usize = 32_000;

/// A short, operator-visible checklist. The journal stores a milestone per change.
#[derive(Deserialize, JsonSchema)]
pub(in crate::mira) struct Update {
    #[schemars(length(max = 32))]
    plan: Vec<Step>,
}

#[derive(Deserialize, Serialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub(in crate::mira) struct Step {
    #[schemars(length(min = 1, max = 240))]
    step: String,
    status: Status,
}

#[derive(Deserialize, Serialize, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Status {
    Pending,
    InProgress,
    Completed,
}

/// One previous ordering is enough to explain a revision, even after reconnecting.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::mira) struct PlanChange {
    previous: Vec<String>,
    changed_at: String,
}

fn current(steps: &[Step]) -> Option<(usize, &str)> {
    steps
        .iter()
        .enumerate()
        .find(|(_, s)| s.status == Status::InProgress)
        .map(|(i, s)| (i, s.step.as_str()))
}

/// The dashboard journals the public summary when its activity row changes.
/// Raw provider reasoning and tool inputs never enter that row.
pub(in crate::mira) struct Progress {
    phase: &'static str,
    plan: Vec<Step>,
    plan_change: Option<PlanChange>,
    step_started_at: Option<String>,
    tool: Option<String>,
    section: String,
    summary: String,
    chars: usize,
    offset: i32,
    dirty: bool,
    milestone: Option<(&'static str, String)>,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            phase: "working",
            plan: Vec::new(),
            plan_change: None,
            step_started_at: None,
            tool: None,
            section: String::new(),
            summary: String::new(),
            chars: 0,
            offset: 0,
            dirty: false,
            milestone: None,
        }
    }
}

impl Progress {
    /// Accept the complete public plan, including an empty list to clear it.
    /// A malformed notification cannot partially replace an earlier plan.
    pub(in crate::mira) fn plan(&mut self, value: &Value) -> Result<(), Error> {
        let invalid = || {
            Error::bad(
                "Use up to 32 short steps (1–240 characters) with a status of pending, inProgress or completed. Only one step can be in progress.",
            )
        };
        if value["plan"].as_array().is_none_or(|rows| rows.len() > 32) {
            return Err(invalid());
        }
        let Update { mut plan } = Update::deserialize(value).map_err(|_| invalid())?;
        let mut active = false;
        for step in &mut plan {
            step.step = step.step.trim().to_owned();
            if step.step.is_empty()
                || step.step.chars().count() > 240
                || step.step.contains('\0')
            {
                return Err(invalid());
            }
            if step.status == Status::InProgress {
                if active {
                    return Err(invalid());
                }
                active = true;
            }
        }
        if plan != self.plan {
            let now = Utc::now().to_rfc3339();
            if current(&self.plan) != current(&plan) {
                self.step_started_at = active.then(|| now.clone());
            }
            let revised = !self.plan.is_empty()
                && self
                    .plan
                    .iter()
                    .map(|s| &s.step)
                    .ne(plan.iter().map(|s| &s.step));
            if plan.is_empty() {
                self.plan_change = None;
            } else if revised {
                self.plan_change = Some(PlanChange {
                    previous: self.plan.iter().map(|s| s.step.clone()).collect(),
                    changed_at: now,
                });
            }
            let done = plan
                .iter()
                .filter(|s| s.status == Status::Completed)
                .count();
            let total = plan.len();
            let event = if plan.is_empty() {
                "plan_cleared"
            } else if done == total {
                "plan_completed"
            } else if self.plan.is_empty() {
                "plan_created"
            } else if revised {
                "plan_revised"
            } else if active && current(&self.plan) != current(&plan) {
                "step_started"
            } else {
                "plan_updated"
            };
            let detail = if let Some((index, step)) = current(&plan) {
                format!("{}/{total} · {step}", index + 1)
            } else if plan.is_empty() {
                String::new()
            } else {
                format!("{done}/{total} complete")
            };
            self.milestone = Some((event, detail));
            self.plan = plan;
            self.dirty = true;
        }
        Ok(())
    }

    /// Show what the run is doing: `thinking`, `replying`, `compacting`, `tool` with the
    /// tool's name, or `working`.
    pub(in crate::mira) fn stage(&mut self, phase: &'static str, tool: Option<&str>) {
        if self.phase != phase || self.tool.as_deref() != tool {
            self.phase = phase;
            self.tool = tool.map(str::to_owned);
            self.dirty = true;
        }
    }

    /// Both providers explicitly acknowledge the end of a compaction.
    pub(in crate::mira) fn compacted(&mut self) {
        self.stage("working", None);
        self.milestone = Some(("context_compacted", String::new()));
        self.dirty = true;
    }

    /// Show a Homelab tool the run is about to call, at once, when the run may use it.
    pub(in crate::mira) async fn calling(
        &mut self,
        pool: &PgPool,
        claim: &Claim,
        turn: &str,
        principal: &RunPrincipal,
        tool: &str,
    ) -> Result<(), Error> {
        if crate::mcp::operation(tool).is_some_and(|op| principal.allows(op)) {
            self.stage("tool", Some(tool));
            self.flush(pool, claim, turn).await?;
        }
        Ok(())
    }

    /// Add to the thinking summary the model is writing. `section` names one summary
    /// within the turn; a new one replaces the last.
    pub(in crate::mira) async fn think(
        &mut self,
        pool: &PgPool,
        claim: &Claim,
        turn: &str,
        section: String,
        delta: &str,
    ) -> Result<(), Error> {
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
        let excess = self.chars.saturating_sub(SUMMARY);
        if excess > 0 {
            let cut = self
                .summary
                .char_indices()
                .nth(excess)
                .expect("tail remains")
                .0;
            self.summary.drain(..cut);
            self.chars -= excess;
            self.offset = self
                .offset
                .checked_add(excess as i32)
                .ok_or_else(|| Error::bad("The summary exceeds the supported size."))?;
        }
        self.dirty = true;
        Ok(())
    }

    /// Save what changed since the last save.
    pub(in crate::mira) async fn flush(
        &mut self,
        pool: &PgPool,
        claim: &Claim,
        turn: &str,
    ) -> Result<(), Error> {
        if !self.dirty || claim.peer.is_some() {
            return Ok(());
        }
        let mut state = json!({"phase":self.phase,"tool":self.tool});
        if !self.plan.is_empty() {
            state["plan"] = json!(self.plan);
            if let Some(change) = &self.plan_change {
                state["planChange"] = json!(change);
            }
            if let Some(start) = &self.step_started_at {
                state["stepStartedAt"] = json!(start);
            }
        }
        if !self.summary.is_empty() {
            state["thinking"] = json!(self.summary);
            state["thinkingId"] = json!(self.section);
            state["thinkingOffset"] = json!(self.offset);
        }
        let save=sqlx::query("UPDATE mira_runs SET activity=$1 WHERE id=$2 AND owner=$3 AND lease_token=$4 AND provider_turn=$5
            AND state='running' AND NOT cancel_requested AND lease_expires_at>clock_timestamp()")
           .bind(state).bind(claim.id).bind(&claim.owner).bind(claim.token).bind(turn);
        // Normal streaming checkpoints remain one statement. Only an actual
        // transition needs a transaction and one short journal entry.
        let saved = if let Some((event, detail)) = &self.milestone {
            let mut tx = pool.begin().await?;
            let updated = save.execute(&mut *tx).await?;
            if updated.rows_affected() == 1 {
                crate::mira::activity::milestone(&mut tx, claim.id, event, detail)
                    .await?;
                tx.commit().await?;
            }
            updated
        } else {
            save.execute(pool).await?
        };
        if saved.rows_affected() != 1 {
            return Err(Error::conflict(
                "The run changed before its activity was saved.",
            ));
        }
        self.milestone = None;
        self.dirty = false;
        Ok(())
    }
}
