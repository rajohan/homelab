use super::{
    admission, discovered,
    evidence::{Active, Observation},
    plans,
    recipe::{self, Kind, Recipe},
    worker::{observe, save},
};
use crate::{
    Error,
    ops::{
        host,
        runtime::claims::Claim,
        sha256,
        updates::{
            config::{self, Driver, Target},
            report,
        },
    },
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use tokio::time::{Instant, sleep};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    target: String,
    configuration: String,
    revision: String,
    expected: Observation,
    unit: Option<String>,
    #[serde(default)]
    required_only: bool,
}

async fn refusal(
    pool: &PgPool,
    claim: &Claim,
    label: &str,
    reason: &str,
    deferred: bool,
) -> Result<(), Error> {
    let mut tx = claim.transaction(pool).await?;
    let result = json!([{"label":label,"operation":"restart-not-started","installed":null,"health":"not-checked","rebootRequired":null,"warnings":[reason]}]);
    if deferred {
        crate::ops::audit(
            &mut tx,
            "system:worker",
            "jobs.restart_deferred",
            &claim.id.to_string(),
        )
        .await?;
    }
    sqlx::query("UPDATE job_runs SET results=$2 WHERE id=$1")
        .bind(claim.id)
        .bind(result)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Err(Error::conflict(reason))
}

struct Run<'a> {
    pool: &'a PgPool,
    claim: &'a Claim,
    base: &'a Recipe,
    target: Recipe,
    connection: &'a Target,
    connections: &'a [Target],
    owner: Option<&'a Recipe>,
    request: Request,
}

