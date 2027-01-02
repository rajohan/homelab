use super::*;
use crate::calendar::automatic::{Interruption, Work};
use chrono::{DateTime, Utc};
use sqlx::Row;

pub(super) struct Claim {
    pub id: Uuid,
    pub target: String,
    pub configuration: String,
    pub plan: Value,
    pub receipt: Value,
    pub state: String,
    pub expired: bool,
    pub policy_version: Option<i32>,
    window_end: Option<DateTime<Utc>>,
    controller: Uuid,
    lease: Uuid,
}
pub(super) struct Transition<'a> {
    pub state: &'a str,
    pub phase: &'a str,
    pub message: &'a str,
    pub finished: bool,
    pub interruption: Option<Interruption>,
}
impl<'a> Transition<'a> {
    pub fn pending(state: &'a str, phase: &'a str, message: &'a str) -> Self {
        Self {
            state,
            phase,
            message,
            finished: false,
            interruption: None,
        }
    }
    pub fn finished(state: &'a str, phase: &'a str, message: &'a str) -> Self {
        Self {
            state,
            phase,
            message,
            finished: true,
            interruption: None,
        }
    }
}

impl Claim {
    pub async fn check_policy(&mut self, pool: &PgPool) -> Result<bool, Error> {
        let Some(version) = self.policy_version else {
            return Ok(true);
        };
        if let Some(end) = self.window_end {
            let mut db = pool.acquire().await?;
            if policy::allowed(&mut db, &self.target, &self.configuration, version, end)
                .await?
            {
                return Ok(true);
            }
        }
        // Recheck under the queue lock. A tick that still has authority writes nothing.
        self.write(
            pool,
            Transition::pending(
                "waiting",
                "draining",
                "Waiting for active work to finish.",
            ),
            None,
            None,
        )
        .await
    }
    pub async fn take(pool: &PgPool, controller: Uuid) -> Result<Option<Self>, Error> {
        let waiting:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM release_deployments WHERE finished_at IS NULL AND (lease_expires_at IS NULL OR lease_expires_at<=clock_timestamp()))").fetch_one(pool).await?;
        if !waiting {
            return Ok(None);
        }
        let mut tx = pool.begin().await?;
        lock_queue(&mut tx).await?;
        let lease = Uuid::now_v7();
        let row=sqlx::query("UPDATE release_deployments SET controller=$1,lease_token=$2,lease_expires_at=clock_timestamp()+interval '180 seconds'
            WHERE id=(SELECT id FROM release_deployments WHERE finished_at IS NULL AND (lease_expires_at IS NULL OR lease_expires_at<=clock_timestamp()) ORDER BY id LIMIT 1)
            RETURNING id,target,configuration,plan,receipt,state,policy_version,window_ends_at,created_at NOT BETWEEN clock_timestamp()-interval '30 minutes' AND clock_timestamp()+interval '1 minute' AS expired")
            .bind(controller).bind(lease).fetch_optional(&mut *tx).await?;
        tx.commit().await?;
        let Some(r) = row else { return Ok(None) };
        Ok(Some(Self {
            id: r.try_get("id")?,
            target: r.try_get("target")?,
            configuration: r.try_get("configuration")?,
            plan: r.try_get("plan")?,
            receipt: r
                .try_get::<Option<Value>, _>("receipt")?
                .unwrap_or_default(),
            state: r.try_get("state")?,
            expired: r.try_get("expired")?,
            policy_version: r.try_get("policy_version")?,
            window_end: r.try_get("window_ends_at")?,
            controller,
            lease,
        }))
    }
    pub async fn release(&self, pool: &PgPool) -> Result<(), Error> {
        sqlx::query("UPDATE release_deployments SET controller=NULL,lease_token=NULL,lease_expires_at=NULL WHERE id=$1 AND lease_token=$2")
            .bind(self.id).bind(self.lease).execute(pool).await?;
        Ok(())
    }
    pub async fn write(
        &mut self,
        pool: &PgPool,
        mut step: Transition<'_>,
        receipt: Option<&Value>,
        replacement: Option<Replacement<'_>>,
    ) -> Result<bool, Error> {
        let mut tx = pool.begin().await?;
        lock_queue(&mut tx).await?;
        let mut allowed = true;
        if let Some(version) = self.policy_version
            && self.state == "waiting"
            && matches!(step.state, "waiting" | "submitting")
        {
            allowed = if let Some(end) = self.window_end {
                policy::allowed(&mut tx, &self.target, &self.configuration, version, end)
                    .await?
            } else {
                false
            };
            if !allowed {
                step = Transition::finished(
                    "cancelled",
                    "policy",
                    "Automatic deployment cancelled before replacement because its policy or maintenance window changed.",
                );
            }
        }
        let receipt = receipt.filter(|_| allowed);
        let evidence = receipt.unwrap_or(&self.receipt);
        // Preflight can outlast the drain deadline. Refuse the first submission here,
        // then let the next tick close the expired request. Paired work already
        // submitted to Auth still needs its Main step and recovery journal.
        let row:Option<bool>=sqlx::query_scalar("WITH previous AS (
            SELECT id,(state,phase,message,coalesce(receipt,'null'::jsonb)) IS DISTINCT FROM ($3::text,$4::text,$5::text,$6::jsonb) AS changed
            FROM release_deployments WHERE id=$1 AND lease_token=$2 AND lease_expires_at>clock_timestamp() AND finished_at IS NULL
            AND ($3 <> 'submitting' OR state <> 'waiting' OR created_at BETWEEN clock_timestamp()-interval '30 minutes' AND clock_timestamp()+interval '1 minute') FOR UPDATE)
            UPDATE release_deployments d SET state=$3,phase=$4,message=$5,receipt=$6,updated_at=CASE WHEN p.changed OR $7 THEN now() ELSE d.updated_at END,
            finished_at=CASE WHEN $7 THEN now() END FROM previous p WHERE d.id=p.id RETURNING p.changed")
            .bind(self.id).bind(self.lease).bind(step.state).bind(step.phase).bind(step.message).bind(evidence).bind(step.finished).fetch_optional(&mut *tx).await?;
        let Some(changed) = row else { return Ok(false) };
        let deployment = Work::Deployment(self.id);
        let interrupting = step.interruption.is_some();
        if let Some(impact) = step.interruption {
            deployment.start(&mut tx, impact).await?;
        } else if step.finished || step.phase == "auth_complete" {
            deployment.finish(&mut tx).await?;
        }
        if step.finished {
            let action = format!("releases.{}", step.state);
            sqlx::query("INSERT INTO operation_audit(id,actor,action,target,message) VALUES($1,$2,$3,$4,$5)")
                .bind(Uuid::now_v7()).bind(format!("worker:{}",self.controller)).bind(&action).bind(self.id.to_string()).bind(step.message).execute(&mut *tx).await?;
            crate::events::append(
                &mut tx,
                "system:operations",
                &action,
                &self.id.to_string(),
            )
            .await?;
        } else if changed {
            crate::events::append(
                &mut tx,
                "system:operations",
                "releases.progress",
                &self.id.to_string(),
            )
            .await?;
        }
        if allowed && let Some(replacement) = replacement {
            replacement.record(&mut tx).await?;
        }
        if step.finished && step.state == "succeeded" {
            if self.plan.get("tools").is_some() {
                tools::after_release(&mut tx, self.id, &self.plan).await?;
            } else {
                crate::ops::updates::automatic::soon(&mut tx).await?;
            }
        }
        tx.commit().await?;
        if interrupting {
            crate::ops::delivery::before_dispatch(pool).await;
        }
        self.state = step.state.into();
        if let Some(r) = receipt {
            self.receipt = r.clone();
        }
        Ok(allowed)
    }
}
pub(super) async fn drain(pool: &PgPool, id: Uuid) -> Result<Value, Error> {
    Ok(sqlx::query_scalar("SELECT jsonb_build_object(
        'jobs',EXISTS(SELECT 1 FROM job_runs WHERE state='running'),
        'workers',EXISTS(SELECT 1 FROM workers WHERE heartbeat_at>clock_timestamp()-interval '30 seconds' AND deployment_drained_for IS DISTINCT FROM $1::uuid),
        'legacy',EXISTS(SELECT 1 FROM workers WHERE heartbeat_at>clock_timestamp()-interval '30 seconds' AND deployment_protocol<>1),
        'runtime',EXISTS(SELECT 1 FROM mira_runtime_status WHERE heartbeat_at>clock_timestamp()-interval '30 seconds'),
        'mira',EXISTS(SELECT 1 FROM mira_runtime_status WHERE heartbeat_at>clock_timestamp()-interval '30 seconds' AND deployment_drained_for IS DISTINCT FROM $1::uuid)
            OR EXISTS(SELECT 1 FROM mira_runs WHERE state='running' AND lease_expires_at>clock_timestamp())
            OR EXISTS(SELECT 1 FROM mira_code_jobs WHERE lease_expires_at>clock_timestamp()),
        'browsers',EXISTS(SELECT 1 FROM mira_browser_processes WHERE state<>'removed'),
        'code',EXISTS(SELECT 1 FROM mira_code_jobs WHERE state='running' OR cleanup='pending'))")
        .bind(id).fetch_one(pool).await?)
}
pub(super) fn failure(r: &Value, progress: &Value, recovered: bool) -> String {
    let stage = if progress.is_null() {
        "Deployment failed. "
    } else if progress["stage"] == "auth" {
        "Auth deployment failed. "
    } else if progress["authAlreadyCurrent"] == true {
        "Auth already runs the release, but deployment on the dashboard host failed. "
    } else {
        "Auth was updated, but deployment on the dashboard host failed. "
    };
    let recovery = if !recovered {
        "Work remains paused. Inspect the host journal and database backup before recovery."
    } else if r["changesStarted"] == false && r["code"] != "operator_recovered" {
        "The runner did not start replacing services on this host. Queued work can continue."
    } else {
        "The previous services on this host are verified. Queued work can continue."
    };
    let refused;
    let prefix = match r["code"].as_str() {
        Some("backup_size_limit") => "The database backup exceeded the 8 GiB limit. ",
        Some("backup_space") => {
            "The database backup needs more free disk space. At least 1 GiB must remain available. "
        }
        Some("backup_verification") => "The database backup could not be verified. ",
        Some("command_timeout") => "A deployment command timed out. ",
        Some("command_output_limit") => {
            "A deployment command exceeded its output limit. "
        }
        Some("compose_source") => {
            "The release's Compose file for this host could not be read or does not resolve here. "
        }
        Some("compose_source_names") => {
            "The release passes a new environment name to a service that its Compose file for this host does not list. "
        }
        Some("release_recipe") => {
            "The release's Compose file carries a different release recipe than the confirmed one. Bring the recipe in use and the host's copy in step with the release first. "
        }
        // The reason names the setting and what it must be, never its value.
        Some("auth_configuration") => match r["reason"].as_str() {
            Some(reason) => {
                refused = format!("Auth rejected its configuration. {reason}. ");
                refused.as_str()
            }
            None => {
                "Auth's configuration could not be checked with the release's image. "
            }
        },
        _ => "",
    };
    format!("{stage}{prefix}{recovery}")
}
