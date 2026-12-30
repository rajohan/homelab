//! What CrowdSec detected on the public apps, and whether Edge refuses anyone for it.
//! The worker reads Edge's own status once a minute, and that read is also the contact
//! Edge requires to keep blocking. A change is one job that only a signed-in operator
//! can queue. Edge decides it, measures it in Traefik and answers what is true.
//! Nothing here can block: without this integration, or with the dashboard down, Edge
//! stays in Observe or returns there by itself.
use super::{
    audit, host, lock_queue, object,
    registry::{self, Definition},
    responses::{
        self,
        security::{
            Action, Change, Kept, KeptExemption, Measured, Mode, Overview, Status,
        },
    },
    runtime::{Completion, Registry, backups::control::connection, claims::Claim},
    updates::config::{self, Target},
};
use crate::Error;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use std::{net::IpAddr, time::Duration};
use uuid::Uuid;

mod country;
pub(super) mod requests;

pub(super) const STATUS: &str = "security.status";
pub(super) const CONTROL: &str = "security.control";
const SNAPSHOT: &str = "security.edge";
/// The operator's choices, kept in the dashboard's database so that they outlive Edge.
const KEPT: &str = "security.kept";
/// Both jobs hold this, so a read never runs across a change.
const LEASE: &str = "snapshot:security";
const UNAVAILABLE: &str =
    "Edge security controls are not available on the current worker.";
const CHANGED: &str =
    "The security status changed or is out of date. Review it and try again.";
const BUSY: &str = "Another security change is in progress. Wait for it to end, then try again. A return to Observe is accepted meanwhile.";
const UNCONFIRMED: &str =
    "Edge did not confirm the change. Check the security status before trying again.";
const UNREADABLE: &str =
    "Edge answered with a security status this dashboard version cannot read.";

/// The worker's existing pinned connection to Edge. A worker that has one reads the
/// feature's status: what Edge still lacks comes back as a checklist, not as a setting
/// somebody has to remember.
fn edge() -> Result<Option<Target>, Error> {
    Ok(connection(&config::load()?.targets, "edge").cloned())
}

/// Only gate the very first read. Once Edge has answered, a release mismatch,
/// missing permission or lost connection must never silence its checks.
pub(super) async fn setup_hint(
    db: &mut PgConnection,
) -> Result<Option<&'static str>, Error> {
    let started: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT FROM operation_snapshots WHERE key=$1)")
            .bind(SNAPSHOT)
            .fetch_one(&mut *db)
            .await?;
    if started {
        return Ok(None);
    }
    super::updates::configuration::updater_setup(db, "edge").await
}

pub(super) fn register(entries: &mut Registry) -> Result<(), Error> {
    if edge()?.is_none() {
        return Ok(());
    }
    Definition {
        key: STATUS.into(),
        label: "Refresh Edge security status".into(),
        description:
            "Read detections, blocks and the mode from Edge. Edge returns to Observe when these reads stop."
                .into(),
        resource_class: "network".into(),
        capability: "alerts:refresh".into(),
        resource_keys: vec![LEASE.into()],
        timeout_ms: 60_000,
        attempt_limit: 1,
        retry_safe: true,
        interval_seconds: Some(60),
        admission: None,
    }
    .register(entries)?;
    Definition {
        key: CONTROL.into(),
        label: "Change Edge security".into(),
        description:
            "One operator-confirmed change on Edge: mode, block, exemption, setup or the connection to CrowdSec's Central API."
                .into(),
        resource_class: "network".into(),
        capability: "security:manage".into(),
        resource_keys: vec![LEASE.into()],
        // The setup downloads two programs and waits for CrowdSec to start.
        timeout_ms: 600_000,
        attempt_limit: 1,
        retry_safe: false,
        interval_seconds: None,
        admission: Some("integration".into()),
    }
    .register(entries)
}

