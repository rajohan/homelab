//! Serialized updates results returned by the operations service.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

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
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Updates {
    items: Vec<ListedUpdate>,
    stale: bool,
    next_sort_cursor: Option<super::TableCursor>,
    next_cursor: Option<String>,
}
