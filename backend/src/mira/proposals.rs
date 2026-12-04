use super::*;
use sqlx::{Postgres, Row, Transaction};

type Tx<'a> = Transaction<'a, Postgres>;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Decision {
    id: Uuid,
    #[schemars(regex(pattern = "^[a-f0-9]{64}$"))]
    input_hash: String,
    approve: bool,
}

pub(super) const OPS: &[Operation] = &[Operation::operator::<Decision>(
    "mira_proposals_decide",
    "Approve or decline the exact change shown in the conversation.",
)];

pub(super) fn valid_hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(super) async fn lock_owner(tx: &mut Tx<'_>, owner: &str) -> Result<(), Error> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('mira:proposals:'||$1,0))",
    )
    .bind(owner)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn lock_request(
    tx: &mut Tx<'_>,
    owner: &str,
    id: Uuid,
) -> Result<(), Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("mira:request:{owner}:{id}"))
        .execute(&mut **tx)
        .await?;
    lock_owner(tx, owner).await
}

pub(super) async fn decide(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let decision: Decision = serde_json::from_value(input)?;
    if !valid_hash(&decision.input_hash) {
        return Err(Error::bad("Invalid proposal fingerprint."));
    }
    let mut tx = pool.begin().await?;
    lock_request(&mut tx, owner, decision.id).await?;
    let state = if decision.approve {
        "approved"
    } else {
        "rejected"
    };
    let result = json!({"state":state});
    let (chat,hash,prior): (Uuid,String,String) = sqlx::query_as(
        "SELECT r.conversation_id,t.input_hash,t.state FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id
         WHERE t.id=$1 AND r.owner=$2",
    ).bind(decision.id).bind(owner).fetch_optional(&mut *tx).await?
        .ok_or_else(|| Error::missing("Proposed change not found."))?;
    let changed =
        || Error::conflict("The proposed change differs from the reviewed content.");
    if hash != decision.input_hash {
        return Err(changed());
    }
    if prior == state {
        return Ok(result);
    }
    sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_conversations WHERE id=$1 AND owner=$2 AND deleted_at IS NULL AND archived_at IS NULL FOR UPDATE")
        .bind(chat).bind(owner).fetch_optional(&mut *tx).await?
        .ok_or_else(|| Error::missing("Conversation not found."))?;
    let receipt = sqlx::query("SELECT tool,input_hash,proposal,state,created_at>clock_timestamp()-interval '24 hours' AS fresh
        FROM mira_tool_receipts WHERE id=$1 FOR UPDATE").bind(decision.id).fetch_one(&mut *tx).await?;
    if receipt.try_get::<String, _>("input_hash")? != hash {
        return Err(changed());
    }
    let prior: String = receipt.try_get("state")?;
    if prior == state {
        return Ok(result);
    }
    if prior != "awaiting_approval" || !receipt.try_get::<bool, _>("fresh")? {
        return Err(Error::conflict(
            "This proposal is no longer awaiting approval. Request a fresh proposal if needed.",
        ));
    }
    let tool: String = receipt.try_get("tool")?;
    let payload: Value = receipt
        .try_get::<Option<Value>, _>("proposal")?
        .ok_or_else(changed)?;
    let host_command = tool == "mira_homelab_command";
    let message = match (host_command, decision.approve) {
        (true, true) => "The operator approved this exact host command.",
        (true, false) => "The operator rejected this host command.",
        (false, true) => "The operator approved and applied this exact change.",
        (false, false) => "The operator rejected this change.",
    };
    if host_command {
        check_host(&mut tx, owner, &decision, &payload).await?;
    } else if decision.approve {
        apply(&mut tx, owner, &tool, payload).await?;
    }
    sqlx::query("UPDATE mira_tool_receipts SET state=$2,proposal=CASE WHEN $3 THEN proposal END,message=$4,finished_at=clock_timestamp() WHERE id=$1")
        .bind(decision.id).bind(state).bind(host_command).bind(message).execute(&mut *tx).await?;
    if host_command {
        let id = decision.id;
        let text = if decision.approve {
            format!(
                "I approved host command request {id}. Continue with mira_homelab_resume using this request ID. This approval covers only the saved command."
            )
        } else {
            format!(
                "I rejected host command request {id}. Do not execute or recreate it."
            )
        };
        steering::send_response(&mut tx, owner, chat, id, text).await?;
    }
    crate::event(
        &mut tx,
        owner,
        &format!("proposal.{state}"),
        &decision.id.to_string(),
    )
    .await?;
    crate::events::append(
        &mut tx,
        owner,
        "conversation.proposal_decided",
        &chat.to_string(),
    )
    .await?;
    tx.commit().await?;
    Ok(result)
}

async fn apply(
    tx: &mut Tx<'_>,
    owner: &str,
    tool: &str,
    payload: Value,
) -> Result<(), Error> {
    let op = match tool {
        "mira_task_create" => "tasks.create",
        "mira_task_update" => "tasks.update",
        "mira_task_progress" => "tasks.addProgress",
        "mira_calendar_create" => "calendar.create",
        "mira_calendar_update" => "calendar.update",
        "mira_calendar_delete" => "calendar.delete",
        "mira_memory_create" => "mira_memory_create",
        _ => return Err(Error::forbidden("This action cannot be approved here.")),
    };
    product::apply(tx, owner, op, payload).await?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HostCommand {
    target: String,
    command: String,
    reason: String,
    #[serde(default = "host_timeout")]
    timeout_seconds: u32,
    binding: String,
    permission_epoch: Option<String>,
}

fn host_timeout() -> u32 {
    120
}

async fn check_host(
    tx: &mut Tx<'_>,
    owner: &str,
    decision: &Decision,
    payload: &Value,
) -> Result<(), Error> {
    if decision.approve
        && !(crate::has_grant("updates:apply") && crate::has_grant("jobs:run"))
    {
        return Err(Error::forbidden(
            "Host command approval requires a verified operator with maintenance access.",
        ));
    }
    let cmd: HostCommand = serde_json::from_value(payload.clone())?;
    let target = cmd.target.as_bytes();
    if !valid_hash(&cmd.binding)
        || target.len() > 64
        || !target.first().is_some_and(u8::is_ascii_lowercase)
        || !target
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
        || cmd.command.is_empty()
        || cmd.command.contains('\0')
        || cmd.command.encode_utf16().count() > 16_384
        || cmd.reason.is_empty()
        || cmd.reason.encode_utf16().count() > 1_000
        || !(1..=86_400).contains(&cmd.timeout_seconds)
        || cmd
            .permission_epoch
            .as_ref()
            .is_some_and(|s| s.encode_utf16().count() > 64)
    {
        return Err(Error::bad("Invalid host command proposal."));
    }
    let current = sqlx::query_scalar::<_,Uuid>("SELECT r.id FROM mira_runs r JOIN mira_tool_receipts t ON t.run_id=r.id
        WHERE t.id=$1 AND r.owner=$2 AND (r.state='completed' OR (r.state='running' AND r.lease_expires_at>clock_timestamp()))
        AND NOT r.cancel_requested AND r.approval_revoked_at::text IS NOT DISTINCT FROM t.proposal->>'permissionEpoch'
        AND r.manual AND r.automation_id IS NULL AND NOT EXISTS (SELECT FROM mira_tasks task WHERE task.id=r.task_id AND task.owner=r.owner
            AND (task.deleted_at IS NOT NULL OR task.work_stopped_at>=r.created_at)) FOR UPDATE OF r")
        .bind(decision.id).bind(owner).fetch_optional(&mut **tx).await?;
    if current.is_none() {
        return Err(Error::conflict(
            "This command was stopped or its authorization expired. Request a fresh proposal.",
        ));
    }
    Ok(())
}
