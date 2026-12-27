use super::*;
use crate::mira::{executor, proposals, turns};

impl HostCall<'_> {
    pub(super) async fn review_command(&self, command: &str) -> Result<(), Error> {
        let (task,provider,model,original):(String,String,String,String)=sqlx::query_as("SELECT m.content,coalesce(r.effective_settings->>'provider',''),coalesce(r.effective_settings->>'model',''),t.input_hash
        FROM mira_runs r JOIN mira_messages m ON m.id=r.user_message_id AND m.conversation_id=r.conversation_id
        JOIN mira_tool_receipts t ON t.run_id=r.id WHERE r.id=$1 AND r.owner=$2 AND t.id=$3 AND t.state='running' AND t.tool=$4 AND m.role='user' AND m.state='completed' AND r.manual AND r.automation_id IS NULL AND r.task_id IS NULL")
        .bind(self.who.id()).bind(self.who.owner()).bind(self.receipt).bind(SSH).fetch_optional(self.pool).await?.ok_or_else(unavailable)?;
        let t = self.target;
        let mut evidence = json!({"task":task,"target":t.id,"host":t.host,"port":t.port,"user":t.user,"command":command,"binding":turns::fingerprint(t)?,"permissionEpoch":self.bound,"receipt":self.receipt});
        evidence.sort_all_objects();
        let request = evidence.to_string();
        if diagnostics::eligible(command)
            && !task.trim().is_empty()
            && request.len() <= 48000
            && tokio::time::timeout(
                Duration::from_secs(45),
                executor::review_ssh(&provider, &model, &request),
            )
            .await
            .unwrap_or(false)
        {
            return Ok(());
        }
        self.check().await?;
        let mut tx = self.pool.begin().await?;
        proposals::reserve(&mut tx, self.who).await?;
        let expires: i64 = sqlx::query_scalar(
            "SELECT floor(extract(epoch FROM clock_timestamp()))::bigint+120",
        )
        .fetch_one(&mut *tx)
        .await?;
        evidence["expires"] = json!(expires);
        evidence.sort_all_objects();
        let hash = turns::fingerprint(&evidence)?;
        proposals::publish(
            tx,
            self.who,
            self.receipt,
            SSH,
            &evidence,
            "Review the exact host and command before allowing execution.",
        )
        .await?;
        // Only this waiting call can consume its approval. Restore the original
        // input hash so recovery still fences an uncertain remote result.
        loop {
            tokio::time::sleep(Duration::from_millis(750)).await;
            let state:Option<String>=sqlx::query_scalar("UPDATE mira_tool_receipts SET state=CASE WHEN state='approved' AND statement_timestamp()<to_timestamp($5) THEN 'running' ELSE 'failed' END,finished_at=CASE WHEN state='approved' AND statement_timestamp()<to_timestamp($5) THEN NULL ELSE clock_timestamp() END,proposal=NULL,input_hash=$3,message=NULL
            WHERE id=$1 AND input_hash=$2 AND proposal=$4 AND command_record IS NULL AND (state='approved' OR (state='awaiting_approval' AND clock_timestamp()>=to_timestamp($5))) RETURNING state")
            .bind(self.receipt).bind(&hash).bind(&original).bind(&evidence).bind(expires as f64).fetch_optional(self.pool).await?;
            if state.as_deref() == Some("running") {
                return Ok(());
            }
            let waiting:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id WHERE t.id=$1 AND t.input_hash=$2 AND t.state IN ('awaiting_approval','approved') AND r.state='running' AND NOT r.cancel_requested AND r.lease_token=$3 AND r.lease_expires_at>clock_timestamp() AND r.approval_revoked_at::text IS NOT DISTINCT FROM $4)")
            .bind(self.receipt).bind(&hash).bind(self.who.lease()).bind(self.bound.as_deref()).fetch_one(self.pool).await?;
            if !waiting {
                return Err(Error::precondition(
                    "SSH was not approved. No command was sent. Do not retry.",
                ));
            }
        }
    }
}
