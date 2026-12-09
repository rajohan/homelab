mod guidance;
use super::health;
pub(in crate::mira) mod leases;
mod notifications;
mod runner;
pub(in crate::mira) mod task;
use super::{
    codex::Runtime as Codex,
    connection,
    integration_records::mail::{outbox, poll, provider::Provider},
    runtime::{Inspection, Runtime},
    skills,
};
use crate::Error;
use chrono::SecondsFormat;
use futures_util::{FutureExt, StreamExt, stream};
use serde_json::{Value, json};
use sqlx::{Connection, PgPool, Row};
use std::{path::Path, sync::Arc, time::Duration};
use tokio::{
    sync::watch,
    time::{MissedTickBehavior, interval},
};
use uuid::Uuid;

fn timer(seconds: u64) -> tokio::time::Interval {
    let mut tick = interval(Duration::from_secs(seconds));
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    tick
}
// In-flight integration work takes a shared permit. A drain can be acknowledged only
// while holding the exclusive permit, after all admitted provider operations have finished.
struct Integrations {
    mail: Option<Provider>,
    github: Option<&'static super::github::Provider>,
    moltbook: Option<&'static super::integrations::moltbook::Provider>,
    herenow: Option<&'static super::integrations::herenow::Provider>,
    active: tokio::sync::RwLock<()>,
}
pub(super) const DRAIN: &str = "SELECT id FROM release_deployments WHERE finished_at IS NULL UNION ALL SELECT (value->>'id')::uuid FROM operation_snapshots WHERE key='maintenance.proxmox.active' LIMIT 1";

