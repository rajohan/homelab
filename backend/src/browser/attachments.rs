use super::*;
use url::Url;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Attach {
    id: Uuid,
    epoch: Uuid,
    file_id: Uuid,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct DownloadPermission {
    id: Uuid,
    epoch: Uuid,
    #[serde(deserialize_with = "Option::<String>::deserialize")]
    origin: Option<String>,
}

pub(super) async fn attach(
    pool: &PgPool,
    owner: &str,
    input: Attach,
) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    let access = console::current(&mut tx, owner, input.id).await?;
    let valid = access.try_get::<String, _>("mode")? == "control"
        && access.try_get::<String, _>("controller")? == "human"
        && access
            .try_get::<Option<Value>, _>("policy")?
            .is_some_and(|p| p["origins"].as_array().is_some_and(|s| s.len() == 1));
    if !valid {
        return Err(Error::precondition(
            "Take control of the browser before adding a file.",
        ));
    }
    let console: Option<Uuid> = sqlx::query_scalar("SELECT access_id FROM mira_browser_consoles WHERE access_id=$1 AND epoch=$2 AND controller='human' FOR SHARE")
        .bind(input.id).bind(input.epoch).fetch_optional(&mut *tx).await?;
    if console.is_none() {
        return Err(Error::conflict(
            "Browser control changed. Choose the file again.",
        ));
    }
    let record: Option<(String,i64,String)> = sqlx::query_as("SELECT name,bytes::bigint,sha256 FROM mira_attachments WHERE id=$1 AND owner=$2 AND ready_at IS NOT NULL AND deleted_at IS NULL FOR SHARE")
        .bind(input.file_id).bind(owner).fetch_optional(&mut *tx).await?;
    let (name, size, hash) = record
        .ok_or_else(|| Error::missing("The selected attachment is unavailable."))?;
    if !(1..=25 * 1024 * 1024).contains(&size)
        || name.trim().is_empty()
        || name == "."
        || name == ".."
        || name.len() > 200
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
        || hash.len() != 64
        || !hash
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
    {
        return Err(Error::bad(
            "The file name or size cannot be used in the browser.",
        ));
    }
    let run = if access.try_get::<bool, _>("retained")? {
        None
    } else {
        Some(access.try_get::<Uuid, _>("run_id")?)
    };
    link(
        &mut tx,
        owner,
        access.try_get("conversation_id")?,
        run,
        input.file_id,
    )
    .await?;
    crate::event(
        &mut tx,
        owner,
        "browser.file_attached",
        &input.file_id.to_string(),
    )
    .await?;
    tx.commit().await?;
    Ok(json!({"id":input.file_id,"name":name,"size":size,"sha256":hash}))
}

pub(crate) async fn link(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    owner: &str,
    chat: Uuid,
    run: Option<Uuid>,
    file_id: Uuid,
) -> Result<(), Error> {
    let files = json!([file_id]);
    if run.is_none() {
        let active: Option<Uuid> = sqlx::query_scalar("SELECT id FROM mira_conversations WHERE id=$1 AND owner=$2 AND deleted_at IS NULL AND archived_at IS NULL FOR UPDATE")
            .bind(chat).bind(owner).fetch_optional(&mut **tx).await?;
        if active.is_none() {
            return Err(Error::missing("This conversation is unavailable."));
        }
        let changed=sqlx::query("INSERT INTO mira_messages(id,conversation_id,role,content,state,attachment_ids)
            SELECT $1,$2,'user','','completed',$3 WHERE NOT EXISTS(SELECT FROM mira_messages WHERE conversation_id=$2 AND attachment_ids @> $3)")
            .bind(Uuid::now_v7()).bind(chat).bind(&files).execute(&mut **tx).await?.rows_affected();
        if changed > 0 {
            sqlx::query("UPDATE mira_conversations SET version=version+1,updated_at=now() WHERE id=$1").bind(chat).execute(&mut **tx).await?;
        }
    } else {
        let linked=sqlx::query("UPDATE mira_messages m SET attachment_ids=CASE WHEN attachment_ids @> $1 THEN attachment_ids ELSE attachment_ids||$1 END
            FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
            WHERE r.id=$2 AND r.owner=$3 AND c.id=$4 AND c.deleted_at IS NULL AND m.id=r.assistant_message_id AND m.conversation_id=c.id
            AND (jsonb_array_length(m.attachment_ids)<100 OR m.attachment_ids @> $1)")
            .bind(&files).bind(run).bind(owner).bind(chat).execute(&mut **tx).await?;
        if linked.rows_affected() != 1 {
            return Err(Error::conflict(
                "This response is unavailable or already contains 100 files.",
            ));
        }
    }
    Ok(())
}

pub(super) async fn permission(
    pool: &PgPool,
    owner: &str,
    input: DownloadPermission,
) -> Result<Value, Error> {
    if let Some(origin) = input.origin.as_deref() {
        let canonical = Url::parse(origin).ok().filter(|u| {
            u.scheme() == "https" && u.origin().ascii_serialization() == origin
        });
        if origin.len() > 2048 || canonical.is_none() {
            return Err(Error::bad("Select a valid HTTPS site."));
        }
        let console = console::read(pool, owner, input.id).await?;
        let tabs = &console["tabs"];
        let selected = tabs["items"]
            .as_array()
            .and_then(|a| a.iter().find(|t| t["id"] == tabs["selectedId"]))
            .and_then(|t| t["url"].as_str())
            .and_then(|s| Url::parse(s).ok());
        if console["epoch"] != json!(input.epoch)
            || !selected.is_some_and(|url| url.origin().ascii_serialization() == origin)
        {
            return Err(Error::conflict(
                "The selected website changed. Review the current tab before allowing chat attachments.",
            ));
        }
    }
    let mut tx = pool.begin().await?;
    let access = console::current(&mut tx, owner, input.id).await?;
    if access.try_get::<String, _>("mode")? != "control"
        || access.try_get::<bool, _>("retained")?
        || access.try_get::<Option<Uuid>, _>("epoch")? != Some(input.epoch)
    {
        return Err(Error::precondition(
            "Browser control is unavailable or changed. Refresh before continuing.",
        ));
    }
    if let Some(origin) = &input.origin {
        let policy: Option<Value> = access.try_get("policy")?;
        if !policy
            .as_ref()
            .and_then(|p| p["origins"].as_array())
            .is_some_and(|s| {
                s.iter()
                    .filter_map(Value::as_str)
                    .any(|scope| reserve::checked_url(origin, scope).is_ok())
            })
        {
            return Err(Error::forbidden(
                "This website is outside the approved browser scope.",
            ));
        }
    }
    let approval = input.origin.as_ref().map(|_| Uuid::now_v7());
    let changed=sqlx::query("UPDATE mira_browser_access g SET download_origin=$1,download_approval=$2 FROM mira_runs r
        WHERE g.id=$3 AND g.owner=$4 AND r.id=g.run_id AND r.owner=g.owner AND r.lease_token=g.run_lease AND r.automation_id IS NULL AND r.manual")
        .bind(&input.origin).bind(approval).bind(input.id).bind(owner).execute(&mut *tx).await?;
    if changed.rows_affected() != 1 {
        return Err(Error::precondition(
            "Browser control is unavailable or changed.",
        ));
    }
    let action = if approval.is_some() {
        "browser.chat_downloads_allowed"
    } else {
        "browser.chat_downloads_disabled"
    };
    crate::event(&mut tx, owner, action, &input.id.to_string()).await?;
    tx.commit().await?;
    Ok(Value::Null)
}
