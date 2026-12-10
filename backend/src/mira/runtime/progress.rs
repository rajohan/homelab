//! What an interactive run is doing, as the dashboard shows it while the run works.
use crate::{
    Error,
    mira::{authority::RunPrincipal, executor::leases::Claim},
};
use serde_json::json;
use sqlx::PgPool;

/// The most characters of one thinking summary the run's activity row holds. The start
/// of a longer one is dropped, and the offset says how much.
const SUMMARY: usize = 32_000;

/// The dashboard journals the public summary when its activity row changes.
/// Raw provider reasoning and tool inputs never enter that row.
pub(in crate::mira) struct Progress {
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
    /// Show what the run is doing: `thinking`, `replying`, `compacting`, `tool` with the
    /// tool's name, or `working`.
    pub(in crate::mira) fn stage(&mut self, phase: &'static str, tool: Option<&str>) {
        if self.phase != phase || self.tool.as_deref() != tool {
            self.phase = phase;
            self.tool = tool.map(str::to_owned);
            self.dirty = true;
        }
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
