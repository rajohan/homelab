//! Approval is per action. The executor supplies the operator context and
//! evidence. A reviewer never issues permissions or gets access to tools.
use super::{authority::RunPrincipal, executor, proposals, turns};
use crate::Error;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use std::time::Duration;
use uuid::Uuid;

fn changed() -> Error {
    Error::conflict(
        "The conversation changed. No action was taken. Read the latest operator message first.",
    )
}

// Structured replies are stored as one user message. Separate the agent's
// question from the operator's answer using server-authored character offsets.
fn exchange(content: &str, parts: &Value) -> Option<Value> {
    let parts = parts.as_array()?;
    if parts.is_empty() || parts.len() % 2 != 0 {
        return None;
    }
    let text: Vec<_> = content.chars().collect();
    let mut pairs = vec![];
    let offset = |i: usize| usize::try_from(parts.get(i)?["offset"].as_u64()?).ok();
    for i in (0..parts.len()).step_by(2) {
        if parts[i]["role"] != "assistant" || parts[i + 1]["role"] != "user" {
            return None;
        }
        let middle = offset(i + 1)?;
        let end = if i + 2 == parts.len() {
            text.len()
        } else {
            offset(i + 2)?
        };
        let question = text.get(offset(i)?..middle)?.iter().collect::<String>();
        let answer = text.get(middle..end)?.iter().collect::<String>();
        if question.trim().is_empty() || answer.trim().is_empty() {
            return None;
        }
        pairs.push(json!({"question":question.trim(),"answer":answer.trim()}));
    }
    Some(json!(pairs))
}

fn context(rows: &Value) -> Option<Value> {
    let mut history = vec![];
    let mut operator = vec![];
    for row in rows.as_array()? {
        let current = row["current"].as_bool()?;
        let text = row["text"].as_str();
        if !current && text.is_none() {
            history.push(json!({"omitted":true}));
            continue;
        }
        let text = text?.trim_end();
        if text.trim().is_empty() && current {
            return None;
        }
        let message = if row["structured"] == true {
            json!({"exchange":exchange(text,&row["parts"])?})
        } else {
            json!({"role":row["role"],"text":text})
        };
        if current {
            if row["role"] != "user" || row["root"] != operator.is_empty() {
                return None;
            }
            operator.push(message);
        } else {
            history.push(message);
        }
    }
    (!operator.is_empty()).then(|| json!({"history":history,"operator":operator}))
}

#[derive(serde::Deserialize, serde::Serialize)]
pub(super) struct Reviewed {
    pub(super) version: i32,
    pub(super) expires: Option<i64>,
    pub(super) epoch: Option<String>,
}

impl Reviewed {
    // Sending a message locks this same conversation and increments its version.
    // Take the lock before recording intent, never while asking a model.
    pub(super) async fn lock(
        &self,
        db: &mut PgConnection,
        who: &RunPrincipal,
    ) -> Result<(), Error> {
        sqlx::query_scalar::<_,Uuid>("SELECT c.id FROM mira_conversations c
             JOIN mira_runs r ON r.conversation_id=c.id AND r.owner=c.owner
             WHERE c.id=$1 AND c.owner=$2 AND c.version=$3 AND c.archived_at IS NULL AND c.deleted_at IS NULL
             AND r.id=$4 AND r.state='running' AND NOT r.cancel_requested AND r.lease_token=$5
             AND r.lease_expires_at>clock_timestamp() AND r.approval_revoked_at::text IS NOT DISTINCT FROM $6
             AND ($7::double precision IS NULL OR clock_timestamp()<to_timestamp($7))
             AND NOT EXISTS (SELECT FROM mira_chat_inputs i WHERE i.conversation_id=c.id AND i.state IN ('pending','sending'))
             FOR UPDATE OF c")
            .bind(who.chat()).bind(who.owner()).bind(self.version).bind(who.id()).bind(who.lease())
            .bind(self.epoch.as_deref()).bind(self.expires.map(|n|n as f64))
            .fetch_optional(db).await?.ok_or_else(changed)?;
        Ok(())
    }
}

pub(super) struct Intent {
    pub(super) reviewed: Reviewed,
    original: String,
    provider: String,
    model: String,
    chat: Option<Value>,
}

impl Intent {
    pub(super) async fn load(
        pool: &PgPool,
        who: &RunPrincipal,
        receipt: Uuid,
        tool: &str,
    ) -> Result<Self, Error> {
        let (version, provider, model, original, epoch, rows): (
            i32,
            String,
            String,
            String,
            Option<String>,
            Value,
        ) = sqlx::query_as(include_str!("review_intent.sql"))
            .bind(who.id())
            .bind(who.owner())
            .bind(receipt)
            .bind(tool)
            .bind(who.lease())
            .fetch_optional(pool)
            .await?
            .ok_or_else(changed)?;
        Ok(Self {
            reviewed: Reviewed {
                version,
                expires: None,
                epoch,
            },
            original,
            provider,
            model,
            chat: context(&rows),
        })
    }

