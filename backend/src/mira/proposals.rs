use super::integration_records::mail::inbox::organize;
use super::operations::backup;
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
    call: Option<voice::Check>,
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
    QueueRestart,
    RunSsh,
    RunAction,
    QueueBackup {
        action: String,
        group: String,
        datastore: String,
        created_at: String,
        basis: bool,
        removes_protection: bool,
        impact: String,
    },
    OrganizeMail {
        action: String,
    },
    Unavailable {
        reason: String,
    },
}

fn exact(payload: &Value, hash: &str) -> bool {
    let mut sorted = payload.clone();
    sorted.sort_all_objects();
    turns::fingerprint(&sorted).is_ok_and(|h| h == hash)
}

pub(super) fn review(tool: &str, payload: &Value, hash: &str) -> Option<Review> {
    let decision = match tool {
        "mira_request_user_input" => return None,
        operations::SSH | operations::GH | operations::TERMINAL
            if exact(payload, hash) =>
        {
            Review::RunSsh
        }
        _ if payload["oneUse"] == true
            && payload["tool"] == tool
            && payload["arguments"].is_object()
            && crate::mcp::operation(tool).is_some_and(super::review::external)
            && exact(payload, hash) =>
        {
            Review::RunAction
        }
        operations::PROPOSE if operations::valid_restart(payload, hash) => {
            Review::QueueRestart
        }
        backup::BACKUP => {
            backup::review(payload, hash).unwrap_or_else(|_| Review::Unavailable {
                reason: "This backup operation needs a fresh review.".into(),
            })
        }
        organize::PROPOSE => organize::review(payload, hash).map_or_else(
            |_| Review::Unavailable {
                reason: "This mail change needs a fresh review.".into(),
            },
            |action| Review::OrganizeMail { action },
        ),
        "mira_homelab_command" => Review::Unavailable {
            reason:
                "Saved inspections can no longer run. Request a new inspection in Chat."
                    .into(),
        },
        _ => Review::Unavailable {
            reason: "This request is no longer available. Ask for a new one in Chat."
                .into(),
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
    Queued(MaintenanceReceipt),
}

#[derive(serde::Serialize, JsonSchema)]
#[serde(
    tag = "state",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(in crate::mira) enum Awaiting {
    AwaitingApproval { request_id: Uuid },
}

// A request must be published with a live run, the checked permission epoch,
// and a fingerprint of the exact server-constructed review.
pub(in crate::mira) async fn reserve(
    tx: &mut Tx<'_>,
    who: &authority::RunPrincipal,
) -> Result<(), Error> {
    lock_owner(tx, who.owner()).await?;
    let count = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id
      WHERE r.owner=$1 AND r.conversation_id=$2 AND t.state='awaiting_approval' AND t.created_at>now()-interval '24 hours'")
        .bind(who.owner())
        .bind(who.chat())
        .fetch_one(&mut **tx)
        .await?;
    if count >= 20 {
        return Err(Error::precondition(
            "Review an existing request before proposing another.",
        ));
    }
    Ok(())
}

pub(in crate::mira) async fn publish(
    mut tx: Tx<'_>,
    who: &authority::RunPrincipal,
    receipt: Uuid,
    tool: &str,
    reviewed: &impl serde::Serialize,
    message: &str,
) -> Result<Value, Error> {
    let value = serde_json::to_value(reviewed)?;
    let saved = sqlx::query("UPDATE mira_tool_receipts t SET state='awaiting_approval',proposal=$6,input_hash=$7,
        message=$10,finished_at=clock_timestamp()
        WHERE t.id=$1 AND t.run_id=$2 AND t.tool=$4 AND t.state='running' AND EXISTS(SELECT FROM mira_runs r
        WHERE r.id=t.run_id AND r.owner=$8 AND r.conversation_id=$9 AND r.manual AND r.automation_id IS NULL AND r.state='running'
        AND r.lease_token=$3 AND r.lease_expires_at>clock_timestamp() AND NOT r.cancel_requested
        AND r.approval_revoked_at::text IS NOT DISTINCT FROM $5 AND NOT EXISTS(SELECT FROM mira_tasks task WHERE task.id=r.task_id
        AND task.owner=r.owner AND (task.deleted_at IS NOT NULL OR task.work_stopped_at>=r.created_at)) FOR UPDATE)")
        .bind(receipt)
        .bind(who.id())
        .bind(who.lease())
        .bind(tool)
        .bind(value["permissionEpoch"].as_str())
        .bind(&value)
        .bind(turns::fingerprint(reviewed)?)
        .bind(who.owner())
        .bind(who.chat())
        .bind(message)
        .execute(&mut *tx)
        .await?;
    if saved.rows_affected() != 1 {
        return Err(Error::conflict(
            "The proposal lost its active run or permission.",
        ));
    }
    crate::events::append(
        &mut tx,
        who.owner(),
        "conversation.proposal_requested",
        &who.chat().to_string(),
    )
    .await?;
    crate::events::append(
        &mut tx,
        who.owner(),
        "attention.approval",
        &who.chat().to_string(),
    )
    .await?;
    tx.commit().await?;
    Ok(json!(Awaiting::AwaitingApproval {
        request_id: receipt
    }))
}

/// Keep proposal publication, resolution and deletion in the same owner order.
pub(crate) async fn lock_owner(tx: &mut Tx<'_>, owner: &str) -> Result<(), Error> {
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

pub(super) async fn expire(pool: &PgPool) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    let expired = sqlx::query_as::<_, (String, Uuid, String)>(
        "WITH expired AS (
            UPDATE mira_tool_receipts SET proposal=NULL,state='expired',
                message='The proposed change expired without approval.',finished_at=now()
            WHERE state='awaiting_approval' AND created_at<=now()-interval '24 hours'
            RETURNING tool,run_id
         )
         SELECT r.owner,r.id,e.tool FROM expired e JOIN mira_runs r ON r.id=e.run_id
         WHERE e.tool IN ($1,$2,$3) AND r.task_id IS NOT NULL",
    )
    .bind(operations::PROPOSE)
    .bind(organize::PROPOSE)
    .bind(backup::BACKUP)
    .fetch_all(&mut *tx)
    .await?;
    for (owner, run, tool) in expired {
        follow::task_progress(
            &mut tx, &owner, run, "system:review",
            if tool == organize::PROPOSE {
                "The mail change expired without approval."
            } else if tool==backup::BACKUP {
             "The PBS request expired without approval. No operation was queued."
            } else {
                "The service restart request expired without approval. No restart was queued."
            },
        ).await?;
    }
    tx.commit().await?;
    Ok(())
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
    let receipt = sqlx::query("SELECT t.run_id,t.tool,t.proposal,t.state,t.created_at>clock_timestamp()-interval '24 hours' AS fresh,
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
            (true, operations::PROPOSE | backup::BACKUP) => {
                // A retry must return the original decision even while its job
                // is being tracked or after the worker has verified the result.
                let mut saved = payload.ok_or_else(changed)?;
                let fields = saved.as_object_mut().ok_or_else(changed)?;
                fields.remove("follow");
                fields.remove("jobStatus");
                serde_json::from_value(saved)?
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
    if let Some(call) = &decision.call {
        call.require_card(&mut tx, owner, decision.id, &hash)
            .await?;
    }
    let mut retained = None;
    let mut dispatch = None;
    let (result, message) = if !decision.approve {
        if payload["oneUse"] == true
            && let Some(hash) = payload["requestHash"].as_str()
        {
            // Drop the command and arguments. A retry alone cannot turn
            // an operator rejection into an automatic approval.
            retained = Some(json!({"declinedInput":hash}));
        }
        (
            DecisionResult::Rejected,
            "The operator rejected this change.".to_owned(),
        )
    } else {
        if (payload["oneUse"] == true
            || matches!(
                tool.as_str(),
                operations::PROPOSE
                    | organize::PROPOSE
                    | backup::BACKUP
                    | operations::SSH
                    | operations::TERMINAL
                    | operations::GH
            ))
            && !receipt.try_get::<bool, _>("allowed")?
        {
            return Err(Error::conflict(
                "The original run or task no longer permits this operation.",
            ));
        }
        match review(&tool, &payload, &hash) {
            Some(Review::QueueRestart | Review::QueueBackup { .. }) => {
                let (job_id, controller) = if tool == backup::BACKUP {
                    (
                        backup::queue(
                            &mut tx,
                            owner,
                            decision.id,
                            receipt.try_get("run_id")?,
                            &payload,
                            &hash,
                        )
                        .await?,
                        false,
                    )
                } else {
                    operations::queue_restart(
                        &mut tx,
                        owner,
                        decision.id,
                        receipt.try_get("run_id")?,
                        &payload,
                        &hash,
                    )
                    .await?
                };
                let result = DecisionResult::Queued(MaintenanceReceipt {
                    job_id,
                    channel: if controller {
                        Channel::Controller
                    } else {
                        Channel::Job
                    },
                });
                let mut queued = json!(result);
                queued["follow"] = json!({"ids":[job_id],"controller":controller});
                retained = Some(queued);
                let operation = if tool == backup::BACKUP {
                    "PBS operation"
                } else {
                    "service restart"
                };
                (
                    result,
                    format!(
                        "The operator queued this {operation}. Worker receipt {job_id}."
                    ),
                )
            }
            Some(Review::RunSsh | Review::RunAction) => {
                let live:bool=sqlx::query_scalar("SELECT r.state='running' AND r.lease_expires_at>clock_timestamp()
                    AND clock_timestamp()<to_timestamp($2) AND c.version::bigint=$3
                    FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id WHERE r.id=$1")
                    .bind(receipt.try_get::<Uuid,_>("run_id")?).bind(payload["expires"].as_f64().ok_or_else(changed)?)
                    .bind(payload["conversationVersion"].as_i64().ok_or_else(changed)?).fetch_one(&mut *tx).await?;
                if !live {
                    return Err(Error::conflict("This request expired."));
                }
                if tool == operator::REQUEST {
                    dispatch = Some(
                        operator::Dispatch::claim(
                            &mut tx,
                            owner,
                            decision.id,
                            receipt.try_get("run_id")?,
                            &payload,
                        )
                        .await?,
                    );
                } else {
                    retained = Some(payload);
                }
                (
                    DecisionResult::Approved,
                    "Approved once for this action.".to_owned(),
                )
            }
            Some(Review::OrganizeMail { .. }) => {
                // Bound provider time while this exact decision is serialized with
                // cancellation, revocation and competing decisions.
                tokio::time::timeout(
                    std::time::Duration::from_secs(8),
                    organize::approve(&mut tx,owner,&payload,&hash),
                ).await.map_err(|_| Error::conflict("The mail change timed out. Check the message in Mail before trying again."))??;
                (
                    DecisionResult::Approved,
                    "The operator approved the mail change and the message was verified."
                        .to_owned(),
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
    let message = if decision.call.is_some() {
        format!("{message} Decision received by voice.")
    } else {
        message
    };
    sqlx::query("UPDATE mira_tool_receipts SET state=$2,proposal=$3,message=$4,finished_at=clock_timestamp() WHERE id=$1")
        .bind(decision.id)
        .bind(state)
        .bind(retained)
        .bind(message)
        .execute(&mut *tx)
        .await?;
    if tool == organize::PROPOSE {
        follow::task_progress(
            &mut tx,
            owner,
            receipt.try_get("run_id")?,
            "system:review",
            if decision.approve {
                "The requested mail change was approved and verified."
            } else {
                "The operator declined the mail change."
            },
        )
        .await?;
    }
    if !decision.approve && matches!(tool.as_str(), operations::PROPOSE | backup::BACKUP)
    {
        follow::task_progress(
            &mut tx,
            owner,
            receipt.try_get("run_id")?,
            "system:review",
            if tool == backup::BACKUP {
                "The operator declined the PBS operation. No job was queued."
            } else {
                "The operator declined the service restart. No restart was queued."
            },
        )
        .await?;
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
    if let Some(request) = dispatch {
        request.execute(pool, owner).await?;
    }
    Ok(json!(result))
}