impl Run<'_> {
    async fn refuse(&self, message: &str) -> Result<(), Error> {
        refusal(self.pool, self.claim, &self.target.label, message, false).await
    }
    async fn confirmation(&self) -> Result<(i64, bool), Error> {
        let mut tx = self.claim.transaction(self.pool).await?;
        let row=sqlx::query_as::<_,(i64,bool)>("SELECT floor(extract(epoch FROM created_at))::bigint+300, created_at+interval '5 minutes'>clock_timestamp() FROM job_runs WHERE id=$1").bind(self.claim.id).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(row)
    }
    async fn execute(
        &self,
        call: &impl AsyncFn(&Target, &str, &Value, Duration) -> Result<Value, Error>,
    ) -> Result<(), Error> {
        let request = &self.request;
        let expected = &request.expected;
        let unit = self.target.service.as_deref();
        let ha = matches!(self.connection.driver, Driver::HomeAssistant { .. });
        let required = request.required_only || request.unit.is_some() && !ha;
        let revision_valid = request.revision.len() == 64
            && request
                .revision
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !revision_valid
            || self.target.id != request.target
            || self.target.revision(
                self.connections,
                request.unit.as_ref().map(|_| self.base.id.as_str()),
            )? != request.configuration
            || !self.target.worker_independent
            || required && unit.is_none()
        {
            return self
                .refuse("The confirmed target or its restart policy has changed.")
                .await;
        }
        let (expires, fresh) = self.confirmation().await?;
        if !fresh {
            return self
                .refuse("The restart confirmation expired in the queue.")
                .await;
        }
        let before =
            match observe(self.connection, unit, unit.is_none(), false, call).await {
                Ok(state) => state,
                Err(_) => return self
                    .refuse(
                        "The host could not confirm the service identity before restart.",
                    )
                    .await,
            };
        if before.boot_id != expected.boot_id
            || before.invocation_id != expected.invocation_id
            || before.active != expected.active
            || unit.is_some()
                && (before.active != Some(Active::Active)
                    || before.invocation_id.is_none())
        {
            return self
                .refuse("The host or service identity changed after confirmation.")
                .await;
        }
        self.claim
            .progress(
                self.pool,
                if unit.is_none() {
                    "Requesting the confirmed host restart."
                } else {
                    "Restarting the confirmed service."
                },
            )
            .await?;
        if !self.confirmation().await?.1 {
            return self
                .refuse("The restart confirmation expired in the queue.")
                .await;
        }
        let mut intent = json!({"id":self.claim.id,"scope":if ha{"home-assistant"}else{"local"},"authority":self.base,"unit":request.unit,"bootId":expected.boot_id,"invocationId":expected.invocation_id,"requiredOnly":required,"wasRequired":if unit.is_some(){expected.service_restart_required==Some(true)}else{expected.reboot_required==Some(true)},"expires":expires});
        intent.sort_all_objects();
        let hash = sha256(&serde_json::to_vec(&intent)?);
        // Only send once. A fresh SSH connection reads the durable host receipt even if the original connection was lost.
        let _ = call(
            self.connection,
            "maintenance-submit",
            &intent,
            Duration::from_secs(20),
        )
        .await;
        self.claim
            .progress(
                self.pool,
                "Verifying recovery through a fresh host connection.",
            )
            .await?;
        let budget = if unit.is_none() {
            520
        } else if ha || self.target.system_bus_profile.is_some() {
            200
        } else {
            80
        };
        let deadline = Instant::now() + Duration::from_secs(budget);
        let query = json!({"id":self.claim.id});
        while Instant::now() < deadline {
            let receipt = call(
                self.connection,
                "maintenance-status",
                &query,
                Duration::from_secs(50),
            )
            .await;
            if let Ok(r) = receipt
                && r["id"] == self.claim.id.to_string()
                && r["requestHash"] == hash
            {
                if r["state"] == "refused" {
                    if unit == Some("pvescheduler.service")
                        && r["reason"] == "proxmox-backup"
                    {
                        return refusal(
                            self.pool,
                            self.claim,
                            &self.target.label,
                            super::plans::BACKUP_WAIT,
                            true,
                        )
                        .await;
                    }
                    return self.refuse("The host declined the restart before dispatch. Refresh the restart status.").await;
                }
                if r["state"] == "verified"
                    && let Ok(after) =
                        observe(self.connection, unit, true, true, call).await
                    && self.confirmed(&after, &r["identity"], required)
                {
                    return self.finish(after).await;
                }
            }
            sleep(Duration::from_secs(2)).await;
        }
        Err(Error::precondition(
            "The host could not verify restart recovery before the deadline.",
        ))
    }
    fn confirmed(&self, after: &Observation, receipt: &Value, required: bool) -> bool {
        let before = &self.request.expected;
        let ha = self.target.home_assistant == Some(true);
        if receipt["bootId"] != after.boot_id.to_string()
            || receipt.get("invocationId") != Some(&json!(after.invocation_id))
            || ha && !after.health
        {
            return false;
        }
        let Some(unit) = self.target.service.as_deref() else {
            return after.boot_id != before.boot_id
                && (!ha
                    || before.reboot_required != Some(true)
                    || after.reboot_required == Some(false));
        };
        after.boot_id == before.boot_id
            && after.active == Some(Active::Active)
            && after.invocation_id.is_some()
            && (unit == "systemd-manager" || after.invocation_id != before.invocation_id)
            && (!(required
                || before.service_restart_required == Some(true)
                || unit == "systemd-manager")
                || after.service_restart_required == Some(false))
    }
    async fn finish(&self, mut after: Observation) -> Result<(), Error> {
        let mut tx = self.claim.transaction(self.pool).await?;
        let is_host = self.target.kind == Kind::Host;
        let result = json!([{"label":self.target.label,"operation":if is_host{"host-restart"}else{"service-restart"},"installed":null,"health":"passed","rebootRequired":after.reboot_required,"warnings":[]}]);
        sqlx::query("UPDATE job_runs SET results=$2 WHERE id=$1")
            .bind(self.claim.id)
            .bind(result)
            .execute(&mut *tx)
            .await?;
        let observed: DateTime<Utc> = sqlx::query_scalar("SELECT clock_timestamp()")
            .fetch_one(&mut *tx)
            .await?;
        report::restart(
            &mut tx,
            &self.connection.source,
            if self.connection.sole_endpoint_for_source(self.connections) {
                json!(after.reboot_required)
            } else {
                Value::Null
            },
            observed,
        )
        .await?;
        let fleet = after.fleet.take();
        after.health = false;
        if self.request.unit.is_none() {
            if is_host {
                after.fleet = fleet;
                save(
                    &mut tx,
                    &self.base.id,
                    &self.request.configuration,
                    Some(&after),
                    true,
                )
                .await?;
            } else {
                save(
                    &mut tx,
                    &self.base.id,
                    &self.request.configuration,
                    Some(&after),
                    false,
                )
                .await?;
                after.fleet = fleet;
            }
        } else {
            after.fleet = fleet;
        }
        if !is_host && let Some(owner) = self.owner {
            after.active = None;
            after.invocation_id = None;
            after.canonical_unit = None;
            after.service_restart_required = None;
            after.service_evidence = Some(None);
            save(
                &mut tx,
                &owner.id,
                &owner.revision(self.connections, None)?,
                after.fleet.is_some().then_some(&after),
                true,
            )
            .await?;
        }
        tx.commit().await?;
        self.claim
            .progress(self.pool, "Restart completed and health verified.")
            .await
    }
}

/// Restarts the unit of a service plan within another job that a human confirmed, such
/// as a configuration change. The host runs the plan's check before the restart and its
/// health check after it, and the result is recorded as for the plan's own restart.
pub(in crate::ops) async fn planned(
    pool: &PgPool,
    claim: &Claim,
    connections: &[Target],
    host: &Target,
    unit: &str,
) -> Result<(), Error> {
    let recipes = recipe::load(connections)?;
    let same_host = |r: &Recipe| {
        connections
            .iter()
            .any(|t| t.id == r.connection && t.same_endpoint(host))
    };
    let base = recipes
        .iter()
        .find(|r| {
            r.kind == Kind::Service && r.service.as_deref() == Some(unit) && same_host(r)
        })
        .ok_or_else(|| Error::missing("Maintenance target no longer exists."))?;
    let c = connections
        .iter()
        .find(|c| c.id == base.connection)
        .ok_or_else(|| Error::missing("Maintenance host no longer exists."))?;
    // What the plan's own restart takes from a confirmation is read here, right before.
    let expected = observe(c, Some(unit), false, false, &host::call)
        .await
        .map_err(|_| {
            Error::precondition(
                "The host could not confirm the service identity before restart.",
            )
        })?;
    let request = Request {
        target: base.id.clone(),
        configuration: base.revision(connections, None)?,
        revision: sha256(claim.id.as_bytes()),
        expected,
        unit: None,
        required_only: false,
    };
    let owner = recipes
        .iter()
        .find(|r| r.kind == Kind::Host && r.connection == base.connection)
        .or_else(|| {
            recipes
                .iter()
                .find(|r| r.kind == Kind::Host && same_host(r))
        });
    Run {
        pool,
        claim,
        base,
        target: base.clone(),
        connection: c,
        connections,
        owner,
        request,
    }
    .execute(&host::call)
    .await
}

