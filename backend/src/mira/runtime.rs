//! What the executor needs from a model provider. Queueing, leases, budgets, tool
//! authority and the stored conversation belong to Mira; a runtime signs in, reports
//! what the account can use, and carries one claimed run to an outcome.
//!
//! What a run shows while it works is shared as well: a runtime translates its own
//! stream into `progress` and provider receipts, and hands operator updates from
//! `guidance` to the model in its own way. Installed skills reach every provider's model
//! through `skills`.

pub(in crate::mira) mod continuation;
pub(in crate::mira) mod endpoint;
pub(in crate::mira) mod guidance;
pub(in crate::mira) mod input;
pub(in crate::mira) mod progress;
mod reply;
pub(in crate::mira) mod scratch;
pub(in crate::mira) mod search;
pub(in crate::mira) mod skills;
pub(in crate::mira) mod tools;
pub(in crate::mira) mod visual;
pub(in crate::mira) mod workspace;
pub(in crate::mira) use reply::Reply;

use super::executor::leases::{Claim, Outcome};
use crate::Error;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// Why a model could not take a run's work. Work that has fallback models goes on with
/// the next one that can, as long as nothing was done yet.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::mira) enum Unavailable {
    /// The account that runs the model is not connected.
    Disconnected,
    /// The account is signed out, or its sign-in expired.
    SignedOut,
    /// The account's allowance is spent, or it is rate-limited.
    Limited,
    /// The provider does not offer the model.
    NotOffered,
    /// The provider failed before the turn did any work.
    Failed,
    /// The model cannot read an image the request attaches.
    Images,
}
impl Unavailable {
    /// Why, as the run's message and activity say it.
    pub(in crate::mira) fn text(self) -> &'static str {
        match self {
            Self::Disconnected => "account not connected",
            Self::SignedOut => "signed out",
            Self::Limited => "allowance spent or rate-limited",
            Self::NotOffered => "model not offered",
            Self::Failed => "provider failed to start",
            Self::Images => "cannot read the attached images",
        }
    }
}

/// A provider account, as its models, its quotas and the dashboard name it.
pub(in crate::mira) struct Account {
    /// The name its models and quotas carry, such as `chatgpt`.
    pub id: &'static str,
    /// The name people see.
    pub name: &'static str,
    /// Whether an operator signs it in from the dashboard. The deployment holds the
    /// sign-in of an account that is not.
    pub sign_in: bool,
}

/// What a provider account can do right now.
#[derive(Clone)]
pub(in crate::mira) struct Inspection {
    pub account: &'static Account,
    /// `connected`, `disconnected`, `expired` or `error`.
    pub state: &'static str,
    pub at: DateTime<Utc>,
    /// Executor-local confirmation of the account, without its identity.
    pub session: Option<String>,
    pub models: Vec<Value>,
    /// What is left of the account's allowance, each window as `{label, remainingPercent,
    /// resetsAt}`. A window read during a run, rather than at this check, also carries
    /// `observedAt`.
    pub windows: Vec<Value>,
}
impl Inspection {
    pub(in crate::mira) fn new(account: &'static Account, state: &'static str) -> Self {
        Self {
            account,
            state,
            at: Utc::now(),
            session: None,
            models: vec![],
            windows: vec![],
        }
    }
}

pub(in crate::mira) trait Runtime {
    /// The model the deployment pins, when it pins one.
    fn configured_model(&self) -> Option<&str>;
    /// Read each account's sign-in state, models and remaining allowance, and hand each
    /// account to `publish` once it is read, so a slow check holds back no other account.
    /// Each account is ready on its own: one that is signed out holds back only its own
    /// models.
    async fn inspect(&self, publish: &impl Fn(Inspection));
    /// The account that runs `model`, whether or not it offers the model right now.
    fn account(&self, model: &str) -> &'static Account;
    /// Advance a sign-in the operator requested. `true` when one was handled, so the
    /// account is worth inspecting again.
    async fn login_next(&self, pool: &PgPool, worker: Uuid) -> Result<bool, Error>;
    /// Carry a claimed run to an outcome, writing what the model says into `reply`. An
    /// interactive run keeps its activity in `progress`, saves the provider's own tool
    /// calls with `tools::receipt`, and takes the operator's updates from `guidance`
    /// while it works.
    async fn report(
        &self,
        pool: &PgPool,
        claim: &Claim,
        reply: &mut Reply,
    ) -> Result<Outcome, Error>;
    /// Run one isolated review with no tools, session or permission to change the work.
    async fn review(
        &self,
        provider: &str,
        model: &str,
        instructions: &str,
        request: &str,
    ) -> Result<String, Error>;
    /// Remove provider state that no conversation or run refers to any longer.
    async fn cleanup(&self, pool: &PgPool) -> Result<(), Error>;
}

