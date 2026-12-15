use super::*;
use sqlx::{Postgres, Transaction};

mod task_archive;
pub(super) use task_archive::archive_completed;
pub(crate) use task_archive::reopen;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Action {
    Archive,
    Restore,
    Delete,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    id: Uuid,
    #[schemars(range(min = 1))]
    version: i32,
    action: Action,
}

pub(super) async fn change(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let q: Change = serde_json::from_value(input)?;
    let mut tx = pool.begin().await?;
    lock_controls(&mut tx, owner).await?;
    if matches!(q.action, Action::Delete) {
        lock_proposals(&mut tx, owner).await?;
    }
    let conversation=sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_conversations WHERE id=$1 AND owner=$2 AND version=$3 AND deleted_at IS NULL FOR UPDATE")
        .bind(q.id).bind(owner).bind(q.version).fetch_optional(&mut *tx).await?;
    if conversation.is_none() {
        return Err(Error::conflict(
            "The conversation changed. Refresh before continuing.",
        ));
    }
    if let Some(message) = blocker(&mut tx, owner, q.id).await? {
        return Err(Error::conflict(&message));
    }
    if matches!(q.action, Action::Delete) {
        // The conversations Mira opened for agents from this one go with it, and those
        // their work opened in turn, deepest first.
        let delegated = sqlx::query_scalar::<_, Uuid>(
            "WITH RECURSIVE tree AS (
                SELECT c.id,1 AS level FROM mira_conversations c
                JOIN mira_runs r ON r.id=c.parent_run_id AND r.owner=c.owner
                WHERE c.owner=$1 AND r.conversation_id=$2
                UNION ALL
                SELECT c.id,tree.level+1 FROM tree
                JOIN mira_runs r ON r.conversation_id=tree.id AND r.owner=$1
                JOIN mira_conversations c ON c.parent_run_id=r.id AND c.owner=$1
                WHERE tree.level<3)
             SELECT c.id FROM mira_conversations c JOIN tree ON tree.id=c.id
             WHERE c.owner=$1 AND c.deleted_at IS NULL
             ORDER BY tree.level DESC,c.id FOR UPDATE OF c",
        )
        .bind(owner)
        .bind(q.id)
        .fetch_all(&mut *tx)
        .await?;
        for child in delegated {
            if let Some(message) = blocker(&mut tx, owner, child).await? {
                return Err(Error::conflict(&message));
            }
            apply(&mut tx, owner, child, Action::Delete, &crate::actor(owner)).await?;
        }
    }
    apply(&mut tx, owner, q.id, q.action, &crate::actor(owner)).await?;
    tx.commit().await?;
    Ok(Value::Null)
}

/// The operator move holds the controls lock and the versioned conversation row.
/// Keep the ordinary lifecycle checks inside its transaction.
pub(super) async fn set_archived(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    id: Uuid,
    archived: bool,
) -> Result<i32, Error> {
    if let Some(message) = blocker(tx, owner, id).await? {
        return Err(Error::conflict(&message));
    }
    let action = if archived {
        Action::Archive
    } else {
        Action::Restore
    };
    apply(tx, owner, id, action, &crate::actor(owner)).await
}

