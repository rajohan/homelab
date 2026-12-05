use super::*;
mod outbox;
pub(in crate::mira) use outbox::cycle;
use serde::Serialize;
use sqlx::Row;

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Content {
    Post {
        community: String,
        title: String,
        text: String,
    },
    Comment {
        post_id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        parent_id: Option<String>,
        text: String,
    },
}
impl Content {
    fn fingerprint(&self) -> Result<String, Error> {
        let text_ok = |value: &str, max| {
            !value.trim().is_empty() && value.encode_utf16().count() <= max
        };
        let ok = match self {
            Self::Post {
                community,
                title,
                text,
            } => {
                (2..=30).contains(&community.len())
                    && community.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'
                    })
                    && text_ok(title, 300)
                    && text_ok(text, 40_000)
            }
            Self::Comment {
                post_id,
                parent_id,
                text,
            } => {
                integrations::identifier(post_id)
                    && parent_id
                        .as_ref()
                        .is_none_or(|id| integrations::identifier(id))
                    && text_ok(text, 10_000)
            }
        };
        if !ok {
            return Err(Error::bad("Invalid post text or destination."));
        }
        turns::fingerprint(self)
    }
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Save {
    id: Uuid,
    version: i32,
    #[serde(deserialize_with = "Option::deserialize")]
    conversation_id: Option<Uuid>,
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
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Verify {
    id: Uuid,
    version: i32,
    answer: String,
}

pub(in crate::mira) const OPS: &[Operation] = &[
    Operation::operator::<Save>(
        "mira_social_save",
        "Save a local Moltbook post or comment for review.",
    ),
    Operation::operator::<Approve>(
        "mira_social_approve",
        "Queue the exact reviewed Moltbook text and destination.",
    ),
    Operation::operator::<Verify>(
        "mira_social_verify",
        "Submit your answer to an unexpired challenge on an approved post.",
    ),
];

async fn stamp(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    hash: &str,
) -> Result<Option<String>, Error> {
    Ok(sqlx::query_scalar("SELECT r.version::text || ':' || p.version::text FROM mira_switches r JOIN mira_switches p ON p.owner=r.owner AND p.key='integration:moltbook-publish'
      JOIN mira_integration_receivers h ON h.key='moltbook' AND h.binding_hash=r.binding_hash AND h.heartbeat_at>clock_timestamp()-interval '45 seconds'
      WHERE r.owner=$1 AND r.key='integration:moltbook' AND r.enabled AND p.enabled AND r.binding_hash=$2 AND p.binding_hash=$2 AND EXISTS
      (SELECT FROM mira_runtime_status WHERE id=1 AND heartbeat_at>clock_timestamp()-interval '45 seconds' AND integrations @> jsonb_build_array(jsonb_build_object('owner',$1::text,'key','moltbook-publish','bindingHash',$2::text,'sendConfigured',true)))")
        .bind(owner).bind(hash).fetch_optional(&mut **tx).await?)
}
async fn save(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    hash: &str,
    q: Save,
    from_chat: bool,
) -> Result<Uuid, Error> {
    if q.version < 0 {
        return Err(Error::bad("Invalid draft version."));
    }
    let digest = q.content.fingerprint()?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("mira:social:{}", q.id))
        .execute(&mut **tx)
        .await?;
    let row=sqlx::query("SELECT owner,version,state,content_hash,binding_hash,conversation_id FROM mira_social_drafts WHERE id=$1 FOR UPDATE").bind(q.id).fetch_optional(&mut **tx).await?;
    if let Some(ref r) = row {
        if r.try_get::<String, _>("owner")? != owner {
            return Err(Error::missing("Moltbook draft not found."));
        }
        if from_chat
            && r.try_get::<Option<Uuid>, _>("conversation_id")? != q.conversation_id
        {
            return Err(Error::missing(
                "Moltbook draft not found in this conversation.",
            ));
        }
        let bound = r.try_get::<String, _>("binding_hash")? == hash;
        if q.version == 0
            && bound
            && r.try_get::<String, _>("content_hash")? == digest
            && r.try_get::<Option<Uuid>, _>("conversation_id")? == q.conversation_id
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
        return Err(Error::missing("Moltbook draft not found."));
    }
    super::require_conversation(tx, owner, q.conversation_id).await?;
    if row.is_some() {
        sqlx::query("UPDATE mira_social_drafts SET content=$2,content_hash=$3,conversation_id=$4,message=NULL,version=version+1,updated_at=now() WHERE id=$1").bind(q.id).bind(json!(q.content)).bind(digest).bind(q.conversation_id).execute(&mut **tx).await?;
    } else {
        let account = std::env::var("HOMELAB_MIRA_MOLTBOOK_AGENT_NAME")
            .map_err(|_| Error::precondition("Moltbook is not configured."))?;
        sqlx::query("INSERT INTO mira_social_drafts(id,owner,conversation_id,agent_name,binding_hash,content,content_hash) VALUES($1,$2,$3,$4,$5,$6,$7)").bind(q.id).bind(owner).bind(q.conversation_id).bind(account).bind(hash).bind(json!(q.content)).bind(digest).execute(&mut **tx).await?;
    }
    crate::event(tx, owner, "social.draft_saved", &q.id.to_string()).await?;
    Ok(q.id)
}
async fn approve(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    hash: &str,
    q: Approve,
    origin: Option<Uuid>,
) -> Result<Uuid, Error> {
    if q.version < 1 || !proposals::valid_hash(&q.content_hash) {
        return Err(Error::bad("Invalid draft approval."));
    }
    let r=sqlx::query("SELECT version,state,content,content_hash,binding_hash,approved_version,conversation_id FROM mira_social_drafts WHERE id=$1 AND owner=$2 FOR UPDATE")
      .bind(q.id).bind(owner).fetch_optional(&mut **tx).await?.ok_or_else(||Error::missing("Moltbook draft not found."))?;
    let stored: Content = serde_json::from_value(r.try_get("content")?)?;
    if r.try_get::<String, _>("content_hash")? != q.content_hash
        || stored.fingerprint()? != q.content_hash
        || q.reviewed_content.fingerprint()? != q.content_hash
    {
        return Err(Error::conflict(
            "This draft changed. Review its current text and destination.",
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
            "This draft changed or belongs to a previous Moltbook account.",
        ));
    }
    super::require_conversation(tx, owner, r.try_get("conversation_id")?).await?;
    let stamp=stamp(tx,owner,hash).await?.ok_or_else(||Error::precondition("Enable Moltbook reads and publishing with a connected publishing credential first."))?;
    sqlx::query("UPDATE mira_social_drafts SET state='queued',approval_run_id=$4,message=NULL,retry_after=NULL,approved_version=version,approved_by=$2,approved_at=clock_timestamp(),control_stamp=$3,version=version+1,updated_at=now() WHERE id=$1")
        .bind(q.id).bind(crate::actor(owner)).bind(stamp).bind(origin).execute(&mut **tx).await?;
    crate::event(tx, owner, "social.approved", &q.id.to_string()).await?;
    Ok(q.id)
}
fn valid_answer(input: &str) -> bool {
    input
        .strip_prefix('-')
        .unwrap_or(input)
        .split_once('.')
        .is_some_and(|(n, f)| {
            (1..=12).contains(&n.len())
                && f.len() == 2
                && n.bytes().chain(f.bytes()).all(|b| b.is_ascii_digit())
        })
}
async fn verify(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    hash: &str,
    q: Verify,
) -> Result<Uuid, Error> {
    if q.version < 1 || !valid_answer(&q.answer) {
        return Err(Error::bad(
            "Enter the numeric answer with two decimal places.",
        ));
    }
    let stamp = stamp(tx, owner, hash).await?.ok_or_else(|| {
        Error::forbidden("Moltbook publishing is paused or unavailable.")
    })?;
    let changed=sqlx::query("UPDATE mira_social_drafts SET state='queued_verification',answer=$6,approval_run_id=NULL,approved_by=$7,approved_version=version,approved_at=clock_timestamp(),version=version+1,updated_at=now()
      WHERE id=$1 AND owner=$2 AND version=$3 AND binding_hash=$4 AND control_stamp=$5 AND state='verification_required' AND expires_at>clock_timestamp() AND approved_at>clock_timestamp()-interval '15 minutes'")
        .bind(q.id).bind(owner).bind(q.version).bind(hash).bind(stamp).bind(q.answer).bind(crate::actor(owner)).execute(&mut **tx).await?.rows_affected();
    if changed != 1 {
        return Err(Error::conflict(
            "The challenge expired, access changed or this draft already advanced. Refresh its status.",
        ));
    }
    crate::event(tx, owner, "social.verification_queued", &q.id.to_string()).await?;
    Ok(q.id)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Submission {
    content: Content,
}
pub(super) async fn requested(
    tx: &mut turns::Tx<'_>,
    run: &authority::RunPrincipal,
    q: actions::Request<Submission>,
) -> Result<Value, Error> {
    let owner = run.owner();
    let hash = integrations::owner_hash(owner, "moltbook")?
        .ok_or_else(|| Error::precondition("Moltbook is not configured."))?;
    let id = save(
        tx,
        owner,
        hash,
        Save {
            id: q.id,
            version: q.version,
            conversation_id: Some(run.chat()),
            content: q.detail.content,
        },
        true,
    )
    .await?;
    let collection = Collection::for_tool("mira_social_list").expect("social drafts");
    let mut record = collection.one(&mut **tx, owner, id).await?;
    if let Some(draft) = actions::Draft::<Content>::review(&mut record)? {
        approve(
            tx,
            owner,
            hash,
            Approve {
                id,
                version: draft.version,
                content_hash: draft.content_hash,
                reviewed_content: draft.content,
            },
            Some(run.id()),
        )
        .await?;
        record = collection.one(&mut **tx, owner, id).await?;
    }
    if let Some(obj) = record.as_object_mut() {
        obj.remove("challenge");
    }
    Ok(record)
}
pub(in crate::mira) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let hash = integrations::owner_hash(owner, "moltbook")?.ok_or_else(|| {
        Error::precondition("Moltbook is not configured for this account.")
    })?;
    let mut tx = pool.begin().await?;
    automations::controls(&mut tx, owner).await?;
    let id = match op {
        "mira_social_save" => {
            save(&mut tx, owner, hash, serde_json::from_value(input)?, false).await?
        }
        "mira_social_approve" => {
            approve(&mut tx, owner, hash, serde_json::from_value(input)?, None).await?
        }
        "mira_social_verify" => {
            verify(&mut tx, owner, hash, serde_json::from_value(input)?).await?
        }
        _ => return Err(Error::missing("Unknown social action.")),
    };
    let result = Collection::for_tool("mira_social_list")
        .expect("social collection")
        .one(&mut *tx, owner, id)
        .await?;
    tx.commit().await?;
    Ok(result)
}
