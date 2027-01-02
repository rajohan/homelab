use super::{
    batch, discovered,
    evidence::Observation,
    recipe::{self, Kind, Recipe},
};
use crate::{
    Error,
    calendar::automatic::{Interruption, Work},
    ops::{
        audit, host, lock_queue, releases, sha256,
        updates::{config, configuration},
    },
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use tokio::sync::watch;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Restart {
    id: Uuid,
    target: String,
    configuration: String,
    expected: Observation,
    reported_host: Option<String>,
    unit: Option<String>,
    #[serde(default)]
    required_only: bool,
    phase: String,
    started: i64,
}
struct Binding<'a> {
    base: &'a Recipe,
    target: Recipe,
    controller: &'a config::Target,
    guest: Option<&'a config::Target>,
}

impl Restart {
    fn binding<'a>(
        &self,
        recipes: &'a [Recipe],
        connections: &'a [config::Target],
    ) -> Option<Binding<'a>> {
        let base = recipes.iter().find(|r| {
            r.id == self.reported_host.as_ref().unwrap_or(&self.target).as_str()
        })?;
        let target = match (&self.reported_host, &self.unit) {
            (Some(_), Some(unit)) => discovered::recipe(base, unit).ok()?,
            (None, None) => base.clone(),
            _ => return None,
        };
        if target.id != self.target
            || self.required_only
                && (target.kind != Kind::Service
                    || self.expected.service_restart_required != Some(true))
            || target
                .revision(connections, self.reported_host.as_deref())
                .ok()?
                != self.configuration
        {
            return None;
        }
        let lookup = |name: &str| connections.iter().find(|t| t.id == name);
        let (controller, guest) = match (&target.proxmox, target.physical_node) {
            (Some(p), _) => {
                let guest = if target
                    .service
                    .as_deref()
                    .is_some_and(discovered::requires_fresh_ssh)
                {
                    Some(lookup(&target.connection)?)
                } else {
                    None
                };
                (lookup(&p.connection)?, guest)
            }
            (None, Some(true)) if target.kind == Kind::Host && !self.required_only => {
                (lookup(&target.connection)?, None)
            }
            _ => return None,
        };
        Some(Binding {
            base,
            target,
            controller,
            guest,
        })
    }
    async fn finish(&self, pool: &PgPool, state: &str) -> Result<(), Error> {
        let mut tx = pool.begin().await?;
        lock_queue(&mut tx).await?;
        let removed=sqlx::query("DELETE FROM operation_snapshots a WHERE a.key='maintenance.proxmox.active' AND a.value->>'id'=$1 AND EXISTS (SELECT FROM operation_snapshots j WHERE j.key='maintenance.proxmox.run:'||$1 AND j.value->>'phase'=$2)")
            .bind(self.id.to_string()).bind(&self.phase).execute(&mut *tx).await?;
        if removed.rows_affected() == 1 {
            Work::Restart(self.id).finish(&mut tx).await?;
            sqlx::query("UPDATE operation_snapshots SET value=jsonb_set(value,'{phase}',to_jsonb($2::text)),captured_at=now() WHERE key='maintenance.proxmox.run:'||$1").bind(self.id.to_string()).bind(state).execute(&mut *tx).await?;
            audit(
                &mut tx,
                "worker",
                &format!("maintenance.proxmox.{state}"),
                &self.target,
            )
            .await?;
            // The unit may be one a host lists as running with an earlier release's files.
            if state == "verified" {
                configuration::soon(&mut tx).await?;
            }
        }
        tx.commit().await?;
        Ok(())
    }
    async fn advance(
        &mut self,
        pool: &PgPool,
        now: i64,
        call: &impl AsyncFn(&config::Target, &str, &Value, Duration) -> Result<Value, Error>,
    ) -> Result<(), Error> {
        let age = now.saturating_sub(self.started);
        let waiting = self.phase == "waiting";
        if waiting && age >= 300 {
            return self.finish(pool, "refused").await;
        }
        if !(waiting || self.phase == "submitted") {
            return Err(Error::conflict("Unexpected restart phase."));
        }
        if age >= 3600 {
            return self.finish(pool, "unverified").await;
        }
        let connections = config::load()?.targets;
        let recipes = recipe::load(&connections)?;
        let Some(binding) = self.binding(&recipes, &connections) else {
            if waiting {
                return self.finish(pool, "refused").await;
            }
            return Ok(());
        };
        if age
            >= if binding.target.physical_node == Some(true) {
                3600
            } else {
                1000
            }
        {
            return self.finish(pool, "unverified").await;
        }
        let mut intent = json!({"id":self.id,"authority":binding.base,"unit":self.unit,"bootId":self.expected.boot_id,
            "invocationId":self.expected.invocation_id,"requiredOnly":self.required_only,"wasRequired":self.expected.service_restart_required==Some(true),"expires":self.started+300});
        intent.sort_all_objects();
        if waiting {
            let needs_runtime = releases::require_mira_drain()?;
            let mut tx = pool.begin().await?;
            let changed=sqlx::query("UPDATE operation_snapshots SET value=jsonb_set(value,'{phase}','\"submitted\"'::jsonb),captured_at=now()
                WHERE key='maintenance.proxmox.run:'||$1 AND value->>'phase'='waiting'
                AND EXISTS(SELECT FROM operation_snapshots WHERE key='maintenance.proxmox.active' AND value->>'id'=$1)
                AND NOT EXISTS(SELECT FROM job_runs WHERE state='running')
                AND NOT EXISTS(SELECT FROM workers WHERE heartbeat_at>now()-interval '30 seconds' AND (deployment_protocol<>1 OR deployment_drained_for IS DISTINCT FROM $2))
                AND (EXISTS(SELECT FROM mira_runtime_status WHERE deployment_drained_for=$2 AND heartbeat_at>now()-interval '15 seconds') OR (NOT $3 AND NOT EXISTS(SELECT FROM mira_runtime_status WHERE heartbeat_at>now()-interval '30 seconds')))
                AND NOT EXISTS(SELECT FROM mira_browser_processes WHERE state<>'removed')
                AND NOT EXISTS(SELECT FROM mira_code_jobs WHERE (state='running' OR cleanup='pending'))
                AND floor(extract(epoch FROM clock_timestamp())) < $4")
                .bind(self.id.to_string()).bind(self.id).bind(needs_runtime).bind(self.started+300).execute(&mut *tx).await?;
            if changed.rows_affected() == 0 {
                return Ok(());
            }
            // A command sent through PVE may restart a guest rather than PVE.
            let target = &binding.target;
            let connection = connections
                .iter()
                .find(|t| t.id == target.connection)
                .ok_or_else(|| Error::conflict("The restart connection changed."))?;
            let physical = target.physical_node == Some(true);
            let impact = Interruption::restart(
                &target.label,
                config::monitoring_host(connection),
                target.service.as_deref(),
                if physical { 3600 } else { 1000 },
                physical,
            );
            Work::Restart(self.id).start(&mut tx, impact).await?;
            tx.commit().await?;
            self.phase = "submitted".into();
            crate::ops::delivery::before_dispatch(pool).await;
            // Losing this acknowledgement must never submit the command a second time.
            call(
                binding.controller,
                "maintenance-submit",
                &intent,
                Duration::from_secs(25),
            )
            .await?;
        }
        let receipt = call(
            binding.controller,
            "maintenance-status",
            &json!({"id":self.id}),
            Duration::from_secs(100),
        )
        .await?;
        if receipt["id"] != self.id.to_string()
            || receipt["requestHash"] != sha256(&serde_json::to_vec(&intent)?)
        {
            return Ok(());
        }
        match receipt["state"].as_str() {
            Some("refused") => self.finish(pool, "refused").await?,
            Some("verified") => {
                let evidence = &receipt["identity"];
                let Some(boot) = evidence["bootId"]
                    .as_str()
                    .and_then(|v| Uuid::parse_str(v).ok())
                    .filter(|v| !v.is_nil())
                else {
                    return Ok(());
                };
                let invocation = evidence["invocationId"].as_str();
                let service = binding.target.service.as_deref();
                let changed = match service {
                    None => {
                        boot != self.expected.boot_id
                            && evidence.get("invocationId") == Some(&Value::Null)
                    }
                    Some("systemd-manager") => {
                        boot == self.expected.boot_id
                            && invocation == Some(boot.simple().to_string().as_str())
                    }
                    Some(_) => {
                        boot == self.expected.boot_id
                            && invocation.is_some_and(super::evidence::invocation)
                            && invocation != self.expected.invocation_id.as_deref()
                    }
                };
                if !changed {
                    return Ok(());
                }
                if let Some(guest) = binding.guest {
                    let seen = call(
                        guest,
                        "maintenance-state",
                        &json!({"unit":service}),
                        Duration::from_secs(25),
                    )
                    .await?;
                    if seen != *evidence {
                        return Ok(());
                    }
                }
                self.finish(pool, "verified").await?;
            }
            _ => (),
        }
        Ok(())
    }
}

