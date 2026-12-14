use super::*;

pub(crate) fn connected(owner: &str) -> bool {
    !owner.is_empty()
        && std::env::var("HOMELAB_MIRA_BROWSER_NETWORK_OWNER").is_ok_and(|s| s == owner)
}
pub(crate) use crate::mira::lock_controls as lock;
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
pub(super) fn summary<V>(
    row: &PgRow,
    verification: V,
) -> Result<output::Grant<V>, Error> {
    let state = match row.try_get::<&str, _>("state")? {
        "pending" | "active" if !row.try_get::<bool, _>("available")? => "unavailable",
        "active" if row.try_get::<bool, _>("retained")? => "held",
        s => s,
    };
    let policy = row
        .try_get::<Option<Value>, _>("policy")?
        .unwrap_or(Value::Null);
    Ok(output::Grant {
        id: row.try_get("id")?,
        run_id: row.try_get("run_id")?,
        state: serde_json::from_value(json!(state))?,
        mode: serde_json::from_value(json!(row.try_get::<&str, _>("mode")?))?,
        expires_at: row.try_get("expires_at")?,
        origins: serde_json::from_value(
            policy.get("origins").cloned().unwrap_or(json!([])),
        )?,
        initial_url: serde_json::from_value(policy["initialUrl"].clone())?,
        verification,
    })
}
/// A browser the operator opened, and a run of Mira's then used, is the operator's again
/// when that run ends: the session carries a mark of it. One Mira opened has none and
/// closes with the run.
pub(crate) async fn hand_back(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    owner: &str,
    run: Uuid,
) -> Result<(), Error> {
    let kept:Vec<Uuid>=sqlx::query_scalar("UPDATE mira_browser_access g SET retained=true,run_id=NULL,run_lease=NULL,policy=policy-'operators',download_origin=NULL,download_approval=NULL
         WHERE g.owner=$1 AND g.run_id=$2 AND g.state IN ('pending','active')
         AND NOT g.retained AND g.policy ? 'operators' RETURNING g.id").bind(owner).bind(run).fetch_all(&mut **tx).await?;
    for id in kept {
        // Nothing Mira saw or asked for holds in the operator's period of control.
        sqlx::query("UPDATE mira_browser_consoles SET controller='human',epoch=$1,attempts='[]' WHERE access_id=$2")
            .bind(Uuid::now_v7()).bind(id).execute(&mut **tx).await?;
        scrub_commands(tx, owner, id).await?;
        // Both the host and executor return sessions outside a dashboard request.
        crate::event_as(
            tx,
            owner,
            &format!("mira:{run}"),
            "browser.returned_to_operator",
            &id.to_string(),
        )
        .await?;
    }
    Ok(())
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
    scrub_commands(db, owner, id).await?;
    Ok(true)
}

/// Drop transient page data and refuse unclaimed commands. Dispatched commands
/// without a consumed result stay uncertain. The caller holds the account lock.
pub(crate) async fn scrub_commands(
    db: &mut PgConnection,
    owner: &str,
    id: Uuid,
) -> Result<(), Error> {
    sqlx::query("UPDATE mira_browser_consoles SET frame=NULL,frame_at=NULL,file_frame=NULL,file_frame_at=NULL,payload=NULL,state='idle',method=NULL,expires_at=NULL WHERE access_id=$1 AND EXISTS(SELECT FROM mira_browser_access WHERE id=$1 AND owner=$2)").bind(id).bind(owner).execute(&mut *db).await?;
    sqlx::query("UPDATE mira_browser_commands SET state=CASE WHEN state='queued' THEN 'refused' ELSE 'unknown' END,payload=NULL,result=NULL,finished_at=clock_timestamp()
        WHERE owner=$1 AND access_id=$2 AND state IN ('queued','claimed','completed')").bind(owner).bind(id).execute(db).await?;
    Ok(())
}
/// Expire transient page data even if the browser host and its process are offline.
pub(crate) async fn cleanup(pool: &PgPool) -> Result<(), Error> {
    sqlx::query("UPDATE mira_browser_consoles SET frame=NULL,frame_at=NULL WHERE frame_at<=clock_timestamp()-interval '60 seconds'")
        .execute(pool).await?;
    sqlx::query("UPDATE mira_browser_consoles SET file_frame=NULL,file_frame_at=NULL WHERE file_frame_at<=clock_timestamp()-interval '60 seconds'")
        .execute(pool).await?;
    let candidates: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id,owner FROM mira_browser_access WHERE state IN ('pending','active')
         UNION SELECT c.access_id,g.owner FROM mira_browser_consoles c JOIN mira_browser_access g ON g.id=c.access_id WHERE c.state<>'idle' OR c.frame IS NOT NULL OR c.file_frame IS NOT NULL
         UNION SELECT access_id,owner FROM mira_browser_commands WHERE state IN ('queued','claimed','completed')",
    ).fetch_all(pool).await?;
    for (id, owner) in candidates {
        let mut tx = pool.begin().await?;
        lock(&mut tx, &owner).await?;
        let Some(grant) = get(&mut tx, &owner, id).await? else {
            continue;
        };
        let available = grant.try_get::<bool, _>("available")?;
        let expired: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM mira_browser_consoles WHERE access_id=$1 AND state<>'idle' AND expires_at<=clock_timestamp())
             OR EXISTS(SELECT FROM mira_browser_commands c WHERE c.access_id=$1 AND c.owner=$2 AND c.state IN ('queued','claimed','completed') AND (
                 c.expires_at<=clock_timestamp() OR NOT EXISTS(SELECT FROM mira_tool_receipts t
                     WHERE t.id=c.id AND t.run_id=c.run_id AND t.state='running')
                 OR (c.state<>'queued' AND NOT EXISTS(SELECT FROM mira_browser_processes p WHERE p.id=c.process_id AND p.access_id=c.access_id
                     AND p.lease_token=c.process_token AND p.state='active' AND p.lease_expires_at>clock_timestamp()))))",
        ).bind(id).bind(&owner).fetch_one(&mut *tx).await?;
        if !available || expired {
            if matches!(grant.try_get::<&str, _>("state")?, "pending" | "active") {
                stop(&mut tx, &owner, id).await?;
            } else {
                // A closed, sleeping browser retains its saved tabs.
                scrub_commands(&mut tx, &owner, id).await?;
            }
        }
        tx.commit().await?;
    }
    Ok(())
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
        && a.try_get::<&str, _>("state")? == "active"
        && a.try_get::<&str, _>("mode")? == "control"
        && a.try_get::<Option<Value>, _>("policy")?
            .is_some_and(|p| p["origins"].as_array().is_some_and(|v| v.len() == 1));
    if !valid {
        return Err(Error::precondition("This browser cannot take a file."));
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
    let files: Vec<sqlx::types::Json<commands::File>> = sqlx::query_scalar("SELECT jsonb_build_object('id',f.id,'name',f.name,'size',f.bytes,'sha256',f.sha256)
         FROM mira_attachments f WHERE f.owner=$1 AND f.ready_at IS NOT NULL AND f.deleted_at IS NULL AND f.bytes BETWEEN 1 AND $3
         AND octet_length(f.name) BETWEEN 1 AND 200 AND btrim(f.name)<>'' AND f.name NOT IN ('.','..')
         AND f.name !~ '[[:cntrl:]/]' AND strpos(f.name,chr(92))=0 AND f.sha256 ~ '^[a-f0-9]{64}$'
         AND EXISTS (SELECT 1 FROM mira_messages m WHERE m.conversation_id=$2 AND m.attachment_ids @> jsonb_build_array(f.id::text))
         ORDER BY f.created_at DESC,f.id DESC LIMIT 100").bind(owner).bind(conversation).bind(crate::attachments::LIMIT as i64).fetch_all(db).await?;
    Ok(files.into_iter().map(|f| json!(f.0)).collect())
}
