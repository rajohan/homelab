use super::*;
mod outbox;
mod publisher;
pub(in crate::mira) use outbox::cycle;
use std::collections::HashSet;

#[derive(Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Target {
    slug: String,
    base_version_id: String,
}
#[derive(Clone, Deserialize, Serialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
struct Selection {
    id: Uuid,
    path: String,
}
#[derive(Clone, Deserialize, Serialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct File {
    #[serde(flatten)]
    selection: Selection,
    name: String,
    media_type: String,
    bytes: i32,
    sha256: String,
}
#[derive(Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Visibility {
    AnyoneWithLink,
}
#[derive(Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Site<F> {
    title: String,
    #[serde(deserialize_with = "Option::deserialize")]
    target: Option<Target>,
    visibility: Visibility,
    files: Vec<F>,
}
fn version_id(s: &str) -> bool {
    (1..=128).contains(&s.encode_utf16().count()) && !s.chars().any(char::is_control)
}
impl<F> Site<F> {
    fn validate(&mut self) -> Result<(), Error> {
        self.title = bounded(&self.title, 1, 80)?.to_owned();
        if let Some(t) = &self.target
            && (!integrations::herenow::valid_slug(&t.slug)
                || !version_id(&t.base_version_id))
        {
            return Err(Error::bad("Invalid publication destination."));
        }
        if !(1..=8).contains(&self.files.len()) {
            return Err(Error::bad("Choose between one and eight files."));
        }
        Ok(())
    }
}
impl Site<File> {
    fn selections(&self) -> Vec<Selection> {
        self.files.iter().map(|f| f.selection.clone()).collect()
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Save {
    id: Uuid,
    version: i32,
    content: Site<Selection>,
    #[serde(deserialize_with = "Option::deserialize")]
    conversation_id: Option<Uuid>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Approve {
    id: Uuid,
    version: i32,
    content_hash: String,
    reviewed_content: Site<File>,
}

pub(in crate::mira) const OPS: &[Operation] = &[
    Operation::operator::<Save>(
        "mira_publications_save",
        "Prepare a website from selected owned files without publishing.",
    ),
    Operation::operator::<Approve>(
        "mira_publications_approve",
        "Queue the reviewed files, destination and visibility for publication.",
    ),
];

fn media_type(path: &str, source: &str) -> Result<&'static str, Error> {
    let ext = path
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let text = source.starts_with("text/plain");
    let media = match (text, ext.as_str()) {
        (true, "html" | "htm") => "text/html; charset=utf-8",
        (true, "css") => "text/css; charset=utf-8",
        (true, "js" | "mjs") => "text/javascript; charset=utf-8",
        (true, "json") => "application/json",
        (true, "txt") => "text/plain; charset=utf-8",
        (true, "md") => "text/markdown; charset=utf-8",
        (true, "csv") => "text/csv; charset=utf-8",
        (true, "svg") => "image/svg+xml",
        (false, "png") if source == "image/png" => "image/png",
        (false, "jpg" | "jpeg") if source == "image/jpeg" => "image/jpeg",
        (false, "gif") if source == "image/gif" => "image/gif",
        (false, "webp") if source == "image/webp" => "image/webp",
        (false, "pdf") if source == "application/pdf" => "application/pdf",
        _ => {
            return Err(Error::bad(
                "Use a supported web, text, image or PDF extension matching the selected file.",
            ));
        }
    };
    Ok(media)
}
async fn files(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    selected: &[Selection],
) -> Result<Vec<File>, Error> {
    let mut ids = HashSet::new();
    let mut paths = HashSet::new();
    let mut total = 0i64;
    let mut snapshots = Vec::with_capacity(selected.len());
    for selection in selected {
        if !ids.insert(selection.id) || !paths.insert(&selection.path) {
            return Err(Error::bad(
                "Choose different files and a unique path for each file.",
            ));
        }
        if selection.path.len() > 240
            || selection.path.split('/').any(|p| {
                !p.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
                    || !p.bytes().all(|b| {
                        b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')
                    })
            })
        {
            return Err(Error::bad("Invalid path for a publication file."));
        }
        let meta = AttachmentSnapshot::load(tx, owner, selection.id).await?;
        total += i64::from(meta.bytes);
        if total > 25 * 1024 * 1024 {
            return Err(Error::bad(
                "Publication files must total no more than 25 MiB.",
            ));
        }
        snapshots.push(File {
            selection: selection.clone(),
            name: meta.name,
            media_type: media_type(&selection.path, &meta.media_type)?.into(),
            bytes: meta.bytes,
            sha256: meta.sha256,
        });
    }
    Ok(snapshots)
}
async fn save(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    hash: &str,
    mut q: Save,
    from_chat: bool,
) -> Result<Uuid, Error> {
    if q.version < 0 {
        return Err(Error::bad("Invalid draft version."));
    }
    q.content.validate()?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("mira:publication:{}", q.id))
        .execute(&mut **tx)
        .await?;
    let row=sqlx::query("SELECT owner,version,state,content,binding_hash,conversation_id FROM mira_publications WHERE id=$1 FOR UPDATE").bind(q.id).fetch_optional(&mut **tx).await?;
    let mut check_link = true;
    if let Some(ref r) = row {
        if r.try_get::<String, _>("owner")? != owner {
            return Err(Error::missing("Publication draft not found."));
        }
        let previous: Site<File> = serde_json::from_value(r.try_get("content")?)?;
        let bound = r.try_get::<String, _>("binding_hash")? == hash;
        check_link =
            r.try_get::<Option<Uuid>, _>("conversation_id")? != q.conversation_id;
        if from_chat && check_link {
            return Err(Error::missing(
                "Publication not found in this conversation.",
            ));
        }
        if q.version == 0
            && bound
            && !check_link
            && previous.title == q.content.title
            && previous.target == q.content.target
            && previous.selections() == q.content.files
        {
            return Ok(q.id);
        }
        if !bound
            || q.version != r.try_get::<i32, _>("version")?
            || r.try_get::<String, _>("state")? != "draft"
        {
            return Err(Error::conflict(
                "This draft changed or entered publication. Refresh before editing.",
            ));
        }
    } else if q.version != 0 {
        return Err(Error::missing("Publication draft not found."));
    }
    if check_link {
        super::require_conversation(tx, owner, q.conversation_id).await?;
    }
    let site = Site {
        files: files(tx, owner, &q.content.files).await?,
        title: q.content.title,
        target: q.content.target,
        visibility: q.content.visibility,
    };
    let fingerprint = turns::fingerprint(&site)?;
    if row.is_some() {
        sqlx::query("UPDATE mira_publications SET content=$2,content_hash=$3,conversation_id=$4,message=NULL,version=version+1,updated_at=now() WHERE id=$1").bind(q.id).bind(json!(site)).bind(fingerprint).bind(q.conversation_id).execute(&mut **tx).await?;
    } else {
        let account = std::env::var("HOMELAB_MIRA_HERENOW_ACCOUNT_ID")
            .map_err(|_| Error::precondition("here.now is not configured."))?;
        sqlx::query("INSERT INTO mira_publications(id,owner,conversation_id,account_id,binding_hash,content,content_hash) VALUES($1,$2,$3,$4,$5,$6,$7)").bind(q.id).bind(owner).bind(q.conversation_id).bind(account).bind(hash).bind(json!(site)).bind(fingerprint).execute(&mut **tx).await?;
    }
    crate::event(tx, owner, "publication.draft_saved", &q.id.to_string()).await?;
    Ok(q.id)
}
async fn approve(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    hash: &str,
    mut q: Approve,
    origin: Option<Uuid>,
) -> Result<Uuid, Error> {
    if q.version < 1 || !proposals::valid_hash(&q.content_hash) {
        return Err(Error::bad("Invalid publication approval."));
    }
    q.reviewed_content.validate()?;
    let r=sqlx::query("SELECT version,state,content,content_hash,binding_hash,approved_version FROM mira_publications WHERE id=$1 AND owner=$2 FOR UPDATE")
      .bind(q.id).bind(owner).fetch_optional(&mut **tx).await?.ok_or_else(||Error::missing("Publication draft not found."))?;
    let site: Site<File> = serde_json::from_value(r.try_get("content")?)?;
    if r.try_get::<String, _>("content_hash")? != q.content_hash
        || turns::fingerprint(&site)? != q.content_hash
        || site != q.reviewed_content
    {
        return Err(Error::conflict(
            "The publication changed. Review its current files, destination and visibility.",
        ));
    }
    if r.try_get::<Option<i32>, _>("approved_version")? == Some(q.version) {
        return Ok(q.id);
    }
    if r.try_get::<String, _>("state")? != "draft"
        || r.try_get::<i32, _>("version")? != q.version
        || r.try_get::<String, _>("binding_hash")? != hash
    {
        return Err(Error::conflict(
            "This draft changed or belongs to a previous here.now account.",
        ));
    }
    if files(tx, owner, &site.selections()).await? != site.files {
        return Err(Error::conflict(
            "A publication file changed. Save and review the draft again.",
        ));
    }
    for f in &site.files {
        crate::attachments::verified_bytes(f.selection.id, f.bytes, &f.sha256).await?;
    }
    let version=integrations::send_permission(tx,owner,"here-now",hash).await?.ok_or_else(||Error::precondition("here.now must be enabled and connected with a publishing credential before publication."))?;
    sqlx::query("UPDATE mira_publications SET state='queued',approval_run_id=$4,message=NULL,retry_after=NULL,approved_version=version,approved_by=$2,approved_at=clock_timestamp(),control_version=$3,version=version+1,updated_at=now() WHERE id=$1")
        .bind(q.id).bind(crate::actor(owner)).bind(version).bind(origin).execute(&mut **tx).await?;
    crate::event(tx, owner, "publication.approved", &q.id.to_string()).await?;
    Ok(q.id)
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ChatSite {
    content: Site<Selection>,
}

pub(super) async fn requested(
    tx: &mut turns::Tx<'_>,
    run: &authority::RunPrincipal,
    mut request: actions::Request<ChatSite>,
) -> Result<Value, Error> {
    let owner = run.owner();
    let binding = integrations::owner_hash(owner, "here-now")?.ok_or_else(|| {
        Error::precondition("here.now is not configured for this account.")
    })?;
    request.detail.content.validate()?;
    // The operator can choose from their library. Mira can publish only files shared with this conversation.
    for entry in &request.detail.content.files {
        super::require_chat_file(tx, run.chat(), entry.id).await?;
    }
    let id = save(
        tx,
        owner,
        binding,
        Save {
            id: request.id,
            version: request.version,
            content: request.detail.content,
            conversation_id: Some(run.chat()),
        },
        true,
    )
    .await?;
    let records =
        Collection::for_tool("mira_publications_list").expect("publication collection");
    let mut value = records.one(&mut **tx, owner, id).await?;
    if let Some(draft) = actions::Draft::<Site<File>>::review(&mut value)? {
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
        )
        .await?;
        return records.one(&mut **tx, owner, id).await;
    }
    Ok(value)
}
pub(in crate::mira) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let hash = integrations::owner_hash(owner, "here-now")?.ok_or_else(|| {
        Error::precondition("here.now is not configured for this account.")
    })?;
    let mut tx = pool.begin().await?;
    automations::controls(&mut tx, owner).await?;
    let id = match op {
        "mira_publications_save" => {
            save(&mut tx, owner, hash, serde_json::from_value(input)?, false).await?
        }
        "mira_publications_approve" => {
            approve(&mut tx, owner, hash, serde_json::from_value(input)?, None).await?
        }
        _ => return Err(Error::missing("Unknown publication action.")),
    };
    let result = Collection::for_tool("mira_publications_list")
        .expect("publication collection")
        .one(&mut *tx, owner, id)
        .await?;
    tx.commit().await?;
    Ok(result)
}