async fn tick(pool: &PgPool) -> Result<(), Error> {
    let row:Option<(Value,i64)>=sqlx::query_as("SELECT j.value,floor(extract(epoch FROM clock_timestamp()))::bigint FROM operation_snapshots a JOIN operation_snapshots j ON j.key='maintenance.proxmox.run:'||(a.value->>'id') AND j.value->>'id'=a.value->>'id' WHERE a.key='maintenance.proxmox.active'").fetch_optional(pool).await?;
    if let Some((value, now)) = row {
        let mut restart: Restart = serde_json::from_value(value)?;
        restart.advance(pool, now, &host::call).await?;
    }
    Ok(())
}

pub(in crate::ops) async fn run(
    pool: &PgPool,
    mut shutdown: watch::Receiver<bool>,
    once: bool,
    registry: &crate::ops::runtime::Registry,
) -> Result<(), Error> {
    let mut timer = tokio::time::interval(Duration::from_secs(5));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        if *shutdown.borrow() {
            return Ok(());
        }
        tokio::select! { biased; _=shutdown.changed()=>return Ok(()),_=timer.tick()=>() }
        let check = async {
            let (controller, batch) =
                tokio::join!(tick(pool), batch::tick(pool, registry));
            controller.and(batch)
        };
        let result = tokio::select! {
            biased;
            _ = shutdown.changed() => return Ok(()),
            result = check => result,
        };
        if once {
            return result;
        }
        if result.is_err() {
            tracing::warn!(
                "Could not confirm maintenance status. The next check will use the recorded operation"
            );
        }
    }
}
