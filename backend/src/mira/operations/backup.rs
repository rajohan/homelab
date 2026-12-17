//! Chat can ask for one exact catalog operation. Only the browser queues it.
use super::*;
use crate::{
    access::Machine,
    mira::{proposals, turns},
    ops::{BackupPlan, BackupPreview, BackupSelection},
};
use sqlx::{Postgres, Transaction};

pub(in crate::mira) const BACKUP: &str = "mira_backup_propose";

pub(in crate::mira) fn permitted(machine: &Machine) -> bool {
    machine.has_grant("backups:propose") && machine.has_grant("backups:read")
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Reviewed {
    plan: BackupPlan,
    origin: (Uuid, Uuid, String),
    permission_epoch: Option<String>,
}

fn decode(value: &Value, hash: &str) -> Result<Reviewed, Error> {
    let reviewed: Reviewed = serde_json::from_value(value.clone())?;
    if serde_json::to_value(&reviewed)? != *value
        || turns::fingerprint(&reviewed)? != hash
    {
        return Err(Error::conflict(
            "The PBS selection differs from the reviewed request.",
        ));
    }
    Ok(reviewed)
}

pub(in crate::mira) fn review(
    value: &Value,
    hash: &str,
) -> Result<proposals::Review, Error> {
    let plan = decode(value, hash)?.plan;
    Ok(proposals::Review::QueueBackup {
        created_at: plan.at().to_owned(),
        basis: plan.creates(),
        removes_protection: plan.removes_protection(),
        group: plan.group,
        datastore: plan.datastore,
        action: plan.action,
        impact: plan.impact,
    })
}

pub(super) async fn propose(
    pool: &PgPool,
    who: &RunPrincipal,
    receipt: Uuid,
    input: Value,
    bound: Option<String>,
) -> Result<Value, Error> {
    let selection: BackupSelection = serde_json::from_value(input)?;
    let preview: BackupPreview = serde_json::from_value(
        crate::mira::dashboard::call(pool, who, "ops_backups_preview", json!(selection))
            .await?,
    )?;
    if preview.plan.selection != selection {
        return Err(unavailable());
    }
    let fresh = who.refresh_for(pool, BACKUP).await?;
    let reviewed = Reviewed {
        plan: preview.plan,
        origin: fresh.backup_origin().ok_or_else(unavailable)?,
        permission_epoch: bound,
    };
    super::offer(
        pool,
        who,
        receipt,
        BACKUP,
        &reviewed,
        &preview.captured_at,
        "Waiting for the operator to confirm this PBS operation.",
    )
    .await
}

pub(in crate::mira) async fn queue(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    request: Uuid,
    run_id: Uuid,
    payload: &Value,
    hash: &str,
) -> Result<Uuid, Error> {
    let reviewed = decode(payload, hash)?;
    let (account, credential, subject) = reviewed.origin;
    if !crate::mira::authority::still_authorized(tx, run_id).await?
        || !crate::access::current(&mut **tx, account, credential)
            .await?
            .is_some_and(|m| m.subject == subject && permitted(&m))
    {
        return Err(Error::forbidden(
            "The dashboard no longer permits this backup proposal.",
        ));
    }
    crate::ops::queue_reviewed_backup(tx, owner, request, &reviewed.plan).await
}
