//! What the executor needs from a model provider. Queueing, leases, budgets, tool
//! authority and the stored conversation belong to Mira; a runtime signs in, reports
//! what the account can use, and carries one claimed run to an outcome.

pub(in crate::mira) mod input;
mod reply;
pub(in crate::mira) mod tools;
pub(in crate::mira) mod visual;
pub(in crate::mira) use reply::Reply;

use super::executor::leases::{Claim, Outcome};
use crate::Error;
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

/// What a provider account can do right now.
pub(in crate::mira) struct Inspection {
    /// `connected`, `disconnected`, `expired` or `error`.
    pub state: &'static str,
    pub at: DateTime<Utc>,
    pub models: Vec<Value>,
    pub quotas: Vec<Value>,
}
impl Inspection {
    pub(in crate::mira) fn new(state: &'static str) -> Self {
        Self {
            state,
            at: Utc::now(),
            models: vec![],
            quotas: vec![],
        }
    }
}

pub(in crate::mira) trait Runtime {
    /// The model the deployment pins, when it pins one.
    fn configured_model(&self) -> Option<&str>;
    /// Read the account's sign-in state, models and remaining allowance.
    async fn inspect(&self) -> Inspection;
    /// Advance a sign-in the operator requested. `true` when one was handled, so the
    /// account is worth inspecting again.
    async fn login_next(&self, pool: &PgPool, worker: Uuid) -> Result<bool, Error>;
    /// Carry a claimed run to an outcome, writing what the model says into `reply`.
    async fn report(
        &self,
        pool: &PgPool,
        claim: &Claim,
        reply: &mut Reply,
    ) -> Result<Outcome, Error>;
    /// Remove provider state that no conversation or run refers to any longer.
    async fn cleanup(&self, pool: &PgPool) -> Result<(), Error>;
}
