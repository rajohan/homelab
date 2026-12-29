use super::{Cleanup, lost};
use crate::{Error, browser::grants};

use axum::http::StatusCode;
use homelab_workspace::engine::Host;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Postgres, Row, Transaction, postgres::PgRow};
use std::time::Duration;
use uuid::Uuid;

#[derive(Clone)]
pub(super) struct Lease {
    pub id: Uuid,
    pub access: Uuid,
    pub owner: String,
    pub chat: Uuid,
    pub host: Uuid,
    pub token: Uuid,
    pub host_token: Uuid,
    pub profile: Option<Uuid>,
    pub slot: Option<usize>,
    pub scope: String,
    pub initial: String,
    pub mode: String,
    pub reopen: Option<crate::browser::handoff::Saved>,
}
pub(super) async fn pending(pool: &PgPool) -> Result<Vec<(Uuid, String)>, Error> {
    Ok(sqlx::query_as("SELECT g.id,g.owner FROM mira_browser_access g LEFT JOIN mira_runs r ON r.id=g.run_id AND r.owner=g.owner WHERE g.state='pending' AND ((g.retained AND g.run_id IS NULL) OR (r.state='running' AND NOT r.cancel_requested AND r.lease_token=g.run_lease AND r.lease_expires_at>clock_timestamp())) ORDER BY g.created_at,g.id LIMIT 4").fetch_all(pool).await?)
}
impl Lease {
    pub async fn reserve(
        pool: &PgPool,
        host: &Host,
        access: Uuid,
        owner: String,
        devices: &super::desktop::Devices,
    ) -> Result<Option<(Self, Option<super::desktop::Link>)>, Error> {
        let mut tx = pool.begin().await?;
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtextextended('mira:browser:capacity',0))",
        )
        .execute(&mut *tx)
        .await?;
        grants::lock(&mut tx, &owner).await?;
        let Some(g) = grants::get(&mut tx, &owner, access).await? else {
            return Ok(None);
        };
        if !g.try_get::<bool, _>("available")?
            || g.try_get::<String, _>("state")? != "pending"
        {
            return Ok(None);
        }
        let used: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM mira_browser_processes WHERE state<>'removed'",
        )
        .fetch_one(&mut *tx)
        .await?;
        if used >= homelab_browser::SESSIONS {
            return Ok(None);
        }
        let policy: Value = g.try_get("policy")?;
        let scopes = policy["origins"]
            .as_array()
            .filter(|v| v.len() == 1)
            .ok_or_else(lost)?;
        let scope = scopes[0].as_str().ok_or_else(lost)?;
        let initial = policy["initialUrl"].as_str().ok_or_else(lost)?;
        let connected = scope == "connected-web";
        let windows = connected && grants::connected(&owner);
        let switch = policy
            .get("switchToPc")
            .cloned()
            .map(serde_json::from_value::<crate::browser::handoff::Offer>)
            .transpose()?;
        let mut desktop = if windows {
            devices.reserve(
                &owner,
                access,
                switch.as_ref().map(|offer| offer.computer_id),
            )
        } else {
            None
        };
        if let Some(link) = &desktop {
            let valid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM mira_computers WHERE id=$1 AND owner=$2 AND connection_id=$3 AND state='paired' AND expires_at>clock_timestamp() AND connection_expires_at>clock_timestamp())")
                .bind(link.device_id()).bind(&owner).bind(link.connection()).fetch_one(&mut *tx).await?;
            if !valid {
                desktop = None;
            }
        }
        let pc = desktop.as_ref().map(|link| link.connection());
        // Presence and the browser's outbound poll reconnect independently. Give an
        // online Windows app a bounded chance to claim a new session before fallback.
        if pc.is_none() && windows
            && sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT FROM mira_browser_access g JOIN mira_computers c ON c.owner=g.owner
                 WHERE g.id=$1 AND g.created_at>clock_timestamp()-interval '8 seconds'
                 AND c.platform='win32' AND c.state='paired' AND c.expires_at>clock_timestamp()
                 AND c.connection_expires_at>clock_timestamp())"
            ).bind(access).fetch_one(&mut *tx).await?
        {
            return Ok(None);
        }
        let mode: String = g.try_get("mode")?;
        if !matches!(scope, "connected-web" | "internet-web" | "public-web")
            || connected != policy["connected"].as_bool().unwrap_or(false)
            || ((connected || pc.is_some()) && !grants::connected(&owner))
            || (pc.is_some() && !connected)
            || policy["mode"] != mode
            || (initial != "about:blank"
                && homelab_browser::website(initial, scope).is_none())
        {
            return Err(lost());
        }
        let busy:Vec<String>=sqlx::query_scalar("SELECT network_id FROM mira_browser_processes WHERE host_id=$1 AND state<>'removed' AND network_id IS NOT NULL").bind(host.host_id).fetch_all(&mut *tx).await?;
        let slot = host.networks.iter().flatten().position(|s| {
            (s.mode() == Some("connected")) == connected
                && !busy.contains(&s.egress().network_id)
        });
        if pc.is_none() && slot.is_none() && (connected || host.networks.is_some()) {
            return Ok(None);
        }
        let slot = slot.filter(|_| pc.is_none());
        let profile: Option<Uuid> = g.try_get("profile_id")?;
        if pc.is_none()
            && let Some(profile) = profile
        {
            let n=sqlx::query("UPDATE mira_browser_profiles p SET host_id=$3 WHERE id=$1 AND owner=$2 AND state='active' AND (host_id IS NULL OR host_id=$3) AND NOT EXISTS(SELECT FROM mira_browser_processes b JOIN mira_browser_access g ON g.id=b.access_id WHERE g.profile_id=p.id AND b.state<>'removed')").bind(profile).bind(&owner).bind(host.host_id).execute(&mut *tx).await?;
            if n.rows_affected() != 1 {
                return Ok(None);
            }
        }
        let id = Uuid::now_v7();
        let token = Uuid::new_v4();
        let host_token = Uuid::new_v4();
        let n=sqlx::query("UPDATE mira_browser_access SET state='active',host_token=$2,claimed_at=clock_timestamp(),policy=policy-'switchToPc' WHERE id=$1 AND state='pending'").bind(access).bind(host_token).execute(&mut *tx).await?;
        if n.rows_affected() != 1 {
            return Ok(None);
        }
        let network = slot
            .and_then(|i| host.networks.as_ref()?.get(i))
            .map(|s| s.egress().network_id);
        sqlx::query("INSERT INTO mira_browser_processes(id,access_id,host_id,image_id,desktop_connection_id,network_id,lease_token,lease_expires_at) VALUES($1,$2,$3,$4,$5,$6,$7,clock_timestamp()+interval '15 seconds')")
            .bind(id).bind(access).bind(host.host_id).bind(pc.is_none().then_some(&host.image_id)).bind(pc).bind(network).bind(token).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(Some((
            Self {
                id,
                access,
                owner,
                chat: g.try_get("conversation_id")?,
                host: host.host_id,
                token,
                host_token,
                profile,
                slot,
                scope: scope.into(),
                initial: initial.into(),
                mode,
                reopen: switch.map(|offer| offer.tabs),
            },
            desktop,
        )))
    }
    pub fn grant(&self) -> Value {
        let mut grant =
            json!({"origins":[self.scope],"initialUrl":self.initial,"mode":self.mode});
        if self.mode == "control" {
            grant["uploads"] = json!(true);
            grant["downloads"] = json!(true)
        }
        grant
    }
    /// All operator and model commands use the same current process and account checks.
    pub async fn authority(&self, tx: &mut PgConnection) -> Result<PgRow, Error> {
        grants::lock(tx, &self.owner).await?;
        self.authority_locked(tx).await
    }
    async fn authority_locked(&self, tx: &mut PgConnection) -> Result<PgRow, Error> {
        let row = grants::get(tx, &self.owner, self.access)
            .await?
            .ok_or_else(lost)?;
        let state = row.try_get::<&str, _>("state")?;
        if state == "stopping" {
            return Err(Error(
                StatusCode::GONE,
                "The browser session is stopping.".into(),
            ));
        }
        if state != "active" || !row.try_get::<bool, _>("available")? {
            return Err(lost());
        }
        let valid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM mira_browser_processes p JOIN mira_browser_access g ON g.id=p.access_id WHERE p.id=$1 AND p.host_id=$2 AND p.lease_token=$3 AND p.state='active' AND p.lease_expires_at>clock_timestamp() AND g.host_token=$4
             AND (p.desktop_connection_id IS NULL OR EXISTS(SELECT FROM mira_computers c WHERE c.connection_id=p.desktop_connection_id AND c.owner=g.owner AND c.state='paired' AND c.expires_at>clock_timestamp() AND c.connection_expires_at>clock_timestamp())))")
            .bind(self.id).bind(self.host).bind(self.token).bind(self.host_token).fetch_one(&mut *tx).await?;
        if !valid {
            return Err(lost());
        }
        Ok(row)
    }
    /// Only a recorded Stop or switch explains an interrupted poll. An expired
    /// command can also put a session into stopping. Check after cleanup so
    /// reporting never holds the account lock or delays fencing the device.
    pub async fn outcome(
        &self,
        pool: &PgPool,
        result: Result<(), Error>,
    ) -> Result<(), Error> {
        if matches!(result, Err(Error(StatusCode::GONE, _))) {
            let requested: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT FROM mira_audit WHERE owner=$1 AND target=$2
                 AND action IN ('browser.access_stopped','browser.switch_requested'))",
            )
            .bind(&self.owner)
            .bind(self.access.to_string())
            .fetch_one(pool)
            .await?;
            if requested {
                return Ok(());
            }
        }
        result
    }
    /// A run that is being stopped, or that lets its lease or its time run out, has lost
    /// Mira's authority over the browser. One the operator opened goes back to them here,
    /// before that end takes this process's permit or a command of the run with it: the
    /// run itself is settled after it.
    async fn release(&self, tx: &mut Transaction<'_, Postgres>) -> Result<bool, Error> {
        grants::lock(tx, &self.owner).await?;
        let run:Option<Uuid>=sqlx::query_scalar("SELECT g.run_id FROM mira_browser_access g JOIN mira_runs r ON r.id=g.run_id AND r.owner=g.owner
             WHERE g.owner=$1 AND g.id=$2 AND NOT g.retained AND g.policy ? 'operators' AND r.state='running'
             AND (r.cancel_requested OR r.lease_expires_at<=clock_timestamp()+interval '1 second'
                  OR (r.budget_seconds>0 AND r.started_at+r.budget_seconds*interval '1 second'<=clock_timestamp()+interval '1 second'))")
            .bind(&self.owner).bind(self.access).fetch_optional(&mut **tx).await?.flatten();
        let Some(run) = run else {
            return Ok(false);
        };
        grants::hand_back(tx, &self.owner, run).await?;
        Ok(true)
    }
    /// A handover invalidates pending commands. Commit it before returning.
    pub async fn command_authority(
        &self,
        tx: &mut Transaction<'_, Postgres>,
    ) -> Result<Option<PgRow>, Error> {
        if self.release(tx).await? {
            return Ok(None);
        }
        self.authority_locked(tx).await.map(Some)
    }
    pub async fn renew(&self, pool: &PgPool) -> Result<Duration, Error> {
        let mut tx = pool.begin().await?;
        self.release(&mut tx).await?;
        let row = self.authority_locked(&mut tx).await?;
        let remaining: Option<i64> = row.try_get("lease_millis")?;
        let n=sqlx::query("UPDATE mira_browser_processes SET lease_expires_at=clock_timestamp()+interval '15 seconds' WHERE id=$1 AND lease_token=$2 AND lease_expires_at>clock_timestamp()").bind(self.id).bind(self.token).execute(&mut *tx).await?;
        if n.rows_affected() != 1 {
            return Err(lost());
        }
        tx.commit().await?;
        let budget = Duration::from_secs(5);
        Ok(match remaining {
            Some(ms) if ms > 0 => budget.min(Duration::from_millis(ms as u64)),
            Some(_) => return Err(lost()),
            None => budget,
        })
    }
    pub async fn phase(
        &self,
        pool: &PgPool,
        previous: &str,
        next: &str,
        container: Option<&str>,
    ) -> Result<(), Error> {
        let mut tx = pool.begin().await?;
        self.authority(&mut tx).await?;
        let n=sqlx::query("UPDATE mira_browser_processes SET phase=$4,container_id=$5,lease_expires_at=clock_timestamp()+interval '15 seconds' WHERE id=$1 AND lease_token=$2 AND phase=$3 AND state='active' AND lease_expires_at>clock_timestamp()")
            .bind(self.id).bind(self.token).bind(previous).bind(next).bind(container).execute(&mut *tx).await?;
        if n.rows_affected() != 1 {
            return Err(lost());
        }
        tx.commit().await?;
        Ok(())
    }
    pub async fn snapshot(&self, pool: &PgPool) -> Result<Option<String>, Error> {
        let Some(id) = self.profile else {
            return Ok(None);
        };
        let mut tx = pool.begin().await?;
        self.authority(&mut tx).await?;
        let saved=sqlx::query_scalar("SELECT snapshot FROM mira_browser_profiles WHERE id=$1 AND host_id=$2 AND owner=$3 AND state='active'")
            .bind(id).bind(self.host).bind(&self.owner).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(saved)
    }
    pub async fn cleaning(
        &self,
        pool: &PgPool,
        rejected: bool,
    ) -> Result<Cleanup, Error> {
        let mut tx = pool.begin().await?;
        grants::lock(&mut tx, &self.owner).await?;
        let row=sqlx::query("UPDATE mira_browser_processes SET state='cleanup',phase=CASE WHEN $4 AND phase='creating' THEN 'rejected' ELSE phase END,lease_expires_at=clock_timestamp()+interval '15 seconds' WHERE id=$1 AND host_id=$2 AND lease_token=$3 AND state<>'removed' RETURNING image_id,desktop_connection_id,phase,container_id")
            .bind(self.id).bind(self.host).bind(self.token).bind(rejected).fetch_optional(&mut *tx).await?.ok_or_else(lost)?;
        stop(&mut tx, &self.owner, self.access).await?;
        tx.commit().await?;
        Ok(Cleanup {
            id: self.id,
            host: self.host,
            token: self.token,
            owner: self.owner.clone(),
            access: self.access,
            image: row.try_get("image_id")?,
            desktop: row.try_get("desktop_connection_id")?,
            phase: row.try_get("phase")?,
            container: row.try_get("container_id")?,
        })
    }
    pub async fn save(&self, pool: &PgPool, snapshot: String) -> Result<(), Error> {
        let mut tx = pool.begin().await?;
        grants::lock(&mut tx, &self.owner).await?;
        let n=sqlx::query("UPDATE mira_browser_profiles SET snapshot=$5 WHERE id=$1 AND host_id=$2 AND owner=$3 AND state='active' AND EXISTS(SELECT FROM mira_browser_processes p JOIN mira_browser_access g ON g.id=p.access_id WHERE g.profile_id=$1 AND p.id=$4 AND p.lease_token=$6 AND p.state='cleanup' AND p.lease_expires_at>clock_timestamp())")
            .bind(self.profile).bind(self.host).bind(&self.owner).bind(self.id).bind(snapshot).bind(self.token).execute(&mut *tx).await?;
        if n.rows_affected() != 1 {
            return Err(lost());
        }
        tx.commit().await?;
        Ok(())
    }
}
pub(super) async fn stop(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    access: Uuid,
) -> Result<(), Error> {
    grants::scrub_commands(tx, owner, access).await?;
    // Keep the sleep marker when the host retires an idle session.
    sqlx::query("UPDATE mira_browser_access SET state='stopping',policy=NULL WHERE id=$1 AND owner=$2 AND state='active'").bind(access).bind(owner).execute(&mut **tx).await?;
    Ok(())
}
