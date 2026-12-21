use super::*;
use chrono::{DateTime, Utc};
use sqlx::{PgConnection, Row};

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
    #[schemars(extend("enum" = ["login","switch","logout"]))]
    action: String,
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
    /// Opaque confirmation for this particular account and executor.
    revision: Option<String>,
    login: Option<Login>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum ChangeAction {
    Switch,
    Logout,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ChatgptChange {
    action: ChangeAction,
    revision: String,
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
    Operation::operator::<ChatgptChange>(
        "mira_chatgpt_change",
        "Sign out the confirmed shared ChatGPT account and optionally start a new device sign-in.",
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

/// The session never goes to the browser. Its confirmation also changes after
/// each request so a late confirmation cannot sign out a replacement account.
struct Snapshot {
    status: Subscription,
    worker: Option<Uuid>,
    session: Option<String>,
}

async fn snapshot(
    db: &mut PgConnection,
    owner: &str,
    can_manage: bool,
) -> Result<Snapshot, Error> {
    let runtime = sqlx::query(concat!(
        "SELECT s.worker_id,s.providers,coalesce(",fresh_heartbeat!("s.heartbeat_at"),",false) AS fresh,
         l.request_id,l.invalidated_at >= s.heartbeat_at AS refreshing,
         coalesce(l.state IN ('requested','starting','waiting'),false) AS pending,
         CASE WHEN l.owner=$1 THEN jsonb_build_object(
            'requestId',l.request_id,'owner',l.owner,'action',l.action,'state',l.state,
            'verificationUrl',CASE WHEN l.state='waiting' AND l.expires_at>now() AND $2 AND ",fresh_heartbeat!("s.heartbeat_at")," THEN l.verification_url END,
            'userCode',CASE WHEN l.state='waiting' AND l.expires_at>now() AND $2 AND ",fresh_heartbeat!("s.heartbeat_at")," THEN l.user_code END,
            'message',l.message,'expiresAt',l.expires_at::text) END AS login
         FROM (VALUES (1)) singleton(id)
         LEFT JOIN mira_runtime_status s USING(id) LEFT JOIN mira_chatgpt_login l USING(id)"
    )).bind(owner).bind(can_manage).fetch_one(db).await?;
    let fresh: bool = runtime.get("fresh");
    let worker = runtime.get::<Option<Uuid>, _>("worker_id");
    let stored = runtime
        .get::<Option<Value>, _>("providers")
        .unwrap_or_default();
    let chatgpt = &super::codex::ACCOUNT;
    let refreshing = runtime.get::<Option<bool>, _>("refreshing") == Some(true);
    let account = connections(&stored, fresh && !refreshing)
        .into_iter()
        .find(|c| c.provider == chatgpt.id)
        .unwrap_or_else(|| Connection::unchecked(chatgpt));
    let session = stored
        .as_array()
        .into_iter()
        .flatten()
        .find(|p| p["provider"] == chatgpt.id)
        .and_then(|p| p["session"].as_str())
        .map(str::to_owned);
    let revision = if can_manage
        && account.state == "connected"
        && !runtime.get::<bool, _>("pending")
    {
        let previous = runtime.get::<Option<Uuid>, _>("request_id");
        session.as_ref().map(|key| {
            crate::ops::sha256(format!("{worker:?}:{previous:?}:{key}").as_bytes())
        })
    } else {
        None
    };
    let login = runtime
        .get::<Option<sqlx::types::Json<Login>>, _>("login")
        .map(|row| row.0);
    Ok(Snapshot {
        status: Subscription {
            account,
            online: fresh,
            can_manage,
            revision,
            login,
        },
        worker,
        session,
    })
}

async fn request(
    pool: &PgPool,
    owner: &str,
    change: Option<ChatgptChange>,
) -> Result<Requested, Error> {
    let mut tx = pool.begin().await?;
    // The claim lock orders this request against every lane, including
    // delegated work which can use a different provider from the parent.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('homelab:mira:claim',0))")
        .execute(&mut *tx)
        .await?;
    let Snapshot {
        status,
        worker,
        session,
    } = snapshot(&mut tx, owner, true).await?;
    if !status.online
        || sqlx::query_scalar::<_, Uuid>(super::executor::DRAIN)
            .fetch_optional(&mut *tx)
            .await?
            .is_some()
    {
        return Err(Error::precondition(
            "Wait for Mira to be online and out of maintenance.",
        ));
    }
    let (action, target, assigned, seconds, event) = if let Some(change) = change {
        if status.revision.as_ref() != Some(&change.revision) {
            return Err(Error::conflict(
                "The ChatGPT connection changed. Check it again before signing out.",
            ));
        }
        if sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT FROM mira_runs WHERE state='running')",
        )
        .fetch_one(&mut *tx)
        .await?
        {
            return Err(Error::conflict(
                "Wait for Mira and the specialists to finish running work before signing out.",
            ));
        }
        match change.action {
            ChangeAction::Switch => {
                ("switch", session, worker, 60, "chatgpt.switch_requested")
            }
            ChangeAction::Logout => {
                ("logout", session, worker, 60, "chatgpt.logout_requested")
            }
        }
    } else {
        if !matches!(status.account.state, "disconnected" | "expired") {
            return Err(Error::conflict(
                "Check the current ChatGPT connection before signing in.",
            ));
        }
        ("login", None, None, 600, "chatgpt.login_requested")
    };
    let id = Uuid::now_v7();
    let saved=sqlx::query("INSERT INTO mira_chatgpt_login(id,request_id,owner,action,target_session,worker_id,state,expires_at)
        VALUES(1,$1,$2,$3,$4,$5,'requested',clock_timestamp()+make_interval(secs=>$6))
        ON CONFLICT(id) DO UPDATE SET request_id=excluded.request_id,owner=excluded.owner,action=excluded.action,
           target_session=excluded.target_session,worker_id=excluded.worker_id,state='requested',expires_at=excluded.expires_at,
           verification_url=NULL,user_code=NULL,message=NULL
        WHERE mira_chatgpt_login.state IN ('completed','failed','cancelled')")
        .bind(id).bind(owner).bind(action).bind(target).bind(assigned).bind(f64::from(seconds)).execute(&mut *tx).await?;
    if saved.rows_affected() == 0 {
        return Err(Error::conflict(
            "A ChatGPT account request is already in progress.",
        ));
    }
    crate::event(&mut tx, owner, event, &id.to_string()).await?;
    tx.commit().await?;
    Ok(Requested { request_id: id })
}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let can_manage = !crate::is_external()
        && crate::has_grant("worker:control")
        && crate::has_grant("jobs:run");
    match op {
        "mira_chatgpt_status" => {
            let _: Empty = serde_json::from_value(input)?;
            Ok(json!(
                snapshot(&mut *pool.acquire().await?, owner, can_manage)
                    .await?
                    .status
            ))
        }
        _ if !can_manage => Err(Error::forbidden(
            "Managing ChatGPT requires worker control and permission to run jobs.",
        )),
        "mira_chatgpt_login" => {
            let _: Empty = serde_json::from_value(input)?;
            Ok(json!(request(pool, owner, None).await?))
        }
        "mira_chatgpt_change" => {
            let change: ChatgptChange = serde_json::from_value(input)?;
            Ok(json!(request(pool, owner, Some(change)).await?))
        }
        "mira_chatgpt_cancel" => {
            let Record { id } = serde_json::from_value(input)?;
            let mut tx = pool.begin().await?;
            let updated=sqlx::query("UPDATE mira_chatgpt_login SET state='cancelled',verification_url=NULL,user_code=NULL,message='Sign-in cancelled.'
                WHERE id=1 AND owner=$1 AND request_id=$2 AND (state='waiting' OR (action='login' AND state IN ('requested','starting')))")
                .bind(owner).bind(id).execute(&mut *tx).await?;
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