/// A single model request. Cached input is part of input and never counted twice.
#[derive(Clone, Copy)]
pub(in crate::mira) struct Usage {
    pub total: i64,
    pub input: Option<i64>,
    pub output: Option<i64>,
    pub cached: Option<i64>,
}

/// The lifetime of a cumulative provider counter. A thread can predate this run.
pub(in crate::mira) enum Counter<'a> {
    Thread(&'a str, i64),
    Message(&'a str),
}

impl Usage {
    // Attribute only what we actually saw. Never charge the first observation
    // for a thread's earlier turns. A message delta includes its prior output,
    // and the window can arrive again after the last delta.
    fn accumulate(
        &self,
        previous: &Value,
        current: &mut Value,
        counter: Counter<'_>,
    ) -> bool {
        let (key, thread) = match counter {
            Counter::Thread(id, total) => (id, Some(total)),
            Counter::Message(id) => (id, None),
        };
        current["threadTokens"] = json!(thread);
        current["counter"] = json!(crate::ops::sha256(key.as_bytes()));
        let same_model = previous["model"] == current["model"]
            && previous["provider"] == current["provider"];
        let accumulated = if same_model {
            previous["reportedTokens"].as_i64().unwrap_or(0)
        } else {
            0
        };
        let mut delta = self.total;
        if same_model && previous["counter"] == current["counter"] {
            let change = if let Some(thread) = thread {
                thread - previous["threadTokens"].as_i64().unwrap_or(0)
            } else {
                self.total - previous["contextTokens"].as_i64().unwrap_or(0)
            };
            if change < 0 {
                return false;
            }
            delta = delta.min(change);
        }
        let Some(total) = accumulated.checked_add(delta) else {
            return false;
        };
        current["reportedTokens"] = json!(total);
        true
    }
    /// Keep the same bounded observation per run. Do not infer a breakdown from a
    /// thread total, or expose inconsistent counters as disjoint slices.
    pub(in crate::mira) async fn save(
        self,
        pool: &PgPool,
        claim: &Claim,
        turn: &str,
        window: Option<i64>,
        counter: Counter<'_>,
        compact_at: Option<u64>,
    ) -> Result<(), Error> {
        if claim.peer.is_some() {
            return Ok(());
        }
        let mut value = json!({"contextTokens":self.total,"contextWindow":window,
            "provider":claim.provider,"model":claim.model,"reportedAt":Utc::now().to_rfc3339(),
            "compactAt":compact_at});
        if let (Some(input), Some(output)) = (self.input, self.output)
            && input >= 0
            && output >= 0
            && input.checked_add(output) == Some(self.total)
        {
            value["inputTokens"] = json!(input);
            value["outputTokens"] = json!(output);
            value["cachedInputTokens"] =
                json!(self.cached.filter(|v| (0..=input).contains(v)));
        }
        let mut tx = pool.begin().await?;
        let previous=sqlx::query_scalar::<_,Value>(
            "SELECT coalesce(usage,'{}'::jsonb) FROM mira_runs WHERE id=$1 AND owner=$2 AND lease_token=$3
              AND state='running' AND provider_turn=$4 AND NOT cancel_requested AND lease_expires_at>clock_timestamp() FOR UPDATE")
            .bind(claim.id).bind(&claim.owner).bind(claim.token).bind(turn).fetch_optional(&mut *tx).await?;
        if !previous.is_some_and(|prior| self.accumulate(&prior, &mut value, counter)) {
            return Ok(());
        }
        sqlx::query("UPDATE mira_runs SET usage=$1 WHERE id=$2 AND owner=$3 AND lease_token=$4
            AND state='running' AND provider_turn=$5 AND NOT cancel_requested AND lease_expires_at>clock_timestamp()")
            .bind(value).bind(claim.id).bind(&claim.owner).bind(claim.token).bind(turn)
            .execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
}