    pub(super) async fn permits(
        &self,
        evidence: &Value,
        terminal: Option<&Value>,
    ) -> bool {
        let Some(chat) = &self.chat else { return false };
        if terminal.is_some_and(Value::is_null) {
            return false;
        }
        let request = json!({"chat":chat, "action":evidence, "terminalContext":terminal})
            .to_string();
        request.len() <= 48000
            && tokio::time::timeout(
                Duration::from_secs(45),
                executor::review_action(&self.provider, &self.model, &request),
            )
            .await
            .unwrap_or(false)
    }

    pub(super) fn matches(&self, input: &Value) -> Result<(), Error> {
        if turns::fingerprint(input)? != self.original {
            return Err(changed());
        }
        Ok(())
    }

    pub(super) async fn present(
        &mut self,
        pool: &PgPool,
        who: &RunPrincipal,
        receipt: Uuid,
        tool: &str,
        evidence: &mut Value,
        message: &str,
    ) -> Result<(String, i64), Error> {
        let reviewed = &mut self.reviewed;
        let version = reviewed.version;
        evidence["permissionEpoch"] = json!(reviewed.epoch);
        evidence["conversationVersion"] = json!(version);
        evidence["receipt"] = json!(receipt);
        evidence["tool"] = json!(tool);
        evidence["oneUse"] = json!(true);
        // The decision hash includes a fresh receipt and expiry. Keep the
        // underlying request identity across retries with a new call ID.
        evidence["requestHash"] = json!(self.original);
        let mut tx = pool.begin().await?;
        proposals::reserve(&mut tx, who).await?;
        reviewed.lock(&mut tx, who).await?;
        let expires: i64 = sqlx::query_scalar(
            "SELECT floor(extract(epoch FROM clock_timestamp()))::bigint+120",
        )
        .fetch_one(&mut *tx)
        .await?;
        reviewed.expires = Some(expires);
        evidence["expires"] = json!(expires);
        evidence.sort_all_objects();
        let hash = turns::fingerprint(evidence)?;
        proposals::publish(tx, who, receipt, tool, evidence, message).await?;
        Ok((hash, expires))
    }

