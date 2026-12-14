//! Serialized releases results returned by the operations service.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum PolicyMode {
    Manual,
    Minor,
    Patch,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Window {
    start: String,
    minutes: i64,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct DeploymentPolicy {
    target: String,
    revision: String,
    version: i64,
    mode: PolicyMode,
    window: Window,
    paused: bool,
    reason: Option<String>,
    until: Option<f64>,
    configuration_changed: bool,
    time_zone: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Repair {
    can_stop: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum PublicationState {
    Failed,
    Publishing,
    Unverified,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Publication {
    version: String,
    state: PublicationState,
    build_url: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Target {
    id: String,
    label: String,
    policy: DeploymentPolicy,
    version: Option<String>,
    revision: Option<String>,
    repair: Option<Repair>,
    publication: Option<Publication>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Deployment {
    id: String,
    target: String,
    version: String,
    state: String,
    phase: String,
    message: Option<String>,
    active: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Deployments {
    targets: Vec<Target>,
    history: Vec<Deployment>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum UpdateState {
    Available,
    Current,
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Dependency {
    id: String,
    name: String,
    url: String,
    pinned: String,
    available: Option<String>,
    status: UpdateState,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct DependencyInventory {
    fingerprint: String,
    items: Vec<Dependency>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum PendingState {
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct PendingDependency {
    id: String,
    name: String,
    pinned: String,
    url: String,
    available: (),
    status: PendingState,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Dependencies {
    configured: bool,
    snapshot: Option<super::Observation<DependencyInventory>>,
    pending: Vec<PendingDependency>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct WorkerVersion {
    version: String,
    online: bool,
    heartbeat_at: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct AuthVersion {
    name: String,
    version: String,
    image: String,
    captured_at: String,
    stale: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct MiraVersion {
    version: String,
    ready: bool,
    online: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum PairingState {
    Paired,
    Pending,
    Revoked,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Computer {
    id: String,
    label: String,
    version: i64,
    state: PairingState,
    platform: Option<String>,
    companion_version: Option<String>,
    paired_at: Option<String>,
    expires_at: String,
    last_seen_at: Option<String>,
    connected: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum ImageRole {
    Auth,
    Dashboard,
    Mira,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Image {
    app: ImageRole,
    reference: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum PlatformName {
    #[serde(rename = "linux/amd64")]
    LinuxAmd64,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(super) enum RuntimeRole {
    CodeCheck,
    MiraBrowser,
    MiraBrowserProxy,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct RuntimeImage {
    app: RuntimeRole,
    reference: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Runtime {
    version: String,
    revision: String,
    platform: PlatformName,
    images: Vec<RuntimeImage>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct ComputerRelease {
    version: String,
    revision: String,
    size: f64,
    sha256: String,
    url: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Release {
    repository: String,
    version: String,
    revision: String,
    images: Vec<Image>,
    tests: String,
    verified: bool,
    url: String,
    build_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    auth_schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    dashboard_schema: Option<String>,
    browser: Option<Runtime>,
    code: Option<Runtime>,
    computer: Option<ComputerRelease>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Releases {
    configured: bool,
    dashboard: String,
    workers: Vec<WorkerVersion>,
    auth: Vec<AuthVersion>,
    mira: Option<MiraVersion>,
    computers_available: bool,
    computers: Vec<Computer>,
    release: Option<super::Observation<Release>>,
}
