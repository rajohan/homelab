use super::leases::Claim;
use crate::Error;
use crate::mira::steering::{StepReference, stop_input};
use sqlx::PgPool;
use uuid::Uuid;

impl Claim {
    /// Keep the oldest outstanding message at the head of the queue. Attachments go
    /// through the ordinary turn input pipeline, which owns their temporary files.
    /// Answers to questions reach only the turn that asked them; one that turn missed
    /// becomes a turn of the agent that asked.
    pub(in crate::mira) async fn claim_message(
        &self,
        pool: &PgPool,
        turn: &str,
    ) -> Result<Option<(Uuid, String, Option<StepReference>)>, Error> {
        let mut tx = pool.begin().await?;
        let live = sqlx::query_scalar::<_, Uuid>(
            "SELECT r.id FROM mira_runs r JOIN mira_conversations c
                ON c.id=r.conversation_id AND c.owner=r.owner
             WHERE r.id=$1 AND r.lease_token=$2 AND r.provider_turn=$3 AND r.manual
                AND r.automation_id IS NULL AND r.state='running' AND NOT r.cancel_requested
                AND r.lease_expires_at>clock_timestamp() AND c.archived_at IS NULL AND c.deleted_at IS NULL
             AND NOT EXISTS(SELECT FROM mira_tasks t WHERE t.id=r.task_id AND t.owner=r.owner
                AND (t.deleted_at IS NOT NULL OR t.work_stopped_at>=r.created_at))
            FOR UPDATE OF r"
        ).bind(self.id).bind(self.token).bind(turn).fetch_optional(&mut *tx).await?;
        if live.is_none() {
            return Ok(None);
        }
        let message = sqlx::query_as::<_, (Uuid, String, Option<i16>, Option<String>)>(
            "WITH oldest AS (
                SELECT i.id,i.state,i.run_id FROM mira_chat_inputs i
                WHERE i.owner=$1 AND i.conversation_id=$2 AND i.state IN ('pending','sending')
                    AND NOT i.handoff
                ORDER BY i.id LIMIT 1 FOR UPDATE
             )
             UPDATE mira_chat_inputs i SET state='sending',run_id=$3,lease_token=$4
             FROM oldest o, mira_messages m, mira_runs prior
             WHERE i.id=o.id AND o.state='pending' AND m.id=i.id AND m.conversation_id=$2
                AND m.role='user' AND m.state='queued' AND jsonb_array_length(m.attachment_ids)=0
                AND prior.id=o.run_id AND prior.owner=i.owner AND prior.conversation_id=i.conversation_id
                AND (prior.id=$3 OR (i.step_number IS NULL AND prior.state IN ('completed','failed','needs_attention')
                    AND NOT prior.cancel_requested AND prior.approval_revoked_at IS NULL
                    AND NOT EXISTS(SELECT FROM mira_tasks t WHERE t.id=prior.task_id AND t.owner=prior.owner
                        AND (t.deleted_at IS NOT NULL OR t.work_stopped_at>=prior.created_at))
                    AND NOT EXISTS(SELECT 1 FROM jsonb_array_elements(m.parts) part
                        WHERE part->>'role'='assistant')))
             RETURNING i.id,m.content,i.step_number,i.step_label"
        ).bind(&self.owner).bind(self.chat).bind(self.id).bind(self.token)
            .fetch_optional(&mut *tx).await?;
        let Some((id, text, number, label)) = message else {
            tx.commit().await?;
            return Ok(None);
        };
        // The plan can change while a note waits behind an earlier message.
        // Retire an obsolete note without handing it to the provider.
        let step = if let (Some(number), Some(label)) = (number, label) {
            let step = StepReference { number, label };
            if !step.current(&mut tx, &self.owner, self.id).await? {
                stop_input(&mut tx, &self.owner, id).await?;
                tx.commit().await?;
                return Ok(None);
            }
            Some(step)
        } else {
            None
        };
        tx.commit().await?;
        Ok(Some((id, text, step)))
    }

    pub(in crate::mira) async fn ack_message(
        &self,
        pool: &PgPool,
        turn: &str,
        id: Uuid,
    ) -> Result<(), Error> {
        let mut tx = pool.begin().await?;
        let changed = sqlx::query(
            "UPDATE mira_runs r SET source_computer=i.source_computer
             FROM mira_chat_inputs i
             WHERE r.id=$1 AND r.lease_token=$2 AND r.provider_turn=$3 AND r.state='running'
                AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp()
                AND i.id=$4 AND i.owner=r.owner AND i.conversation_id=r.conversation_id
                AND i.run_id=r.id AND i.state='sending' AND i.lease_token=r.lease_token"
        ).bind(self.id).bind(self.token).bind(turn).bind(id).execute(&mut *tx).await?;
        if changed.rows_affected() != 1 {
            return Err(Error::conflict("The run no longer owns this message."));
        }
        crate::companion::supersede_sequences(&mut tx, self.id, &self.owner, self.token)
            .await?;
        sqlx::query(
            "UPDATE mira_chat_inputs SET state='delivered',lease_token=NULL WHERE id=$1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE mira_messages SET state='completed' WHERE id=$1 AND conversation_id=$2")
            .bind(id).bind(self.chat).execute(&mut *tx).await?;
        crate::mira::activity::milestone(&mut tx, self.id, "guidance_received", "")
            .await?;
        tx.commit().await?;
        Ok(())
    }
}