impl Integrations {
    async fn cycle(&self, pool: &PgPool) -> Result<(), Error> {
        let _active = self.active.read().await;
        if sqlx::query_scalar::<_, Uuid>(DRAIN)
            .fetch_optional(pool)
            .await?
            .is_some()
        {
            return Ok(());
        }
        let delivery = async {
            outbox::reconcile(pool, self.mail.as_ref()).await?;
            if let Some(mail) = &self.mail {
                outbox::dispatch(pool, mail).await?;
            }
            Ok::<(), Error>(())
        };
        let intake = async {
            if let Some(mail) = &self.mail {
                poll::run(pool, mail).await?;
            }
            Ok::<(), Error>(())
        };
        let publications = async {
            super::github::reconcile(pool, self.github).await?;
            if let Some(github) = self.github {
                github.inspect(pool).await?;
                github.dispatch(pool).await?;
            }
            Ok::<(), Error>(())
        };
        // Leave connections for heartbeats and run leases while providers wait on I/O.
        let mut providers = stream::iter([
            delivery.boxed(),
            intake.boxed(),
            publications.boxed(),
            super::integration_records::publication::cycle(pool, self.herenow).boxed(),
            super::integration_records::social::cycle(pool, self.moltbook).boxed(),
            super::improvements::coordinator::cycle(pool, self.github).boxed(),
        ])
        .buffer_unordered(2);
        let mut result = Ok(());
        while let Some(completed) = providers.next().await {
            result = result.and(completed);
        }
        result
    }
}
async fn heartbeat(
    pool: &PgPool,
    worker: Uuid,
    runtime: &impl Runtime,
    observed: &Inspection,
    integrations: &Integrations,
) -> Result<bool, Error> {
    let mut tx = pool.begin().await?;
    let current = sqlx::query(
        "SELECT model,chosen_model,models,quotas FROM mira_runtime_status WHERE id=1 FOR UPDATE",
    )
    .fetch_optional(&mut *tx)
    .await?;
    let (models, quotas) = if observed.state == "error" {
        current
            .as_ref()
            .map(|r| (r.get::<Value, _>("models"), r.get::<Value, _>("quotas")))
            .unwrap_or((json!([]), json!([])))
    } else {
        (json!(observed.models), json!(observed.quotas))
    };
    let available = models.as_array().map(Vec::as_slice).unwrap_or_default();
    let previous = current
        .as_ref()
        .and_then(|r| r.get::<Option<String>, _>("model"));
    let chosen = current
        .as_ref()
        .and_then(|r| r.get::<Option<String>, _>("chosen_model"));
    let model = runtime
        .configured_model()
        .or_else(|| {
            // The operator's choice, while the account still offers it.
            chosen
                .as_deref()
                .filter(|m| available.iter().any(|v| v["model"] == *m))
        })
        .or_else(|| {
            previous
                .as_deref()
                .filter(|m| available.iter().any(|v| v["model"] == *m))
        })
        .or_else(|| {
            available
                .iter()
                .find(|v| v["isDefault"] == true)
                .and_then(|v| v["model"].as_str())
        })
        .or_else(|| available.first().and_then(|v| v["model"].as_str()))
        .or(previous.as_deref());
    let drain = sqlx::query_scalar::<_, Uuid>(DRAIN)
        .fetch_optional(&mut *tx)
        .await?;
    let default_ready = model.is_some_and(|m| available.iter().any(|v| v["model"] == m));
    let ready = drain.is_none() && observed.state == "connected" && !available.is_empty();
    let notice = if drain.is_some() {
        Some("Mira is waiting for the Homelab deployment. Queued work is preserved.")
    } else if observed.state != "connected" {
        Some(connection::message(observed.state))
    } else if !default_ready {
        Some(
            "The default model is unavailable. Work using it is waiting; choose an available model in Chat or Automation settings.",
        )
    } else {
        None
    };
    let provider = json!({"state":observed.state,"checkedAt":observed.at.to_rfc3339_opts(SecondsFormat::Millis,true)});
    // A separate check below records a drained window only after owned work has actually stopped.
    sqlx::query("INSERT INTO mira_runtime_status(id,worker_id,version,model,ready,message,heartbeat_at,models,skill_catalog_hash,skill_catalog_worker_id,quotas,chatgpt,integrations) VALUES(1,$1,$2,$3,$4,$5,now(),$6,$7,$1,$8,$9,$10)
      ON CONFLICT(id) DO UPDATE SET worker_id=EXCLUDED.worker_id,version=EXCLUDED.version,model=EXCLUDED.model,ready=EXCLUDED.ready,message=EXCLUDED.message,heartbeat_at=now(),models=EXCLUDED.models,integrations=EXCLUDED.integrations,skill_catalog_hash=EXCLUDED.skill_catalog_hash,skill_catalog_worker_id=EXCLUDED.worker_id,quotas=EXCLUDED.quotas,chatgpt=EXCLUDED.chatgpt,deployment_drained_for=NULL")
        .bind(worker).bind(env!("CARGO_PKG_VERSION")).bind(model).bind(ready).bind(notice).bind(models).bind(skills::catalog_hash()?).bind(quotas).bind(provider).bind(json!(integrations.mail.iter().map(Provider::heartbeat).chain(integrations.github.map(super::github::Provider::heartbeat)).chain(integrations.moltbook.into_iter().flat_map(super::integrations::moltbook::Provider::heartbeat)).chain(integrations.herenow.map(super::integrations::herenow::Provider::heartbeat)).chain(super::operations::registered_inventory()).collect::<Vec<_>>())).execute(&mut *tx).await?;
    let drained = if let Some(drain) = drain
        && let Ok(_drained) = integrations.active.try_write()
    {
        sqlx::query("UPDATE mira_runtime_status SET deployment_drained_for=$2 WHERE id=1 AND worker_id=$1 AND NOT EXISTS(SELECT 1 FROM mira_runs WHERE state='running') AND NOT EXISTS(SELECT 1 FROM mira_chatgpt_login WHERE state IN ('starting','waiting') AND expires_at>now())")
            .bind(worker).bind(drain).execute(&mut *tx).await?.rows_affected() == 1
    } else {
        false
    };
    let waiting =
        (observed.state != "connected").then(|| connection::message(observed.state));
    sqlx::query("UPDATE mira_runs SET message=$1 WHERE state='queued' AND NOT cancel_requested AND message IS DISTINCT FROM $1 AND (message IS NULL OR message LIKE 'ChatGPT %')").bind(waiting).execute(&mut *tx).await?;
    tx.commit().await?;
    // The host verifies the new service while deployment still holds the work queue.
    // Only acknowledge health after the executor has persisted its own drain receipt.
    Ok(ready || drained)
}

async fn expire_logins(pool: &PgPool, worker: Uuid) -> Result<(), Error> {
    sqlx::query("UPDATE mira_chatgpt_login SET state='failed',verification_url=NULL,user_code=NULL,message='Sign-in interrupted by executor restart. Sign in again.' WHERE state IN ('starting','waiting') AND worker_id IS DISTINCT FROM $1").bind(worker).execute(pool).await?;
    Ok(())
}

/// Run only against the explicitly configured Mira profile. A session lock prevents two coordinators owning it.
pub(crate) async fn run(pool: &PgPool, path: &Path, once: bool) -> Result<(), Error> {
    super::codex::images::serve(path);
    let providers = Providers {
        codex: Codex::load(path).await?,
        claude: super::claude::Runtime::configured()?,
    };
    serve(pool, &providers, once).await
}

/// Every configured provider behind one runtime. Codex holds the sign-in the dashboard
/// shows and decides readiness; Claude adds its models when its subscription is accepted.
struct Providers {
    codex: Codex,
    claude: Option<super::claude::Runtime>,
}
impl Runtime for Providers {
    fn configured_model(&self) -> Option<&str> {
        self.codex.configured_model()
    }
    async fn inspect(&self) -> Inspection {
        let mut observed = Runtime::inspect(&self.codex).await;
        if let Some(claude) = &self.claude
            && observed.state == "connected"
        {
            observed.models.extend(claude.inspect().await.models);
        }
        observed
    }
    async fn login_next(&self, pool: &PgPool, worker: Uuid) -> Result<bool, Error> {
        Runtime::login_next(&self.codex, pool, worker).await
    }
    async fn report(
        &self,
        pool: &PgPool,
        claim: &leases::Claim,
        reply: &mut super::runtime::Reply,
    ) -> Result<leases::Outcome, Error> {
        match &self.claude {
            Some(claude) if claude.runs(&claim.model) => {
                claude.report(pool, claim, reply).await
            }
            _ => Runtime::report(&self.codex, pool, claim, reply).await,
        }
    }
    async fn cleanup(&self, pool: &PgPool) -> Result<(), Error> {
        self.codex.cleanup(pool).await
    }
}

async fn serve(pool: &PgPool, runtime: &impl Runtime, once: bool) -> Result<(), Error> {
    let integrations = Integrations {
        mail: Provider::configured()?,
        github: super::github::Provider::configured()?,
        moltbook: super::integrations::moltbook::Provider::configured()?,
        herenow: super::integrations::herenow::Provider::configured()?,
        active: Default::default(),
    };
    let mut session = pool.acquire().await?.detach();
    let exclusive = sqlx::query_scalar::<_, bool>(
        "SELECT pg_try_advisory_lock(hashtextextended('homelab:mira:executor',0))",
    )
    .fetch_one(&mut session)
    .await?;
    if !exclusive {
        return Err(Error::conflict(
            "This dashboard already has a running Mira executor.",
        ));
    }
    let worker = Uuid::now_v7();
    expire_logins(pool, worker).await?;
    let first = Arc::new(runtime.inspect().await);
    let ready = heartbeat(pool, worker, runtime, &first, &integrations).await?;
    if once {
        if runtime.login_next(pool, worker).await? {
            heartbeat(
                pool,
                worker,
                runtime,
                &runtime.inspect().await,
                &integrations,
            )
            .await?;
        }
        integrations.cycle(pool).await?;
        runner::run(pool, runtime, worker, true).await?;
        super::lifecycle::archive_completed(pool, None).await?;
        cleanup(pool, runtime).await?;
        session.close().await?;
        return Ok(());
    }
    let listener = health::bind("HOMELAB_MIRA_HEALTH_PORT", 3440).await?;
    let (health_tx, health_rx) = watch::channel(ready.then(std::time::Instant::now));
    let (inspect_tx, inspect_rx) = watch::channel(first);
    let wake = tokio::sync::Notify::new();
    let inspections = async {
        loop {
            tokio::select! {_=tokio::time::sleep(Duration::from_secs(30))=>{},_=wake.notified()=>{}}
            inspect_tx.send_replace(Arc::new(runtime.inspect().await));
        }
    };
    let persistence = async {
        let mut tick = timer(5);
        // Readiness is not refreshed while the heartbeat fails, so health reports the outage.
        let mut tolerance = crate::Tolerance::new(Duration::from_secs(120));
        loop {
            tick.tick().await;
            // This connection holds the lock that makes this the only executor. Losing it lets
            // another executor start, so it ends this one at once and is never retried.
            session.ping().await?;
            let started = std::time::Instant::now();
            let beat = async {
                let observation = inspect_rx.borrow().clone();
                let ready =
                    heartbeat(pool, worker, runtime, &observation, &integrations).await?;
                health_tx.send_replace(ready.then(std::time::Instant::now));
                Ok(())
            };
            tolerance.check("Mira heartbeat", started, beat.await)?;
        }
        #[allow(unreachable_code)]
        Ok::<(), Error>(())
    };
    let logins = async {
        let mut tick = timer(1);
        let mut tolerance = crate::Tolerance::new(Duration::from_secs(120));
        loop {
            tick.tick().await;
            let started = std::time::Instant::now();
            let next = runtime.login_next(pool, worker).await.map(|changed| {
                if changed {
                    wake.notify_one()
                }
            });
            tolerance.check("Mira provider sign-in polling", started, next)?;
        }
        #[allow(unreachable_code)]
        Ok::<(), Error>(())
    };
    let files = async {
        let mut tick = timer(60);
        loop {
            tick.tick().await;
            if let Err(error) = cleanup(pool, runtime).await {
                tracing::warn!(error = %error.1, "Mira cleanup will retry");
            }
        }
        #[allow(unreachable_code)]
        Ok::<(), Error>(())
    };
    let providers = async {
        let mut tick = timer(5);
        loop {
            tick.tick().await;
            if let Err(error) = integrations.cycle(pool).await {
                tracing::warn!(error = %error.1, "Mira integration dispatch could not complete");
            }
            if let Err(error) = super::memory::index(pool).await {
                tracing::warn!(error = %error.1, "Mira will retry indexing saved memory");
            }
        }
    };
    let archives = async {
        let mut tick = timer(15);
        let mut after = None;
        loop {
            tick.tick().await;
            match super::lifecycle::archive_completed(pool, after).await {
                Ok(next) => after = next,
                Err(error) => {
                    tracing::warn!(error = %error.1, "Mira will retry archiving completed task chats")
                }
            }
        }
    };
    let result = tokio::select! {
      res=health::serve(listener,vec![(health_rx,Duration::from_secs(30))])=>res,res=persistence=>res,res=logins=>res,res=files=>res,res=runner::run(pool,runtime,worker,false)=>res,
      _=providers=>Err(Error::precondition("Mira integration polling stopped unexpectedly.")),
      _=archives=>Err(Error::precondition("Mira task chat archiving stopped unexpectedly.")),
      _=inspections=>Err(Error::precondition("Mira provider polling stopped unexpectedly.")),
      _=crate::worker::shutdown()=>Ok(()),
    };
    sqlx::query("UPDATE mira_runtime_status SET ready=false,heartbeat_at='-infinity',deployment_drained_for=NULL WHERE id=1 AND worker_id=$1").bind(worker).execute(pool).await?;
    session.close().await?;
    result
}

async fn cleanup(pool: &PgPool, runtime: &impl Runtime) -> Result<(), Error> {
    let (files, devices, provider, events, proposals, browser, memory, delegated) = tokio::join!(
        crate::attachments::cleanup(pool),
        crate::companion::cleanup(pool),
        runtime.cleanup(pool),
        super::automations::events::cleanup(pool),
        sqlx::query("UPDATE mira_tool_receipts SET proposal=NULL,state='expired',message='The proposed change expired without approval.',finished_at=now() WHERE state='awaiting_approval' AND created_at<=now()-interval '24 hours'").execute(pool),
        crate::browser::grants::cleanup(pool),
        super::memory::purge(pool),
        super::agents::recall(pool)
    );
    files?;
    devices?;
    provider?;
    events?;
    proposals?;
    browser?;
    memory?;
    delegated?;
    Ok(())
}
