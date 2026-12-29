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
    /// Edge brings the confirmed terms back by itself once its checks pass.
    resumes: bool,
    /// The blocking that ended had been confirmed, so its end is a gap to what the
    /// operator wants. A trial that ended is not.
    confirmed: bool,
}

/// What Traefik answered on one selected name during the trial, by where the request
/// came from. Only a request from outside the homelab is evidence for a visitor.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Tried {
    host: String,
    answered: u64,
    redirected: u64,
    /// Requests from the homelab's own networks and addresses.
    inside: u64,
    last_outside_at: Option<DateTime<Utc>>,
}

/// The terms Edge enforces. They exist only outside Observe.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Terms {
    hosts: Vec<String>,
    scenarios: Vec<String>,
    /// The external lists whose addresses are refused.
    lists: Vec<String>,
    ban_minutes: i64,
    /// Only detections made after this moment can block.
    since: DateTime<Utc>,
    /// When an unconfirmed trial returns to Observe.
    deadline: Option<DateTime<Utc>>,
    /// When Traefik last answered from the current route file. It says nothing about
    /// Auth or the dashboard.
    route_confirmed_at: Option<DateTime<Utc>>,
    tried: Vec<Tried>,
    actor: String,
}

/// The last time Edge asked Auth and the dashboard through Traefik: before and after an
/// activation, at its confirmation and before blocking comes back by itself. Each has
/// to answer its health check as itself, and their sign-in pages have to lead to each
/// other. Nobody signs in for it, and a public app that answers never moves it.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Administration {
    checked_at: DateTime<Utc>,
    /// What was wrong with the first answer that was. Nothing when all were right.
    failure: Option<String>,
}

/// The terms an operator confirmed after a trial, kept apart from what Edge enforces.
/// They end with a chosen Observe, the emergency stop and every cause that is not an
/// ordinary restart.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct Policy {
    pub hosts: Vec<String>,
    pub scenarios: Vec<String>,
    pub lists: Vec<String>,
    pub ban_minutes: i64,
    confirmed_at: DateTime<Utc>,
    actor: String,
}

/// Block was confirmed and Edge is in Observe.
#[derive(Serialize, Deserialize, JsonSchema)]
struct Divergence {
    since: DateTime<Utc>,
    reason: String,
    /// Edge closes the gap by itself once nothing is left in `waiting`.
    resumes: bool,
    waiting: Vec<String>,
    /// `wait` when Edge resumes by itself, `activate` when an operator has to confirm
    /// Block again.
    action: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct Scenario {
    name: String,
    label: String,
    description: String,
    /// Whether a detection of this kind can block. One that cannot only reports.
    blocks: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Limits {
    blocks: u32,
    exemptions: u32,
    /// How many listed addresses one route can refuse.
    listed: u32,
    ban_minutes: [i64; 2],
    exempt_minutes: [i64; 2],
    trial_minutes: i64,
}

/// One thing the feature needs on Edge, and who can provide it.
#[derive(Serialize, Deserialize, JsonSchema)]
struct Step {
    key: String,
    label: String,
    done: bool,
    /// `setup` is the setup action here, `host-files` the approval of Edge's host
    /// files, `updates` the Updates page and `wait` nobody.
    action: Option<String>,
    detail: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct Setup {
    complete: bool,
    steps: Vec<Step>,
}

/// One source of addresses CrowdSec received: its community list or a list the Console
/// account subscribes to.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Source {
    key: String,
    name: String,
    addresses: u64,
    /// Entries that name a network. Edge refuses single addresses only.
    ranges: u64,
    other: u64,
    updated_at: Option<DateTime<Utc>>,
    until: Option<DateTime<Utc>>,
    /// The active trial or blocking policy includes this list.
    confirmed: bool,
    /// Addresses Edge would refuse, addresses it never blocks and addresses beyond the
    /// limit. Absent for lists outside the active scope or when protections are unknown.
    eligible: Option<u64>,
    protected: Option<u64>,
    over: Option<u64>,
}

/// The optional connection to CrowdSec's Central API, and what it brought.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Central {
    registered: bool,
    /// This run of CrowdSec got the registration. It starts without it when the
    /// Central API does not accept the sign-in.
    connected: bool,
    checked_at: Option<DateTime<Utc>>,
    reached: Option<bool>,
    reached_at: Option<DateTime<Utc>>,
    /// The Console counts this CrowdSec as part of an account.
    enrolled: bool,
    plan: String,
    retried_at: Option<DateTime<Utc>>,
    restarts: u8,
    /// Every Console option that shares something is off. Nothing when unreadable.
    sharing_off: Option<bool>,
    read_at: Option<DateTime<Utc>>,
    failed_at: Option<DateTime<Utc>>,
    /// Decisions of an origin Edge does not use.
    foreign: u64,
    limit: u32,
    /// Listed addresses the block route refuses right now.
    enforced: u64,
    published_at: Option<DateTime<Utc>>,
    sources: Vec<Source>,
}

/// Requests from one listed address on one selected name. `refused` of them were
/// refused; the others were counted while that list was not enforced.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Hit {
    client: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    country: Option<String>,
    source: String,
    host: String,
    first_at: DateTime<Utc>,
    last_at: DateTime<Utc>,
    requests: u64,
    refused: u64,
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
    /// Requests refused for a block Edge made from its own detection.
    rejected: u64,
    /// Requests refused because an external list names the client.
    listed: u64,
    /// Requests from a listed client that were served: Observe, or a list that is not
    /// confirmed.
    matched: u64,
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
    /// Outside the blocking scope an operator confirmed.
    OutsideScope,
    /// Detected before blocking was confirmed. Such a detection never blocks later.
    BeforeBlock,
    /// The trusted proxies or the homelab's own addresses were not known.
    Unverified,
    Full,
    /// The events were counted in the /64 of an IPv6 client and no single address sent
    /// enough of them, so nobody is blocked.
    NoSingleAddress,
    /// A detection that only reports. No block is made for it in any mode.
    ReportOnly,
}

