use super::{Children, Update};
use crate::Error;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

impl Children<'_> {
    async fn lock(&self, tx: &mut Transaction<'_, Postgres>) -> Result<(), Error> {
        let ok=sqlx::query_scalar::<_,Uuid>("SELECT c.id FROM mira_conversations c JOIN mira_runs r ON r.conversation_id=c.id AND r.owner=c.owner
            WHERE c.id=$1 AND c.owner=$2 AND r.id=$3 AND r.lease_token=$4 AND r.provider_turn=$5
            AND r.state='running' AND r.manual AND r.automation_id IS NULL AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp()
            AND c.deleted_at IS NULL AND c.archived_at IS NULL AND (c.provider_thread IS NULL OR c.provider_thread=$6)
            FOR UPDATE OF c FOR SHARE OF r")
            .bind(self.claim.chat).bind(&self.claim.owner).bind(self.claim.id).bind(self.claim.token)
            .bind(self.turn).bind(self.parent).fetch_optional(&mut **tx).await?;
        ok.ok_or_else(|| {
            Error::conflict("The parent conversation no longer owns the subagent.")
        })
        .map(|_| ())
    }

    pub(super) async fn update(
        &self,
        thread: Uuid,
        item: Update<'_>,
        register: bool,
    ) -> Result<Uuid, Error> {
        let mut tx = self.pool.begin().await?;
        self.lock(&mut tx).await?;
        if register {
            sqlx::query("UPDATE mira_conversations SET provider_retired_threads=provider_retired_threads||jsonb_build_array($2::text),
                provider_purge_retry_at=NULL WHERE id=$1 AND NOT provider_retired_threads ? $2")
                .bind(self.claim.chat).bind(thread.to_string()).execute(&mut *tx).await?;
        }
        let id=sqlx::query_scalar::<_,Uuid>("INSERT INTO mira_subagents(id,run_id,thread_id,name,model,effort,state,assignment,reply)
            VALUES($1,$2,$3,coalesce($4,'Subagent'),$5,$6,coalesce($7,'running'),$8,$9)
            ON CONFLICT(run_id,thread_id) DO UPDATE SET
            name=coalesce($4,mira_subagents.name),model=coalesce($5,mira_subagents.model),effort=coalesce($6,mira_subagents.effort),
            state=CASE WHEN $7='completed' AND mira_subagents.state IN ('interrupted','failed') THEN mira_subagents.state ELSE coalesce($7,mira_subagents.state) END,
            assignment=coalesce(mira_subagents.assignment,$8),reply=coalesce($9,mira_subagents.reply),updated_at=clock_timestamp() RETURNING id")
            .bind(Uuid::now_v7()).bind(self.claim.id).bind(thread).bind(item.name).bind(item.model).bind(item.effort)
            .bind(item.state).bind(item.assignment).bind(item.reply).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(id)
    }

    pub(super) async fn messages(
        &self,
        thread: Uuid,
        messages: Vec<Value>,
    ) -> Result<(), Error> {
        if messages.is_empty() {
            return Ok(());
        }
        let mut tx = self.pool.begin().await?;
        self.lock(&mut tx).await?;
        sqlx::query("INSERT INTO mira_subagent_messages(id,agent_id,provider_turn,provider_item,position,role,content)
            SELECT m.id,a.id,m.turn,m.item,m.position,m.role,m.content FROM mira_subagents a CROSS JOIN
            jsonb_to_recordset($3) AS m(id uuid,turn text,item text,position integer,role text,content text)
            WHERE a.run_id=$1 AND a.thread_id=$2
            ON CONFLICT(agent_id,provider_turn,provider_item) DO UPDATE SET
            position=least(mira_subagent_messages.position,excluded.position),content=excluded.content
            WHERE mira_subagent_messages.position>excluded.position OR mira_subagent_messages.content IS DISTINCT FROM excluded.content")
            .bind(self.claim.id).bind(thread).bind(json!(messages)).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
}
