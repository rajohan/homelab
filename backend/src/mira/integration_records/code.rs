use super::*;
use crate::mira::code_job::{self, Check};
use homelab_workspace::Plan;
use regex::Regex;
use std::sync::LazyLock;

#[derive(Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(in crate::mira) struct Proposal {
    pub(in crate::mira) title: String,
    pub(in crate::mira) body: String,
    pub(in crate::mira) check_id: Uuid,
    pub(in crate::mira) commit: String,
}
impl Proposal {
    pub(in crate::mira) fn validate(&self) -> Result<(), Error> {
        static TITLE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^(build|chore|ci|docs|feat|fix|perf|refactor|revert|test)\([a-z0-9-]+\)!?: \S[^\r\n]*\z").expect("PR title")
        });
        if !TITLE.is_match(&self.title)
            || self.title.encode_utf16().count() > 160
            || self.title.contains(char::is_control)
        {
            return Err(Error::bad(
                "Use a scoped PR title of at most 160 characters, for example fix(dashboard): keep sort controls visible.",
            ));
        }
        if self.body.trim().is_empty()
            || self.body.contains('\0')
            || self.body.encode_utf16().count() > 16000
            || !code_job::commit_id(&self.commit)
        {
            return Err(Error::bad("Invalid pull-request body or base commit."));
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
struct Source {
    id: Uuid,
    sha256: String,
}
#[derive(Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Reviewed {
    #[serde(flatten)]
    proposal: Proposal,
    edits: Source,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Save {
    id: Uuid,
    version: i32,
    #[serde(deserialize_with = "Option::deserialize")]
    conversation_id: Option<Uuid>,
    content: Proposal,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Approve {
    id: Uuid,
    version: i32,
    content_hash: String,
    reviewed_content: Reviewed,
}

pub(in crate::mira) const OPS: &[Operation] = &[
    Operation::operator::<Save>(
        "mira_code_save",
        "Prepare a draft PR from a successful code check in this conversation.",
    ),
    Operation::operator::<Approve>(
        "mira_code_approve",
        "Queue the reviewed scoped PR title, body and exactly the changes that passed the selected check.",
    ),
    Operation::new::<Record>(
        "mira_code_source",
        "Read the verified edit plan and its proposal fingerprint.",
        "mira:code:read",
    ),
];

async fn captured(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    chat: Option<Uuid>,
    q: &Proposal,
) -> Result<(Source, i32), Error> {
    q.validate()?;
    super::require_conversation(tx, owner, chat).await?;
    let row=sqlx::query_scalar::<_,Value>("SELECT content FROM mira_code_jobs WHERE owner=$1 AND id=$2 AND conversation_id IS NOT DISTINCT FROM $3 AND state='completed' AND outcome='completed' AND cleanup='confirmed' AND exit_code=0 AND NOT cancel_requested AND phase='closed' FOR SHARE")
        .bind(owner).bind(q.check_id).bind(chat).fetch_optional(&mut **tx).await?.ok_or_else(||Error::precondition("Choose a successful edit check from this conversation with confirmed cleanup."))?;
    let mut job: code_job::Content = serde_json::from_value(row)?;
    job.normalize()?;
    let profile = job.fixed(q.check_id).map_err(|_| {
        Error::conflict(
            "Run a current structured edit check for this base and edit plan.",
        )
    })?;
    let ([input], Check::Edits { commit, .. }) = (job.inputs.as_slice(), profile) else {
        return Err(Error::bad("Choose the fixed structured-edit check."));
    };
    if commit != q.commit {
        return Err(Error::conflict(
            "The check targets a different base commit.",
        ));
    }
    let bytes=sqlx::query_scalar::<_,i32>("SELECT bytes FROM mira_attachments WHERE owner=$1 AND id=$2 AND sha256=$3 AND ready_at IS NOT NULL AND deleted_at IS NULL AND bytes BETWEEN 1 AND 1048576 AND media_type='text/plain; charset=utf-8' FOR SHARE")
        .bind(owner).bind(input.id).bind(&input.sha256).fetch_optional(&mut **tx).await?.ok_or_else(||Error::conflict("The tested edit plan is no longer available."))?;
    crate::mira::flows::publication(tx, owner, chat, q.check_id, input.id, &input.sha256)
        .await?;
    Ok((
        Source {
            id: input.id,
            sha256: input.sha256.clone(),
        },
        bytes,
    ))
}

async fn source(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    chat: Option<Uuid>,
    draft: &Reviewed,
) -> Result<Plan, Error> {
    let (file, bytes) = captured(tx, owner, chat, &draft.proposal).await?;
    if file != draft.edits {
        return Err(Error::conflict(
            "The selected source changed. Review a new proposal.",
        ));
    }
    let raw = crate::attachments::verified_bytes(file.id, bytes, &file.sha256).await?;
    Plan::parse(&raw, &draft.proposal.commit).map_err(Error::bad)
}

pub(in crate::mira) async fn approved_source(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    chat: Option<Uuid>,
    content: Value,
    hash: &str,
    check_id: Uuid,
) -> Result<(Proposal, Plan), Error> {
    let draft: Reviewed = serde_json::from_value(content)?;
    if turns::fingerprint(&draft)? != hash || draft.proposal.check_id != check_id {
        return Err(Error::conflict(
            "The approved code proposal no longer matches its fingerprint.",
        ));
    }
    let plan = source(tx, owner, chat, &draft).await?;
    Ok((draft.proposal, plan))
}
async fn save(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    binding: &str,
    q: Save,
    from_chat: bool,
    actor: &str,
) -> Result<Uuid, Error> {
    q.content.validate()?;
    if sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM mira_improvements WHERE owner=$1 AND id=$2 AND ($3 OR id<>$4))")
        .bind(owner).bind(q.content.check_id).bind(from_chat).bind(q.id).fetch_one(&mut **tx).await? {
        return Err(Error::forbidden("This scheduled check belongs to its original automatic publication."));
    }
    if q.version < 0 {
        return Err(Error::bad("Invalid proposal version."));
    }
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("mira:code:{}", q.id))
        .execute(&mut **tx)
        .await?;
    let row=sqlx::query("SELECT owner,version,state,content,binding_hash,conversation_id FROM mira_code_publications WHERE id=$1 FOR UPDATE").bind(q.id).fetch_optional(&mut **tx).await?;
    if let Some(ref r) = row {
        if r.try_get::<String, _>("owner")? != owner
            || (from_chat
                && r.try_get::<Option<Uuid>, _>("conversation_id")? != q.conversation_id)
        {
            return Err(Error::missing("Code proposal not found."));
        }
        let unchanged = r.try_get::<String, _>("binding_hash")? == binding;
        let original: Reviewed = serde_json::from_value(r.try_get("content")?)?;
        if q.version == 0
            && original.proposal == q.content
            && unchanged
            && r.try_get::<Option<Uuid>, _>("conversation_id")? == q.conversation_id
        {
            return Ok(q.id);
        }
        if !unchanged
            || q.version != r.try_get::<i32, _>("version")?
            || r.try_get::<String, _>("state")? != "draft"
        {
            return Err(Error::conflict(
                "This proposal changed or entered publication. Refresh before editing.",
            ));
        }
    } else if q.version != 0 {
        return Err(Error::missing("Code proposal not found."));
    }
    let (edits, _) = captured(tx, owner, q.conversation_id, &q.content).await?;
    let content = Reviewed {
        proposal: q.content,
        edits,
    };
    let fingerprint = turns::fingerprint(&content)?;
    if row.is_some() {
        sqlx::query("UPDATE mira_code_publications SET content=$2,content_hash=$3,check_id=$4,conversation_id=$5,message=NULL,version=version+1,updated_at=now() WHERE id=$1")
            .bind(q.id).bind(json!(content)).bind(fingerprint).bind(content.proposal.check_id).bind(q.conversation_id).execute(&mut **tx).await?;
    } else {
        sqlx::query("INSERT INTO mira_code_publications(id,owner,conversation_id,check_id,binding_hash,content,content_hash) VALUES($1,$2,$3,$4,$5,$6,$7)")
            .bind(q.id).bind(owner).bind(q.conversation_id).bind(content.proposal.check_id).bind(binding).bind(json!(content)).bind(fingerprint).execute(&mut **tx).await?;
    }
    crate::event_as(tx, owner, actor, "code.draft_saved", &q.id.to_string()).await?;
    Ok(q.id)
}
async fn approve(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    binding: &str,
    q: Approve,
    origin: Option<Uuid>,
    actor: &str,
) -> Result<Uuid, Error> {
    if q.version < 1 || !proposals::valid_hash(&q.content_hash) {
        return Err(Error::bad("Invalid code proposal approval."));
    }
    q.reviewed_content.proposal.validate()?;
    let r=sqlx::query("SELECT state,version,binding_hash,content,content_hash,approved_version,conversation_id FROM mira_code_publications WHERE id=$1 AND owner=$2 FOR UPDATE")
        .bind(q.id).bind(owner).fetch_optional(&mut **tx).await?.ok_or_else(||Error::missing("Code proposal not found."))?;
    let content: Reviewed = serde_json::from_value(r.try_get("content")?)?;
    if r.try_get::<String, _>("content_hash")? != q.content_hash
        || content != q.reviewed_content
        || turns::fingerprint(&content)? != q.content_hash
    {
        return Err(Error::conflict(
            "The code proposal changed. Review its current source and PR text.",
        ));
    }
    if r.try_get::<Option<i32>, _>("approved_version")? == Some(q.version) {
        return Ok(q.id);
    }
    if r.try_get::<String, _>("state")? != "draft"
        || r.try_get::<i32, _>("version")? != q.version
        || r.try_get::<String, _>("binding_hash")? != binding
    {
        return Err(Error::conflict(
            "This proposal changed or belongs to a previous GitHub binding.",
        ));
    }
    source(tx, owner, r.try_get("conversation_id")?, &content).await?;
    let permission = integrations::send_permission(tx, owner, "github", binding)
        .await?
        .ok_or_else(|| {
            Error::precondition(
                "GitHub must be enabled and connected before publication.",
            )
        })?;
    if sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM mira_code_publications WHERE check_id=$1 AND state NOT IN ('draft','cancelled'))").bind(content.proposal.check_id).fetch_one(&mut **tx).await?{return Err(Error::conflict("This check already has a queued or attempted publication."))}
    sqlx::query("UPDATE mira_code_publications SET state='queued',approval_run_id=$4,message=NULL,approved_version=version,approved_by=$2,approved_at=clock_timestamp(),control_version=$3,version=version+1,updated_at=now() WHERE id=$1")
        .bind(q.id).bind(actor).bind(permission).bind(origin).execute(&mut **tx).await?;
    crate::event_as(tx, owner, actor, "code.approved", &q.id.to_string()).await?;
    Ok(q.id)
}
pub(in crate::mira) async fn scheduled(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    chat: Uuid,
    automation: Uuid,
    proposal: Proposal,
    review: bool,
) -> Result<String, Error> {
    let id = proposal.check_id;
    let binding = integrations::owner_hash(owner, "github")?
        .ok_or_else(|| Error::precondition("GitHub is unavailable."))?;
    save(
        tx,
        owner,
        binding,
        Save {
            id,
            version: 0,
            conversation_id: Some(chat),
            content: proposal,
        },
        false,
        &format!("policy:{automation}"),
    )
    .await?;
    let (version,hash,record):(i32,String,Value)=sqlx::query_as("SELECT version,content_hash,content FROM mira_code_publications WHERE id=$1 AND owner=$2 AND state='draft' FOR UPDATE")
        .bind(id).bind(owner).fetch_one(&mut **tx).await?;
    if !review {
        approve(
            tx,
            owner,
            binding,
            Approve {
                id,
                version,
                content_hash: hash.clone(),
                reviewed_content: serde_json::from_value(record)?,
            },
            None,
            &format!("policy:{automation}"),
        )
        .await?;
    }
    Ok(hash)
}
pub(super) async fn requested(
    tx: &mut turns::Tx<'_>,
    run: &authority::RunPrincipal,
    request: actions::Request<Proposal>,
) -> Result<Value, Error> {
    let owner = run.owner();
    let binding = integrations::owner_hash(owner, "github")?.ok_or_else(|| {
        Error::precondition("GitHub is not configured for this account.")
    })?;
    let codes = Collection::for_tool("mira_code_read").expect("code publication view");
    let id = save(
        tx,
        owner,
        binding,
        Save {
            id: request.id,
            version: request.version,
            conversation_id: Some(run.chat()),
            content: request.detail,
        },
        true,
        &crate::actor(owner),
    )
    .await?;
    let mut code = codes.one(&mut **tx, owner, id).await?;
    let Some(draft) = actions::Draft::<Reviewed>::review(&mut code)? else {
        return Ok(code);
    };
    approve(
        tx,
        owner,
        binding,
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
    codes.one(&mut **tx, owner, id).await
}
pub(in crate::mira) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    if op == "mira_code_source" {
        if !crate::has_grant("mira:files:read") {
            return Err(Error::forbidden(
                "Reading the source requires access to files.",
            ));
        }
        let q: Record = serde_json::from_value(input)?;
        let (chat,content,hash,check):(Option<Uuid>,Value,String,Option<Uuid>)=sqlx::query_as("SELECT conversation_id,content,content_hash,check_id FROM mira_code_publications WHERE id=$1 AND owner=$2 FOR SHARE")
            .bind(q.id).bind(owner).fetch_optional(&mut *tx).await?.ok_or_else(||Error::missing("Code proposal not found."))?;
        if check.is_none() {
            return Err(Error::precondition(
                "The original code check for this historical publication was removed.",
            ));
        }
        let content: Reviewed = serde_json::from_value(content)?;
        if turns::fingerprint(&content)? != hash {
            return Err(Error::conflict(
                "The current proposal fingerprint does not match the saved source.",
            ));
        }
        let plan = source(&mut tx, owner, chat, &content).await?;
        tx.commit().await?;
        return Ok(json!({"contentHash":hash,"plan":plan}));
    }
    let binding = integrations::owner_hash(owner, "github")?.ok_or_else(|| {
        Error::precondition("GitHub is not configured for this account.")
    })?;
    automations::controls(&mut tx, owner).await?;
    let id = match op {
        "mira_code_save" => {
            save(
                &mut tx,
                owner,
                binding,
                serde_json::from_value(input)?,
                false,
                &crate::actor(owner),
            )
            .await?
        }
        "mira_code_approve" => {
            approve(
                &mut tx,
                owner,
                binding,
                serde_json::from_value(input)?,
                None,
                &crate::actor(owner),
            )
            .await?
        }
        _ => return Err(Error::missing("Unknown code action.")),
    };
    let result = Collection::for_tool("mira_code_read")
        .expect("code collection")
        .one(&mut *tx, owner, id)
        .await?;
    tx.commit().await?;
    Ok(result)
}
