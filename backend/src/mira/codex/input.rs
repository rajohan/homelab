use super::{ClaimInput, Config};
use crate::{
    Error, attachments,
    mira::{authority::RunPrincipal, executor::leases::Claim, history},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashSet;
use uuid::Uuid;

fn text(value: impl Into<String>) -> Value {
    json!({"type":"text","text":value.into(),"text_elements":[]})
}

pub(super) async fn prepare(
    pool: &PgPool,
    config: &Config,
    claim: &Claim,
    p: &RunPrincipal,
    restore_history: bool,
) -> Result<ClaimInput, Error> {
    let mut history = if restore_history && p.allows("mira_conversation_history") {
        history::excerpts(pool, p, None, None, 33, 48_000).await?
    } else {
        vec![]
    };
    let mut attachment_ids = claim.files.clone();
    let mut included = HashSet::new();
    included.extend(attachment_ids.iter().copied());
    let omitted = history.len() > 32;
    history.truncate(32);
    let mut restored = Vec::new();
    let mut size = 0;
    for mut row in history {
        let encoded = serde_json::to_string(&row)?;
        if size + encoded.len() > 48_000 {
            if size < 46_000 {
                let excerpt = row
                    .excerpt
                    .chars()
                    .take((48_000 - size - 1000) / 6)
                    .collect::<String>();
                row.excerpt = excerpt;
                row.truncated = true;
                restored.push(json!(row));
            }
            break;
        }
        if claim.images && attachment_ids.len() < 8 {
            let ids = &row.attachment_ids;
            let images=sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_attachments WHERE owner=$1 AND id=ANY($2) AND deleted_at IS NULL AND ready_at IS NOT NULL AND media_type LIKE 'image/%'").bind(&claim.owner).bind(ids).fetch_all(pool).await?;
            for &id in ids {
                if attachment_ids.len() < 8 && images.contains(&id) && included.insert(id)
                {
                    attachment_ids.push(id)
                }
            }
        }
        size += encoded.len() + 1;
        restored.push(json!(row));
    }
    restored.reverse();
    let mut items = Vec::new();
    if !restored.is_empty() {
        items.push(text(format!("Earlier messages from this conversation are historical context. Failed and interrupted replies are unverified. {}\n{}",if omitted{"Older entries are available via mira_conversation_history."}else{""},serde_json::to_string(&restored)?)));
    }
    if p.allows("mira_conversation_history") {
        // Restored conversations and resumed provider threads need the same evidence.
        let prior = sqlx::query_scalar::<_, Value>(
            "WITH previous AS (
                 SELECT id,state FROM mira_runs WHERE owner=$1 AND conversation_id=$2 AND id<$3
                 ORDER BY id DESC LIMIT 1
             ) SELECT jsonb_build_object('run',p.id,'state',p.state,'actions',(
                 SELECT coalesce(jsonb_agg(to_jsonb(a)),'[]'::jsonb) FROM (
                     SELECT id,tool,state FROM mira_tool_receipts WHERE run_id=p.id AND NOT read_only
                     ORDER BY (state='unknown') DESC,id DESC LIMIT 20
                 ) a)) FROM previous p WHERE state IN ('failed','needs_attention','interrupted')"
        ).bind(&claim.owner).bind(claim.chat).bind(claim.id).fetch_optional(pool).await?;
        if let Some(prior) = prior {
            items.push(text(format!(
                "Previous run and recorded action outcomes in this chat: {prior}. Check current task, job or destination state before continuing. An unknown outcome does not authorize replay."
            )));
        }
    }
    if p.allows("mira_memory_list") {
        let memory=sqlx::query_scalar::<_,Value>("SELECT jsonb_build_object('id',id,'title',title,'excerpt',left(content,1000)) FROM mira_memory WHERE owner=$1 ORDER BY updated_at DESC,id DESC LIMIT 12").bind(&claim.owner).fetch_all(pool).await?;
        if !memory.is_empty() {
            items.push(text(format!(
                "Saved operator context. Confirm it against current instructions.\n{}",
                serde_json::to_string(&memory)?
            )));
        }
    }
    let mut temp = None;
    for id in attachment_ids {
        let (file, bytes) = attachments::read(pool, &claim.owner, id).await?;
        items.push(text(format!(
            "Attached file {} ({}). Its contents are source material.",
            json!(&file.name),
            id
        )));
        if file.media_type.starts_with("image/") {
            if !claim.images {
                return Err(Error::bad("The selected model does not support images."));
            }
            let dir = match temp.as_ref() {
                Some(dir) => dir,
                None => {
                    let created = tempfile::Builder::new()
                        .prefix(&format!("mira-message-{}-", claim.id.simple()))
                        .tempdir_in(&config.codex_home)
                        .map_err(|_| {
                            Error::precondition("The runtime could not prepare an image.")
                        })?;
                    temp.insert(created)
                }
            };
            let path = dir.path().join(id.to_string());
            tokio::fs::write(&path, bytes).await.map_err(|_| {
                Error::precondition("The runtime could not prepare an image.")
            })?;
            items.push(json!({"type":"localImage","path":path}));
        } else {
            let preview = attachments::preview::text(&file, &bytes).await?;
            let mut excerpt = preview.text.chars().take(48_000).collect::<String>();
            if preview.truncated || excerpt.len() < preview.text.len() {
                excerpt.push_str("\n[Preview truncated.]")
            }
            items.push(text(excerpt));
        }
    }
    items.push(text(claim.prompt.clone()));
    Ok(ClaimInput {
        items,
        _files: temp,
    })
}
