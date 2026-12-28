//! The Edge security status as the worker read it, and what the dashboard and Mira
//! are given. The worker stores only what parses as these types.

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(in crate::ops) enum Mode {
    /// Detections are recorded and nothing is refused.
    Observe,
    /// Blocking until the operator confirms it or the deadline returns to Observe.
    Trial,
    Block,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Requested {
    mode: Mode,
    at: DateTime<Utc>,
    actor: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Returned {
    at: DateTime<Utc>,
    reason: String,
}

/// The confirmed terms of blocking. They exist only outside Observe.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Terms {
    hosts: Vec<String>,
    scenarios: Vec<String>,
    ban_minutes: i64,
    /// Only detections made after this moment can block.
    since: DateTime<Utc>,
    /// When an unconfirmed trial returns to Observe.
    deadline: Option<DateTime<Utc>>,
    /// When Traefik last answered from the current route file.
    verified_at: Option<DateTime<Utc>>,
    /// Requests Traefik served on the selected names since blocking started.
    served: u64,
    actor: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct Scenario {
    name: String,
    label: String,
    description: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Limits {
    blocks: u32,
    ban_minutes: [i64; 2],
    exempt_minutes: [i64; 2],
    trial_minutes: i64,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Health {
    /// The last run of the independent return on Edge.
    guard_at: Option<DateTime<Utc>>,
    agent_at: Option<DateTime<Utc>>,
    detector_at: Option<DateTime<Utc>>,
    detector_failed_at: Option<DateTime<Utc>>,
    /// CrowdSec records that are not Edge detections, such as manual or imported ones.
    ignored_records: u64,
    addresses_at: Option<DateTime<Utc>>,
    /// Since when a removed block route has not been confirmed gone from Traefik.
    lingering_since: Option<DateTime<Utc>>,
    /// What must hold before blocking can start, in words for the operator.
    missing: Vec<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Coverage {
    source: String,
    available: bool,
    last_at: Option<DateTime<Utc>>,
    detail: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct Hour {
    hour: DateTime<Utc>,
    requests: u64,
    rejected: u64,
    /// Requests whose log line named no single client.
    unattributed: u64,
    detections: u64,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Route {
    name: String,
    requests: u64,
    last_at: DateTime<Utc>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Traffic {
    read_at: Option<DateTime<Utc>>,
    failed_at: Option<DateTime<Utc>>,
    last_event_at: Option<DateTime<Utc>>,
    /// When log lines were last skipped, so counts since then are a lower bound.
    gap_at: Option<DateTime<Utc>>,
    hours: Vec<Hour>,
    routes: Vec<Route>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
enum Verdict {
    /// Observe: this client would have been blocked.
    WouldBlock,
    Blocked,
    AlreadyBlocked,
    /// An address that is never blocked.
    Shielded,
    Exempt,
    /// The log named no single client, so nobody is blocked.
    UnknownClient,
    /// Not on a selected name, or not a detection the operator confirmed.
    OutsideScope,
    /// Detected before blocking was confirmed. Such a detection never blocks later.
    BeforeBlock,
    /// The trusted proxies or the homelab's own addresses were not known.
    Unverified,
    Full,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
enum Shield {
    Internal,
    Intermediary,
    Own,
    Unroutable,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct Detection {
    alert: u64,
    at: DateTime<Utc>,
    scenario: String,
    client: String,
    events: u64,
    host: String,
    outcome: Verdict,
    shield: Option<Shield>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub(in crate::ops) struct Block {
    client: String,
    alert: u64,
    scenario: String,
    host: String,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
    /// Requests Traefik refused for this block.
    rejected: u64,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct Exemption {
    client: String,
    at: DateTime<Utc>,
    until: DateTime<Utc>,
    actor: String,
    reason: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct Entry {
    at: DateTime<Utc>,
    actor: String,
    action: String,
    target: String,
    reason: String,
    outcome: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct Status {
    pub checked_at: DateTime<Utc>,
    /// Counts mode changes. A change reviewed against an older one is refused.
    pub revision: u64,
    /// What Traefik can refuse right now, whatever was asked for.
    pub actual: Mode,
    requested: Option<Requested>,
    /// The last automatic return to Observe and why.
    returned: Option<Returned>,
    /// Set by the console command on Edge. Blocking stays off until an operator
    /// acknowledges it in a new activation.
    emergency_stop: bool,
    terms: Option<Terms>,
    eligible_hosts: Vec<String>,
    scenarios: Vec<Scenario>,
    limits: Limits,
    health: Health,
    coverage: Vec<Coverage>,
    traffic: Traffic,
    detections: Vec<Detection>,
    pub blocks: Vec<Block>,
    exemptions: Vec<Exemption>,
    history: Vec<Entry>,
}

impl Status {
    /// Edge names what is missing by code. The operator reads sentences.
    pub(in crate::ops) fn explain(&mut self) {
        for missing in &mut self.health.missing {
            *missing = homelab_versions::update_failure("edge-security-control", missing)
                .unwrap_or(
                    "Edge reported a condition this dashboard version does not know.",
                )
                .to_owned();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(in crate::ops) enum Action {
    Activate,
    Confirm,
    Observe,
    Unblock,
    Unexempt,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct Check {
    check: String,
    ok: bool,
    detail: String,
}

/// What Edge measured after a change. Each action fills its own fields.
#[derive(Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct Measured {
    pub trial_until: Option<DateTime<Utc>>,
    pub served: Option<u64>,
    /// No selected name is refused any more.
    pub open: Option<bool>,
    /// Traefik answered, so `open` is its answer and not its silence.
    pub answered: Option<bool>,
    pub client: Option<String>,
    pub lifted: Option<Vec<Block>>,
    pub exempt_until: Option<DateTime<Utc>>,
    /// Traefik confirmed that the address is no longer refused.
    pub effective: Option<bool>,
    checks: Option<Vec<Check>>,
    pub removed: Option<bool>,
}

/// The last change a verified operator made, with what Edge answered.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct Change {
    /// The job that carried it.
    pub id: Uuid,
    pub action: Action,
    pub at: DateTime<Utc>,
    /// Why Edge refused it, when it did.
    pub refused: Option<String>,
    pub measured: Option<Measured>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct Overview {
    /// A connected worker reads Edge. Without one there is no status and no control.
    pub configured: bool,
    /// A connected, unpaused worker accepts changes from a verified operator.
    pub controls: bool,
    /// A change is queued or running.
    pub busy: bool,
    pub captured_at: Option<DateTime<Utc>>,
    /// The status is older than three minutes. Edge returns to Observe by itself when
    /// the reads stop for five.
    pub stale: bool,
    pub status: Option<Status>,
    pub change: Option<Change>,
}