async fn blocker(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    id: Uuid,
) -> Result<Option<String>, Error> {
    Ok(sqlx::query_scalar("SELECT CASE
        WHEN EXISTS(SELECT 1 FROM mira_improvements WHERE owner=$1 AND conversation_id=$2 AND state IN ('queued','checking','publishing','needs_attention')) THEN 'Finish or review automatic code work before changing this conversation.'
        WHEN EXISTS(SELECT 1 FROM mira_code_publications WHERE owner=$1 AND conversation_id=$2 AND state IN ('queued','publishing')) THEN 'Cancel or finish code publication before changing this conversation.'
        WHEN EXISTS(SELECT 1 FROM mira_code_jobs WHERE owner=$1 AND conversation_id=$2 AND (state IN ('queued','running') OR cleanup='pending')) THEN 'Cancel or finish code jobs before changing this conversation.'
        WHEN EXISTS(SELECT 1 FROM mira_runs WHERE owner=$1 AND conversation_id=$2 AND state IN ('queued','running')) THEN 'Stop the active run before changing the conversation.' END")
        .bind(owner).bind(id).fetch_one(&mut **tx).await?)
}

async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    id: Uuid,
    action: Action,
    actor: &str,
) -> Result<i32, Error> {
    let (archive, delete, event) = match action {
        Action::Archive => (true, false, "conversation.archive"),
        Action::Restore => (false, false, "conversation.restore"),
        Action::Delete => (false, true, "conversation.delete"),
    };
    if archive || delete {
        retire(tx, owner, id).await?;
    }
    if delete {
        scrub(tx, owner, actor, id).await?;
    }
    let version = sqlx::query_scalar::<_, i32>("UPDATE mira_conversations SET archived_at=CASE WHEN $3 THEN now() END,deleted_at=CASE WHEN $4 THEN now() END,
        reported_at=CASE WHEN ($3 OR $4) AND parent_run_id IS NOT NULL THEN coalesce(reported_at,now()) ELSE reported_at END,
        title=CASE WHEN $4 THEN 'Deleted conversation' ELSE title END,version=version+1,updated_at=now() WHERE owner=$1 AND id=$2 RETURNING version")
        .bind(owner).bind(id).bind(archive).bind(delete).fetch_one(&mut **tx).await?;
    crate::event_as(tx, owner, actor, event, &id.to_string()).await?;
    Ok(version)
}

async fn retire(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    id: Uuid,
) -> Result<(), Error> {
    for statement in [
        "UPDATE mira_runs SET approval_revoked_at=clock_timestamp() WHERE owner=$1 AND (conversation_id=$2 OR ceiling_conversation_id=$2) AND approval_revoked_at IS NULL",
        "UPDATE mira_chat_inputs SET state='stopped',lease_token=NULL WHERE owner=$1 AND conversation_id=$2 AND state IN ('pending','sending')",
        "UPDATE mira_addressees SET state='stopped' WHERE owner=$1 AND conversation_id=$2 AND state='pending'",
        // An answer of this conversation's assignment, waiting in the conversation that
        // asked, and the turn it started there, end with it: they work within its limits.
        "WITH stopped AS (
            UPDATE mira_chat_inputs SET state='stopped',lease_token=NULL
            WHERE owner=$1 AND ceiling_conversation_id=$2 AND state IN ('pending','sending') RETURNING id)
            UPDATE mira_messages m SET state='interrupted' FROM stopped s WHERE m.id=s.id AND m.state='queued'",
        "WITH ended AS (
            UPDATE mira_runs SET cancel_requested=true,state=CASE WHEN state='queued' THEN 'interrupted' ELSE state END,
                finished_at=CASE WHEN state='queued' THEN now() ELSE finished_at END
            WHERE owner=$1 AND ceiling_conversation_id=$2 AND state IN ('queued','running') AND NOT cancel_requested
            RETURNING assistant_message_id,state)
            UPDATE mira_messages m SET state='interrupted' FROM ended e WHERE m.id=e.assistant_message_id AND e.state='interrupted'",
        "UPDATE mira_messages SET state='interrupted' WHERE conversation_id=$2 AND role='user' AND state='queued'
            AND EXISTS (SELECT 1 FROM mira_conversations WHERE owner=$1 AND id=$2)",
        "UPDATE mira_browser_consoles SET frame=NULL,frame_at=NULL,file_frame=NULL,file_frame_at=NULL,payload=NULL,state='idle',method=NULL,expires_at=NULL
            WHERE access_id IN (SELECT id FROM mira_browser_access WHERE owner=$1 AND conversation_id=$2)",
        "UPDATE mira_browser_commands SET state=CASE WHEN state='queued' THEN 'refused' ELSE 'unknown' END,payload=NULL,result=NULL,finished_at=clock_timestamp()
            WHERE owner=$1 AND state IN ('queued','claimed','completed')
                AND access_id IN (SELECT id FROM mira_browser_access WHERE owner=$1 AND conversation_id=$2)",
        "UPDATE mira_browser_access SET policy=NULL,state=CASE WHEN state='pending' THEN 'closed' ELSE 'stopping' END,
            closed_at=CASE WHEN state='pending' THEN clock_timestamp() END WHERE owner=$1 AND conversation_id=$2 AND state IN ('pending','active')",
    ] {
        sqlx::query(statement).bind(owner).bind(id).execute(&mut **tx).await?;
    }
    Ok(())
}

