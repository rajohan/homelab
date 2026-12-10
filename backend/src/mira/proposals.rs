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
    #[schemars(regex(pattern = "^[a-f0-9]{64}$"))]
    recipe_revision: Option<String>,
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

#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Review {
    Apply,
    QueueRestart,
    ResumeInspection {
        #[serde(skip_serializing_if = "Option::is_none")]
        recipe_name: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        recipe_revision: Option<String>,
    },
    Unavailable {
        reason: String,
    },
}

pub(super) fn review(
    tool: &str,
    payload: &Value,
    hash: &str,
    registered: Option<&operations::RegisteredEntry>,
) -> Option<Review> {
    let decision = match tool {
        "mira_request_user_input" => return None,
        operations::PROPOSE if operations::valid_restart(payload, hash) => Review::QueueRestart,
        "mira_homelab_command" if operations::can_resume(payload, hash) || registered.is_some() => {
            Review::ResumeInspection {
                recipe_name: registered.map(|recipe| recipe.name.clone()),
                recipe_revision: registered.map(|recipe| recipe.revision.clone()),
            }
        }
        _ if product_operation(tool).is_some() => Review::Apply,
        _ => Review::Unavailable {
            reason: "This saved request has no matching executable operation. Choose a current dashboard operation.".into(),
        },
    };
    Some(decision)
}

#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Channel {
    Job,
    Controller,
}

#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::mira) struct MaintenanceReceipt {
    job_id: Uuid,
    channel: Channel,
}

