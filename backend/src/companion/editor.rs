//! The owner selects one Windows source. Only the paired receiver handles profile
//! contents. The settings UI receives names, versions and status, never the values.
use super::device;
use crate::Error;
use chrono::{DateTime, Utc};
use homelab_versions::{
    editor::{MAX_EXTENSIONS, Profile, extension_id},
    editor_sync::{Decisions, Outcome, Report},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Row, types::Json};
use uuid::Uuid;

mod transfer;
pub(super) use transfer::receive;

pub(crate) fn owner() -> Option<String> {
    std::env::var("HOMELAB_MIRA_DASHBOARD_OWNER")
        .ok()
        .filter(|v| !v.trim().is_empty())
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, tag = "action", rename_all = "camelCase")]
pub(super) enum Change {
    Enable {
        computer: Uuid,
        revision: Option<Uuid>,
    },
    Disable {
        revision: Uuid,
    },
    Restore {
        computer: Uuid,
        revision: Uuid,
    },
    Extension {
        revision: Uuid,
        extension: String,
        allow: bool,
    },
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Status {
    revision: Option<Uuid>,
    computer: Option<Uuid>,
    state: State,
    captured_at: Option<DateTime<Utc>>,
    applied_at: Option<DateTime<Utc>>,
    settings: Vec<String>,
    extensions: Vec<Extension>,
    pending_removals: Vec<String>,
    restore_target: Option<Uuid>,
    restore_state: Option<Restore>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
enum Restore {
    Pending,
    Running,
    Restored,
    Partial,
    Missing,
    Failed,
    Expired,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
enum State {
    Off,
    Offline,
    Missing,
    Unreadable,
    Waiting,
    Queued,
    Failed,
    Synced,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Extension {
    id: String,
    version: String,
    allowed: Option<bool>,
    state: Option<ExtensionState>,
}
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
enum ExtensionState {
    Waiting,
    Unavailable,
    Restricted,
    Failed,
    Managed,
    Installed,
}

impl From<&Outcome> for ExtensionState {
    fn from(value: &Outcome) -> Self {
        match value {
            Outcome::Waiting => Self::Waiting,
            Outcome::Unavailable => Self::Unavailable,
            Outcome::Restricted => Self::Restricted,
            Outcome::Failed => Self::Failed,
            Outcome::Managed => Self::Managed,
            Outcome::Installed => Self::Installed,
        }
    }
}

pub(super) async fn status(pool: &PgPool, account: &str) -> Result<Value, Error> {
    if owner().as_deref() != Some(account) {
        return Ok(Value::Null);
    }
    let mut status = Status {
        revision: None,
        computer: None,
        state: State::Off,
        captured_at: None,
        applied_at: None,
        settings: vec![],
        extensions: vec![],
        pending_removals: vec![],
        restore_target: None,
        restore_state: None,
    };
    let row=sqlx::query("SELECT e.*, (c.connection_expires_at>now() AND c.state='paired' AND c.expires_at>now()) IS TRUE AS online,
            (e.connection_id=c.connection_id) IS TRUE AS current_connection,
            (e.restore_until>now()) IS TRUE AS restoring,
            EXISTS (SELECT FROM job_runs j WHERE j.action=$2 AND j.state='running'
                AND j.payload->>'revision'=e.revision::text) AS applying
        FROM mira_editor_sync e LEFT JOIN mira_computers c ON c.id=e.computer_id AND c.owner=e.owner WHERE e.owner=$1")
        .bind(account).bind(crate::ops::editor::JOB).fetch_optional(pool).await?;
    if let Some(row) = row {
        status.revision = Some(row.try_get("revision")?);
        status.computer = row.try_get("computer_id")?;
        status.captured_at = row.try_get("captured_at")?;
        status.applied_at = row.try_get("applied_at")?;
        status.restore_target = row.try_get("restore_target")?;
        status.restore_state = match row.try_get::<Option<&str>, _>("restore_state")? {
            Some("pending" | "running") if !row.try_get::<bool, _>("restoring")? => {
                Some(Restore::Expired)
            }
            Some("pending") => Some(Restore::Pending),
            Some("running") => Some(Restore::Running),
            Some("restored") => Some(Restore::Restored),
            Some("partial") => Some(Restore::Partial),
            Some("missing") => Some(Restore::Missing),
            Some("failed") => Some(Restore::Failed),
            _ => None,
        };
        let report = row.try_get::<Option<Json<Report>>, _>("report")?;
        status.state = match row.try_get::<Option<&str>, _>("issue")? {
            _ if status.computer.is_none() => State::Off,
            _ if !row.try_get::<bool, _>("online")? => State::Offline,
            Some("missing") => State::Missing,
            Some("unreadable") => State::Unreadable,
            _ if !row.try_get::<bool, _>("current_connection")? => State::Waiting,
            _ if row.try_get::<bool, _>("applying")? => State::Queued,
            _ if row.try_get::<bool, _>("failed")? => State::Failed,
            _ if report.is_none() => State::Queued,
            _ => State::Synced,
        };
        if let Some(Json(profile)) = row.try_get::<Option<Json<Profile>>, _>("profile")? {
            let Json(decisions): Json<Decisions> = row.try_get("decisions")?;
            if let Some(report) = &report {
                status.pending_removals = report
                    .extensions
                    .keys()
                    .filter(|id| !profile.extensions.contains_key(*id))
                    .cloned()
                    .collect();
            }
            status.settings = profile.settings.into_keys().collect();
            status.extensions = profile
                .extensions
                .into_iter()
                .map(|(id, version)| Extension {
                    allowed: decisions.get(&id).copied(),
                    state: report
                        .as_ref()
                        .and_then(|r| r.extensions.get(&id))
                        .map(Into::into),
                    id,
                    version,
                })
                .collect();
        }
    }
    Ok(serde_json::to_value(status)?)
}

fn stale() -> Error {
    Error::conflict("Editor sync changed. Refresh Computers and try again.")
}

async fn connected(
    db: &mut PgConnection,
    account: &str,
    computer: Uuid,
) -> Result<(), Error> {
    sqlx::query("SELECT id FROM mira_computers WHERE id=$1 AND owner=$2 AND state='paired' AND platform='win32'
        AND companion_version=$3 AND connection_expires_at>clock_timestamp() AND expires_at>clock_timestamp() FOR UPDATE")
        .bind(computer).bind(account).bind(env!("CARGO_PKG_VERSION")).fetch_optional(db).await?
        .ok_or_else(||Error::precondition("Connect the current Homelab for Windows app first."))?;
    Ok(())
}

pub(super) async fn change(
    pool: &PgPool,
    account: &str,
    change: Change,
) -> Result<Value, Error> {
    if owner().as_deref() != Some(account) {
        return Err(Error::forbidden(
            "Editor sync is limited to the code-server owner.",
        ));
    }
    let mut tx = pool.begin().await?;
    device::lock_owner(&mut tx, account).await?;
    let row=sqlx::query("SELECT revision,computer_id,profile,decisions,(restore_until>now() AND restore_target IS NOT NULL) IS TRUE AS restoring
        FROM mira_editor_sync WHERE owner=$1 FOR UPDATE")
        .bind(account).fetch_optional(&mut *tx).await?;
    let revision = row
        .as_ref()
        .map(|r| r.try_get::<Uuid, _>("revision"))
        .transpose()?;
    let source = row
        .as_ref()
        .map(|r| r.try_get::<Option<Uuid>, _>("computer_id"))
        .transpose()?
        .flatten();
    let restoring = row
        .as_ref()
        .map(|r| r.try_get::<bool, _>("restoring"))
        .transpose()?
        .unwrap_or(false);
    let new = Uuid::new_v4();
    let mut grant = None;
    let target = match change {
        Change::Enable {
            computer,
            revision: expected,
        } => {
            if expected != revision || source.is_some() || restoring {
                return Err(stale());
            }
            connected(&mut tx, account, computer).await?;
            let nonce = Uuid::new_v4();
            let result=sqlx::query("INSERT INTO mira_editor_sync(owner,computer_id,activation,revision) VALUES($1,$2,$3,$4)
                ON CONFLICT(singleton) DO UPDATE SET computer_id=$2,activation=$3,revision=$4,connection_id=NULL,issue=NULL,
                report=NULL,failed=false,next_attempt_at=NULL,restore_target=NULL,restore_state=NULL,restore_digest=NULL,restore_until=NULL
                WHERE mira_editor_sync.owner=$1")
                .bind(account).bind(computer).bind(nonce).bind(new).execute(&mut *tx).await?;
            if result.rows_affected() != 1 {
                return Err(stale());
            }
            grant = Some(nonce);
            computer.to_string()
        }
        Change::Disable { revision: expected } => {
            let Some(computer) = source.filter(|_| Some(expected) == revision) else {
                return Err(stale());
            };
            disconnect(&mut tx, computer).await?;
            computer.to_string()
        }
        Change::Restore {
            computer,
            revision: expected,
        } => {
            if Some(expected) != revision || source.is_some() || restoring {
                return Err(stale());
            }
            connected(&mut tx, account, computer).await?;
            let nonce = Uuid::new_v4();
            let saved=sqlx::query("UPDATE mira_editor_sync SET restore_target=$1,restore_digest=$2,restore_state='pending',
                restore_until=clock_timestamp()+interval '2 minutes',revision=$3 WHERE owner=$4 AND profile IS NOT NULL")
                .bind(computer).bind(device::digest(&nonce.to_string())).bind(new).bind(account).execute(&mut *tx).await?;
            if saved.rows_affected() != 1 {
                return Err(stale());
            }
            grant = Some(nonce);
            computer.to_string()
        }
        Change::Extension {
            revision: expected,
            extension,
            allow,
        } => {
            if Some(expected) != revision || source.is_none() || !extension_id(&extension)
            {
                return Err(stale());
            }
            let row = row.ok_or_else(stale)?;
            let profile = row
                .try_get::<Option<Json<Profile>>, _>("profile")?
                .ok_or_else(stale)?;
            let Json(mut decisions): Json<Decisions> = row.try_get("decisions")?;
            if !profile.extensions.contains_key(&extension) {
                return Err(stale());
            }
            decisions.insert(extension.clone(), allow);
            if decisions.len() > MAX_EXTENSIONS * 2 {
                return Err(Error::precondition("Too many saved extension decisions."));
            }
            sqlx::query("UPDATE mira_editor_sync SET decisions=$1,revision=$2,failed=false,report=NULL,next_attempt_at=now() WHERE owner=$3")
                .bind(Json(decisions)).bind(new).bind(account).execute(&mut *tx).await?;
            format!("{}:{extension}", if allow { "approved" } else { "ignored" })
        }
    };
    crate::event(&mut tx, account, "computer.editor_sync", &target).await?;
    tx.commit().await?;
    Ok(json!(grant))
}

/// Revocation ends the feed, never the last good snapshot or a local installation.
pub(super) async fn disconnect(db: &mut PgConnection, id: Uuid) -> Result<(), Error> {
    sqlx::query("UPDATE mira_editor_sync SET computer_id=NULL,connection_id=NULL,issue=NULL,next_attempt_at=NULL,
        restore_target=NULL,restore_state=NULL,restore_until=NULL,restore_digest=NULL,revision=$2 WHERE computer_id=$1 OR restore_target=$1")
        .bind(id).bind(Uuid::new_v4()).execute(db).await?;
    Ok(())
}
