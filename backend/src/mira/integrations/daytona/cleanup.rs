//! Reconcile previously requested sandboxes even when new paid work is disabled.
use super::{
    Target, configuration,
    control::{Provider, Purpose},
    recorded_name,
};
use crate::Error;
use sqlx::{PgPool, Row};
use uuid::Uuid;

struct Cleanup {
    id: Uuid,
    token: Uuid,
    owner: String,
    record: String,
    hash: String,
    sandbox: Option<String>,
    attempted: bool,
}
impl Cleanup {
    async fn reconcile(&self, pool: &PgPool) -> Result<(), Error> {
        let name = recorded_name(&self.record, &self.owner, self.id, &self.hash)?;
        let original: Target = serde_json::from_str(&self.record)?;
        let configured = configuration()
            .map_err(Error::precondition)?
            .ok_or_else(unavailable)?;
        let current = Provider::new(configured)?;
        let provider = current.for_original(&original)?;
        let found = provider
            .inspect(
                self.id,
                &name,
                &self.hash,
                self.sandbox.as_deref(),
                Purpose::Cleanup,
            )
            .await?;
        match found {
            Some(s) if s.status != "deleted" && s.status != "destroyed" => {
                let changed = sqlx::query("UPDATE mira_daytona_jobs SET delete_attempted=true,sandbox_id=$3,updated_at=clock_timestamp() WHERE id=$1 AND lease_token=$2 AND phase='cleaning' AND cleanup='pending' AND lease_expires_at>clock_timestamp() AND (sandbox_id IS NULL OR sandbox_id=$3)")
                    .bind(self.id).bind(self.token).bind(&s.id).execute(pool).await?;
                if changed.rows_affected() != 1 {
                    return Err(unavailable());
                }
                provider.remove(&s).await?;
                // A successful DELETE is only a receipt. A new GET must confirm absence.
                Ok(())
            }
            None if !self.attempted || self.sandbox.is_none() => Err(unavailable()),
            _ => {
                let mut tx = pool.begin().await?;
                let n = sqlx::query("UPDATE mira_daytona_jobs SET cleanup='confirmed',phase='closed',state=CASE WHEN cancel_requested THEN 'cancelled' ELSE coalesce(outcome,'needs_attention') END,version=version+1,updated_at=clock_timestamp() WHERE id=$1 AND lease_token=$2 AND cleanup='pending' AND phase='cleaning' AND lease_expires_at>clock_timestamp()")
                    .bind(self.id).bind(self.token).execute(&mut *tx).await?;
                if n.rows_affected() != 1 {
                    return Err(unavailable());
                }
                crate::event_as(
                    &mut tx,
                    &self.owner,
                    "worker:daytona",
                    "daytona.finished",
                    &self.id.to_string(),
                )
                .await?;
                tx.commit().await?;
                Ok(())
            }
        }
    }
}
fn unavailable() -> Error {
    Error::precondition("The original Daytona sandbox cleanup could not be confirmed.")
}
pub(crate) async fn cycle(pool: &PgPool) -> Result<(), Error> {
    let token = Uuid::now_v7();
    let row = sqlx::query("WITH next AS (SELECT id FROM mira_daytona_jobs WHERE execution_target='daytona' AND cleanup='pending' AND phase IN ('cleaning','creating','opening','uploading','submitting') AND (lease_expires_at IS NULL OR lease_expires_at<=clock_timestamp()) AND (retry_at IS NULL OR retry_at<=clock_timestamp()) ORDER BY retry_at NULLS FIRST,updated_at,id LIMIT 1 FOR UPDATE SKIP LOCKED)
        UPDATE mira_daytona_jobs j SET lease_token=$1,lease_expires_at=clock_timestamp()+ interval '90 seconds',phase='cleaning',outcome=CASE WHEN cancel_requested THEN 'cancelled' ELSE coalesce(outcome,'needs_attention') END FROM next WHERE j.id=next.id RETURNING j.id,owner,binding::text AS record,binding_hash,sandbox_id,delete_attempted")
        .bind(token).fetch_optional(pool).await?;
    let Some(row) = row else {
        return Ok(());
    };
    let job = Cleanup {
        id: row.try_get("id")?,
        token,
        owner: row.try_get("owner")?,
        record: row.try_get("record")?,
        hash: row.try_get("binding_hash")?,
        sandbox: row.try_get("sandbox_id")?,
        attempted: row.try_get("delete_attempted")?,
    };
    let error = job.reconcile(pool).await.is_err();
    sqlx::query("UPDATE mira_daytona_jobs SET lease_token=NULL,lease_expires_at=NULL,
       retry_at=CASE WHEN cleanup='pending' THEN clock_timestamp()+($3::int*interval '1 second') END,
       state=CASE WHEN cleanup='pending' AND $4 THEN 'needs_attention' ELSE state END,
       message=CASE WHEN cleanup='pending' AND $4 THEN 'The original sandbox cleanup could not be confirmed. Mira will keep checking.' ELSE message END
       WHERE id=$1 AND lease_token=$2 AND lease_expires_at>clock_timestamp()")
        .bind(job.id).bind(token).bind(if error {30} else {2}).bind(error).execute(pool).await?;
    Ok(())
}
