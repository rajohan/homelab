use super::*;
use crate::mira::code_job::Content;

fn main_binding(owner: &str) -> Result<(Value, String), Error> {
    automations::controls::main_binding::record(owner)?.ok_or_else(|| {
        Error::precondition("Main code execution is not configured for this account.")
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Save {
    id: Uuid,
    version: i32,
    #[serde(deserialize_with = "Option::deserialize")]
    conversation_id: Option<Uuid>,
    #[serde(deserialize_with = "Option::deserialize")]
    task_id: Option<Uuid>,
    content: Content,
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Approve {
    id: Uuid,
    version: i32,
    content_hash: String,
    reviewed_content: Content,
}
pub(in crate::mira) const OPS: &[Operation] = &[
    Operation::operator::<Save>(
        "mira_code_jobs_save",
        "Save a code job for the configured Main host.",
    ),
    Operation::operator::<Approve>(
        "mira_code_jobs_approve",
        "Queue the reviewed command and files on Main using its current approval.",
    ),
];

pub(in crate::mira) async fn links(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    chat: Option<Uuid>,
    task: Option<Uuid>,
    content: &Content,
) -> Result<(), Error> {
    require_conversation(tx, owner, chat).await?;
    if let Some(task) = task {
        sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_tasks WHERE id=$1 AND owner=$2 AND deleted_at IS NULL FOR SHARE").bind(task).bind(owner).fetch_optional(&mut **tx).await?.ok_or_else(||Error::missing("Task not found."))?;
    }
    for f in &content.inputs {
        sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_attachments WHERE id=$1 AND owner=$2 AND sha256=$3 AND ready_at IS NOT NULL AND deleted_at IS NULL AND bytes BETWEEN 1 AND 1048576 FOR SHARE").bind(f.id).bind(owner).bind(&f.sha256).fetch_optional(&mut **tx).await?.ok_or_else(||Error::precondition("A selected input changed, was deleted or exceeds 1 MiB."))?;
    }
    Ok(())
}

async fn save(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    mut q: Save,
    receipt: Option<Uuid>,
    actor: &str,
) -> Result<Uuid, Error> {
    if q.version < 0 {
        return Err(Error::bad("Invalid code job version."));
    }
    let (record, binding) = main_binding(owner)?;
    q.content.normalize()?;
    q.content.fixed(q.id)?;
    let hash = turns::fingerprint(&q.content)?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("mira:code-jobs:{}", q.id))
        .execute(&mut **tx)
        .await?;
    let row=sqlx::query("SELECT owner,version,state,binding_hash,content_hash,conversation_id,task_id FROM mira_code_jobs WHERE id=$1 FOR UPDATE").bind(q.id).fetch_optional(&mut **tx).await?;
    let changed = || Error::conflict("The job changed. Refresh before editing.");
    if let Some(r) = row {
        if r.try_get::<String, _>("owner")? != owner
            || (receipt.is_some()
                && (r.try_get::<Option<Uuid>, _>("conversation_id")?
                    != q.conversation_id
                    || r.try_get::<Option<Uuid>, _>("task_id")? != q.task_id))
        {
            return Err(Error::missing("Code job not found."));
        }
        if r.try_get::<String, _>("binding_hash")? != binding {
            return Err(changed());
        }
        let same = r.try_get::<String, _>("content_hash")? == hash
            && r.try_get::<Option<Uuid>, _>("conversation_id")? == q.conversation_id
            && r.try_get::<Option<Uuid>, _>("task_id")? == q.task_id;
        if q.version == 0 && same {
            return Ok(q.id);
        }
        if r.try_get::<String, _>("state")? != "draft"
            || r.try_get::<i32, _>("version")? != q.version
        {
            return Err(changed());
        }
        links(tx, owner, q.conversation_id, q.task_id, &q.content).await?;
        sqlx::query("UPDATE mira_code_jobs SET content=$2,content_hash=$3,source_receipt_id=CASE WHEN $4 THEN COALESCE(source_receipt_id,$7) ELSE $7 END,conversation_id=$5,task_id=$6,version=version+1,updated_at=now(),message=NULL WHERE id=$1")
            .bind(q.id).bind(json!(q.content)).bind(hash).bind(same).bind(q.conversation_id).bind(q.task_id).bind(receipt).execute(&mut **tx).await?;
    } else {
        if q.version != 0 {
            return Err(changed());
        }
        links(tx, owner, q.conversation_id, q.task_id, &q.content).await?;
        sqlx::query("INSERT INTO mira_code_jobs(id,owner,binding,binding_hash,content,content_hash,conversation_id,task_id,source_receipt_id) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)")
            .bind(q.id).bind(owner).bind(record).bind(binding).bind(json!(q.content)).bind(hash).bind(q.conversation_id).bind(q.task_id).bind(receipt).execute(&mut **tx).await?;
    }
    crate::event_as(tx, owner, actor, "code_jobs.draft_saved", &q.id.to_string()).await?;
    Ok(q.id)
}
async fn approve(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    mut q: Approve,
    origin: Option<Uuid>,
    actor: &str,
) -> Result<Uuid, Error> {
    if q.version < 1 || !proposals::valid_hash(&q.content_hash) {
        return Err(Error::bad("Invalid code job approval."));
    }
    let (_, binding) = main_binding(owner)?;
    let row=sqlx::query("SELECT version,state,binding_hash,content_hash,content,conversation_id,task_id FROM mira_code_jobs WHERE owner=$1 AND id=$2 FOR UPDATE")
        .bind(owner).bind(q.id).fetch_optional(&mut **tx).await?.ok_or_else(||Error::missing("Code job not found."))?;
    q.reviewed_content.normalize()?;
    let content: Content = serde_json::from_value(row.try_get("content")?)?;
    if row.try_get::<String, _>("state")? != "draft"
        || row.try_get::<i32, _>("version")? != q.version
        || row.try_get::<String, _>("binding_hash")? != binding
        || row.try_get::<String, _>("content_hash")? != q.content_hash
        || turns::fingerprint(&content)? != q.content_hash
        || q.reviewed_content != content
    {
        return Err(Error::conflict(
            "The reviewed job changed. Refresh and review again.",
        ));
    }
    content.fixed(q.id)?;
    let consent = automations::controls::main_binding::permission(tx, owner, &binding)
        .await?
        .ok_or_else(|| {
            Error::precondition("Main code execution is paused or unavailable.")
        })?;
    links(
        tx,
        owner,
        row.try_get("conversation_id")?,
        row.try_get("task_id")?,
        &content,
    )
    .await?;
    sqlx::query("UPDATE mira_code_jobs SET state='queued',approval_run_id=$3,approved_at=clock_timestamp(),control_version=$2,version=version+1,updated_at=now(),message=NULL WHERE id=$1")
        .bind(q.id).bind(consent).bind(origin).execute(&mut **tx).await?;
    crate::event_as(tx, owner, actor, "code_jobs.approved", &q.id.to_string()).await?;
    Ok(q.id)
}
pub(in crate::mira) async fn scheduled(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    id: Uuid,
    chat: Uuid,
    commit: &str,
    hash: &str,
    actor: &str,
) -> Result<String, Error> {
    use crate::mira::code_job::{Check, Input};
    let content = Content::from_check(
        "Edit and check",
        Check::Edits {
            id,
            commit: commit.into(),
            edits_sha256: hash.into(),
        },
        vec![Input {
            id,
            sha256: hash.into(),
            name: "edits.json".into(),
        }],
    )?;
    save(
        tx,
        owner,
        Save {
            id,
            version: 0,
            conversation_id: Some(chat),
            task_id: None,
            content,
        },
        None,
        actor,
    )
    .await?;
    let (version,hash,record):(i32,String,Value)=sqlx::query_as("SELECT version,content_hash,content FROM mira_code_jobs WHERE owner=$1 AND id=$2 AND state='draft' FOR UPDATE")
        .bind(owner).bind(id).fetch_one(&mut **tx).await?;
    approve(
        tx,
        owner,
        Approve {
            id,
            version,
            content_hash: hash.clone(),
            reviewed_content: serde_json::from_value(record)?,
        },
        None,
        actor,
    )
    .await?;
    Ok(hash)
}
pub(super) async fn requested(
    tx: &mut turns::Tx<'_>,
    run: &authority::RunPrincipal,
    receipt: Uuid,
    task: Option<Uuid>,
    request: actions::Request<Content>,
) -> Result<Value, Error> {
    let owner = run.owner();
    let jobs = Collection::for_tool("mira_code_jobs_read").expect("code job view");
    let id = save(
        tx,
        owner,
        Save {
            id: request.id,
            version: request.version,
            content: request.detail,
            conversation_id: Some(run.chat()),
            task_id: task,
        },
        Some(receipt),
        &crate::actor(owner),
    )
    .await?;
    let mut job = jobs.one(&mut **tx, owner, id).await?;
    let Some(draft) = actions::Draft::<Content>::review(&mut job)? else {
        return Ok(job);
    };
    approve(
        tx,
        owner,
        Approve {
            id,
            version: draft.version,
            content_hash: draft.content_hash,
            reviewed_content: draft.content,
        },
        Some(run.id()),
        &crate::actor(owner),
    )
    .await?;
    jobs.one(&mut **tx, owner, id).await
}
pub(in crate::mira) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    automations::controls(&mut tx, owner).await?;
    let id = match op {
        "mira_code_jobs_save" => {
            save(
                &mut tx,
                owner,
                serde_json::from_value(input)?,
                None,
                &crate::actor(owner),
            )
            .await?
        }
        "mira_code_jobs_approve" => {
            approve(
                &mut tx,
                owner,
                serde_json::from_value(input)?,
                None,
                &crate::actor(owner),
            )
            .await?
        }
        _ => return Err(Error::missing("Unknown code job action.")),
    };
    let job = Collection::for_tool("mira_code_jobs_read")
        .expect("code jobs")
        .one(&mut *tx, owner, id)
        .await?;
    tx.commit().await?;
    Ok(job)
}
