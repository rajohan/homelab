//! A replacement can restart this worker. Record the intent to submit before the
//! external effect, then use the host's journal as the sole source of its outcome.
mod state;
use super::{
    config::{Deployment, Recipe},
    reconcile::Replacement,
    *,
};
use state::{Claim, Transition};
use std::time::Duration;
use tokio::sync::watch;

use super::transport::{Host, Transport, observe};

impl Claim {
    async fn drain(
        &mut self,
        pool: &PgPool,
        cfg: &Deployment,
        target: &Recipe,
        transport: &impl Transport,
    ) -> Result<bool, Error> {
        if !self.check_policy(pool).await? {
            return Ok(false);
        }
        let busy = state::drain(pool, self.id).await?;
        let fresh = busy["runtime"] == true;
        let check = if busy["legacy"] == true || (!target.mira && fresh) {
            Some(Transition::finished(
                "failed",
                "incompatible",
                "The running services do not support this deployment recipe. Complete the initial installation before using self-update.",
            ))
        } else if !fresh
            && target.executor().is_some_and(|e| {
                self.plan["expected"]["containers"][e]["running"] == true
            })
        {
            Some(Transition::finished(
                "failed",
                "draining",
                "Mira is running without a heartbeat. Reopen Deploy release to review the recovery stop before installing.",
            ))
        } else if busy["jobs"] == true
            || busy["workers"] == true
            || target.mira && busy["mira"] == true
            || busy["browsers"] == true
            || busy["code"] == true
        {
            Some(Transition::pending(
                "waiting",
                "draining",
                "Waiting for active work and runtime cleanup. Queued work is preserved.",
            ))
        } else {
            let selected = self.plan["release"]["version"]
                .as_str()
                .filter(|v| self.policy_version.is_none() && published::is_prerelease(v));
            let publication = transport.publication(selected).await?;
            let manifest = preparation::manifest(target, &publication)?;
            let unchanged = manifest.as_ref() == Some(&self.plan["release"])
                && tools::prepare(cfg, &publication)
                    .is_ok_and(|tools| tools.as_ref() == self.plan.get("tools"));
            (!unchanged).then_some(Transition::finished("failed","publication","The published release or its tools changed. Prepare and confirm the current release."))
        };
        if let Some(step) = check {
            self.write(pool, step, None, None).await?;
            return Ok(false);
        }
        // A new recipe with the same id cannot inherit a previous consent.
        Ok(self.configuration == target.revision(&cfg.connections)?)
    }
}
fn invalid() -> Error {
    Error::conflict("The deployment evidence could not be verified.")
}
async fn advance(
    pool: &PgPool,
    cfg: &Deployment,
    c: &mut Claim,
    transport: &impl Transport,
) -> Result<(), Error> {
    let target = cfg.target(&c.target);
    if target
        .as_ref()
        .ok()
        .and_then(|t| t.revision(&cfg.connections).ok())
        .as_deref()
        != Some(&c.configuration)
        || inventory::repository()?.is_none_or(|r| c.plan["release"]["repository"] != r)
    {
        let msg = "Deployment configuration changed. Restore the approved configuration to inspect an already submitted operation.";
        let transition = if c.state == "waiting" {
            Transition::finished("failed", "configuration", msg)
        } else {
            Transition::pending("unknown", "configuration", msg)
        };
        c.write(pool, transition, None, None).await?;
        return Ok(());
    }
    let target = target?;
    // Keep the frozen plan independent of subsequent state transitions.
    let plan = c.plan.clone();
    if !evidence::plan(&plan)
        || plan["configuration"] != c.configuration
        || target.auth.is_some() != plan.get("authExpected").is_some()
    {
        return Err(invalid());
    }
    let release = &plan["release"];
    let mut progress = Value::Null;
    if let Some(auth) = target.auth.as_deref() {
        if c.state == "waiting" {
            progress = if preparation::auth_current(auth, release, &plan["authExpected"])?
            {
                json!({"stage":"main","submitted":false,"authAlreadyCurrent":true})
            } else {
                json!({"stage":"auth","submitted":false})
            };
        } else {
            if !evidence::progress(&c.receipt) {
                return Err(invalid());
            }
            progress = c.receipt.clone();
        }
        if progress["stage"] == "main" {
            let ok = if progress["authAlreadyCurrent"] == true {
                preparation::auth_current(auth, release, &plan["authExpected"])?
            } else {
                evidence::complete(
                    c.id,
                    auth,
                    release,
                    &plan["authExpected"],
                    &progress["auth"],
                )
            };
            if !ok {
                return Err(invalid());
            }
        }
    }
    let is_auth = progress["stage"] == "auth";
    let (host, expected) = if is_auth {
        (
            target.auth.as_deref().ok_or_else(invalid)?,
            &plan["authExpected"],
        )
    } else {
        (target, &plan["expected"])
    };
    if c.state == "waiting" && !c.drain(pool, cfg, target, transport).await? {
        return Ok(());
    }
    if c.state == "waiting"
        || progress["stage"] == "main" && progress["submitted"] == false
    {
        if progress["stage"] == "main" {
            let auth = target.auth.as_deref().ok_or_else(invalid)?;
            let before = if progress["authAlreadyCurrent"] == true {
                &plan["authExpected"]["containers"]
            } else {
                &progress["auth"]["containers"]
            };
            let checked = observe(transport, cfg, auth, release, true, false).await;
            let ok = checked.as_ref().is_ok_and(|o| {
                preparation::auth_current(auth, release, o).unwrap_or(false)
                    && auth.services.iter().all(|s| {
                        before[&s.name].is_object()
                            && ["imageId", "authSchema"].iter().all(|k| {
                                before[&s.name][k] == o["containers"][&s.name][k]
                            })
                    })
            });
            if !ok {
                c.write(pool,Transition::finished("failed","auth_verification","Auth could not be verified before the dashboard deployment. Prepare a new deployment."),Some(&progress),None).await?;
                return Ok(());
            }
        }
        match observe(transport, cfg, host, release, false, true).await {
            Ok(actual) if evidence::same_preflight(&actual, expected) => {}
            Err(e) if e.0 != axum::http::StatusCode::CONFLICT => {
                let state = c.state.clone();
                c.write(pool,Transition::pending(&state,"preflight_retry","Host verification is temporarily unavailable. It will be checked again before any installation is submitted."),progress.as_object().map(|_|&progress),None).await?;
                return Ok(());
            }
            _ => {
                c.write(pool,Transition::finished("failed","preflight","Host verification failed before submission. No installation was started on this host. Check its configuration and prepare a new deployment."),progress.as_object().map(|_|&progress),None).await?;
                return Ok(());
            }
        }
        if progress.is_object() {
            progress["submitted"] = true.into();
        }
        let msg = if is_auth {
            "Starting the Auth deployment."
        } else {
            "Starting the dashboard, worker and Mira deployment."
        };
        if !c
            .write(
                pool,
                Transition {
                    interruption: Some(
                        crate::calendar::automatic::Interruption::services(
                            format!("Deploy {}", host.label),
                            &cfg.connection(host)?.source,
                            host.services
                                .iter()
                                .map(|s| s.name.as_str())
                                .chain(host.units.iter().map(String::as_str)),
                            3600,
                        ),
                    ),
                    ..Transition::pending("submitting", "accepted", msg)
                },
                progress.as_object().map(|_| &progress),
                None,
            )
            .await?
        {
            return Ok(());
        }
        transport.call(cfg,host,"release-submit",json!({"id":c.id,"expected":expected,"release":release,"deadline":chrono::Utc::now().timestamp()+60})).await?;
    }
    let receipt = transport
        .call(cfg, host, "release-status", json!({"id":c.id}))
        .await?;
    if !evidence::receipt(&receipt)
        || receipt["id"] != c.id.to_string()
        || receipt["state"] != "absent"
            && receipt["requestHash"]
                != evidence::digest(&evidence::intent(c.id, host, release, expected))
    {
        return Err(invalid());
    }
    if progress.is_object() {
        progress[if is_auth { "auth" } else { "main" }] = receipt.clone();
    }
    let result = if progress.is_object() {
        &progress
    } else {
        &receipt
    };
    match receipt["state"].as_str() {
        Some("absent" | "unknown") => {
            c.write(pool,Transition::pending("unknown","recovery","The host outcome is unknown. Work remains paused until the host journal and database are recovered."),Some(result),None).await?;
        }
        Some("succeeded") => {
            if !evidence::complete(c.id, host, release, expected, &receipt) {
                return Err(invalid());
            }
            let reconciliation = Replacement {
                source: &cfg.connection(host)?.source,
                expected,
                receipt: &receipt,
                at_confirmation: &plan["inventory"],
            };
            if is_auth {
                progress["stage"] = "main".into();
                progress["submitted"] = false.into();
                c.write(pool,Transition::pending("running","auth_complete","Auth is updated and verified. Preparing the dashboard, worker and Mira deployment."),Some(&progress),Some(reconciliation)).await?;
            } else {
                c.write(
                    pool,
                    Transition::finished(
                        "succeeded",
                        "complete",
                        "Release deployed and all configured services verified.",
                    ),
                    Some(result),
                    Some(reconciliation),
                )
                .await?;
            }
        }
        Some("failed") => {
            let recovered = receipt["recovered"] == true
                && (receipt["migrationStarted"] == false
                    || receipt["code"] == "operator_recovered");
            let message = state::failure(&receipt, &progress, recovered);
            c.write(
                pool,
                Transition {
                    state: "failed",
                    phase: "failed",
                    message: &message,
                    finished: recovered,
                    interruption: None,
                },
                Some(result),
                None,
            )
            .await?;
        }
        Some("running") => {
            let msg = if is_auth {
                "Auth is deploying the confirmed release."
            } else {
                "The dashboard host is deploying the confirmed release. This page will reconnect after restart."
            };
            c.write(
                pool,
                Transition::pending(
                    "running",
                    receipt["phase"].as_str().ok_or_else(invalid)?,
                    msg,
                ),
                Some(result),
                None,
            )
            .await?;
        }
        _ => return Err(invalid()),
    }
    Ok(())
}

