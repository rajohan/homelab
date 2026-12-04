use axum::http::StatusCode;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use subtle::ConstantTimeEq;
use uuid::Uuid;

#[derive(Clone)]
pub struct Machine {
    pub subject: String,
    personal_owner: bool,
    pub id: Uuid,
    pub credential: Uuid,
    capabilities: Vec<String>,
}

impl Machine {
    pub fn capabilities(&self) -> &[String] {
        &self.capabilities
    }
    pub fn has_grant(&self, grant: &str) -> bool {
        self.capabilities.iter().any(|value| value == grant)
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
                    || self.has_grant("updates:read"));
        }
        if !self.personal_owner {
            return false;
        }
        if let Some(grant) = crate::mira::grant(operation) {
            return self.has_grant(grant);
        }
        let grant = match operation {
            "tasks.list" | "tasks.read" | "tasks.references" | "tasks.progress" => {
                "tasks:read"
            }
            "tasks.create" | "tasks.update" | "tasks.delete" | "tasks.addProgress" => {
                "tasks:write"
            }
            "calendar.get" | "calendar.list" => "calendar:read",
            "calendar.create" | "calendar.update" | "calendar.delete" => "calendar:write",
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
    let row = row.ok_or(invalid)?;
    let owner = row
        .try_get::<Option<Uuid>, _>("owner")
        .map_err(unavailable)?;
    let account: Uuid = row.try_get("account_id").map_err(unavailable)?;
    let credential: Uuid = row.try_get("id").map_err(unavailable)?;
    let caps: sqlx::types::Json<Vec<String>> =
        row.try_get("capabilities").map_err(unavailable)?;
    let count: i32 = sqlx::query_scalar("INSERT INTO operation_rate_windows (key,count,expires_at)
        VALUES ($1,1,now()+interval '1 minute') ON CONFLICT(key) DO UPDATE
        SET count=CASE WHEN operation_rate_windows.expires_at<=now() THEN 1 ELSE operation_rate_windows.count+1 END,
        expires_at=CASE WHEN operation_rate_windows.expires_at<=now() THEN now()+interval '1 minute' ELSE operation_rate_windows.expires_at END
        RETURNING count").bind(account.to_string()).fetch_one(&mut *tx).await.map_err(unavailable)?;
    if count > 120 {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    sqlx::query(
        "UPDATE automation_credentials SET last_used_at=now()
        WHERE id=$1 AND (last_used_at IS NULL OR last_used_at<now()-interval '1 minute')",
    )
    .bind(credential)
    .execute(&mut *tx)
    .await
    .map_err(unavailable)?;
    tx.commit().await.map_err(unavailable)?;
    Ok(Machine {
        subject: owner.unwrap_or(account).to_string(),
        personal_owner: owner.is_some(),
        id: account,
        credential,
        capabilities: caps.0,
    })
}

/// Recheck a previously authorized subscription against the exact credential and live grants.
pub(crate) async fn current(
    pool: &PgPool,
    account: Uuid,
    credential: Uuid,
) -> Result<Option<Machine>, sqlx::Error> {
    let row=sqlx::query("SELECT a.capabilities,o.owner FROM automation_accounts a JOIN automation_credentials c ON c.account_id=a.id
        LEFT JOIN automation_personal_owners o ON o.account_id=a.id WHERE a.id=$1 AND c.id=$2 AND a.disabled_at IS NULL
        AND c.revoked_at IS NULL AND (c.expires_at IS NULL OR c.expires_at>now())")
        .bind(account).bind(credential).fetch_optional(pool).await?;
    row.map(|row| {
        let owner: Option<Uuid> = row.try_get("owner")?;
        let capabilities: sqlx::types::Json<Vec<String>> = row.try_get("capabilities")?;
        Ok(Machine {
            subject: owner.unwrap_or(account).to_string(),
            personal_owner: owner.is_some(),
            id: account,
            credential,
            capabilities: capabilities.0,
        })
    })
    .transpose()
}
