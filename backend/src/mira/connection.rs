use super::*;
use chrono::{DateTime, Utc};
use sqlx::Row;

#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum LoginState {
    Requested,
    Starting,
    Waiting,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Login {
    request_id: Uuid,
    owner: String,
    state: LoginState,
    verification_url: Option<String>,
    user_code: Option<String>,
    message: Option<String>,
    expires_at: String,
}

/// One provider account's connection, in the shape every provider reports.
#[derive(serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Connection {
    /// The name the account's models and quotas carry, such as `chatgpt`.
    provider: String,
    /// The name people see.
    name: String,
    #[schemars(extend("enum" = ["connected","disconnected","expired","error"]))]
    state: &'static str,
    /// When the executor last checked the account. Missing while the check is not recent.
    checked_at: Option<String>,
    /// Whether an operator signs the account in here. The deployment holds the sign-in of
    /// an account that is not.
    sign_in: bool,
    /// What the state means for the work waiting for the account.
    message: String,
}
impl Connection {
    /// An account the executor has not reported, which reads as not checked.
    fn unchecked(account: &super::runtime::Account) -> Self {
        Self {
            provider: account.id.to_owned(),
            name: account.name.to_owned(),
            state: "error",
            checked_at: None,
            sign_in: account.sign_in,
            message: message(account.name, account.sign_in, "error"),
        }
    }
}

pub(super) fn recent(at: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    let age = now - at;
    age >= chrono::TimeDelta::seconds(-account_clock_skew!())
        && age < chrono::TimeDelta::seconds(account_max_age!())
}

/// The accounts the executor last reported, from the runtime status's `providers`. An
/// account reads as `error` unless the executor is `fresh` and checked it recently.
pub(super) fn connections(stored: &Value, fresh: bool) -> Vec<Connection> {
    let now = Utc::now();
    stored
        .as_array()
        .into_iter()
        .flatten()
        .take(16)
        .filter_map(|entry| {
            let provider = entry["provider"]
                .as_str()
                .filter(|id| !id.is_empty() && id.len() <= 64)?;
            let name = entry["name"]
                .as_str()
                .filter(|name| !name.is_empty() && name.len() <= 64)?;
            let sign_in = entry["signIn"].as_bool()?;
            let state = match entry["state"].as_str() {
                Some("connected") => "connected",
                Some("disconnected") => "disconnected",
                Some("expired") => "expired",
                _ => "error",
            };
            let checked = entry["checkedAt"]
                .as_str()
                .filter(|at| {
                    DateTime::parse_from_rfc3339(at)
                        .is_ok_and(|at| recent(at.to_utc(), now))
                })
                .filter(|_| fresh);
            let state = if checked.is_some() { state } else { "error" };
            Some(Connection {
                provider: provider.to_owned(),
                name: name.to_owned(),
                state,
                checked_at: checked.map(str::to_owned),
                sign_in,
                message: message(name, sign_in, state),
            })
        })
        .collect()
}

/// Count only recent, signed-in accounts using the same rules as Chat.
pub(super) fn checked_accounts(stored: &Value) -> (usize, usize) {
    let entries = connections(stored, true);
    (
        entries.iter().filter(|s| s.state == "connected").count(),
        entries.len(),
    )
}

/// The ChatGPT account and the operator's own sign-in to it.
#[derive(serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Subscription {
    account: Connection,
    online: bool,
    can_manage: bool,
    login: Option<Login>,
}

#[derive(serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Requested {
    request_id: Uuid,
}

pub(super) const OPS: &[Operation] = &[
    Operation::operator::<Empty>(
        "mira_chatgpt_status",
        "Read the subscription status and your own pending device sign-in.",
    ),
    Operation::operator::<Empty>(
        "mira_chatgpt_login",
        "Request operator sign-in to the shared ChatGPT subscription.",
    ),
    Operation::operator::<Record>(
        "mira_chatgpt_cancel",
        "Cancel your own pending device sign-in.",
    ),
];