async fn scrub(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    actor: &str,
    id: Uuid,
) -> Result<(), Error> {
    for statement in [
        // Remove briefs, reviewer replies and findings with their conversation.
        // Keep the state and digest so an old check cannot bypass a required review.
        "UPDATE mira_flow_runs f SET details='{}'::jsonb,updated_at=clock_timestamp(),
            state=CASE WHEN state IN ('working','reviewing') THEN 'interrupted' ELSE state END
            FROM mira_runs r WHERE f.owner=$1 AND r.owner=f.owner AND r.id=f.parent_run_id AND r.conversation_id=$2",
        "DELETE FROM mira_git_links WHERE owner=$1 AND conversation_id=$2",
        "DELETE FROM mira_browser_workspaces WHERE conversation_id=$2 AND EXISTS(SELECT 1 FROM mira_conversations WHERE id=$2 AND owner=$1)",
        "WITH retired AS (
            UPDATE mira_computer_commands SET state=CASE WHEN state='queued' THEN 'refused' ELSE 'unknown' END,payload=NULL,result=NULL,finished_at=clock_timestamp()
            WHERE owner=$1 AND state IN ('queued','claimed','completed') AND access_id IN (
                SELECT g.id FROM mira_computer_access g JOIN mira_runs r ON r.id=g.run_id AND r.owner=g.owner
                WHERE g.owner=$1 AND r.conversation_id=$2)
            RETURNING access_id)
            UPDATE mira_computer_access SET state='stopped',stopped_at=clock_timestamp()
            WHERE owner=$1 AND state<>'stopped' AND id IN (SELECT access_id FROM retired)",
        "UPDATE mira_improvements SET content='{}'::jsonb,content_hash='',message=NULL WHERE owner=$1 AND conversation_id=$2",
        r#"UPDATE mira_code_publications SET content=jsonb_set(jsonb_set(content,'{title}','"chore: deleted proposal"'::jsonb),'{body}','"Conversation deleted."'::jsonb),
            content_hash='',message=NULL,inspection_requested=false,inspection_token=NULL,observation=NULL,state=CASE WHEN state='draft' THEN 'cancelled' ELSE state END,
            version=version+1,updated_at=now() WHERE owner=$1 AND conversation_id=$2"#,
        r#"UPDATE mira_code_jobs SET content='{"title":"Deleted job","command":"true","inputs":[],"outputs":[]}'::jsonb,content_hash='',stdout='',stderr='',output='',files='[]'::jsonb,
            message=NULL,state=CASE WHEN state='draft' THEN 'cancelled' ELSE state END,version=version+1 WHERE owner=$1 AND conversation_id=$2"#,
        "UPDATE mira_tool_receipts SET proposal=NULL,file_change=NULL,command_record=NULL,state=CASE WHEN state='awaiting_approval' THEN 'rejected' ELSE state END
            WHERE run_id IN (SELECT id FROM mira_runs WHERE conversation_id=$2 AND owner=$1) AND (proposal IS NOT NULL OR file_change IS NOT NULL OR command_record IS NOT NULL)",
        // The activity shown under a reply: what each tool call reported and the
        // last live progress. The rows stay because other records refer to them.
        "UPDATE mira_tool_receipts SET message=NULL
            WHERE run_id IN (SELECT id FROM mira_runs WHERE conversation_id=$2 AND owner=$1) AND message IS NOT NULL",
        "UPDATE mira_runs SET activity=NULL WHERE owner=$1 AND conversation_id=$2 AND activity IS NOT NULL",
        "DELETE FROM mira_work_notes WHERE run_id IN (SELECT id FROM mira_runs WHERE conversation_id=$2 AND owner=$1)",
        "DELETE FROM mira_message_reactions WHERE conversation_id=$2 AND EXISTS(SELECT 1 FROM mira_conversations WHERE owner=$1 AND id=$2)",
        "UPDATE mira_messages SET content='',work_context=NULL,sender=NULL,suggestion=NULL,parts='[]'::jsonb,attachment_ids='[]'::jsonb WHERE conversation_id=$2 AND EXISTS(SELECT 1 FROM mira_conversations WHERE owner=$1 AND id=$2)",
        "UPDATE mira_conversations SET summary=NULL,summary_through=NULL WHERE owner=$1 AND id=$2",
        "UPDATE mira_tasks SET conversation_id=NULL,version=version+1,updated_at=now() WHERE owner=$1 AND conversation_id=$2",
    ] {
        sqlx::query(statement).bind(owner).bind(id).execute(&mut **tx).await?;
    }
    // Drafts nobody approved and no provider saw belong to the conversation alone. A
    // cancelled record that was approved or reached the provider stays: the content it
    // names may still exist there. Each deletion is announced so open lists drop it.
    for (kind, statement) in [
        (
            "mail.deleted",
            "DELETE FROM mira_mail_drafts WHERE owner=$1 AND conversation_id=$2 AND state IN ('draft','cancelled')
                AND approved_at IS NULL AND started_at IS NULL AND provider_message_id IS NULL RETURNING id",
        ),
        (
            "social.deleted",
            "DELETE FROM mira_social_drafts WHERE owner=$1 AND conversation_id=$2 AND state IN ('draft','cancelled')
                AND approved_at IS NULL AND started_at IS NULL AND provider_id IS NULL RETURNING id",
        ),
        (
            "publication.deleted",
            "DELETE FROM mira_publications WHERE owner=$1 AND conversation_id=$2 AND state IN ('draft','cancelled')
                AND approved_at IS NULL AND started_at IS NULL AND phase IS NULL AND provider_version_id IS NULL RETURNING id",
        ),
    ] {
        let deleted: Vec<Uuid> = sqlx::query_scalar(statement)
            .bind(owner)
            .bind(id)
            .fetch_all(&mut **tx)
            .await?;
        for record in deleted {
            crate::event_as(tx, owner, actor, kind, &record.to_string()).await?;
        }
    }
    // The runs stay, without their activity and tool calls. Announce each so an open run
    // list or run dialog reads it again.
    let runs: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM mira_runs WHERE owner=$1 AND conversation_id=$2",
    )
    .bind(owner)
    .bind(id)
    .fetch_all(&mut **tx)
    .await?;
    for run in runs {
        crate::event_as(tx, owner, actor, "run.cleared", &run.to_string()).await?;
    }
    Ok(())
}
