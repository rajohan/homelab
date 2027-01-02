//! Follow a confirmed queue submission using the same receipt as the originating
//! agent. Settling it never starts a model, replays a write or closes the task.
use super::authority::RunPrincipal;
use crate::Error;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

pub(super) fn submitted(
    run: &RunPrincipal,
    operation: &str,
    value: &Value,
) -> Option<Value> {
    let ids = jobs(operation, value)?;
    let (account, credential) = run.job_reader()?;
    Some(
        json!({"follow":{"account":account,"credential":credential,"ids":ids,"controller":false}}),
    )
}

pub(super) fn jobs(operation: &str, value: &Value) -> Option<Vec<Uuid>> {
    let ids: Vec<Uuid> = match operation {
        "ops_updates_batchRequest" => {
            serde_json::from_value(value["ids"].clone()).ok()?
        }
        "ops_applications_request"
        | "ops_jobs_run"
        | "ops_updates_prepare"
        | "ops_updates_request"
        | "ops_updates_check" => vec![value["id"].as_str()?.parse().ok()?],
        _ => return None,
    };
    if ids.is_empty() || ids.len() > 100 {
        return None;
    }
    Some(ids)
}

/// Submission and execution have independent lifecycles. Only the latter
/// may claim verification. The tool state remains the original submission.
#[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum JobStatus {
    Waiting,
    Verified,
    Review,
    Stopped,
    Unavailable,
}

fn outcome(rows: &[Value], expired: bool) -> (JobStatus, &'static str) {
    if rows.is_empty() || rows.iter().any(|r| r["state"].is_null()) {
        return (
            JobStatus::Review,
            "Missing receipt. Review the original job before retrying.",
        );
    }
    if rows.iter().any(|r| {
        matches!(
            r["state"].as_str(),
            Some("failed" | "timed_out" | "cancelled" | "refused" | "unverified")
        )
    }) {
        return (
            JobStatus::Stopped,
            "Work stopped or could not be verified. Review the job and any partial results.",
        );
    }
    if rows.iter().any(|r| r["batch"] == "attention") {
        return (
            JobStatus::Review,
            "A follow-up restart needs attention. Review Restarts before closing this task.",
        );
    }
    // The dedicated backup worker only succeeds after a fresh PBS catalog
    // confirms the exact selected operation. This never proves restorability.
    if let [result] = rows
        && result["action"] == "backups.control"
        && result["state"] == "succeeded"
    {
        return (
            JobStatus::Verified,
            "The worker confirmed the requested backup operation in PBS. This was not a restore test.",
        );
    }
    let mut health = true;
    for row in rows {
        if row["state"] == "verified" {
            continue;
        }
        if row["state"] != "succeeded"
            || !(row["batch"].is_null() || row["batch"] == "complete")
        {
            return (
                JobStatus::Review,
                if expired {
                    "Verification timed out. Inspect the outstanding work before retrying."
                } else {
                    "Unexpected job state. Review the result manually."
                },
            );
        }
        // A valid partial result is still useful in Jobs, but cannot verify the submission.
        let action = row["action"].as_str().unwrap_or_default();
        let (operation, count) = if action.starts_with("updates.batch.") {
            ("update", row["items"].as_u64().unwrap_or_default())
        } else if action.starts_with("updates.install.") {
            ("update", 1)
        } else if action.starts_with("maintenance.restart.")
            || action.starts_with("maintenance.reported.")
        {
            ("service-restart", 1)
        } else {
            health = false;
            continue;
        };
        let Some(proof) = row["proof"].as_array().filter(|a| {
            count > 0
                && a.len() as u64 == count
                && crate::ops::public_results(&row["proof"])
        }) else {
            health = false;
            continue;
        };
        for item in proof {
            if item["rebootRequired"] != false
                || item["warnings"].as_array().is_some_and(|a| !a.is_empty())
            {
                return (
                    JobStatus::Review,
                    "Work finished with outstanding checks. Review the recorded warnings and restart status.",
                );
            }
            health &= item["operation"] == operation
                && item["health"] == "passed"
                && (operation != "update" || item["installed"].is_string());
        }
    }
    if health {
        (
            JobStatus::Verified,
            "The worker verified the change and service health. Check the task criteria separately.",
        )
    } else {
        (
            JobStatus::Review,
            "Execution completed. The receipt alone does not verify the requested outcome.",
        )
    }
}