/// What an account's state means for the work waiting for it, in the same words for
/// every provider. Each message starts with the account's `name`.
pub(super) fn message(name: &str, sign_in: bool, state: &str) -> String {
    match (state, sign_in) {
        ("connected", _) => format!("{name} connected. Sign-in verified."),
        ("disconnected", true) => format!(
            "{name} is not signed in. Sign in to continue waiting messages automatically."
        ),
        ("disconnected", false) => format!(
            "{name} is not signed in. Renew its sign-in in the deployment to continue waiting messages automatically."
        ),
        ("expired", true) => format!(
            "{name} sign-in has expired. Sign in again to continue waiting messages automatically."
        ),
        ("expired", false) => format!(
            "{name} sign-in has expired. Renew it in the deployment to continue waiting messages automatically."
        ),
        _ => format!(
            "{name} availability could not be checked. Retrying automatically; waiting messages are saved."
        ),
    }
}
pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "mira_chatgpt_status" => {
            let _: Empty = serde_json::from_value(input)?;
            let runtime = sqlx::query(concat!(
                "SELECT providers,",
                fresh_heartbeat!("heartbeat_at"),
                " AS fresh FROM mira_runtime_status WHERE id=1"
            ))
            .fetch_optional(pool)
            .await?;
            let fresh = runtime.as_ref().is_some_and(|r| r.get::<bool, _>("fresh"));
            let stored = runtime.map_or(Value::Null, |r| r.get::<Value, _>("providers"));
            let chatgpt = &super::codex::ACCOUNT;
            let account = connections(&stored, fresh)
                .into_iter()
                .find(|c| c.provider == chatgpt.id)
                .unwrap_or_else(|| Connection::unchecked(chatgpt));
            let can_manage = !crate::is_external()
                && crate::has_grant("worker:control")
                && crate::has_grant("jobs:run");
            let login:Option<sqlx::types::Json<Login>>=sqlx::query_scalar("SELECT jsonb_build_object('requestId',request_id,'owner',owner,'state',state,'verificationUrl',CASE WHEN state='waiting' AND expires_at>now() AND $2 THEN verification_url END,'userCode',CASE WHEN state='waiting' AND expires_at>now() AND $2 THEN user_code END,'message',message,'expiresAt',expires_at::text) FROM mira_chatgpt_login WHERE id=1 AND owner=$1").bind(owner).bind(fresh && can_manage).fetch_optional(pool).await?;
            Ok(json!(Subscription {
                account,
                online: fresh,
                can_manage,
                login: login.map(|row| row.0)
            }))
        }
        "mira_chatgpt_login" => {
            let _: Empty = serde_json::from_value(input)?;
            let mut tx = pool.begin().await?;
            let fresh = sqlx::query_scalar::<_, bool>(concat!(
                "SELECT EXISTS(SELECT 1 FROM mira_runtime_status WHERE id=1 AND ",
                fresh_heartbeat!("heartbeat_at"),
                ")"
            ))
            .fetch_one(&mut *tx)
            .await?;
            if !fresh {
                return Err(Error::precondition(
                    "Mira is offline. Reconnect the executor before signing in.",
                ));
            }
            let id = Uuid::now_v7();
            let saved=sqlx::query_scalar::<_,Uuid>("INSERT INTO mira_chatgpt_login(id,request_id,owner,state,expires_at) VALUES(1,$1,$2,'requested',now()+interval '10 minutes') ON CONFLICT(id) DO UPDATE SET request_id=EXCLUDED.request_id,owner=EXCLUDED.owner,state='requested',expires_at=EXCLUDED.expires_at,worker_id=NULL,verification_url=NULL,user_code=NULL,message=NULL WHERE mira_chatgpt_login.state IN ('completed','failed','cancelled') OR mira_chatgpt_login.expires_at<=now() RETURNING request_id").bind(id).bind(owner).fetch_optional(&mut *tx).await?;
            let id = if let Some(id) = saved {
                crate::event(&mut tx, owner, "chatgpt.login_requested", &id.to_string())
                    .await?;
                id
            } else {
                sqlx::query_scalar::<_,Uuid>("SELECT request_id FROM mira_chatgpt_login WHERE id=1 AND owner=$1").bind(owner).fetch_optional(&mut *tx).await?.ok_or_else(||Error::conflict("Another operator is signing in to the shared ChatGPT connection."))?
            };
            tx.commit().await?;
            Ok(json!(Requested { request_id: id }))
        }
        "mira_chatgpt_cancel" => {
            let Record { id } = serde_json::from_value(input)?;
            let mut tx = pool.begin().await?;
            let updated=sqlx::query("UPDATE mira_chatgpt_login SET state='cancelled',verification_url=NULL,user_code=NULL,message='Sign-in cancelled.' WHERE id=1 AND owner=$1 AND request_id=$2 AND state IN ('requested','starting','waiting')").bind(owner).bind(id).execute(&mut *tx).await?;
            if updated.rows_affected() > 0 {
                crate::event(&mut tx, owner, "chatgpt.login_cancelled", &id.to_string())
                    .await?
            }
            tx.commit().await?;
            Ok(Value::Null)
        }
        _ => Err(Error::missing("Unknown ChatGPT connection operation.")),
    }
}