/// One change as the operator confirmed it. Edge checks every value again.
#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Request {
    action: Action,
    reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hosts: Vec<String>,
    /// The external lists to refuse, as the status names them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lists: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ban_minutes: Option<i64>,
    /// The selected names the operator was shown as not asked for from outside.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    untried: Option<Vec<String>>,
    /// The emergency stop the operator was shown, as the status names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    emergency_acknowledged: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    client: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exempt_minutes: Option<i64>,
    /// Exempt the address until an operator removes the exemption.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    exempt_lasting: bool,
    /// With restore: take over the exemptions of the earlier installation. Without
    /// it the earlier installation's choices are only put aside.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    exemptions: bool,
}

impl Request {
    fn address(&self) -> Option<IpAddr> {
        self.client.as_deref()?.parse().ok()
    }

    /// Each action takes its own values and no others, so the queued record says
    /// exactly what was confirmed.
    fn check(&self) -> Result<(), Error> {
        let reason = self.reason.trim();
        let plain = !reason.is_empty()
            && self.reason.chars().count() <= 500
            && !self.reason.chars().any(char::is_control);
        let scope = !self.hosts.is_empty()
            && self.hosts.len() <= 16
            && self
                .hosts
                .iter()
                .all(|name| !name.is_empty() && name.len() <= 253);
        let names = |list: &[String], limit: usize| {
            list.len() <= limit
                && list
                    .iter()
                    .all(|name| !name.is_empty() && name.len() <= 253)
        };
        let unscoped = self.hosts.is_empty()
            && self.lists.is_empty()
            && self.ban_minutes.is_none()
            && self.emergency_acknowledged.is_none();
        let unaddressed = self.client.is_none()
            && self.exempt_minutes.is_none()
            && !self.exempt_lasting;
        // The actions that are not about the mode or one address take a reason only.
        let bare =
            unscoped && unaddressed && self.revision.is_none() && self.untried.is_none();
        let valid = plain
            && (self.exemptions <= (self.action == Action::Restore))
            && match self.action {
                Action::Activate => {
                    scope
                        && names(&self.lists, 16)
                        && self.revision.is_some()
                        && self.ban_minutes.is_some_and(|n| (5..=60).contains(&n))
                        && self.emergency_acknowledged.as_ref().is_none_or(|stop| {
                            stop.len() <= 64 && !stop.chars().any(char::is_control)
                        })
                        && unaddressed
                        && self.untried.is_none()
                }
                Action::Confirm => {
                    unscoped
                        && self.revision.is_some()
                        && unaddressed
                        && self.untried.as_ref().is_some_and(|list| names(list, 16))
                }
                Action::Observe
                | Action::Setup
                | Action::Connect
                | Action::Disconnect
                | Action::Restore => bare,
                Action::Unblock => {
                    unscoped
                        && self.revision.is_none()
                        && self.untried.is_none()
                        && self.address().is_some()
                        && self
                            .exempt_minutes
                            .is_none_or(|n| n == 0 || (5..=1440).contains(&n))
                        && !(self.exempt_lasting
                            && self.exempt_minutes.is_some_and(|n| n > 0))
                }
                Action::Unexempt => {
                    unscoped
                        && self.revision.is_none()
                        && self.untried.is_none()
                        && self.address().is_some()
                        && self.exempt_minutes.is_none()
                        && !self.exempt_lasting
                }
            };
        if valid {
            Ok(())
        } else {
            Err(Error::bad("Invalid security change."))
        }
    }

    fn label(&self) -> String {
        let client = self.client.as_deref().unwrap_or_default();
        match self.action {
            Action::Activate => "Start a blocking trial on Edge".into(),
            Action::Confirm => "Confirm blocking on Edge".into(),
            Action::Observe => "Return Edge to Observe".into(),
            Action::Unblock => format!("Lift the block on {client}"),
            Action::Unexempt => format!("Remove the exemption for {client}"),
            Action::Setup => "Set up security detection on Edge".into(),
            Action::Connect => "Connect CrowdSec on Edge to its Central API".into(),
            Action::Disconnect => {
                "Disconnect CrowdSec on Edge from its Central API".into()
            }
            Action::Restore if self.exemptions => {
                "Restore the exemptions of the earlier Edge".into()
            }
            Action::Restore => "Start without the earlier Edge's exemptions".into(),
        }
    }

