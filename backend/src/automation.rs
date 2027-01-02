use crate::mcp::typed_tool as tool;
use crate::{Caller, Empty, Error};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use indexmap::IndexMap;
use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Transaction};
use std::{collections::HashSet, sync::LazyLock};
use uuid::Uuid;
pub(crate) mod usage;

pub(crate) static GRANTS: LazyLock<IndexMap<String, serde::de::IgnoredAny>> =
    LazyLock::new(|| {
        serde_json::from_str(include_str!(
            "../../packages/contracts/src/automationGrants.json"
        ))
        .expect("valid capability catalog")
    });

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Page {
    before: Option<Uuid>,
    limit: Option<u32>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Create {
    label: String,
    #[schemars(schema_with = "grant_names")]
    capabilities: Vec<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(schema_with = "Option::<i64>::json_schema")]
    expires_at: Option<i64>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Rotate {
    id: Uuid,
    version: i32,
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(schema_with = "Option::<i64>::json_schema")]
    expires_at: Option<i64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Permissions {
    id: Uuid,
    version: i32,
    #[schemars(schema_with = "grant_names")]
    capabilities: Vec<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Revoke {
    id: Uuid,
    version: i32,
    credential_id: Uuid,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Disable {
    id: Uuid,
    version: i32,
}

fn grant_names(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "type": "array", "items": {"type":"string", "enum":GRANTS.keys().collect::<Vec<_>>()},
        "minItems":1, "maxItems": GRANTS.len(), "uniqueItems":true
    })
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Account {
    id: Uuid,
    label: String,
    capabilities: Vec<String>,
    version: i32,
    disabled_at: Option<String>,
    created_at: String,
    publisher: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CredentialInfo {
    id: Uuid,
    account_id: Uuid,
    prefix: String,
    created_at: String,
    expires_at: Option<String>,
    revoked_at: Option<String>,
    last_used_at: Option<String>,
    last_action: Option<usage::Action>,
    mira: bool,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Accounts {
    accounts: Vec<Account>,
    credentials: Vec<CredentialInfo>,
    available_capabilities: Vec<String>,
    next_cursor: Option<Uuid>,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Access<'a> {
    capabilities: &'a [String],
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Created {
    id: Uuid,
    credential_id: Uuid,
    token: String,
}

pub(crate) fn output_schema(name: &str) -> Option<Value> {
    use crate::mcp::serialized_schema;
    Some(match name {
        "automation_access" => serialized_schema::<Access>(),
        "automation_list" => {
            let mut schema = serialized_schema::<Accounts>();
            schema["properties"]["availableCapabilities"]["items"]["enum"] =
                json!(GRANTS.keys().collect::<Vec<_>>());
            schema
        }
        "automation_create" => serialized_schema::<Created>(),
        "automation_rotate" => serialized_schema::<Credential>(),
        "automation_permissions" | "automation_disable" | "automation_revoke" => {
            json!({"type":"object","properties":{"ok":{"const":true}},"required":["ok"],"additionalProperties":false})
        }
        _ => return None,
    })
}

pub(super) fn catalog() -> Vec<Tool> {
    vec![
        tool::<Empty>(
            "automation_access",
            "Read the active credential's granted capabilities.",
        ),
        tool::<Page>(
            "automation_list",
            "Read machine accounts and credential metadata.",
        ),
        tool::<Create>(
            "automation_create",
            "Create an operator-owned machine account with selected grants.",
        ),
        tool::<Rotate>(
            "automation_rotate",
            "Issue a replacement credential for a selected machine account.",
        ),
        tool::<Permissions>(
            "automation_permissions",
            "Change the permission grants on a machine account.",
        ),
        tool::<Revoke>(
            "automation_revoke",
            "Revoke one credential on the selected machine account.",
        ),
        tool::<Disable>(
            "automation_disable",
            "Disable a machine account and revoke its credentials.",
        ),
    ]
}

async fn list(pool: &PgPool, owner: &str, p: Page) -> Result<Value, Error> {
    let limit = p.limit.unwrap_or(30);
    if !(1..=100).contains(&limit) {
        return Err(Error::bad("Invalid page size."));
    }
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let mut rows:Vec<sqlx::types::Json<Account>>=sqlx::query_scalar(r#"SELECT to_jsonb(a) FROM (SELECT id,label,capabilities,version,disabled_at::text AS "disabledAt",created_at::text AS "createdAt" FROM automation_accounts WHERE $1::uuid IS NULL OR id<$1 ORDER BY id DESC LIMIT $2) a ORDER BY id DESC"#)
        .bind(p.before).bind(i64::from(limit)+1).fetch_all(&mut *tx).await?;
    let has_more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    let mut publishers = crate::ops::publishers();
    for row in &mut rows {
        row.publisher = publishers.remove(&row.id);
    }
    let ids: Vec<_> = rows.iter().map(|r| r.id).collect();
    let creds:Vec<sqlx::types::Json<CredentialInfo>>=sqlx::query_scalar(r#"SELECT to_jsonb(c)-'position' FROM (
        SELECT id,account_id AS "accountId",prefix,created_at::text AS "createdAt",expires_at::text AS "expiresAt",revoked_at::text AS "revokedAt", last_used_at::text AS "lastUsedAt",
        (last_action-'call') || coalesce((
            SELECT jsonb_build_object('agentRun',r.id) FROM mira_dashboard_calls d
            JOIN mira_tool_receipts t ON t.id=d.receipt_id
            JOIN mira_runs r ON r.id=t.run_id AND r.owner=$2
            JOIN mira_conversations chat ON chat.id=r.conversation_id AND chat.owner=r.owner AND chat.deleted_at IS NULL
            WHERE d.id=(c.last_action->>'call')::uuid AND d.credential_id=c.id AND d.account_id=c.account_id
        ),'{}'::jsonb) AS "lastAction",
        EXISTS (SELECT FROM mira_runtime_status r WHERE r.id=1
            AND r.heartbeat_at BETWEEN clock_timestamp()-interval '45 seconds' AND clock_timestamp()
            AND NOT EXISTS(SELECT FROM mira_dashboard_profiles p WHERE p.owner=$2)
            AND r.integrations @> jsonb_build_array(jsonb_build_object(
                'key','dashboard','owner',$2::text,'account',c.account_id,'credential',c.id))) AS mira,
        row_number() OVER(PARTITION BY account_id ORDER BY (revoked_at IS NULL AND (expires_at IS NULL OR expires_at>now())) DESC,id DESC) AS position
        FROM automation_credentials c WHERE account_id=ANY($1)) c WHERE position<=10 ORDER BY "accountId",id DESC"#).bind(&ids).bind(owner).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    let next = if has_more { ids.last().copied() } else { None };
    Ok(json!(Accounts {
        accounts: rows.into_iter().map(|row| row.0).collect(),
        credentials: creds.into_iter().map(|row| row.0).collect(),
        available_capabilities: GRANTS.keys().cloned().collect(),
        next_cursor: next,
    }))
}

type Tx<'a> = Transaction<'a, Postgres>;

async fn audit(
    tx: &mut Tx<'_>,
    actor: &str,
    action: &str,
    target: Uuid,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO operation_audit(id,actor,action,target) VALUES($1,$2,$3,$4)",
    )
    .bind(Uuid::now_v7())
    .bind(actor)
    .bind(action)
    .bind(target.to_string())
    .execute(&mut **tx)
    .await?;
    Ok(())
}
async fn bind_grants(
    tx: &mut Tx<'_>,
    account: Uuid,
    owner: Uuid,
    grants: &[String],
) -> Result<(), Error> {
    if grants.is_empty()
        || grants.len() > GRANTS.len()
        || grants.iter().any(|s| !GRANTS.contains_key(s))
        || grants.iter().collect::<HashSet<_>>().len() != grants.len()
    {
        return Err(Error::bad("Choose valid permissions once each."));
    }
    if grants.iter().any(|s| {
        s.starts_with("mira:") || s.starts_with("tasks:") || s.starts_with("calendar:")
    }) {
        let bound:Option<Uuid>=sqlx::query_scalar("INSERT INTO automation_personal_owners(account_id,owner) VALUES($1,$2) ON CONFLICT(account_id) DO UPDATE SET owner=automation_personal_owners.owner WHERE automation_personal_owners.owner=excluded.owner RETURNING owner").bind(account).bind(owner).fetch_optional(&mut **tx).await?;
        if bound.is_none() {
            return Err(Error::forbidden(
                "Personal access belongs to another operator.",
            ));
        }
    }
    Ok(())
}
async fn lock(tx: &mut Tx<'_>, id: Uuid, version: i32) -> Result<(), Error> {
    if version < 1 {
        return Err(Error::bad("Invalid account version."));
    }
    let row:Option<Uuid>=sqlx::query_scalar("SELECT id FROM automation_accounts WHERE id=$1 AND version=$2 AND disabled_at IS NULL FOR UPDATE").bind(id).bind(version).fetch_optional(&mut **tx).await?;
    if row.is_none() {
        return Err(Error::conflict(
            "The account changed. Refresh before trying again.",
        ));
    }
    Ok(())
}
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Credential {
    #[serde(rename = "credentialId")]
    id: Uuid,
    token: String,
}
async fn issue(
    tx: &mut Tx<'_>,
    id: Uuid,
    expiry: Option<i64>,
) -> Result<Credential, Error> {
    let now = Utc::now().timestamp_millis();
    if expiry.is_some_and(|v| v <= now || v > now + 366 * 86_400_000) {
        return Err(Error::bad(
            "Choose an expiry within the next year, or no expiry.",
        ));
    }
    let n:i64=sqlx::query_scalar("SELECT count(*) FROM automation_credentials WHERE account_id=$1 AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at>now())").bind(id).fetch_one(&mut **tx).await?;
    if n >= 5 {
        return Err(Error::conflict(
            "Revoke an unused token before creating another.",
        ));
    }
    let prefix = Uuid::now_v7();
    let mut material = [0; 32];
    getrandom::fill(&mut material).map_err(|_| {
        Error(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "Could not issue a credential.".into(),
        )
    })?;
    let token = format!("hlb_{prefix}.{}", URL_SAFE_NO_PAD.encode(material));
    let credential_id = Uuid::now_v7();
    let digest = Sha256::digest(token.as_bytes());
    sqlx::query("INSERT INTO automation_credentials(id,account_id,prefix,digest,expires_at) VALUES($1,$2,$3,encode($4,'hex'),$5)").bind(credential_id).bind(id).bind(prefix.to_string()).bind(digest.as_slice()).bind(expiry.and_then(DateTime::from_timestamp_millis)).execute(&mut **tx).await?;
    Ok(Credential {
        id: credential_id,
        token,
    })
}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    if op == "automation_access" {
        let _: Empty = serde_json::from_value(input)?;
        return crate::CALLER.with(|caller| match caller {
            Caller::Automation(machine) => Ok(json!(Access {
                capabilities: machine.capabilities()
            })),
            _ => Err(Error::forbidden("A machine account is required.")),
        });
    }
    let permitted = crate::CALLER.with(|c| matches!(c, Caller::Browser(_)));
    if !permitted {
        return Err(Error::forbidden("A signed-in operator is required."));
    }
    if op == "automation_list" {
        return list(pool, owner, serde_json::from_value(input)?).await;
    }
    let owner = Uuid::parse_str(owner)
        .map_err(|_| Error::forbidden("A verified operator is required."))?;
    let actor = format!("human:{owner}");
    if matches!(op, "automation_create" | "automation_rotate")
        && input.get("expiresAt").is_none()
    {
        return Err(Error::bad("Choose an expiry, or no expiry."));
    }
    let mut tx = pool.begin().await?;
    let result = match op {
        "automation_create" => {
            let p: Create = serde_json::from_value(input)?;
            let id = Uuid::now_v7();
            let name = p.label.trim();
            if name.is_empty()
                || name.encode_utf16().count() > 80
                || name.chars().any(char::is_control)
            {
                return Err(Error::bad("Invalid account label."));
            }
            sqlx::query(
                "INSERT INTO automation_accounts(id,label,capabilities) VALUES($1,$2,$3)",
            )
            .bind(id)
            .bind(name)
            .bind(json!(p.capabilities))
            .execute(&mut *tx)
            .await?;
            bind_grants(&mut tx, id, owner, &p.capabilities).await?;
            let c = issue(&mut tx, id, p.expires_at).await?;
            audit(&mut tx, &actor, "automation.created", id).await?;
            json!(Created {
                id,
                credential_id: c.id,
                token: c.token
            })
        }
        "automation_rotate" => {
            let p: Rotate = serde_json::from_value(input)?;
            lock(&mut tx, p.id, p.version).await?;
            let binding: Option<Uuid> = sqlx::query_scalar(
                "SELECT owner FROM automation_personal_owners WHERE account_id=$1",
            )
            .bind(p.id)
            .fetch_optional(&mut *tx)
            .await?;
            if binding.is_some_and(|v| v != owner) {
                return Err(Error::forbidden(
                    "Only the owner of this personal access can issue another token.",
                ));
            }
            let c = issue(&mut tx, p.id, p.expires_at).await?;
            sqlx::query("UPDATE automation_accounts SET version=version+1 WHERE id=$1")
                .bind(p.id)
                .execute(&mut *tx)
                .await?;
            audit(&mut tx, &actor, "automation.token.created", c.id).await?;
            json!(c)
        }
        "automation_permissions" => {
            let p: Permissions = serde_json::from_value(input)?;
            lock(&mut tx, p.id, p.version).await?;
            bind_grants(&mut tx, p.id, owner, &p.capabilities).await?;
            sqlx::query("UPDATE automation_accounts SET capabilities=$2,version=version+1 WHERE id=$1").bind(p.id).bind(json!(p.capabilities)).execute(&mut *tx).await?;
            audit(&mut tx, &actor, "automation.capabilities", p.id).await?;
            json!({"ok":true})
        }
        "automation_revoke" => {
            let p: Revoke = serde_json::from_value(input)?;
            lock(&mut tx, p.id, p.version).await?;
            let n=sqlx::query("UPDATE automation_credentials SET revoked_at=COALESCE(revoked_at,now()) WHERE id=$1 AND account_id=$2").bind(p.credential_id).bind(p.id).execute(&mut *tx).await?.rows_affected();
            if n != 1 {
                return Err(Error::missing("Token not found."));
            }
            sqlx::query("UPDATE automation_accounts SET version=version+1 WHERE id=$1")
                .bind(p.id)
                .execute(&mut *tx)
                .await?;
            audit(&mut tx, &actor, "automation.revoke", p.credential_id).await?;
            json!({"ok":true})
        }
        "automation_disable" => {
            let p: Disable = serde_json::from_value(input)?;
            lock(&mut tx, p.id, p.version).await?;
            sqlx::query("UPDATE automation_accounts SET disabled_at=now(),version=version+1 WHERE id=$1").bind(p.id).execute(&mut *tx).await?;
            sqlx::query("UPDATE automation_credentials SET revoked_at=COALESCE(revoked_at,now()) WHERE account_id=$1").bind(p.id).execute(&mut *tx).await?;
            audit(&mut tx, &actor, "automation.disable", p.id).await?;
            json!({"ok":true})
        }
        _ => return Err(Error::missing("Unknown automation account operation.")),
    };
    tx.commit().await?;
    Ok(result)
}
