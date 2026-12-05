//! Serialized maintenance results returned by the operations service.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum ControllerPhase {
    Refused,
    Submitted,
    Unverified,
    Verified,
    Waiting,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct ControllerStatus {
    label: String,
    phase: ControllerPhase,
    started: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum BatchPhase {
    Attention,
    Complete,
    Running,
    Waiting,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct FollowUp {
    target: String,
    label: String,
    reason: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct ActiveStep {
    target: String,
    message: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct RestartBatch {
    id: String,
    phase: BatchPhase,
    requested_at: String,
    total: i64,
    completed: i64,
    skipped: i64,
    skipped_services: Vec<FollowUp>,
    failed: i64,
    not_attempted: i64,
    follow_up: Vec<FollowUp>,
    pending: i64,
    active: Option<String>,
    active_steps: Vec<ActiveStep>,
}
