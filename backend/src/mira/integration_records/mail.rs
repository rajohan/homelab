use super::*;
use sqlx::Row;
pub(in crate::mira) mod chat;
mod content;
mod format;
pub(in crate::mira) mod inbox;
pub(in crate::mira) mod outbox;
pub(in crate::mira) mod poll;
pub(in crate::mira) mod provider;
pub(super) use content::Content;
use content::{Attachment, Draft, Reply, capture};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Save {
    id: Uuid,
    version: i32,
    content: Draft,
    conversation_id: Option<Uuid>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Compose {
    id: Uuid,
    inbox_id: String,
    reply_message_id: Option<String>,
    content: Draft,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Approve {
    id: Uuid,
    version: i32,
    content_hash: String,
    reviewed_reply: Option<Reply>,
    reviewed_html: Option<String>,
    #[serde(default)]
    reviewed_attachments: Vec<Attachment>,
}

pub(in crate::mira) const OPS: &[Operation] = &[
    Operation::operator::<Compose>(
        "mira_mail_prepare",
        "Prepare a message or a reply in the current mailbox for explicit operator review.",
    ),
    Operation::operator::<Save>(
        "mira_mail_save",
        "Save the selected recipients, text and attachments as a local email draft.",
    ),
    Operation::operator::<Approve>(
        "mira_mail_approve",
        "Queue the exact reviewed email and attachments for delivery.",
    ),
];

async fn save(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    hash: &str,
    mut q: Save,
    trusted_reply: Option<Reply>,
) -> Result<Uuid, Error> {
    if q.version < 0 {
        return Err(Error::bad("Invalid draft version."));
    }
    q.content.fields.normalize()?;
    let html = if q.content.markdown {
        let (text, html) = format::alternatives(&q.content.fields.text)?;
        q.content.fields.text = bounded(&text, 1, 48_000)?.to_owned();
        Some(html)
    } else {
        None
    };
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("mira:mail:{owner}:{}", q.id))
        .execute(&mut **tx)
        .await?;
    let row=sqlx::query("SELECT owner,version,state,binding_hash,conversation_id,content FROM mira_mail_drafts WHERE id=$1 FOR UPDATE")
        .bind(q.id).fetch_optional(&mut **tx).await?;
    let mut check_link = true;
    let mut reply = trusted_reply;
    let exists = row.is_some();
    if let Some(row) = row {
        if row.try_get::<String, _>("owner")? != owner {
            return Err(Error::missing("Mail draft not found."));
        }
        let previous: Content = serde_json::from_value(row.try_get("content")?)?;
        check_link =
            row.try_get::<Option<Uuid>, _>("conversation_id")? != q.conversation_id;
        let same_binding = row.try_get::<String, _>("binding_hash")? == hash;
        if q.version == 0
            && same_binding
            && !check_link
            && previous.reply == reply
            && reply
                .as_ref()
                .is_none_or(|r| previous.reply.as_ref() == Some(r))
            && previous.fields == q.content.fields
            && previous.html == html
            && previous.file_ids() == q.content.attachment_ids
        {
            return Ok(q.id);
        }
        if row.try_get::<i32, _>("version")? != q.version
            || row.try_get::<String, _>("state")? != "draft"
            || !same_binding
        {
            return Err(Error::conflict(
                "This draft changed or already entered delivery. Refresh before editing.",
            ));
        }
        if reply.is_some() && previous.reply != reply {
            return Err(Error::conflict(
                "A reply cannot be moved to another email thread.",
            ));
        }
        reply = previous.reply;
        if let Some(ref original) = reply {
            original.validate()?;
            if previous.fields.subject != q.content.fields.subject {
                return Err(Error::bad(
                    "The subject of a reply follows its original email thread.",
                ));
            }
        }
    } else if q.version != 0 {
        return Err(Error::missing("Mail draft not found."));
    }
    if check_link {
        super::require_conversation(tx, owner, q.conversation_id).await?;
    }
    let attachments = capture(tx, owner, &q.content.attachment_ids).await?;
    let content = Content {
        fields: q.content.fields,
        html,
        reply,
        attachments,
    };
    let fingerprint = turns::fingerprint(&content)?;
    if exists {
        sqlx::query("UPDATE mira_mail_drafts SET content=$2,content_hash=$3,conversation_id=$4,version=version+1,updated_at=now() WHERE id=$1")
            .bind(q.id).bind(json!(content)).bind(fingerprint).bind(q.conversation_id).execute(&mut **tx).await?;
    } else {
        let inbox = std::env::var("HOMELAB_MIRA_AGENTMAIL_INBOX")
            .ok()
            .filter(|inbox| crate::mail::binding_hash(owner, inbox) == hash)
            .ok_or_else(|| {
                Error::precondition("AgentMail is not configured for this account.")
            })?;
        sqlx::query("INSERT INTO mira_mail_drafts(id,owner,conversation_id,inbox_id,binding_hash,content,content_hash) VALUES($1,$2,$3,$4,$5,$6,$7)")
            .bind(q.id).bind(owner).bind(q.conversation_id).bind(inbox).bind(hash).bind(json!(content)).bind(fingerprint).execute(&mut **tx).await?;
    }
    crate::event(tx, owner, "mail.draft_saved", &q.id.to_string()).await?;
    Ok(q.id)
}

async fn approve(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    hash: &str,
    q: Approve,
    origin: Option<Uuid>,
) -> Result<Uuid, Error> {
    if q.version < 1
        || !proposals::valid_hash(&q.content_hash)
        || q.reviewed_attachments.len() > crate::mail::MAX_ATTACHMENTS
    {
        return Err(Error::bad("Invalid draft approval."));
    }
    if let Some(ref reply) = q.reviewed_reply {
        reply.validate()?;
    }
    automations::controls(tx, owner).await?;
    let row=sqlx::query("SELECT version,state,binding_hash,content_hash,approved_version,content FROM mira_mail_drafts WHERE id=$1 AND owner=$2 FOR UPDATE")
        .bind(q.id).bind(owner).fetch_optional(&mut **tx).await?.ok_or_else(||Error::missing("Mail draft not found."))?;
    let mut content: Content = serde_json::from_value(row.try_get("content")?)?;
    content.fields.normalize()?;
    if row.try_get::<String, _>("content_hash")? != q.content_hash
        || turns::fingerprint(&content)? != q.content_hash
        || content.html != q.reviewed_html
    {
        return Err(Error::conflict(
            "The email changed. Review the current recipients and content before sending.",
        ));
    }
    if content.reply != q.reviewed_reply {
        return Err(Error::conflict(
            "Reload the dashboard and review the original reply context before sending.",
        ));
    }
    if content.attachments != q.reviewed_attachments {
        return Err(Error::conflict(
            "Reload the dashboard and review every attachment before sending.",
        ));
    }
    if row.try_get::<Option<i32>, _>("approved_version")? == Some(q.version) {
        return Ok(q.id);
    }
    if row.try_get::<String, _>("state")? != "draft"
        || row.try_get::<i32, _>("version")? != q.version
        || row.try_get::<String, _>("binding_hash")? != hash
    {
        return Err(Error::conflict(
            "This draft changed or belongs to a previous inbox. Refresh before sending.",
        ));
    }
    if capture(tx, owner, &content.file_ids()).await? != content.attachments {
        return Err(Error::conflict(
            "An email attachment changed. Save and review the draft again.",
        ));
    }
    content.request_body().await?;
    let control=integrations::send_permission(tx,owner,"agentmail",hash).await?
        .ok_or_else(||Error::precondition("AgentMail must be enabled, connected and provisioned with a send credential before sending."))?;
    sqlx::query("UPDATE mira_mail_drafts SET state='queued',approval_run_id=$4,message=NULL,retry_after=NULL,approved_version=version,
        approved_by=$2,approved_at=now(),control_version=$3,version=version+1,updated_at=now() WHERE id=$1")
        .bind(q.id).bind(crate::actor(owner)).bind(control).bind(origin).execute(&mut **tx).await?;
    crate::event(tx, owner, "mail.send_approved", &q.id.to_string()).await?;
    Ok(q.id)
}

pub(in crate::mira) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let hash = integrations::owner_hash(owner, "agentmail")?.ok_or_else(|| {
        Error::precondition("AgentMail is not configured for this account.")
    })?;
    if op == "mira_mail_prepare" {
        if crate::is_external() {
            return Err(Error::forbidden(
                "Open Mail in the dashboard to compose a message.",
            ));
        }
        let mut q: Compose = serde_json::from_value(input)?;
        let p = inbox::client::for_operator(owner)?;
        if p.inbox != q.inbox_id {
            return Err(Error::conflict("The mailbox changed. Reopen Mail."));
        }
        let version = p.access(&mut *pool.acquire().await?).await?;
        let reply = if let Some(id) = &q.reply_message_id {
            let (subject, reply) = inbox::reply_context(&p, id).await?;
            q.content.fields.subject = subject;
            Some(reply)
        } else {
            None
        };
        inbox::client::verify_session().await?;
        let mut tx = pool.begin().await?;
        if p.access(&mut tx).await? != version {
            return Err(Error::forbidden("Mail access changed."));
        }
        let id = save(
            &mut tx,
            owner,
            hash,
            Save {
                id: q.id,
                version: 0,
                conversation_id: None,
                content: q.content,
            },
            reply,
        )
        .await?;
        return finish(tx, owner, id).await;
    }
    let mut tx = pool.begin().await?;
    let id = match op {
        "mira_mail_save" => {
            save(&mut tx, owner, hash, serde_json::from_value(input)?, None).await?
        }
        "mira_mail_approve" => {
            approve(&mut tx, owner, hash, serde_json::from_value(input)?, None).await?
        }
        _ => return Err(Error::missing("Unknown mail action.")),
    };
    finish(tx, owner, id).await
}
async fn finish(mut tx: turns::Tx<'_>, owner: &str, id: Uuid) -> Result<Value, Error> {
    let result = Collection::for_tool("mira_mail_drafts_list")
        .expect("mail collection")
        .one(&mut *tx, owner, id)
        .await?;
    tx.commit().await?;
    Ok(result)
}