pub(super) async fn settle(pool: &PgPool) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    let ready = sqlx::query(include_str!("follow.sql"))
        .fetch_all(&mut *tx)
        .await?;
    for row in ready {
        let id: Uuid = row.try_get("id")?;
        let owner: String = row.try_get("owner")?;
        let task: Option<Uuid> = row.try_get("task_id")?;
        let follow: Value = row.try_get("follow")?;
        let account: Option<Uuid> = serde_json::from_value(follow["account"].clone())?;
        let allowed = if let Some(account) = account {
            let credential = serde_json::from_value(follow["credential"].clone())?;
            super::dashboard::profile::current(&mut tx, &owner, account, credential)
                .await?
                .is_some_and(|m| m.allows("ops_jobs_detail"))
        } else {
            // Only an explicitly operator-approved operation has no automation account.
            row.try_get::<bool, _>("approved")?
        };
        let (status, message) = if allowed {
            let results: Vec<Value> = serde_json::from_value(row.try_get("results")?)?;
            let (status, summary) = outcome(&results, row.try_get("expired")?);
            let ids: Vec<Uuid> = serde_json::from_value(follow["ids"].clone())?;
            let first = ids.first().ok_or_else(|| Error::bad("Missing job ID."))?;
            let message = if ids.len() == 1 {
                format!("{summary} Receipt {first}.")
            } else {
                format!("{summary} {} jobs, starting with {first}.", ids.len())
            };
            (status, message)
        } else {
            (
                JobStatus::Unavailable,
                "Result unavailable. Access to this job was withdrawn.".to_owned(),
            )
        };
        // Keep only the job link for Worker activity. Never expose the credential ID.
        let link = account
            .filter(|_| allowed)
            .map(|id| json!({"jobs":{"account":id,"ids":follow["ids"]}}));
        sqlx::query(
            "UPDATE mira_tool_receipts
            SET proposal=COALESCE($3, proposal-'follow') || jsonb_build_object('jobStatus',$4::jsonb),message=$2
            WHERE id=$1",
        )
        .bind(id)
        .bind(&message)
        .bind(link)
        .bind(json!(status))
        .execute(&mut *tx)
        .await?;
        if task.is_some() {
            let run: Uuid = row.try_get("run_id")?;
            task_progress(
                &mut tx,
                &owner,
                run,
                &format!("system:jobs:{run}"),
                &message,
            )
            .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

/// Append an outcome only while the same task is still linked to this run.
/// The scheduler follows job results, never a declined or expired proposal.
pub(super) async fn task_progress(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    owner: &str,
    run: Uuid,
    actor: &str,
    message: &str,
) -> Result<(), Error> {
    let progress = Uuid::now_v7();
    let task = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO mira_progress(id,task_id,actor,content)
         SELECT $1,t.id,$2,$3 FROM mira_runs r
         JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
         JOIN mira_tasks t ON t.id=r.task_id AND t.owner=r.owner AND t.conversation_id=c.id
         WHERE r.id=$4 AND r.owner=$5 AND NOT r.cancel_requested AND r.approval_revoked_at IS NULL
           AND c.deleted_at IS NULL AND c.archived_at IS NULL
           AND t.deleted_at IS NULL AND t.status<>'done' AND t.assignee='mira'
           AND (t.work_stopped_at IS NULL OR t.work_stopped_at<r.created_at)
         FOR SHARE OF t RETURNING task_id",
    )
    .bind(progress)
    .bind(actor)
    .bind(message)
    .bind(run)
    .bind(owner)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(task) = task {
        crate::event_with_id(
            tx,
            owner,
            actor,
            "task.progress_added",
            &task.to_string(),
            progress,
        )
        .await?;
    }
    Ok(())
}
