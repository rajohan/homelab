use axum::http::StatusCode;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use subtle::ConstantTimeEq;
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Service,
    Personal,
    MiraProfile,
}

#[derive(Clone)]
pub struct Machine {
    pub subject: String,
    source: Source,
    pub id: Uuid,
    pub credential: Uuid,
    capabilities: Vec<String>,
}

impl Machine {
    /// The internal Dashboard profile has no login or token. It supplies the
    /// same domain permissions, without access to any personal client tools.
    pub(crate) fn profile(
        owner: &str,
        id: Uuid,
        generation: Uuid,
        capabilities: Vec<String>,
    ) -> Self {
        Self {
            subject: owner.to_owned(),
            source: Source::MiraProfile,
            id,
            credential: generation,
            capabilities,
        }
    }

    fn from_row(row: &sqlx::postgres::PgRow) -> Result<Self, sqlx::Error> {
        let owner: Option<Uuid> = row.try_get("owner")?;
        let account = row.try_get("account_id")?;
        let capabilities: sqlx::types::Json<Vec<String>> = row.try_get("capabilities")?;
        Ok(Self {
            subject: owner.unwrap_or(account).to_string(),
            source: if owner.is_some() {
                Source::Personal
            } else {
                Source::Service
            },
            id: account,
            credential: row.try_get("id")?,
            capabilities: capabilities.0,
        })
    }

    /// Only explicit operator choices enable new run-only permissions.
    pub(crate) fn is_mira_profile(&self) -> bool {
        self.source == Source::MiraProfile
    }

    pub fn capabilities(&self) -> &[String] {
        &self.capabilities
    }
    /// A later grant cannot enlarge an in-flight request.
    pub(crate) fn within(mut self, ceiling: &[String]) -> Self {
        self.capabilities.retain(|grant| ceiling.contains(grant));
        self
    }
    pub fn has_grant(&self, grant: &str) -> bool {
        self.capabilities.iter().any(|value| value == grant)
    }

    /// The two versioned lifecycle tools combine reversible edits and deletion.
    /// Compute the choices once for both discovery and invocation.
    pub(crate) fn actions(&self, operation: &str) -> Option<&'static [&'static str]> {
        let delete = match operation {
            "mira_conversations_change" => "mira:conversations:delete",
            "mira_reports_change" => "mira:reports:delete",
            _ => return None,
        };
        let edit = crate::mira::grant(operation).is_some_and(|g| self.has_grant(g));
        Some(match (edit, self.has_grant(delete)) {
            (true, true) => &["archive", "restore", "delete"],
            (true, false) => &["archive", "restore"],
            (false, true) => &["delete"],
            (false, false) => &[],
        })
    }

    pub(crate) fn allows_input(
        &self,
        operation: &str,
        input: &serde_json::Value,
    ) -> bool {
        self.actions(operation).is_none_or(|allowed| {
            input["action"]
                .as_str()
                .is_some_and(|action| allowed.contains(&action))
        })
    }
    /// Check one MCP operation against the grants in this request's live account snapshot.
    pub fn allows(&self, operation: &str) -> bool {
        if crate::ops::human_control(operation) {
            return false;
        }
        if matches!(
            operation,
            "system_status" | "system_weather" | "automation_access"
        ) {
            return true;
        }
        if let Some(grant) = crate::ops::grant(operation) {
            return self.has_grant(grant)
                && (operation != "ops_applications_request"
                    || [
                        "applications:start",
                        "applications:stop",
                        "applications:restart",
                    ]
                    .iter()
                    .any(|g| self.has_grant(g)))
                && (operation != "ops_notifications_restartBatch"
                    || self.has_grant("updates:read"))
                && (operation != "ops_updates_prepare"
                    || self.has_grant("updates:refresh")
                    || self.has_grant("updates:apply"))
                && (!matches!(
                    operation,
                    "ops_updates_check"
                        | "ops_updates_request"
                        | "ops_updates_batchRequest"
                ) || self.has_grant("jobs:run"));
        }
        if self.source != Source::Personal {
            return false;
        }
        if let Some(actions) = self.actions(operation) {
            return !actions.is_empty();
        }
        if let Some(grant) = crate::mira::grant(operation) {
            return self.has_grant(grant);
        }
        let grant = match operation {
            "tasks.list" | "tasks.read" | "tasks.references" | "tasks.progress" => {
                "tasks:read"
            }
            "tasks.delete" => "tasks:delete",
            "tasks.create" | "tasks.update" | "tasks.addProgress" => "tasks:write",
            "calendar.get" | "calendar.list" => "calendar:read",
            "calendar.create" | "calendar.update" => "calendar:write",
            "calendar.delete" => "calendar:delete",
            _ => return false,
        };
        self.has_grant(grant)
    }
}