    /// How long Edge gets. The setup downloads two programs, and a change of the
    /// connection starts CrowdSec again and waits for it.
    fn budget(&self) -> Duration {
        Duration::from_secs(match self.action {
            Action::Setup => homelab_versions::SECURITY_SETUP_WAIT,
            Action::Connect | Action::Disconnect => {
                homelab_versions::SECURITY_CONNECTION_WAIT
            }
            _ => 120,
        })
    }

    fn progress(&self) -> &'static str {
        match self.action {
            Action::Activate => {
                "Starting a blocking trial on Edge and checking that administration still answers."
            }
            Action::Confirm => "Confirming blocking on Edge.",
            Action::Observe => {
                "Returning Edge to Observe and checking that nothing is refused."
            }
            Action::Unblock => "Lifting the block and checking the effect in Traefik.",
            Action::Unexempt => "Removing the exemption on Edge.",
            Action::Setup => {
                "Installing what is missing on Edge and starting detection. Edge stays in Observe."
            }
            Action::Connect => {
                "Connecting CrowdSec to its Central API and starting it again."
            }
            Action::Disconnect => {
                "Removing the registration and every listed address from Edge."
            }
            Action::Restore => "Handing the earlier installation's exemptions to Edge.",
        }
    }
}

pub(super) fn schema(op: &str) -> Value {
    let request = json!({"type":"string","format":"uuid"});
    let reason = json!({"type":"string","minLength":1,"maxLength":500,"description":"Why, as it will stand in the security history."});
    match op {
        "ops_security_requests" => object(
            json!({
                "hour":{"type":"string","format":"date-time","description":"Start of a whole UTC hour in the last 24 chart hours."},
                "refused":{"type":"boolean","description":"Only refusals recorded by the local block or blocklist route. Other HTTP 403 responses are excluded."},
                "before":{"type":"string","pattern":"^[0-9a-f]{48}$","description":"Cursor from the preceding page."},
                "search":{"type":"string","maxLength":64,"pattern":"^[ -~]*$","description":"IP, public host, HTTP method or status, across the selected hour."}
            }),
            &["hour"],
        ),
        "ops_security_control" => {
            let change = object(
                json!({
                    "action":{"enum":["activate","confirm","unblock","unexempt","setup","connect","disconnect","restore"],"description":"activate starts a five-minute trial of blocking, confirm keeps it, unblock lifts the block on one address, unexempt removes an exemption. setup installs and starts detection on Edge and can be repeated. connect registers CrowdSec with its Central API or signs in anew, disconnect removes the registration with every listed address. restore decides what happens to the exemptions an earlier installation of Edge held."},
                    "reason":reason,
                    "revision":{"type":"integer","minimum":0,"description":"The revision of the reviewed status. Needed to activate and to confirm."},
                    "hosts":{"type":"array","minItems":1,"maxItems":16,"items":{"type":"string","minLength":1,"maxLength":253},"description":"The public names blocking applies to. Needed to activate."},
                    "lists":{"type":"array","maxItems":16,"items":{"type":"string","minLength":1,"maxLength":253},"description":"With activate: the external lists whose addresses are refused, by the keys the status gives them. None by default."},
                    "banMinutes":{"type":"integer","minimum":5,"maximum":60,"description":"How long one address stays blocked. Needed to activate."},
                    "untried":{"type":"array","maxItems":16,"items":{"type":"string","minLength":1,"maxLength":253},"description":"Needed to confirm: the selected names the reviewed status shows as not asked for from outside the homelab. Edge refuses the confirmation when it has no outside request for a name that is not listed here."},
                    "emergencyAcknowledged":{"type":"string","maxLength":64,"description":"With activate, when the emergency stop is set on Edge: the reviewed status's emergencyStopAt. The operator saw that stop and activates anyway. Another stop is not lifted."},
                    "client":{"type":"string","maxLength":45,"description":"One IPv4 or IPv6 address. Needed to unblock and to unexempt."},
                    "exemptMinutes":{"type":"integer","minimum":0,"maximum":1440,"description":"With unblock: keep new detections of the address from blocking for this long. 0 or 5 to 1440."},
                    "exemptLasting":{"type":"boolean","description":"With unblock: exempt the address until an operator removes the exemption. A list names an address again at every reading, so an address on an enforced list needs an exemption to be lifted."},
                    "exemptions":{"type":"boolean","description":"With restore: true takes over the exemptions of the earlier installation that have not run out, false puts them aside. Neither turns blocking on."}
                }),
                &["action", "reason"],
            );
            object(
                json!({"requestId":request,"change":change}),
                &["requestId", "change"],
            )
        }
        "ops_security_observe" => object(
            json!({"requestId":request,"reason":reason}),
            &["requestId", "reason"],
        ),
        _ => object(json!({}), &[]),
    }
}

