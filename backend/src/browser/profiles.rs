use super::*;
use sqlx::{Postgres, Transaction};

pub(super) async fn list(pool: &PgPool, owner: &str) -> Result<Value, Error> {
    let rows:Vec<sqlx::types::Json<output::SavedProfile>>=sqlx::query_scalar(concat!("SELECT jsonb_build_object('id',p.id,'name',p.name,'origins',p.origins,'homeNetwork',p.home_network,
        'state',p.state,'createdAt',p.created_at,'busy',",include_str!("profile_busy.sql"),")
        FROM mira_browser_profiles p WHERE p.owner=$1 AND p.state<>'deleted' ORDER BY p.created_at,p.id LIMIT 4")).bind(owner).fetch_all(pool).await?;
    Ok(json!(rows))
}
pub(super) async fn delete(pool: &PgPool, owner: &str, id: Uuid) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    grants::lock(&mut tx, owner).await?;
    let busy: Option<bool> = sqlx::query_scalar(concat!(
        "SELECT ",
        include_str!("profile_busy.sql"),
        " FROM mira_browser_profiles p WHERE p.id=$1 AND p.owner=$2 AND p.state='active'"
    ))
    .bind(id)
    .bind(owner)
    .fetch_optional(&mut *tx)
    .await?;
    match busy {
        None => return Ok(Value::Null),
        Some(true) => {
            return Err(Error::precondition(
                "Stop browser access and wait for cleanup before deleting its profile.",
            ));
        }
        Some(false) => {}
    }
    sqlx::query("DELETE FROM mira_browser_workspaces w USING mira_conversations c WHERE c.id=w.conversation_id AND c.owner=$1 AND split_part(w.host_binding,':',1)=$2").bind(owner).bind(id.to_string()).execute(&mut *tx).await?;
    sqlx::query("UPDATE mira_browser_profiles SET state='deleted',snapshot=NULL,quota_slot=NULL WHERE id=$1 AND owner=$2").bind(id).bind(owner).execute(&mut *tx).await?;
    crate::event(
        &mut tx,
        owner,
        "browser.profile_deletion_requested",
        &id.to_string(),
    )
    .await?;
    tx.commit().await?;
    Ok(Value::Null)
}
/// Use temporary storage if the requested profile is still in use.
pub(super) async fn reserve(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    origins: &Value,
    connected: bool,
) -> Result<Option<Uuid>, Error> {
    let existing: Option<(Uuid, bool)> = sqlx::query_as(concat!(
        "SELECT p.id, ", include_str!("profile_busy.sql"),
        " FROM mira_browser_profiles p WHERE owner=$1 AND state='active' AND origins=$2 AND home_network=$3 ORDER BY created_at,id LIMIT 1"
    )).bind(owner).bind(origins).bind(connected).fetch_optional(&mut **tx).await?;
    if let Some((id, busy)) = existing {
        return Ok((!busy).then_some(id));
    }
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM mira_browser_profiles WHERE owner=$1 AND state<>'deleted'",
    )
    .bind(owner)
    .fetch_one(&mut **tx)
    .await?;
    if count >= 4 {
        return Err(Error::precondition(
            "Saved profile capacity is full. Use a temporary browser or remove an unused profile in Browser settings.",
        ));
    }
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('mira:browser:profile-capacity',0))").execute(&mut **tx).await?;
    let slot:i32=sqlx::query_scalar("SELECT s FROM generate_series(0,15) AS s WHERE NOT EXISTS(SELECT 1 FROM mira_browser_profiles p WHERE p.quota_slot=s) ORDER BY s LIMIT 1")
        .fetch_optional(&mut **tx).await?.ok_or_else(||Error::precondition("Saved profile storage is full. Use a temporary browser."))?;
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO mira_browser_profiles(id,owner,name,origins,home_network,quota_slot) VALUES($1,$2,'Mira',$3,$4,$5)")
        .bind(id).bind(owner).bind(origins).bind(connected).bind(slot).execute(&mut **tx).await?;
    crate::event(tx, owner, "browser.profile_created", &id.to_string()).await?;
    Ok(Some(id))
}
