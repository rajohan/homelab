use super::*;

pub(crate) fn connected(owner: &str) -> bool {
    !owner.is_empty()
        && std::env::var("HOMELAB_MIRA_BROWSER_NETWORK_OWNER").is_ok_and(|s| s == owner)
}
pub(crate) async fn lock(db: &mut PgConnection, owner: &str) -> Result<(), Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("mira:controls:{owner}"))
        .execute(db)
        .await?;
    Ok(())
}
pub(super) async fn query(
    db: &mut PgConnection,
    owner: &str,
    id: Option<Uuid>,
    conversation: Option<Uuid>,
    run: Option<Uuid>,
) -> Result<Vec<PgRow>, Error> {
    Ok(sqlx::query(include_str!("access.sql"))
        .bind(owner)
        .bind(connected(owner))
        .bind(id)
        .bind(conversation)
        .bind(run)
        .fetch_all(db)
        .await?)
}
pub(crate) async fn get(
    db: &mut PgConnection,
    owner: &str,
    id: Uuid,
) -> Result<Option<PgRow>, Error> {
    Ok(query(db, owner, Some(id), None, None)
        .await?
        .into_iter()
        .next())
}
pub(super) fn summary(row: &PgRow) -> Result<Value, Error> {
    let state: String = row.try_get("state")?;
    let state = match state.as_str() {
        "pending" | "active" if !row.try_get::<bool, _>("available")? => "unavailable",
        "active" if row.try_get::<bool, _>("retained")? => "held",
        s => s,
    };
    let policy = row
        .try_get::<Option<Value>, _>("policy")?
        .unwrap_or(Value::Null);
    Ok(
        json!({"id":row.try_get::<Uuid,_>("id")?,"runId":row.try_get::<Option<Uuid>,_>("run_id")?,"state":state,
        "mode":row.try_get::<String,_>("mode")?,"expiresAt":row.try_get::<Option<DateTime<Utc>>,_>("expires_at")?,
        "origins":policy.get("origins").cloned().unwrap_or(json!([])), "initialUrl":policy["initialUrl"],"verification":null}),
    )
}
pub(super) async fn stop(
    db: &mut PgConnection,
    owner: &str,
    id: Uuid,
) -> Result<bool, Error> {
    let count=sqlx::query("UPDATE mira_browser_access SET slept=false, state=CASE state WHEN 'pending' THEN 'closed' WHEN 'active' THEN 'stopping' ELSE state END,
         closed_at=CASE WHEN state='pending' THEN clock_timestamp() ELSE closed_at END,policy=NULL
         WHERE owner=$1 AND id=$2 AND (state IN ('pending','active') OR slept)").bind(owner).bind(id).execute(&mut *db).await?.rows_affected();
    if count == 0 {
        return Ok(false);
    }
    sqlx::query("UPDATE mira_browser_consoles SET frame=NULL,frame_at=NULL,payload=NULL,state='idle',method=NULL,expires_at=NULL WHERE access_id=$1").bind(id).execute(&mut *db).await?;
    sqlx::query("UPDATE mira_browser_commands SET state=CASE WHEN state='queued' THEN 'refused' ELSE 'unknown' END,payload=NULL,result=NULL,finished_at=clock_timestamp()
        WHERE owner=$1 AND access_id=$2 AND state IN ('queued','claimed','completed')").bind(owner).bind(id).execute(db).await?;
    Ok(true)
}
pub(super) async fn uploads(
    pool: &PgPool,
    owner: &str,
    id: Uuid,
) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    lock(&mut tx, owner).await?;
    let a = get(&mut tx, owner, id)
        .await?
        .ok_or_else(|| Error::missing("Browser session unavailable."))?;
    let valid = a.try_get::<bool, _>("available")?
        && a.try_get::<String, _>("state")? == "active"
        && a.try_get::<String, _>("mode")? == "control"
        && a.try_get::<String, _>("controller")? == "human"
        && a.try_get::<Option<Value>, _>("policy")?
            .is_some_and(|p| p["origins"].as_array().is_some_and(|v| v.len() == 1));
    if !valid {
        return Err(Error::precondition(
            "Take control of the browser before selecting a file.",
        ));
    }
    let files = choices(&mut tx, owner, a.try_get("conversation_id")?).await?;
    tx.commit().await?;
    Ok(Value::Array(files))
}

pub(crate) async fn choices(
    db: &mut PgConnection,
    owner: &str,
    conversation: Uuid,
) -> Result<Vec<Value>, Error> {
    Ok(sqlx::query_scalar("SELECT jsonb_build_object('id',f.id,'name',f.name,'size',f.bytes,'sha256',f.sha256)
         FROM mira_attachments f WHERE f.owner=$1 AND f.ready_at IS NOT NULL AND f.deleted_at IS NULL AND f.bytes BETWEEN 1 AND 26214400
         AND octet_length(f.name) BETWEEN 1 AND 200 AND btrim(f.name)<>'' AND f.name NOT IN ('.','..')
         AND f.name !~ '[[:cntrl:]/]' AND strpos(f.name,chr(92))=0 AND f.sha256 ~ '^[a-f0-9]{64}$'
         AND EXISTS (SELECT 1 FROM mira_messages m WHERE m.conversation_id=$2 AND m.attachment_ids @> jsonb_build_array(f.id::text))
         ORDER BY f.created_at DESC,f.id DESC LIMIT 100").bind(owner).bind(conversation).fetch_all(db).await?)
}
