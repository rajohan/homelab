use super::*;
use crate::mira::{executor, proposals, turns};
use sqlx::PgConnection;

fn changed() -> Error {
    Error::conflict(
        "The conversation changed. No command was sent. Read the latest operator message first.",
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

pub(super) struct Reviewed {
    version: i32,
    pub(super) expires: Option<i64>,
}

impl Reviewed {
    // Sending a message locks this same conversation and increments its version.
    // Take the lock before recording command intent, never while asking a model.
    pub(super) async fn lock(
        &self,
        db: &mut PgConnection,
        who: &RunPrincipal,
    ) -> Result<(), Error> {
        sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_conversations
             WHERE id=$1 AND owner=$2 AND version=$3 AND archived_at IS NULL AND deleted_at IS NULL FOR UPDATE")
            .bind(who.chat()).bind(who.owner()).bind(self.version)
            .fetch_optional(db).await?.ok_or_else(changed)?;
        Ok(())
    }
}

impl HostCall<'_> {
    pub(super) async fn review_command(&self, command: &str) -> Result<Reviewed, Error> {
        let (version, provider, model, original, rows): (
            i32,
            String,
            String,
            String,
            Value,
        ) = sqlx::query_as(include_str!("ssh_intent.sql"))
            .bind(self.who.id())
            .bind(self.who.owner())
            .bind(self.receipt)
            .bind(self.op)
            .bind(self.who.lease())
            .fetch_optional(self.pool)
            .await?
            .ok_or_else(changed)?;
        let mut reviewed = Reviewed {
            version,
            expires: None,
        };
        let t = self.target;
        // The private conversation is used only for isolated review. Never put
        // its text in an approval, command log or durable tool receipt.
        let mut evidence = json!({"target":t.id,"host":t.host,"port":t.port,"user":t.user,"command":command,"binding":turns::fingerprint(t)?,"permissionEpoch":self.bound,"receipt":self.receipt,"conversationVersion":version});
        let automatic = match self.op {
            SSH => diagnostics::eligible(command),
            TERMINAL => {
                evidence["tool"] = json!(TERMINAL);
                terminal::reviewable(command)
            }
            GH => {
                evidence["githubVersion"] = json!(self.github_version);
                evidence["tool"] = json!(GH);
                let invocation: GithubCommand = serde_json::from_str(command)?;
                invocation.reviewable()
            }
            _ => false,
        };
        if automatic && let Some(chat) = context(&rows) {
            let request = json!({"chat":chat,"action":evidence}).to_string();
            if request.len() <= 48000
                && tokio::time::timeout(
                    Duration::from_secs(45),
                    executor::review_ssh(&provider, &model, &request),
                )
                .await
                .unwrap_or(false)
            {
                return Ok(reviewed);
            }
        }
        self.check().await?;
        let mut tx = self.pool.begin().await?;
        proposals::reserve(&mut tx, self.who).await?;
        reviewed.lock(&mut tx, self.who).await?;
        let expires: i64 = sqlx::query_scalar(
            "SELECT floor(extract(epoch FROM clock_timestamp()))::bigint+120",
        )
        .fetch_one(&mut *tx)
        .await?;
        reviewed.expires = Some(expires);
        evidence["expires"] = json!(expires);
        evidence.sort_all_objects();
        let hash = turns::fingerprint(&evidence)?;
        proposals::publish(
            tx,
            self.who,
            self.receipt,
            self.op,
            &evidence,
            "Review the exact host and command before allowing execution.",
        )
        .await?;
        // Only this waiting call can consume the decision. A new message
        // invalidates both a pending request and an unconsumed approval.
        loop {
            tokio::time::sleep(Duration::from_millis(750)).await;
            let row: Option<(String,bool)>=sqlx::query_as("SELECT t.state,
                c.version=$5 AND c.archived_at IS NULL AND c.deleted_at IS NULL
                AND r.state='running' AND NOT r.cancel_requested AND r.lease_token IS NOT DISTINCT FROM $3
                AND coalesce(r.lease_expires_at>clock_timestamp(),false)
                AND r.approval_revoked_at::text IS NOT DISTINCT FROM $4 AND clock_timestamp()<to_timestamp($6)
                FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id JOIN mira_conversations c ON c.id=r.conversation_id
                WHERE t.id=$1 AND t.input_hash=$2 AND t.state IN ('awaiting_approval','approved')")
                .bind(self.receipt).bind(&hash).bind(self.who.lease()).bind(self.bound.as_deref()).bind(version).bind(expires as f64)
                .fetch_optional(self.pool).await?;
            let allow = match row {
                Some((state, true)) if state == "awaiting_approval" => continue,
                Some((state, true)) => state == "approved",
                Some((_, false)) => false,
                None => {
                    return Err(Error::precondition(
                        "The command was not approved. No command was sent. Do not retry.",
                    ));
                }
            };
            let saved=sqlx::query("UPDATE mira_tool_receipts SET state=CASE WHEN $5 THEN 'running' ELSE 'failed' END,
                finished_at=CASE WHEN $5 THEN NULL ELSE clock_timestamp() END,proposal=NULL,input_hash=$3,message=NULL
                WHERE id=$1 AND input_hash=$2 AND proposal=$4 AND command_record IS NULL
                  AND (state='approved' OR (NOT $5 AND state='awaiting_approval'))")
                .bind(self.receipt).bind(&hash).bind(&original).bind(&evidence).bind(allow).execute(self.pool).await?;
            if !allow || saved.rows_affected() != 1 {
                return Err(Error::conflict(
                    "The command request expired or changed. No command was sent.",
                ));
            }
            return Ok(reviewed);
        }
    }
}