#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(
    tag = "state",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum DecisionResult {
    Approved,
    Rejected,
    ApprovedInspection { request_id: Uuid },
    Queued(MaintenanceReceipt),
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
    let (chat, hash, active): (Uuid, String, bool) = sqlx::query_as(
        "SELECT c.id,t.input_hash,c.deleted_at IS NULL AND c.archived_at IS NULL FROM mira_tool_receipts t
         JOIN mira_runs r ON r.id=t.run_id JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
         WHERE t.id=$1 AND r.owner=$2 FOR UPDATE OF c",
    )
    .bind(decision.id)
    .bind(owner)
    .fetch_optional(&mut *tx)
    .await?
        .ok_or_else(|| Error::missing("Proposed change not found."))?;
    let changed =
        || Error::conflict("The proposed change differs from the reviewed content.");
    if hash != decision.input_hash {
        return Err(changed());
    }
    let receipt = sqlx::query("SELECT t.tool,t.proposal,t.state,t.created_at>clock_timestamp()-interval '24 hours' AS fresh,
        (r.manual AND r.automation_id IS NULL AND r.state IN ('running','completed') AND NOT r.cancel_requested AND
        r.approval_revoked_at::text IS NOT DISTINCT FROM t.proposal->>'permissionEpoch' AND NOT EXISTS(SELECT FROM mira_tasks task
        WHERE task.id=r.task_id AND task.owner=r.owner AND (task.deleted_at IS NOT NULL OR task.work_stopped_at>=r.created_at))) AS allowed
        FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id WHERE t.id=$1 AND t.input_hash=$2 FOR UPDATE OF r,t")
        .bind(decision.id)
        .bind(&hash)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(changed)?;
    let prior: String = receipt.try_get("state")?;
    let tool: String = receipt.try_get("tool")?;
    let payload: Option<Value> = receipt.try_get("proposal")?;
    if prior == state {
        let previous = match (decision.approve, tool.as_str()) {
            (false, _) => DecisionResult::Rejected,
            (true, operations::PROPOSE) => {
                serde_json::from_value(payload.ok_or_else(changed)?)?
            }
            (true, "mira_homelab_command") => {
                let continued: bool = sqlx::query_scalar("SELECT EXISTS(SELECT FROM mira_chat_inputs WHERE owner=$1 AND conversation_id=$2 AND request_key=$3
                    UNION ALL SELECT FROM mira_runs WHERE owner=$1 AND conversation_id=$2 AND request_key=$3)")
                    .bind(owner)
                    .bind(chat)
                    .bind(format!("{owner}:{}", decision.id))
                    .fetch_one(&mut *tx)
                    .await?;
                if continued {
                    DecisionResult::ApprovedInspection {
                        request_id: decision.id,
                    }
                } else {
                    DecisionResult::Approved
                }
            }
            _ => DecisionResult::Approved,
        };
        return Ok(json!(previous));
    }
    if !active {
        return Err(Error::missing("Conversation not found."));
    }
    if prior != "awaiting_approval" || !receipt.try_get::<bool, _>("fresh")? {
        return Err(Error::conflict(
            "This proposal is no longer awaiting approval. Request a fresh proposal if needed.",
        ));
    }
    let payload = payload.ok_or_else(changed)?;
    let mut retained = None;
    let (result, message) = if !decision.approve {
        (
            DecisionResult::Rejected,
            "The operator rejected this change.".to_owned(),
        )
    } else {
        if matches!(tool.as_str(), operations::PROPOSE | "mira_homelab_command")
            && !receipt.try_get::<bool, _>("allowed")?
        {
            return Err(Error::conflict(
                "The original run or task no longer permits this operation.",
            ));
        }
        let entries = if tool == "mira_homelab_command"
            && !operations::can_resume(&payload, &hash)
        {
            operations::registered_catalog(&mut *tx, owner).await?
        } else {
            Vec::new()
        };
        let registered = operations::reviewed_registration(&payload, &hash, &entries);
        if decision.recipe_revision.as_deref() != registered.map(|r| r.revision.as_str())
        {
            return Err(Error::conflict(
                "The registered inspection has changed. Review its current recipe again.",
            ));
        }
        match review(&tool, &payload, &hash, registered) {
            Some(Review::QueueRestart) => {
                let (job_id, controller) = operations::queue_restart(
                    &mut tx,
                    owner,
                    decision.id,
                    &payload,
                    &hash,
                )
                .await?;
                let result = DecisionResult::Queued(MaintenanceReceipt {
                    job_id,
                    channel: if controller {
                        Channel::Controller
                    } else {
                        Channel::Job
                    },
                });
                retained = Some(json!(result));
                (
                    result,
                    format!(
                        "The operator queued this service restart. Maintenance receipt {job_id}."
                    ),
                )
            }
            Some(Review::ResumeInspection { .. }) => {
                let request_id = decision.id;
                let message = format!(
                    "I approved the saved host inspection {request_id}. Continue using mira_homelab_resume with that request ID."
                );
                steering::send_response(&mut tx, owner, chat, request_id, message, None)
                    .await?;
                let mut reviewed = payload;
                if let Some(r) = registered {
                    reviewed["reviewedRegistration"] = json!(r);
                }
                retained = Some(reviewed);
                (
                    DecisionResult::ApprovedInspection { request_id },
                    "The operator approved this inspection and queued its chat continuation.".into(),
                )
            }
            Some(Review::Apply) => {
                let op = product_operation(&tool).ok_or_else(changed)?;
                product::apply(&mut tx, owner, op, payload).await?;
                (
                    DecisionResult::Approved,
                    "The operator approved and applied this exact change.".into(),
                )
            }
            Some(Review::Unavailable { reason }) => {
                return Err(Error::precondition(&reason));
            }
            None => {
                return Err(Error::bad("Answer this question using its answer form."));
            }
        }
    };
    sqlx::query("UPDATE mira_tool_receipts SET state=$2,proposal=$3,message=$4,finished_at=clock_timestamp() WHERE id=$1")
        .bind(decision.id)
        .bind(state)
        .bind(retained)
        .bind(message)
        .execute(&mut *tx)
        .await?;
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
    Ok(json!(result))
}

fn product_operation(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "mira_task_create" => "tasks.create",
        "mira_task_update" => "tasks.update",
        "mira_task_progress" => "tasks.addProgress",
        "mira_calendar_create" => "calendar.create",
        "mira_calendar_update" => "calendar.update",
        "mira_calendar_delete" => "calendar.delete",
        "mira_memory_create" => "mira_memory_create",
        _ => return None,
    })
}