/// Has Proxmox restart the unit of a service plan that the worker depends on, within
/// another job that a human confirmed, as a confirmation under Restarts does: jobs pause,
/// and the restart and its health check run once nothing else does. Returns once the
/// restart is admitted, or with the reason it was not.
pub(in crate::ops) async fn controlled(
    pool: &PgPool,
    claim: &Claim,
    connections: &[Target],
    host: &Target,
    unit: &str,
) -> Result<Option<&'static str>, Error> {
    let recipes = recipe::load(connections)?;
    let base = recipes
        .iter()
        .find(|r| {
            r.kind == Kind::Service
                && r.service.as_deref() == Some(unit)
                && r.proxmox.is_some()
                && connections
                    .iter()
                    .any(|t| t.id == r.connection && t.same_endpoint(host))
        })
        .ok_or_else(|| Error::missing("Maintenance target no longer exists."))?;
    let c = connections
        .iter()
        .find(|c| c.id == base.connection)
        .ok_or_else(|| Error::missing("Maintenance host no longer exists."))?;
    // The instance Proxmox restarts is the one read here, right before.
    let Ok(state) = observe(c, Some(unit), false, false, &host::call).await else {
        return Ok(Some(UNCONFIRMED));
    };
    let actor: String =
        sqlx::query_scalar("SELECT requested_by FROM job_runs WHERE id=$1")
            .bind(claim.id)
            .fetch_one(pool)
            .await?;
    let mut tx = claim.queue_transaction(pool).await?;
    save(
        &mut tx,
        &base.id,
        &base.revision(connections, None)?,
        Some(&state),
        false,
    )
    .await?;
    let Some(entry) = plans::fleet(&mut tx, &recipes, connections)
        .await?
        .into_iter()
        .find(|e| e.target.id == base.id && e.plan.allowed)
    else {
        return Ok(Some(UNCONFIRMED));
    };
    match admission::dispatch(&mut tx, &actor, Uuid::now_v7(), &entry, false).await {
        Ok(_) => {
            tx.commit().await?;
            Ok(None)
        }
        Err(e) if e.0.is_client_error() => Ok(Some(
            "Another restart through Proxmox or a release deployment is in progress. Nothing was changed.",
        )),
        Err(e) => Err(e),
    }
}

const UNCONFIRMED: &str = "The host could not confirm a running instance of this unit, so Proxmox was not asked to restart it.";

pub(in crate::ops) async fn run(pool: &PgPool, claim: &Claim) -> Result<(), Error> {
    let (reported, id) =
        if let Some(id) = claim.action.strip_prefix("maintenance.reported.") {
            (true, id)
        } else {
            (
                false,
                claim
                    .action
                    .strip_prefix("maintenance.restart.")
                    .ok_or_else(|| Error::bad("Invalid restart action."))?,
            )
        };
    let request: Request = serde_json::from_value(claim.payload.clone())?;
    let connections = config::load()?.targets;
    let recipes = recipe::load(&connections)?;
    let base = recipes
        .iter()
        .find(|r| r.id == id)
        .ok_or_else(|| Error::missing("Maintenance target no longer exists."))?;
    let c = connections
        .iter()
        .find(|c| c.id == base.connection)
        .ok_or_else(|| Error::missing("Maintenance host no longer exists."))?;
    let same_host = |r: &Recipe| {
        connections
            .iter()
            .any(|t| t.id == r.connection && t.same_endpoint(c))
    };
    if reported != request.unit.is_some()
        || request.unit.as_ref().is_some_and(|u| {
            recipes
                .iter()
                .any(|r| r.service.as_ref() == Some(u) && same_host(r))
        })
    {
        return refusal(
            pool,
            claim,
            &base.label,
            "This service requires its configured restart recipe.",
            false,
        )
        .await;
    }
    let target = if let Some(unit) = request.unit.as_deref() {
        discovered::recipe(base, unit)?
    } else {
        base.clone()
    };
    let owner = recipes
        .iter()
        .find(|r| r.kind == Kind::Host && r.connection == base.connection)
        .or_else(|| {
            recipes
                .iter()
                .find(|r| r.kind == Kind::Host && same_host(r))
        });
    Run {
        pool,
        claim,
        base,
        target,
        connection: c,
        connections: &connections,
        owner,
        request,
    }
    .execute(&host::call)
    .await
}
