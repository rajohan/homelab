use super::*;
pub(super) use homelab_workspace::commit_id;
use serde::Serialize;
use std::collections::HashSet;

pub(super) const CHECK_PREFIX: &str = "/opt/homelab/check ";
pub(in crate::mira) use homelab_workspace::check::Request as Check;
fn name(s: &str) -> bool {
    (1..=160).contains(&s.len())
        && !s.starts_with('.')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}
#[derive(Serialize, Deserialize, JsonSchema, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    pub id: Uuid,
    pub name: String,
    pub sha256: String,
}
#[derive(Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Content {
    pub title: String,
    pub command: String,
    pub inputs: Vec<Input>,
    pub outputs: Vec<String>,
}

impl Content {
    pub(super) fn from_check(
        label: &str,
        profile: Check,
        inputs: Vec<Input>,
    ) -> Result<Self, Error> {
        profile.validate().map_err(Error::bad)?;
        Ok(Self {
            title: format!("{label} Homelab {}", &profile.commit()[..12]),
            command: format!("{CHECK_PREFIX}{}", profile.arguments()),
            inputs,
            outputs: profile.outputs().iter().map(|s| s.to_string()).collect(),
        })
    }
    pub(super) fn normalize(&mut self) -> Result<(), Error> {
        self.title = bounded(&self.title, 1, 160)?.to_owned();
        if self.command.trim().is_empty()
            || self.command.contains('\0')
            || self.command.len() > 16384
        {
            return Err(Error::bad("Use a nonempty command of up to 16 KiB."));
        }
        let mut names = HashSet::new();
        let mut ids = HashSet::new();
        if self.inputs.len() > 4
            || self.inputs.iter().any(|i| {
                !name(&i.name)
                    || !proposals::valid_hash(&i.sha256)
                    || !names.insert(i.name.as_str())
                    || !ids.insert(i.id)
            })
        {
            return Err(Error::bad("Invalid or duplicate code input."));
        }
        if self.outputs.len() > 4
            || self.outputs.iter().collect::<HashSet<_>>().len() != self.outputs.len()
            || !self.outputs.iter().all(|s| name(s))
        {
            return Err(Error::bad("Invalid or duplicate code output."));
        }
        Ok(())
    }
    /// Parse a complete fixed profile; matching a command prefix alone never authorizes Main.
    pub(super) fn fixed(&self, id: Uuid) -> Result<Check, Error> {
        let invalid =
            || Error::bad("The fixed Homelab check or its selected files changed.");
        let args = self
            .command
            .strip_prefix(CHECK_PREFIX)
            .ok_or_else(invalid)?;
        let request = Check::from_record(args).map_err(Error::bad)?;
        let inputs = match (request.input(), self.inputs.as_slice()) {
            (None, []) => true,
            (Some((name, hash)), [file]) => file.name == name && file.sha256 == hash,
            _ => false,
        };
        if request.id() != id || self.outputs != request.outputs() || !inputs {
            return Err(invalid());
        }
        Ok(request)
    }
}

// Cancelling a running job must leave its cleanup lease intact.
// The operator also supplies the version that was shown for review.
macro_rules! cancel_job {
    ($condition:literal) => {
        concat!(
            "UPDATE mira_code_jobs SET cancel_requested=true,outcome='cancelled',
            state=CASE WHEN cleanup='not_needed' THEN 'cancelled' ELSE state END,
            phase=CASE WHEN cleanup='not_needed' THEN 'closed' ELSE phase END,
            version=version+1,updated_at=now()
            WHERE owner=$1 AND id=$2 AND NOT cancel_requested
            AND cleanup IN ('not_needed','pending')
            AND state IN ('draft','queued','running','needs_attention')",
            $condition
        )
    };
}
pub(super) use cancel_job;

/// Recheck the human approval or its originating chat before an executor uses it.
#[cfg(unix)]
pub(super) async fn origin_allowed(
    db: &mut sqlx::PgConnection,
    owner: &str,
    id: Uuid,
) -> Result<bool, Error> {
    let valid=sqlx::query_scalar::<_,bool>(concat!("SELECT EXISTS(SELECT FROM mira_code_jobs d WHERE d.id=$1 AND d.owner=$2 AND NOT d.cancel_requested AND
      ", approval_origin!(), ")"))
      .bind(id).bind(owner).fetch_one(db).await?;
    Ok(valid)
}
/// Hold the same capacity lock as deploy and maintenance until the admission commits.
#[cfg(unix)]
pub(super) async fn capacity(db: &mut sqlx::PgConnection) -> Result<bool, Error> {
    if !sqlx::query_scalar::<_, bool>("SELECT pg_try_advisory_xact_lock(1869440354,1)")
        .fetch_one(&mut *db)
        .await?
    {
        return Ok(false);
    }
    Ok(!sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT FROM release_deployments WHERE finished_at IS NULL UNION ALL SELECT FROM operation_snapshots WHERE key='maintenance.proxmox.active' UNION ALL SELECT FROM mira_code_jobs WHERE cleanup='pending')").fetch_one(db).await?)
}

#[cfg(unix)]
pub(super) async fn record_command(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    id: Uuid,
    record: Value,
) -> Result<(), Error> {
    sqlx::query("UPDATE mira_tool_receipts t SET command_record=$3 FROM mira_code_jobs j JOIN mira_runs r ON r.owner=j.owner AND r.conversation_id=j.conversation_id JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner AND c.deleted_at IS NULL WHERE j.id=$1 AND j.owner=$2 AND t.run_id=r.id AND r.manual AND r.automation_id IS NULL AND t.id=j.source_receipt_id AND t.tool IN ('mira_code_check','mira_code_edit','mira_code_read_sources')").bind(id).bind(owner).bind(record).execute(&mut **tx).await?;
    Ok(())
}