/// Verify the same opaque token, account status, live grants and budget as Automation access.
pub async fn authenticate(
    pool: &PgPool,
    authorization: &str,
) -> Result<Machine, StatusCode> {
    let invalid = StatusCode::UNAUTHORIZED;
    let token = authorization.strip_prefix("Bearer ").ok_or(invalid)?;
    let (prefix, secret) = token
        .strip_prefix("hlb_")
        .and_then(|token| token.split_once('.'))
        .ok_or(invalid)?;
    if prefix.len() != 36
        || Uuid::parse_str(prefix).is_err()
        || secret.len() != 43
        || !secret
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == b'_' || ch == b'-')
    {
        return Err(invalid);
    }
    let unavailable = |_| StatusCode::SERVICE_UNAVAILABLE;
    let mut tx = pool.begin().await.map_err(unavailable)?;
    let row = sqlx::query("SELECT c.id, c.account_id, decode(c.digest, 'hex') AS digest, a.capabilities, o.owner
        FROM automation_credentials c JOIN automation_accounts a ON a.id=c.account_id
        LEFT JOIN automation_personal_owners o ON o.account_id=a.id
        WHERE c.prefix=$1 AND c.revoked_at IS NULL AND (c.expires_at IS NULL OR c.expires_at>now())
        AND a.disabled_at IS NULL").bind(prefix).fetch_optional(&mut *tx).await.map_err(unavailable)?;
    let expected = row
        .as_ref()
        .map(|row| row.try_get::<&[u8], _>("digest"))
        .transpose()
        .map_err(unavailable)?
        .unwrap_or(&[0; 32]);
    let presented = Sha256::digest(token.as_bytes());
    if !bool::from(presented.as_slice().ct_eq(expected)) {
        return Err(invalid);
    }
    let machine = Machine::from_row(&row.ok_or(invalid)?).map_err(unavailable)?;
    charge(&mut tx, machine.id).await?;
    sqlx::query(
        "UPDATE automation_credentials SET last_used_at=now()
        WHERE id=$1 AND (last_used_at IS NULL OR last_used_at<now()-interval '1 minute')",
    )
    .bind(machine.credential)
    .execute(&mut *tx)
    .await
    .map_err(unavailable)?;
    tx.commit().await.map_err(unavailable)?;
    Ok(machine)
}

/// One authenticated API request or one ticket issued for a run action.
pub(crate) async fn charge(
    db: &mut sqlx::PgConnection,
    account: Uuid,
) -> Result<(), StatusCode> {
    let count: i32 = sqlx::query_scalar("INSERT INTO operation_rate_windows (key,count,expires_at)
        VALUES ($1,1,now()+interval '1 minute') ON CONFLICT(key) DO UPDATE
        SET count=CASE WHEN operation_rate_windows.expires_at<=now() THEN 1 ELSE operation_rate_windows.count+1 END,
        expires_at=CASE WHEN operation_rate_windows.expires_at<=now() THEN now()+interval '1 minute' ELSE operation_rate_windows.expires_at END
        RETURNING count").bind(account.to_string()).fetch_one(db).await.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    if count > 120 {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    Ok(())
}

/// Keep revocation and permission edits ordered with a confirmed queue submission.
pub(crate) async fn locked(
    db: &mut sqlx::PgConnection,
    account: Uuid,
    credential: Uuid,
) -> Result<Option<Machine>, sqlx::Error> {
    sqlx::query("SELECT 1 FROM automation_accounts a JOIN automation_credentials c ON c.account_id=a.id
        WHERE a.id=$1 AND c.id=$2 FOR SHARE OF a,c")
        .bind(account).bind(credential).execute(&mut *db).await?;
    current(db, account, credential).await
}

/// Recheck a previously authorized subscription against the exact credential and live grants.
pub(crate) async fn current<'a>(
    pool: impl sqlx::Executor<'a, Database = sqlx::Postgres>,
    account: Uuid,
    credential: Uuid,
) -> Result<Option<Machine>, sqlx::Error> {
    let row=sqlx::query("SELECT c.id,c.account_id,a.capabilities,o.owner FROM automation_accounts a JOIN automation_credentials c ON c.account_id=a.id
        LEFT JOIN automation_personal_owners o ON o.account_id=a.id WHERE a.id=$1 AND c.id=$2 AND a.disabled_at IS NULL
        AND c.revoked_at IS NULL AND (c.expires_at IS NULL OR c.expires_at>now())")
        .bind(account).bind(credential).fetch_optional(pool).await?;
    row.as_ref().map(Machine::from_row).transpose()
}
