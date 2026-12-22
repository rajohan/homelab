use super::{Profile, device, owner};
use crate::Error;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, types::Json};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Transfer {
    connection_id: Uuid,
    grant: Uuid,
    profile: Option<Profile>,
    issue: Option<Issue>,
    restore: Option<Restore>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Issue {
    Missing,
    Unreadable,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Restore {
    Start,
    Restored,
    Partial,
    Missing,
    Failed,
}

/// Only an outbound request with the current device credential, connection and
/// activation may transfer a profile. A probe never returns any profile data.
pub(in crate::companion) async fn receive(
    pool: &PgPool,
    token: &str,
    input: Value,
) -> Result<Value, Error> {
    let request: Transfer = serde_json::from_value(input)?;
    let mut tx = pool.begin().await?;
    let (id, account) =
        device::require(&mut tx, token, Some(request.connection_id)).await?;
    if owner().as_deref() != Some(&account) {
        return Err(device::refused());
    }
    super::connected(&mut tx, &account, id).await?;
    let next = Uuid::new_v4();
    if let Some(restore) = request.restore {
        if request.profile.is_some() || request.issue.is_some() {
            return Err(device::refused());
        }
        let digest = device::digest(&request.grant.to_string());
        let result = match restore {
            Restore::Start => {
                let Json(profile):Json<Profile>=sqlx::query_scalar(
                    "UPDATE mira_editor_sync SET restore_state='running',restore_until=clock_timestamp()+interval '10 minutes',revision=$4
                     WHERE restore_target=$1 AND owner=$2 AND restore_digest=$3 AND restore_state='pending'
                       AND restore_until>clock_timestamp() AND computer_id IS NULL AND profile IS NOT NULL RETURNING profile")
                    .bind(id).bind(&account).bind(digest).bind(next).fetch_optional(&mut *tx).await?.ok_or_else(device::refused)?;
                profile.validate().map_err(|_| device::refused())?;
                json!({"profile":profile})
            }
            result => {
                let state = match result {
                    Restore::Restored => "restored",
                    Restore::Partial => "partial",
                    Restore::Missing => "missing",
                    _ => "failed",
                };
                let done=sqlx::query("UPDATE mira_editor_sync SET restore_state=$4,restore_digest=NULL,restore_until=NULL,revision=$5
                    WHERE restore_target=$1 AND owner=$2 AND restore_digest=$3 AND restore_state='running' AND restore_until>clock_timestamp()")
                    .bind(id).bind(&account).bind(digest).bind(state).bind(next).execute(&mut *tx).await?;
                if done.rows_affected() != 1 {
                    return Err(device::refused());
                }
                json!({"active":true})
            }
        };
        crate::event_as(
            &mut tx,
            &account,
            &format!("computer:{id}"),
            "computer.editor_restore",
            &id.to_string(),
        )
        .await?;
        tx.commit().await?;
        return Ok(result);
    }
    let enabled=sqlx::query("SELECT 1 FROM mira_editor_sync WHERE computer_id=$1 AND owner=$2 AND activation=$3 FOR UPDATE")
        .bind(id).bind(&account).bind(request.grant).fetch_optional(&mut *tx).await?.is_some();
    if !enabled {
        return Ok(json!({"active":false}));
    }
    let changed = match (request.profile, request.issue) {
        (Some(profile), None) => {
            profile.validate().map_err(|_| device::refused())?;
            // Reconnecting confirms freshness but does not enqueue an identical import.
            sqlx::query("UPDATE mira_editor_sync SET connection_id=$2,issue=NULL,profile=$3,revision=$4,captured_at=now(),
                report=CASE WHEN profile=$3 THEN report END,failed=(failed AND profile=$3) IS TRUE,
                next_attempt_at=CASE WHEN profile=$3 THEN COALESCE(next_attempt_at,now()) ELSE now() END
                WHERE computer_id=$1 AND (connection_id IS DISTINCT FROM $2 OR issue IS NOT NULL OR profile IS DISTINCT FROM $3)")
                .bind(id).bind(request.connection_id).bind(Json(profile)).bind(next).execute(&mut *tx).await?.rows_affected()
        }
        (None, Some(issue)) => {
            let issue = match issue {
                Issue::Missing => "missing",
                Issue::Unreadable => "unreadable",
            };
            sqlx::query(
                "UPDATE mira_editor_sync SET connection_id=NULL,issue=$2,revision=$3
                WHERE computer_id=$1 AND issue IS DISTINCT FROM $2",
            )
            .bind(id)
            .bind(issue)
            .bind(next)
            .execute(&mut *tx)
            .await?
            .rows_affected()
        }
        (None, None) => 0,
        _ => return Err(device::refused()),
    };
    if changed > 0 {
        crate::event_as(
            &mut tx,
            &account,
            &format!("computer:{id}"),
            "computer.editor_report",
            &id.to_string(),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(json!({"active":true}))
}
