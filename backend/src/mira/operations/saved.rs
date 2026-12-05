//! Saved approvals from the old client may resume only an exact registered or built-in inspection.
use super::*;
use crate::mira::{proposals, turns};

// Field order and the distinction between absent and null belong to the old SHA-256 wire format.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Saved {
    target: String,
    command: String,
    reason: String,
    timeout_seconds: u32,
    binding: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_epoch"
    )]
    permission_epoch: Option<Option<String>>,
}
fn present_epoch<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

#[derive(Serialize)]
struct Binding<'a> {
    owner: &'a str,
    #[serde(flatten)]
    target: &'a Target,
}

pub(super) fn binding(owner: &str, target: &Target) -> Result<String, Error> {
    turns::fingerprint(&Binding { owner, target })
}

impl Saved {
    fn decode(payload: &Value, hash: &str) -> Option<Self> {
        let saved: Self = serde_json::from_value(payload.clone()).ok()?;
        if !name(&saved.target, false)
            || saved.reason.is_empty()
            || saved.reason.encode_utf16().count() > 1000
            || !(1..=86_400).contains(&saved.timeout_seconds)
            || !proposals::valid_hash(&saved.binding)
            || turns::fingerprint(&saved).ok()? != hash
        {
            return None;
        }
        Some(saved)
    }
    fn inspect(&self) -> Option<Inspect> {
        let number = self
            .command
            .strip_prefix("gh pr view ")
            .and_then(|args| args.split_once(' '))
            .and_then(|(n, _)| n.parse::<i32>().ok());
        [
            Inspection::Identity,
            Inspection::Health,
            Inspection::Services,
            Inspection::Disk,
            Inspection::Containers,
            Inspection::GithubIdentity,
            Inspection::GithubPrStatus,
        ]
        .into_iter()
        .map(|inspect| Inspect {
            target: self.target.clone(),
            inspect,
            name: None,
            number: matches!(inspect, Inspection::GithubPrStatus)
                .then_some(number)
                .flatten(),
        })
        .find(|candidate| candidate.command().is_ok_and(|cmd| cmd == self.command))
    }
}
pub(in crate::mira) fn can_resume(payload: &Value, hash: &str) -> bool {
    Saved::decode(payload, hash)
        .and_then(|s| s.inspect())
        .is_some()
}
pub(in crate::mira) fn reviewed_registration<'a>(
    payload: &Value,
    hash: &str,
    entries: &'a [RegisteredEntry],
) -> Option<&'a RegisteredEntry> {
    let s = Saved::decode(payload, hash)?;
    entries
        .iter()
        .find(|entry| entry.matches(&s.target, &s.binding, &s.command))
}

pub(super) async fn resume(
    pool: &PgPool,
    who: &RunPrincipal,
    receipt: Uuid,
    config: Config,
    bound: Option<String>,
    id: Uuid,
) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    proposals::lock_owner(&mut tx, who.owner()).await?;
    let (mut payload, hash) = sqlx::query_as::<_, (Value, String)>("SELECT t.proposal,t.input_hash FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id
        JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
        WHERE t.id=$1 AND r.owner=$2 AND r.conversation_id=$3 AND r.manual AND r.automation_id IS NULL
        AND t.tool='mira_homelab_command' AND t.state='approved' AND t.proposal IS NOT NULL AND t.created_at>clock_timestamp()-interval '24 hours'
        AND r.state IN ('running','completed') AND NOT r.cancel_requested AND c.deleted_at IS NULL AND c.archived_at IS NULL
        AND r.approval_revoked_at::text IS NOT DISTINCT FROM t.proposal->>'permissionEpoch'
        AND NOT EXISTS(SELECT FROM mira_tasks task WHERE task.id=r.task_id AND task.owner=r.owner AND (task.deleted_at IS NOT NULL OR task.work_stopped_at>=r.created_at))
        FOR UPDATE OF c,r,t")
        .bind(id)
        .bind(who.owner())
        .bind(who.chat())
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| Error::conflict("This inspection is unavailable, expired, or already consumed."))?;
    let approved = payload
        .as_object_mut()
        .and_then(|m| m.remove("reviewedRegistration"));
    let saved = Saved::decode(&payload, &hash).ok_or_else(|| {
        Error::conflict("The saved inspection differs from the reviewed request.")
    })?;
    let target = config.target(&saved.target)?;
    if binding(who.owner(), target)? != saved.binding {
        return Err(Error::conflict("The registered host binding has changed."));
    }
    let registration = if let Some(value) = approved {
        let entry: RegisteredEntry = serde_json::from_value(value)?;
        let recipe = entry
            .current(&config)
            .filter(|_| entry.matches(&saved.target, &saved.binding, &saved.command))
            .ok_or_else(|| Error::conflict(
                "The approved diagnostic recipe has changed. Review the current recipe."
            ))?;
        Some(recipe)
    } else {
        None
    };
    let command = match registration {
        Some(recipe) => recipe.command().ok_or_else(invalid)?,
        None => {
            let fixed = saved.inspect().ok_or_else(|| Error::conflict(
                "This old approval has no recipe fingerprint. Ask the operator to request the current diagnostic in a new chat message."
            ))?;
            fixed.command()?
        }
    };
    let claimed = sqlx::query("UPDATE mira_tool_receipts t SET input_hash=$4,message=$5,command_record=$6
        FROM mira_runs r WHERE t.id=$1 AND t.tool=$7 AND t.state='running' AND t.command_record IS NULL AND t.run_id=r.id
        AND r.id=$2 AND r.lease_token=$3 AND r.lease_expires_at>clock_timestamp() AND r.approval_revoked_at::text IS NOT DISTINCT FROM $8
        AND r.state='running' AND NOT r.cancel_requested AND r.owner=$9 AND r.conversation_id=$10 AND r.manual AND r.automation_id IS NULL")
        .bind(receipt)
        .bind(who.id())
        .bind(who.lease())
        .bind(&hash)
        .bind(format!("Executing approved inspection {id}."))
        .bind(crate::mira::activity::record::command(&target.id, &command, "", None))
        .bind(RESUME)
        .bind(bound.as_deref())
        .bind(who.owner())
        .bind(who.chat())
        .execute(&mut *tx)
        .await?;
    if claimed.rows_affected() != 1 {
        return Err(unavailable());
    }
    sqlx::query("UPDATE mira_tool_receipts SET proposal=NULL,message=$2 WHERE id=$1")
        .bind(id)
        .bind(format!(
            "Approval consumed once by inspection receipt {receipt}."
        ))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    HostCall {
        pool,
        who,
        receipt,
        op: RESUME,
        registration,
        approval: Some((
            id,
            saved
                .permission_epoch
                .as_ref()
                .and_then(|value| value.as_deref()),
        )),
        target,
        bound,
    }
    .execute(
        &command,
        Duration::from_secs(u64::from(saved.timeout_seconds)),
    )
    .await
}
