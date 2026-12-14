//! Private browser host. Reconciliation operates only on expired leases of this installed host.
mod channel;
mod commands;
mod desktop;
mod device;
mod display;
mod files;
mod gestures;
use crate::browser::observation;
mod operator;
mod server;
mod stream;
pub(crate) use server::serve;
mod lease;
mod tabs;
mod viewer;
use super::codex;
use crate::{Error, browser::grants};
use homelab_workspace::engine::{ContainerKind, Engine, Host};
use sqlx::{PgPool, Row};
use std::{ffi::OsString, path::Path};
use uuid::Uuid;

fn unavailable(_: std::io::Error) -> Error {
    Error::precondition(
        "The local browser container or its Docker connection could not be verified.",
    )
}
pub(super) fn configuration() -> Result<Host, Error> {
    let file: OsString =
        std::env::var_os("HOMELAB_MIRA_BROWSER_CONFIG").ok_or_else(|| {
            Error::precondition("The Main browser host configuration is required.")
        })?;
    let path = Path::new(&file);
    if !path.is_absolute() {
        return Err(Error::precondition(
            "Use an absolute browser host configuration path.",
        ));
    }
    Host::parse(&codex::read_regular(path, 65536)?).map_err(unavailable)
}
fn lost() -> Error {
    Error::conflict("The browser process or its authorization changed.")
}

struct Cleanup {
    id: Uuid,
    host: Uuid,
    token: Uuid,
    access: Uuid,
    owner: String,
    image: Option<String>,
    desktop: Option<Uuid>,
    phase: String,
    container: Option<String>,
}
impl Cleanup {
    async fn claim(pool: &PgPool, host: Uuid) -> Result<Option<Self>, Error> {
        let mut tx = pool.begin().await?;
        let candidate:Option<(Uuid,String)>=sqlx::query_as("SELECT p.id,g.owner FROM mira_browser_processes p JOIN mira_browser_access g ON g.id=p.access_id WHERE p.host_id=$1 AND p.state<>'removed' AND p.lease_expires_at<=clock_timestamp() ORDER BY p.lease_expires_at,p.id LIMIT 1")
            .bind(host).fetch_optional(&mut *tx).await?;
        let Some((id, owner)) = candidate else {
            return Ok(None);
        };
        grants::lock(&mut tx, &owner).await?;
        let token = Uuid::new_v4();
        let row=sqlx::query("UPDATE mira_browser_processes SET state='cleanup',lease_token=$3,lease_expires_at=clock_timestamp()+interval '15 seconds' WHERE id=$1 AND host_id=$2 AND state<>'removed' AND lease_expires_at<=clock_timestamp() RETURNING access_id,image_id,desktop_connection_id,phase,container_id")
            .bind(id).bind(host).bind(token).fetch_optional(&mut *tx).await?;
        let Some(row) = row else { return Ok(None) };
        let access: Uuid = row.try_get("access_id")?;
        lease::stop(&mut tx, &owner, access).await?;
        let lease = Self {
            id,
            host,
            token,
            owner,
            access,
            image: row.try_get("image_id")?,
            desktop: row.try_get("desktop_connection_id")?,
            phase: row.try_get("phase")?,
            container: row.try_get("container_id")?,
        };
        tx.commit().await?;
        Ok(Some(lease))
    }
    /// Persist a discovered immutable ID before removal. A lost creation response cannot free a slot.
    async fn discovered(&self, pool: &PgPool, id: &str) -> Result<(), Error> {
        let n=sqlx::query("UPDATE mira_browser_processes SET phase='created',container_id=$4,lease_expires_at=clock_timestamp()+interval '15 seconds' WHERE id=$1 AND host_id=$2 AND lease_token=$3 AND state='cleanup' AND phase<>'reserved' AND (container_id IS NULL OR container_id=$4) AND lease_expires_at>clock_timestamp()")
            .bind(self.id).bind(self.host).bind(self.token).bind(id).execute(pool).await?;
        if n.rows_affected() != 1 {
            return Err(lost());
        }
        Ok(())
    }
    async fn finish(
        &self,
        pool: &PgPool,
        evidence: &str,
        id: Option<&str>,
    ) -> Result<(), Error> {
        let mut tx = pool.begin().await?;
        grants::lock(&mut tx, &self.owner).await?;
        let n=sqlx::query("UPDATE mira_browser_processes SET state='removed',removed_at=clock_timestamp(),cleanup_evidence=$4 WHERE id=$1 AND host_id=$2 AND lease_token=$3 AND state='cleanup' AND lease_expires_at>clock_timestamp() AND ((desktop_connection_id IS NOT NULL AND $4='device-fenced') OR (desktop_connection_id IS NULL AND ((phase='reserved' AND $4='not-created') OR (phase='rejected' AND $4='rejected') OR (phase='created' AND container_id=$5 AND $4 IN ('removed','absent')))))")
            .bind(self.id).bind(self.host).bind(self.token).bind(evidence).bind(id).execute(&mut *tx).await?;
        if n.rows_affected() != 1 {
            return Err(lost());
        }
        let closed=sqlx::query("UPDATE mira_browser_access g SET state='closed',closed_at=clock_timestamp(),policy=NULL WHERE g.id=$1 AND g.owner=$2 AND state IN ('active','stopping') AND NOT EXISTS (SELECT FROM mira_browser_processes p WHERE p.access_id=g.id AND p.state<>'removed')")
            .bind(self.access).bind(&self.owner).execute(&mut *tx).await?;
        if closed.rows_affected() == 1 {
            sqlx::query("INSERT INTO mira_audit(id,owner,actor,action,target,created_at) VALUES($1,$2,'browser:cleanup','browser.access_closed',$3,clock_timestamp())")
                .bind(Uuid::now_v7()).bind(&self.owner).bind(self.access.to_string()).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }
    async fn reconcile(&self, pool: &PgPool, engine: &Engine) -> Result<(), Error> {
        if self.desktop.is_some() {
            return self.finish(pool, "device-fenced", None).await;
        }
        if self.phase == "reserved" {
            return self.finish(pool, "not-created", None).await;
        }
        let image = self.image.as_deref().ok_or_else(lost)?;
        let container = engine.container(ContainerKind::Browser, self.id, image);
        let known = self.container.as_deref();
        match container.inspect(known).await.map_err(unavailable)? {
            Some(id) => {
                self.discovered(pool, &id).await?;
                container.remove(&id).await.map_err(unavailable)?;
                self.finish(pool, "removed", Some(&id)).await
            }
            None if known.is_some() => self.finish(pool, "absent", known).await,
            None if self.phase == "rejected" => self.finish(pool, "rejected", None).await,
            None => Err(Error::conflict(
                "Browser container creation is still uncertain.",
            )),
        }
    }
}
pub(crate) async fn recover(pool: &PgPool) -> Result<(), Error> {
    let host = configuration()?;
    let engine = Engine::local(&host.socket_path).map_err(unavailable)?;
    // One uncertain creation must not strand independent expired sessions.
    let mut outcome = Ok(());
    for _ in 0..homelab_browser::SESSIONS {
        let Some(lease) = Cleanup::claim(pool, host.host_id).await? else {
            break;
        };
        outcome = outcome.and(lease.reconcile(pool, &engine).await);
    }
    outcome
}
