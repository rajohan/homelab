use super::{Action, Error, PgPool, Postgres, Transaction, Uuid, apply, blocker};

/// Revisit completions after the final reply, publication and workspace cleanup.
/// Page by task so one busy conversation cannot hold up the rest.
pub(in crate::mira) async fn archive_completed(
    pool: &PgPool,
    after: Option<Uuid>,
) -> Result<Option<Uuid>, Error> {
    let tasks = sqlx::query_as::<_, (Uuid, String, Uuid)>(
        "SELECT t.id,t.owner,c.id FROM mira_tasks t JOIN mira_conversations c
         ON c.id=t.conversation_id AND c.owner=t.owner WHERE t.status='done' AND t.deleted_at IS NULL
         AND c.archived_at IS NULL AND c.deleted_at IS NULL AND ($1::uuid IS NULL OR t.id>$1)
         ORDER BY t.id LIMIT 32",
    )
    .bind(after)
    .fetch_all(pool)
    .await?;
    let next = tasks.last().filter(|_| tasks.len() == 32).map(|t| t.0);
    for (task, owner, chat) in tasks {
        let mut tx = pool.begin().await?;
        if !crate::mira::automations::try_controls(&mut tx, &owner).await? {
            continue;
        }
        sqlx::query("SET LOCAL lock_timeout = '750ms'")
            .execute(&mut *tx)
            .await?;
        let ready = sqlx::query_scalar::<_, Uuid>(
            "SELECT c.id FROM mira_conversations c JOIN mira_tasks t ON t.conversation_id=c.id AND t.owner=c.owner
             WHERE c.owner=$1 AND c.id=$2 AND t.id=$3 AND c.archived_at IS NULL AND c.deleted_at IS NULL
             AND t.status='done' AND t.deleted_at IS NULL
             AND NOT EXISTS(SELECT FROM mira_audit a WHERE a.owner=c.owner AND a.target=c.id::text
                 AND a.action='conversation.restore' AND a.created_at>=t.completed_at)
             AND NOT EXISTS(SELECT FROM mira_chat_inputs i WHERE i.owner=c.owner AND i.conversation_id=c.id
                 AND i.state IN ('pending','sending'))
             AND NOT EXISTS(SELECT FROM mira_messages m WHERE m.conversation_id=c.id
                 AND m.role='user' AND m.created_at>t.completed_at)
             AND NOT EXISTS(SELECT FROM mira_tool_receipts receipt JOIN mira_runs r ON r.id=receipt.run_id
                 WHERE r.owner=c.owner AND r.conversation_id=c.id AND receipt.state='awaiting_approval')
             AND NOT EXISTS(SELECT FROM (
                 SELECT owner,conversation_id,approval_run_id FROM mira_mail_drafts WHERE state IN ('queued','sending')
                 UNION ALL SELECT owner,conversation_id,approval_run_id FROM mira_publications WHERE state IN ('queued','publishing')
                 UNION ALL SELECT owner,conversation_id,approval_run_id FROM mira_social_drafts
                     WHERE state IN ('queued','publishing','verification_required','queued_verification','verifying')
             ) job WHERE job.owner=c.owner AND (job.conversation_id=c.id OR job.approval_run_id IN
                 (SELECT id FROM mira_runs r WHERE r.owner=c.owner AND r.conversation_id=c.id)))
             FOR UPDATE OF c SKIP LOCKED FOR SHARE OF t SKIP LOCKED",
        )
        .bind(&owner)
        .bind(chat)
        .bind(task)
        .fetch_optional(&mut *tx)
        .await?;
        if ready.is_some() && blocker(&mut tx, &owner, chat).await?.is_none() {
            apply(
                &mut tx,
                &owner,
                chat,
                Action::Archive,
                &format!("mira:task:{task}"),
            )
            .await?;
            tx.commit().await?;
        }
    }
    Ok(next)
}

/// The caller holds the conversation and task locks. Restore only if this same
/// task archived the chat. A manual archive remains the operator's decision.
pub(crate) async fn reopen(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    chat: Uuid,
    task: Uuid,
) -> Result<(), Error> {
    let actor = format!("mira:task:{task}");
    let archived_by = sqlx::query_scalar::<_, String>(
        "SELECT a.actor FROM mira_audit a JOIN mira_conversations c ON c.owner=a.owner AND c.id::text=a.target
         WHERE c.id=$2 AND c.owner=$1 AND c.archived_at IS NOT NULL AND c.deleted_at IS NULL
         AND a.action='conversation.archive' ORDER BY a.created_at DESC,a.id DESC LIMIT 1",
    )
    .bind(owner)
    .bind(chat)
    .fetch_optional(&mut **tx)
    .await?;
    if archived_by.as_deref() == Some(&actor) {
        apply(tx, owner, chat, Action::Restore, &actor).await?;
    }
    Ok(())
}