    pub(super) async fn confirm(
        mut self,
        pool: &PgPool,
        who: &RunPrincipal,
        receipt: Uuid,
        tool: &str,
        mut evidence: Value,
        message: &str,
    ) -> Result<Reviewed, Error> {
        let (hash, expires) = self
            .present(pool, who, receipt, tool, &mut evidence, message)
            .await?;
        let Self {
            reviewed, original, ..
        } = self;
        let version = reviewed.version;
        // Only this waiting call can consume the decision. A new message
        // invalidates both a pending request and an unconsumed approval.
        loop {
            super::runtime::tools::Order::wait_for_operator(Duration::from_millis(750))
                .await;
            let row: Option<(String,bool)>=sqlx::query_as("SELECT t.state,
                c.version=$5 AND c.archived_at IS NULL AND c.deleted_at IS NULL
                AND r.state='running' AND NOT r.cancel_requested AND r.lease_token IS NOT DISTINCT FROM $3
                AND coalesce(r.lease_expires_at>clock_timestamp(),false)
                AND r.approval_revoked_at::text IS NOT DISTINCT FROM $4 AND clock_timestamp()<to_timestamp($6)
                FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id JOIN mira_conversations c ON c.id=r.conversation_id
                WHERE t.id=$1 AND t.input_hash=$2 AND t.state IN ('awaiting_approval','approved')")
                .bind(receipt).bind(&hash).bind(who.lease()).bind(reviewed.epoch.as_deref()).bind(version).bind(expires as f64)
                .fetch_optional(pool).await?;
            let allow = match row {
                Some((state, true)) if state == "awaiting_approval" => continue,
                Some((state, true)) => state == "approved",
                Some((_, false)) => false,
                None => {
                    return Err(Error::precondition(
                        "The action was not approved. Nothing was sent. Do not retry.",
                    ));
                }
            };
            let saved=sqlx::query("UPDATE mira_tool_receipts SET state=CASE WHEN $5 THEN 'running' ELSE 'failed' END,
                finished_at=CASE WHEN $5 THEN NULL ELSE clock_timestamp() END,proposal=NULL,input_hash=$3,message=NULL
                WHERE id=$1 AND input_hash=$2 AND proposal=$4 AND command_record IS NULL
                  AND (state='approved' OR (NOT $5 AND state='awaiting_approval'))")
                .bind(receipt).bind(&hash).bind(&original).bind(&evidence).bind(allow).execute(pool).await?;
            if !allow || saved.rows_affected() != 1 {
                return Err(Error::conflict(
                    "The request expired or changed. Nothing was sent.",
                ));
            }
            return Ok(reviewed);
        }
    }
}

// Keep ordinary reads, local edits, reversible in-app work and already
// authorized refreshes prompt-free. A change outside that scope is assessed
// against the task. Dedicated approval/consent endpoints are never substituted
// for by an ALLOW, and an automation never acquires direct-chat authority.
pub(super) fn external(op: &str) -> bool {
    if op == super::operator::REQUEST {
        return true;
    }
    if super::record_delete::action(op).is_some() {
        return true;
    }
    if super::dashboard::operation(op) {
        return !super::dashboard::read(op)
            && !matches!(op, "ops_updates_check" | "ops_updates_prepare");
    }
    matches!(
        op,
        "mira_mail_send"
            | "mira_mail_reply"
            | "mira_github_create_pr"
            | "calendar.delete"
            | "mira_checkout_network"
    )
}

pub(super) async fn before(
    pool: &PgPool,
    who: &RunPrincipal,
    op: &str,
    input: &Value,
) -> Result<Option<Reviewed>, Error> {
    // A call can start in a channel or a task. Neither those conversations
    // nor a delegated specialist may turn speech into a trusted request.
    if !external(op)
        || (!who.direct_chat() && !who.from_call)
        || (op == "ops_jobs_run"
            && matches!(
                input["action"].as_str(),
                Some("infrastructure.metrics" | "monitoring.alerts" | "backups.status")
            ))
    {
        return Ok(None);
    }
    let receipt = super::active_receipt()?;
    let tool = op.replace('.', "_");
    let intent = Intent::load(pool, who, receipt, &tool).await?;
    // Bind the review to the real request from the executor, never a rewritten
    // plan or free-form description supplied by a previous tool.
    intent.matches(input)?;
    let mut evidence = json!({"tool":tool, "arguments":input});
    if let Some(delete) = super::record_delete::action(op) {
        let (title, impact) = delete
            .target(&mut *pool.acquire().await?, who, input)
            .await?;
        evidence["target"] = json!(title);
        evidence["impact"] = json!(impact);
    }
    // Transcribed speech can request work, but it is not a confirmation to
    // send, publish or operate a service. Keep the usual one-use chat control.
    if !who.from_call && intent.permits(&evidence, None).await {
        return Ok(Some(intent.reviewed));
    }
    intent
        .confirm(
            pool,
            who,
            receipt,
            &tool,
            evidence,
            "Check the destination and arguments before allowing this action.",
        )
        .await
        .map(Some)
}