/// Whether a connected worker reads Edge, whether one accepts changes, and whether a
/// change is under way.
async fn availability(db: &mut PgConnection) -> Result<(bool, bool, bool), Error> {
    Ok(sqlx::query_as(with_worker_catalog!(
        "SELECT EXISTS(SELECT FROM live_catalogs WHERE value ? 'security.status'),
         EXISTS(SELECT FROM live_catalogs WHERE value ? 'security.control')
         AND NOT EXISTS(SELECT FROM worker_control WHERE id=1 AND paused),
         EXISTS(SELECT FROM job_runs WHERE action='security.control' AND state IN('queued','running'))"
    ))
    .fetch_one(db)
    .await?)
}

pub(super) async fn overview(pool: &PgPool, input: Value) -> Result<Value, Error> {
    super::empty(&input)?;
    let mut db = pool.acquire().await?;
    let (configured, controls, busy) = availability(&mut db).await?;
    let stored: Option<(Value, DateTime<Utc>, bool)> = sqlx::query_as(
        "SELECT value,captured_at,captured_at<now()-interval '3 minutes'
         FROM operation_snapshots WHERE key=$1",
    )
    .bind(SNAPSHOT)
    .fetch_optional(&mut *db)
    .await?;
    let (status, change, captured_at, stale): (Option<Status>, _, _, _) = match stored {
        Some((mut value, at, stale)) => (
            serde_json::from_value(value["status"].take()).ok(),
            serde_json::from_value(value["change"].take()).ok(),
            Some(at),
            stale,
        ),
        None => (None, None, None, true),
    };
    let answered = sqlx::query_scalar(
        "SELECT state='succeeded' FROM job_runs WHERE action=$1
         AND state NOT IN('queued','running') ORDER BY created_at DESC LIMIT 1",
    )
    .bind(STATUS)
    .fetch_optional(&mut *db)
    .await?;
    let setup_hint = if configured && captured_at.is_none() {
        setup_hint(&mut db).await?
    } else {
        None
    };
    let kept = kept(&mut db).await?;
    Ok(json!(Overview {
        configured,
        setup_hint,
        controls,
        busy,
        captured_at,
        stale,
        answered,
        status,
        change,
        kept,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Control {
    request_id: Uuid,
    change: Request,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Observe {
    request_id: Uuid,
    reason: String,
}

pub(super) async fn control(
    pool: &PgPool,
    actor: &str,
    input: Value,
) -> Result<Value, Error> {
    let Control { request_id, change } = serde_json::from_value(input)?;
    if change.action == Action::Observe {
        return Err(Error::bad("Invalid security change."));
    }
    enqueue(pool, actor, request_id, change).await
}

/// The way back needs a signed-in operator and nothing else: no reviewed revision and
/// no fresh status, so it is still there when something else has gone wrong.
pub(super) async fn observe(
    pool: &PgPool,
    actor: &str,
    input: Value,
) -> Result<Value, Error> {
    let Observe { request_id, reason } = serde_json::from_value(input)?;
    let change = Request {
        action: Action::Observe,
        reason,
        revision: None,
        hosts: Vec::new(),
        lists: Vec::new(),
        ban_minutes: None,
        untried: None,
        emergency_acknowledged: None,
        client: None,
        exempt_minutes: None,
        exempt_lasting: false,
        exemptions: false,
    };
    enqueue(pool, actor, request_id, change).await
}

async fn enqueue(
    pool: &PgPool,
    actor: &str,
    request_id: Uuid,
    change: Request,
) -> Result<Value, Error> {
    if crate::is_external()
        || !crate::has_grant("jobs:run")
        || !crate::has_grant("security:manage")
    {
        return Err(Error::forbidden(
            "Edge security changes require a verified operator.",
        ));
    }
    change.check()?;
    let key = format!("{actor}:security:{request_id}");
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    if let Some((id, old)) = sqlx::query_as::<_, (Uuid, Value)>(
        "SELECT id,payload FROM job_runs WHERE idempotency_key=$1",
    )
    .bind(&key)
    .fetch_optional(&mut *tx)
    .await?
    {
        if old != json!(change) {
            return Err(Error::conflict(
                "This request ID belongs to another security change.",
            ));
        }
        return Ok(responses::id(id));
    }
    let (_, controls, busy) = availability(&mut tx).await?;
    if !controls {
        return Err(Error::precondition(UNAVAILABLE));
    }
    // The way back is never turned away: it waits for the change that runs.
    if busy && change.action != Action::Observe {
        return Err(Error::conflict(BUSY));
    }
    if let Some(reviewed) = change.revision {
        // Blocking starts and stays only from the mode the operator has in front of them.
        let current: Option<i64> = sqlx::query_scalar(
            "SELECT (value->'status'->>'revision')::bigint FROM operation_snapshots
             WHERE key=$1 AND captured_at>clock_timestamp()-interval '3 minutes'",
        )
        .bind(SNAPSHOT)
        .fetch_optional(&mut *tx)
        .await?
        .flatten();
        if current != i64::try_from(reviewed).ok() {
            return Err(Error::conflict(CHANGED));
        }
    }
    let (definition, raw) = registry::definition(&mut tx, CONTROL).await?;
    if definition.retry_safe
        || definition.attempt_limit != 1
        || definition.capability != "security:manage"
        || definition.resource_keys != [LEASE]
    {
        return Err(Error::precondition(UNAVAILABLE));
    }
    let id = registry::enqueue_integration(
        &mut tx,
        &definition,
        &raw,
        actor,
        &key,
        &change,
        &change.label(),
    )
    .await?;
    audit(&mut tx, actor, "alerts.security_requested", &id.to_string()).await?;
    tx.commit().await?;
    Ok(responses::id(id))
}

fn parse(reply: Value) -> Result<Status, Error> {
    #[cfg(unix)]
    let supported = reply["requestLog"] == true;
    let mut status: Status =
        serde_json::from_value(reply).map_err(|_| Error::precondition(UNREADABLE))?;
    #[cfg(unix)]
    requests::support(supported);
    status.explain();
    let countries = country::current(status.connected());
    status.locate(|client| countries.as_ref()?.lookup(client));
    Ok(status)
}

async fn read(edge: &Target) -> Result<Status, Error> {
    parse(
        host::call(
            edge,
            "edge-security-status",
            &Value::Null,
            Duration::from_secs(45),
        )
        .await?,
    )
}

async fn kept(db: &mut PgConnection) -> Result<Option<Kept>, Error> {
    let stored: Option<Value> =
        sqlx::query_scalar("SELECT value FROM operation_snapshots WHERE key=$1")
            .bind(KEPT)
            .fetch_optional(db)
            .await?;
    Ok(stored.and_then(|value| serde_json::from_value(value).ok()))
}

/// The operator's choices on Edge, as of this status: who is exempt and the terms last
/// confirmed. They are kept here because Edge's own state goes when Edge is replaced.
/// The exemptions of an earlier installation stay until an operator decides about them
/// (`adopt`), or until the last of them has run out. Its terms are carried over either
/// way: they only fill in the next activation, which an operator confirms.
async fn remember(
    db: &mut PgConnection,
    status: &Status,
    adopt: bool,
) -> Result<(), Error> {
    // Edge names its installation at the first run of its agent.
    if status.installation.is_empty() {
        return Ok(());
    }
    let earlier = kept(db).await?;
    let now = Utc::now();
    if let Some(earlier) = &earlier
        && earlier.installation != status.installation
        && !adopt
        && earlier
            .exemptions
            .iter()
            .any(|row| row.until.is_none_or(|until| until > now))
    {
        return Ok(());
    }
    let terms = match (&status.policy, earlier) {
        (Some(policy), _) => (
            policy.hosts.clone(),
            policy.scenarios.clone(),
            policy.lists.clone(),
            Some(policy.ban_minutes),
        ),
        // Without confirmed terms the last ones stay as what the operator chose.
        (None, Some(earlier)) => (
            earlier.hosts,
            earlier.scenarios,
            earlier.lists,
            earlier.ban_minutes,
        ),
        (None, None) => Default::default(),
    };
    let record = Kept {
        installation: status.installation.clone(),
        kept_at: now,
        exemptions: status
            .exemptions
            .iter()
            .map(|row| KeptExemption {
                client: row.client.clone(),
                until: row.until,
                reason: row.reason.clone(),
            })
            .collect(),
        hosts: terms.0,
        scenarios: terms.1,
        lists: terms.2,
        ban_minutes: terms.3,
    };
    sqlx::query(
        "INSERT INTO operation_snapshots(key,value,captured_at) VALUES($1,$2,now())
         ON CONFLICT(key) DO UPDATE SET value=excluded.value,captured_at=excluded.captured_at
         WHERE operation_snapshots.value-'keptAt' IS DISTINCT FROM excluded.value-'keptAt'",
    )
    .bind(KEPT)
    .bind(json!(record))
    .execute(db)
    .await?;
    Ok(())
}

/// Keep the newest status and, beside it, the last operator change with Edge's answer.
async fn store(
    pool: &PgPool,
    claim: &Claim,
    status: &Status,
    change: Option<&Change>,
) -> Result<(), Error> {
    let mut value = json!({"status": status});
    if let Some(change) = change {
        value["change"] = json!(change);
    }
    let mut tx = claim.transaction(pool).await?;
    sqlx::query(
        "INSERT INTO operation_snapshots(key,value,captured_at) VALUES($1,$2,now())
         ON CONFLICT(key) DO UPDATE
         SET value=operation_snapshots.value || excluded.value,captured_at=excluded.captured_at",
    )
    .bind(SNAPSHOT)
    .bind(value)
    .execute(&mut *tx)
    .await?;
    let adopt = change.is_some_and(|change| {
        change.action == Action::Restore && change.refused.is_none()
    });
    remember(&mut tx, status, adopt).await?;
    crate::events::append(&mut tx, "system:operations", "alerts.security", SNAPSHOT)
        .await?;
    tx.commit().await?;
    Ok(())
}

fn mode(status: &Status) -> &'static str {
    match status.actual {
        Mode::Observe => "Observe",
        Mode::Trial => "a blocking trial",
        Mode::Block => "Block",
    }
}

pub(super) async fn collect(pool: &PgPool, claim: &Claim) -> Result<(), Error> {
    super::empty(&claim.payload)?;
    let edge = edge()?.ok_or_else(|| Error::precondition(UNAVAILABLE))?;
    claim
        .progress(pool, "Reading detections, blocks and the mode from Edge.")
        .await?;
    let status = read(&edge).await?;
    store(pool, claim, &status, None).await?;
    claim.summary(&format!(
        "Edge is in {} with {} active blocks and {} listed addresses refused.{}",
        mode(&status),
        status.blocks.len(),
        status.listed(),
        if status.ready() {
            ""
        } else {
            " Its setup is not complete."
        }
    ))
}

/// What the finished job says. A change Edge could not measure is not a success.
fn verdict(
    request: &Request,
    status: &Status,
    measured: &Measured,
) -> Result<String, &'static str> {
    let client = request.client.as_deref().unwrap_or_default();
    match request.action {
        Action::Activate if status.actual == Mode::Trial => Ok(
            "Edge is blocking on trial. Check administration and real traffic, then confirm within five minutes."
                .into(),
        ),
        Action::Confirm if status.actual == Mode::Block => {
            Ok(match measured.untried.as_deref() {
                Some(names) if !names.is_empty() => format!(
                    "Blocking is confirmed on Edge. Nobody outside the homelab asked for {} during the trial.",
                    names.join(", ")
                ),
                _ => "Blocking is confirmed on Edge. Every selected name was asked for from outside during the trial.".into(),
            })
        }
        Action::Activate | Action::Confirm => Err(UNCONFIRMED),
        Action::Observe => {
            if status.actual == Mode::Observe
                && measured.open == Some(true)
                && measured.answered == Some(true)
            {
                Ok("Edge is in Observe and Traefik confirmed that nothing is refused.".into())
            } else {
                Err("Edge removed the block route, but Traefik has not confirmed that nothing is refused. Use the console command on Edge if this stays.")
            }
        }
        Action::Unblock => match measured.effective {
            Some(true) if measured.list.is_some() => Ok(format!(
                "{client} is exempt, so the list that names it no longer refuses it. Traefik confirmed it."
            )),
            Some(true) if measured.lifted.as_ref().is_some_and(|rows| !rows.is_empty()) => Ok(
                format!("The block on {client} was lifted and Traefik confirmed it."),
            ),
            Some(true) if measured.exempt == Some(true) => Ok(format!(
                "{client} was not blocked and is exempt now. Nothing blocks it."
            )),
            Some(true) => Ok(format!("{client} was not blocked. Nothing blocks it now.")),
            _ => Err("The block was removed on Edge, but its effect could not be confirmed in Traefik. Check the security status."),
        },
        Action::Unexempt if measured.removed == Some(true) => {
            Ok(format!("The exemption for {client} was removed."))
        }
        Action::Unexempt => Ok(format!("{client} had no exemption.")),
        Action::Setup if measured.complete == Some(true) => {
            Ok("Detection runs on Edge. Edge is in Observe.".into())
        }
        Action::Setup => Ok(
            "Detection was started on Edge. The checklist shows what is still open.".into(),
        ),
        Action::Connect if measured.reached == Some(true) => Ok(
            "CrowdSec is signed in to its Central API. It shares no event, address or log."
                .into(),
        ),
        Action::Connect => Err(
            "CrowdSec holds its registration but could not sign in to the Central API. It runs without it and tries again by itself.",
        ),
        Action::Disconnect => Ok(
            "The registration and every listed address were removed from Edge.".into(),
        ),
        Action::Restore if request.exemptions && measured.effective != Some(true) => Err(
            "The exemptions were taken over on Edge, but Traefik has not confirmed a route without their addresses. Check the security status.",
        ),
        Action::Restore if request.exemptions => Ok(format!(
            "{} exemptions of the earlier installation are in force and {} blocks on their addresses were lifted. Edge is in {}.",
            measured.restored.unwrap_or_default(),
            measured.lifted.as_ref().map_or(0, Vec::len),
            mode(status)
        )),
        Action::Restore => Ok(format!(
            "The earlier installation's exemptions were put aside. Edge stays in {}.",
            mode(status)
        )),
    }
}

pub(super) async fn run(pool: &PgPool, claim: &Claim) -> Result<Completion, Error> {
    let Some(edge) = edge()? else {
        return Ok(Completion::Refused(UNAVAILABLE));
    };
    let request: Request = serde_json::from_value(claim.payload.clone())?;
    request.check()?;
    let mut tx = claim.transaction(pool).await?;
    // Never act on a request that waited through a worker outage, or on one that did
    // not come through an operator's own confirmation. A return to Observe may have
    // waited for a change that ran, which takes eight minutes at most.
    let patience = if request.action == Action::Observe {
        15_i32
    } else {
        2
    };
    let actor: Option<String> = sqlx::query_scalar(
        "SELECT requested_by FROM job_runs WHERE id=$1 AND action='security.control'
         AND resource_keys=$2 AND starts_with(requested_by,'human:')
         AND attempt=1 AND attempt_limit=1 AND NOT retry_safe
         AND created_at>clock_timestamp()-make_interval(mins=>$3)",
    )
    .bind(claim.id)
    .bind(vec![LEASE])
    .bind(patience)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    let Some(actor) = actor else {
        return Ok(Completion::Refused(
            "The confirmation expired before the worker could act. Review the security status and try again.",
        ));
    };
    let message = request.progress();
    claim.progress(pool, message).await?;
    let mut body = json!(request);
    body["actor"] = json!(actor);
    match request.action {
        // A host without CrowdSec gets the newest release, found the way Updates
        // finds it. Edge uses it only for a program that is missing.
        Action::Setup => {
            let newest = super::updates::feeds::latest("crowdsec", "");
            let found = tokio::time::timeout(Duration::from_secs(20), newest).await;
            body["version"] = json!(found.ok().and_then(Result::ok));
        }
        Action::Restore => {
            let earlier = kept(&mut *pool.acquire().await?).await?;
            let now = Utc::now();
            let rows = earlier
                .filter(|_| request.exemptions)
                .map(|earlier| earlier.exemptions)
                .unwrap_or_default()
                .into_iter()
                .filter(|row| row.until.is_none_or(|until| until > now))
                .collect::<Vec<_>>();
            body["exemptions"] = json!(rows);
        }
        _ => {}
    }
    // Edge takes up to a minute and a half to start a trial: it waits for Traefik to
    // load the route and probes every name on both address families.
    let reply = claim
        .wait_for_host(
            pool,
            message,
            host::call(&edge, "edge-security-control", &body, request.budget()),
        )
        .await;
    let mut change = Change {
        id: claim.id,
        action: request.action,
        at: Utc::now(),
        refused: None,
        measured: None,
    };
    let reply = match reply {
        Ok(reply) if reply["refused"].is_null() => reply,
        refused => {
            // Edge refused, or the answer was lost on the way. Read what is true now.
            let text = refused
                .ok()
                .and_then(|reply| {
                    homelab_versions::update_failure(
                        "edge-security-control",
                        reply["refused"].as_str()?,
                    )
                })
                .unwrap_or(UNCONFIRMED);
            change.refused = Some(text.into());
            if let Ok(status) = read(&edge).await {
                store(pool, claim, &status, Some(&change)).await?;
            }
            return Ok(Completion::Refused(text));
        }
    };
    let mut reply = reply;
    let Ok(status) = parse(reply["status"].take()) else {
        return Ok(Completion::Refused(UNREADABLE));
    };
    let measured: Measured =
        serde_json::from_value(reply["outcome"].take()).unwrap_or_default();
    let verdict = verdict(&request, &status, &measured);
    if let Err(text) = verdict {
        change.refused = Some(text.into());
    }
    change.measured = Some(measured);
    store(pool, claim, &status, Some(&change)).await?;
    Ok(match verdict {
        Ok(summary) => {
            claim.summary(&summary)?;
            Completion::Succeeded
        }
        Err(text) => Completion::Refused(text),
    })
}
