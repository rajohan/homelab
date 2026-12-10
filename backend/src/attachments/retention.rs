use super::{directory, lock, remove};
use crate::Error;
use sqlx::{PgPool, Row};
use uuid::Uuid;

pub(crate) async fn cleanup(pool: &PgPool) -> Result<usize, Error> {
    if std::env::var_os("HOMELAB_MIRA_FILES_DIR").is_none() {
        return Ok(0);
    }
    let root = directory().await?;
    let mut tx = pool.begin().await?;
    lock(&mut tx).await?;
    let expired: Vec<Uuid> = sqlx::query_scalar(concat!(
        "SELECT a.id FROM mira_attachments a WHERE ",
        include_str!("expired.sql"),
        " ORDER BY a.created_at,a.id LIMIT 20 FOR UPDATE OF a SKIP LOCKED"
    ))
    .fetch_all(&mut *tx)
    .await?;
    if !expired.is_empty() {
        // References take a shared row lock. Recheck on a fresh snapshot after locking candidates.
        sqlx::query(concat!("UPDATE mira_attachments a SET deleted_at=now(),name='Deleted file' WHERE a.id=ANY($1) AND ",include_str!("expired.sql"))).bind(&expired).execute(&mut *tx).await?;
    }
    let rows=sqlx::query("SELECT id,owner,ready_at IS NULL AND deleted_at IS NULL AS abandoned FROM mira_attachments a WHERE purged_at IS NULL AND (purge_retry_at IS NULL OR purge_retry_at<=now()) AND (deleted_at IS NOT NULL OR (ready_at IS NULL AND created_at<now()-interval '1 day')) AND NOT EXISTS(SELECT 1 FROM mira_runs r JOIN mira_messages m ON m.conversation_id=r.conversation_id WHERE r.owner=a.owner AND r.state IN ('queued','running') AND m.attachment_ids @> jsonb_build_array(a.id::text)) ORDER BY created_at LIMIT 20 FOR UPDATE SKIP LOCKED").fetch_all(&mut *tx).await?;
    let mut count = 0;
    let mut retry = false;
    for row in rows {
        let id: Uuid = row.get("id");
        if remove(&super::thumbnail::path(&root, id)).await.is_err()
            || remove(&root.join(id.to_string())).await.is_err()
        {
            sqlx::query("UPDATE mira_attachments SET purge_retry_at=now()+interval '5 minutes' WHERE id=$1").bind(id).execute(&mut *tx).await?;
            retry = true;
            continue;
        }
        if row.try_get::<bool, _>("abandoned")? {
            // Nothing became visible. A future retry can reserve the same identity again.
            sqlx::query("DELETE FROM mira_attachments WHERE id=$1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            count += 1;
            continue;
        }
        sqlx::query("UPDATE mira_attachments SET deleted_at=COALESCE(deleted_at,now()),purged_at=now(),purge_retry_at=NULL,sha256='',name='Deleted file' WHERE id=$1").bind(id).execute(&mut *tx).await?;
        crate::event_as(
            &mut tx,
            row.get("owner"),
            "mira:cleanup",
            "file.purged",
            &id.to_string(),
        )
        .await?;
        count += 1;
    }
    tx.commit().await?;
    let swept = super::thumbnail::sweep(pool, &root).await;
    if retry {
        return Err(Error::precondition(
            "Some deleted files could not be purged. Cleanup will retry.",
        ));
    }
    Ok(count + swept?)
}