async fn tick(
    pool: &PgPool,
    controller: Uuid,
    transport: &impl Transport,
) -> Result<(), Error> {
    let Some(mut claim) = Claim::take(pool, controller).await? else {
        return Ok(());
    };
    let result = if claim.state == "waiting" && claim.expired {
        claim.write(pool, Transition::finished(
            "failed", "expired",
            "Deployment confirmation expired before replacement started. Prepare the release again.",
        ), None, None).await.map(|_| ())
    } else {
        match Deployment::load() {
            Ok(cfg) => advance(pool, &cfg, &mut claim, transport).await,
            Err(err) => Err(err),
        }
    };
    let result = if result.is_err() {
        let state = if claim.state == "waiting" {
            "waiting"
        } else {
            "unknown"
        };
        claim.write(pool,Transition::pending(state,"inspection","Deployment status could not be verified. The coordinator will inspect it again without repeating the installation."),None,None).await.map(|_|())
    } else {
        result
    };
    claim.release(pool).await?;
    result
}
pub(crate) async fn run(
    pool: &PgPool,
    id: Uuid,
    mut stop: watch::Receiver<bool>,
    once: bool,
) -> Result<(), Error> {
    let mut timer = tokio::time::interval(Duration::from_secs(3));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        if *stop.borrow() {
            return Ok(());
        }
        tokio::select! {biased; _=stop.changed()=>return Ok(()),_=timer.tick()=>{}}
        tokio::select! {biased; _=stop.changed()=>return Ok(()), result=tick(pool,id,&Host)=>{
            if once{return result;}
            if result.is_err(){tracing::warn!("Deployment coordinator could not inspect the current operation");}
        }}
    }
}