/// How the events CrowdSec keeps of one alert were spread over the /64 of an IPv6
/// client, which is what they were counted in.
#[derive(Serialize, Deserialize, JsonSchema)]
struct Counted {
    network: String,
    /// How many events CrowdSec keeps of the alert.
    kept: u64,
    /// How many addresses of the network they came from.
    addresses: u64,
    /// How many of them the client of the detection sent. Nothing when the detection
    /// names no single address.
    sent: u64,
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
    /// Report-only Hub alert for the same sign-in burst, if there was one.
    hub: Option<u64>,
    at: DateTime<Utc>,
    scenario: String,
    /// The one address a block names. A detection without one has here the /64 its
    /// events were counted in.
    client: String,
    /// Estimated country of the single public address, never the network.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    country: Option<String>,
    events: u64,
    host: String,
    outcome: Verdict,
    shield: Option<Shield>,
    /// For an IPv6 client, the /64 the events were counted in.
    counted: Option<Counted>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub(in crate::ops) struct Block {
    client: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    country: Option<String>,
    alert: u64,
    scenario: String,
    host: String,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
    /// Requests Traefik refused for this block.
    rejected: u64,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub(in crate::ops) struct Exemption {
    pub client: String,
    at: DateTime<Utc>,
    /// Nothing for an exemption that lasts until an operator removes it.
    pub until: Option<DateTime<Utc>>,
    actor: String,
    pub reason: String,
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
    /// Made up once by each installation of the feature on Edge. A new one means
    /// Edge was set up again without its saved state.
    pub installation: String,
    /// Counts mode changes. A change reviewed against an older one is refused.
    pub revision: u64,
    /// What Traefik can refuse right now, whatever was asked for.
    pub actual: Mode,
    requested: Option<Requested>,
    /// The last return to Observe that nobody chose, and why.
    returned: Option<Returned>,
    /// Block was confirmed and Edge is in Observe.
    divergence: Option<Divergence>,
    /// Set by the console command on Edge. Blocking stays off until an operator
    /// acknowledges it in a new activation.
    emergency_stop: bool,
    /// Which stop it is: the moment it was set, as Edge wrote it down. An activation
    /// names it, so that it lifts the stop the operator saw and no later one.
    #[serde(default)]
    emergency_stop_at: Option<String>,
    terms: Option<Terms>,
    administration: Option<Administration>,
    pub policy: Option<Policy>,
    eligible_hosts: Vec<String>,
    scenarios: Vec<Scenario>,
    limits: Limits,
    setup: Setup,
    health: Health,
    coverage: Vec<Coverage>,
    central: Central,
    traffic: Traffic,
    detections: Vec<Detection>,
    /// The blocks Traefik can refuse with right now.
    pub blocks: Vec<Block>,
    /// Blocks Edge keeps while it is in Observe and waits to bring confirmed blocking
    /// back. They refuse nobody, and come back with the terms until the expiry they had.
    kept_blocks: Vec<Block>,
    hits: Vec<Hit>,
    pub exemptions: Vec<Exemption>,
    history: Vec<Entry>,
}

impl Status {
    pub(in crate::ops) fn connected(&self) -> bool {
        self.central.registered && self.central.connected
    }

    /// Recompute optional display data locally on the worker. A network or a
    /// protected address must not be mistaken for a visitor's location.
    pub(in crate::ops) fn locate(&mut self, lookup: impl Fn(&str) -> Option<String>) {
        for row in &mut self.detections {
            row.country = if row.shield.is_some() {
                None
            } else {
                lookup(&row.client)
            };
        }
        for row in self.blocks.iter_mut().chain(&mut self.kept_blocks) {
            row.country = lookup(&row.client);
        }
        for row in &mut self.hits {
            row.country = lookup(&row.client);
        }
    }

    /// Edge names what is missing by code. The operator reads sentences.
    pub(in crate::ops) fn explain(&mut self) {
        let waiting = self
            .divergence
            .iter_mut()
            .flat_map(|gap| gap.waiting.iter_mut());
        for missing in self.health.missing.iter_mut().chain(waiting) {
            *missing = homelab_versions::update_failure("edge-security-control", missing)
                .unwrap_or(
                    "Edge reported a condition this dashboard version does not know.",
                )
                .to_owned();
        }
    }

    /// How many listed addresses the block route refuses.
    pub(in crate::ops) fn listed(&self) -> u64 {
        self.central.enforced
    }

    /// Whether every step of the setup on Edge is done.
    pub(in crate::ops) fn ready(&self) -> bool {
        self.setup.complete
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
    /// Install CrowdSec on Edge and start the feature's units. Safe to repeat.
    Setup,
    /// Register CrowdSec with its Central API, or sign in to it anew.
    Connect,
    /// Remove that registration from Edge with everything it brought.
    Disconnect,
    /// Take over exemptions an earlier installation of Edge held.
    Restore,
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
    /// The selected names nobody outside the homelab asked for during the trial.
    pub untried: Option<Vec<String>>,
    /// No selected name is refused any more.
    pub open: Option<bool>,
    /// Traefik answered, so `open` is its answer and not its silence.
    pub answered: Option<bool>,
    pub client: Option<String>,
    /// The blocks the change ended: on the lifted address, or on restored exemptions.
    pub lifted: Option<Vec<Block>>,
    /// The external list that names the address, when one does.
    pub list: Option<String>,
    /// The address is exempt after the change.
    pub exempt: Option<bool>,
    pub exempt_until: Option<DateTime<Utc>>,
    /// Traefik confirmed that the address, or every restored exemption, is no longer
    /// refused.
    pub effective: Option<bool>,
    checks: Option<Vec<Check>>,
    pub removed: Option<bool>,
    /// What the setup installed, and whether every step is done after it.
    pub installed: Option<Vec<String>>,
    pub complete: Option<bool>,
    /// The connection to the Central API after the change.
    pub registered: Option<bool>,
    pub reached: Option<bool>,
    pub enrolled: Option<bool>,
    pub restarted: Option<bool>,
    /// Exemptions taken over from an earlier installation, and those left out.
    pub restored: Option<u32>,
    pub skipped: Option<u32>,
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
    /// The prerequisite for the first scheduled read, while it is still missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup_hint: Option<&'static str>,
    /// A connected, unpaused worker accepts changes from a verified operator.
    pub controls: bool,
    /// A change is queued or running.
    pub busy: bool,
    pub captured_at: Option<DateTime<Utc>>,
    /// The status is older than three minutes. Edge returns to Observe by itself when
    /// the reads stop for five.
    pub stale: bool,
    /// Whether Edge answered the newest read. Nothing before the first one finished.
    pub answered: Option<bool>,
    pub status: Option<Status>,
    pub change: Option<Change>,
    /// The operator's choices as the dashboard keeps them. They belong to an earlier
    /// installation of Edge while `installation` differs from the status: then its
    /// exemptions wait for an operator to restore them or put them aside.
    pub kept: Option<Kept>,
}

/// An exemption as the dashboard keeps it for an Edge that is set up again.
#[derive(Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in crate::ops) struct KeptExemption {
    pub client: String,
    pub until: Option<DateTime<Utc>>,
    pub reason: String,
}

/// The operator's choices on one installation of Edge: who is exempt, and the terms
/// last confirmed. No block, detection or mode is kept, so nothing old can block.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct Kept {
    pub installation: String,
    pub kept_at: DateTime<Utc>,
    pub exemptions: Vec<KeptExemption>,
    pub hosts: Vec<String>,
    pub scenarios: Vec<String>,
    pub lists: Vec<String>,
    pub ban_minutes: Option<i64>,
}
