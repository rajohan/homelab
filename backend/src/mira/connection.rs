use super::*;
use chrono::{DateTime, Utc};
use sqlx::Row;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}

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

#[derive(serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Subscription<'a> {
    #[schemars(extend("enum" = ["connected","disconnected","expired","error"]))]
    state: &'a str,
    checked_at: Option<&'a str>,
    online: bool,
    can_manage: bool,
    message: &'static str,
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

pub(super) fn message(state: &str) -> &'static str {
    match state {
        "connected" => "ChatGPT connected. Sign-in verified.",
        "disconnected" => {
            "ChatGPT is not signed in. Sign in to continue waiting messages automatically."
        }
        "expired" => {
            "ChatGPT sign-in has expired. Sign in again to continue waiting messages automatically."
        }
        _ => {
            "ChatGPT availability could not be checked. Retrying automatically; waiting messages are saved."
        }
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
            let runtime=sqlx::query("SELECT chatgpt,heartbeat_at>now()-interval '45 seconds' AS fresh FROM mira_runtime_status WHERE id=1").fetch_optional(pool).await?;
            let fresh = runtime.as_ref().is_some_and(|r| r.get::<bool, _>("fresh"));
            let observed = runtime
                .and_then(|r| r.get::<Option<Value>, _>("chatgpt"))
                .unwrap_or(Value::Null);
            let state = observed["state"].as_str().unwrap_or("error");
            let checked = observed["checkedAt"]
                .as_str()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok());
            let usable = fresh
                && matches!(state, "connected" | "disconnected" | "expired" | "error")
                && checked
                    .is_some_and(|at| (Utc::now() - at.to_utc()).num_seconds() < 90);
            let can_manage = !crate::is_external()
                && crate::has_grant("worker:control")
                && crate::has_grant("jobs:run");
            let login:Option<sqlx::types::Json<Login>>=sqlx::query_scalar("SELECT jsonb_build_object('requestId',request_id,'owner',owner,'state',state,'verificationUrl',CASE WHEN state='waiting' AND expires_at>now() AND $2 THEN verification_url END,'userCode',CASE WHEN state='waiting' AND expires_at>now() AND $2 THEN user_code END,'message',message,'expiresAt',expires_at::text) FROM mira_chatgpt_login WHERE id=1 AND owner=$1").bind(owner).bind(fresh && can_manage).fetch_optional(pool).await?;
            let state = if usable { state } else { "error" };
            Ok(json!(Subscription {
                state,
                checked_at: observed["checkedAt"].as_str().filter(|_| usable),
                online: fresh,
                can_manage,
                message: message(state),
                login: login.map(|row| row.0)
            }))
        }
        "mira_chatgpt_login" => {
            let _: Empty = serde_json::from_value(input)?;
            let mut tx = pool.begin().await?;
            let fresh=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM mira_runtime_status WHERE id=1 AND heartbeat_at>now()-interval '45 seconds')").fetch_one(&mut *tx).await?;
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
