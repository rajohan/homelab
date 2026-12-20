//! Serialized updates results returned by the operations service.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum UpdateKind {
    Application,
    Container,
    Os,
    Runtime,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Platform {
    os: String,
    architecture: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    variant: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct UpdateItem {
    id: String,
    name: String,
    kind: UpdateKind,
    installed: String,
    available: Option<String>,
    status: super::releases::UpdateState,
    security: bool,
    held: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "crate::ops::updates::feeds::Upstream")]
    release: Option<crate::ops::updates::feeds::Upstream>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pinned: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    available_image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    installed_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    available_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    digest_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    candidate_verified: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    available_checksum: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    image_tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Platform")]
    platform: Option<Platform>,
    /// The release the vendor's update server offers this installation, as its host
    /// asked: null when it offers none. Missing when the host could not ask.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    offered: Option<Option<String>>,
    /// A newer published release that the vendor's update server does not offer this
    /// installation yet. It becomes available when the vendor's rollout reaches it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    rollout: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Change {
    Digest,
    Major,
    Minor,
    Patch,
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct Control {
    target: String,
    revision: String,
    change: Change,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("const" = true))]
    #[schemars(with = "bool")]
    latest_only: Option<bool>,
    allowed: bool,
    reason: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct UpdatePlan {
    source: String,
    source_label: String,
    item: UpdateItem,
    control: Control,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct RestartObservation {
    required: Option<bool>,
    observed_at: String,
    stale: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Report {
    captured_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reboot_required: Option<Option<bool>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    reboot_observed_at: Option<String>,
    repository_metadata_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    apt_observed_at: Option<String>,
    complete: bool,
    covered_kinds: Vec<UpdateKind>,
    available: i64,
    security: i64,
    unknown: i64,
    total: i64,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct UpdateSource {
    id: String,
    label: String,
    stale: bool,
    restart: Option<RestartObservation>,
    report: Option<Report>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct ListedUpdate {
    #[serde(flatten)]
    base: UpdateItem,
    control: Option<Control>,
    manual_review: bool,
    /// Why the automatic scheduler is waiting, skipping or considering this update.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    automatic_reason: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Updates {
    items: Vec<ListedUpdate>,
    stale: bool,
    next_cursor: Option<super::TableCursor>,
}

/// What `homelab-host host-files` reports for one host. Anything else it prints is ignored.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct HostFiles {
    pub tool_version: Option<String>,
    pub catalog: Option<String>,
    pub managed_files: Option<u32>,
    /// Aggregate metadata only. No paths or secret contents leave the host.
    pub external_inputs_present: Option<bool>,
    pub runtime_secrets_present: Option<bool>,
    /// A previous apply may still need a reload even when every file matches.
    pub apply_pending: Option<bool>,
    /// Files that differ from the release and that an apply writes.
    #[serde(default)]
    pub changed: Vec<String>,
    /// Retired files that an apply removes.
    #[serde(default)]
    pub removed: Vec<String>,
    /// Changed or guarded files that do not exist on the host yet.
    #[serde(default)]
    pub missing: Vec<String>,
    /// Guarded files that differ and need an operator's approval.
    #[serde(default)]
    pub guarded: Vec<String>,
    /// Guarded files with an earlier copy to return to.
    #[serde(default)]
    pub restorable: Vec<String>,
    /// Units an apply enables and starts.
    #[serde(default)]
    pub not_enabled: Vec<String>,
    /// Units that still run with the files of an earlier release.
    #[serde(default)]
    pub restart_required: Vec<String>,
    /// The invocation of each of those that waits, once systemd has read the new files.
    /// Read for the automatic restart, neither kept nor shown.
    #[serde(default, skip_serializing)]
    #[schemars(skip)]
    pub restart_invocations: BTreeMap<String, String>,
    /// Accounts no release uses any more.
    #[serde(default)]
    pub retired_accounts: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct HostConfiguration {
    /// Compare with the dashboard release even when a stored observation predates it.
    pub desired_version: &'static str,
    /// Unknown when the host is absent from this release or no digest was reported.
    pub catalog_match: Option<bool>,
    pub source: String,
    pub label: String,
    /// The most recent check succeeded within the same window required for a change.
    pub current: bool,
    /// When the host was last asked, whether or not it answered.
    pub checked_at: Option<chrono::DateTime<chrono::Utc>>,
    /// When the host last answered with `report`.
    pub reported_at: Option<chrono::DateTime<chrono::Utc>>,
    pub error: Option<String>,
    pub report: Option<HostFiles>,
    /// The host shares a critical service with another one, which has to answer
    /// before this host is changed.
    pub critical: bool,
    /// Units of `report.restartRequired` that the worker depends on and that Proxmox
    /// restarts while jobs are paused.
    pub proxmox_restarts: Vec<String>,
}
