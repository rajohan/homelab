use super::super::settings::provider_model;
use super::*;
use chrono::{DateTime, SecondsFormat};
use sqlx::PgPool;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;
use uuid::Uuid;

/// The shared ChatGPT subscription Codex runs on, which an operator signs in from the
/// dashboard.
pub(in crate::mira) static ACCOUNT: crate::mira::runtime::Account =
    crate::mira::runtime::Account {
        id: "chatgpt",
        name: "ChatGPT",
        sign_in: true,
    };

async fn read(rpc: &mut Connection, refresh: bool) -> Result<Value, Error> {
    let info = rpc
        .request("account/read", json!({"refreshToken":refresh}))
        .await?;
    let account = info.get("account").ok_or_else(invalid)?;
    if !account.is_null() && !account["type"].is_string() {
        return Err(invalid());
    }
    Ok(info)
}

// Codex exposes a user ID when available. Never store an email, workspace,
// login token or a reusable digest of an account in the dashboard.
fn session(info: &Value) -> Option<String> {
    static NONCE: LazyLock<Uuid> = LazyLock::new(Uuid::new_v4);
    let account = &info["account"];
    if account["type"] != "chatgpt" {
        return None;
    }
    let user = info["userId"]
        .as_str()
        .filter(|id| !id.is_empty())
        .or_else(|| account["email"].as_str().filter(|email| !email.is_empty()))?;
    let key = json!([*NONCE, user, account["workspaceName"]]);
    Some(crate::ops::sha256(key.to_string().as_bytes()))
}

pub(super) async fn account(
    rpc: &mut Connection,
    refresh: bool,
) -> Result<(bool, Option<String>), Error> {
    let info = read(rpc, refresh).await?;
    let account = &info["account"];
    let authenticated = account["type"] == "chatgpt";
    Ok((
        authenticated,
        account["planType"]
            .as_str()
            .filter(|_| authenticated)
            .map(str::to_owned),
    ))
}
pub(super) async fn models(rpc: &mut Connection) -> Result<Vec<Value>, Error> {
    let mut cursor = Value::Null;
    let mut seen = BTreeSet::new();
    let mut out = vec![];
    loop {
        let page = rpc
            .request("model/list", json!({"cursor":cursor,"limit":100}))
            .await?;
        let rows = page["data"]
            .as_array()
            .filter(|a| a.len() <= 100)
            .ok_or_else(invalid)?;
        for row in rows {
            out.push(provider_model(&ACCOUNT, row.clone())?)
        }
        cursor = page.get("nextCursor").cloned().ok_or_else(invalid)?;
        if cursor.is_null() {
            return Ok(out);
        }
        let key = cursor
            .as_str()
            .filter(|s| s.len() <= 4096)
            .ok_or_else(invalid)?;
        if !seen.insert(key.to_owned()) || seen.len() > 20 {
            return Err(invalid());
        }
    }
}
fn quota(raw: Value) -> Result<Vec<Value>, Error> {
    let single;
    let map = match raw.get("rateLimitsByLimitId").filter(|v| !v.is_null()) {
        Some(v) => v.as_object().ok_or_else(invalid)?,
        None => {
            single = serde_json::Map::from_iter([(
                "codex".to_owned(),
                raw.get("rateLimits").cloned().ok_or_else(invalid)?,
            )]);
            &single
        }
    };
    let mut out = vec![];
    for (name, snapshot) in map {
        for (key, fallback) in [("primary", "Primary"), ("secondary", "Secondary")] {
            let entry = &snapshot[key];
            if entry.is_null() {
                continue;
            }
            let used = entry["usedPercent"]
                .as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(invalid)?;
            let label = match entry["windowDurationMins"].as_f64() {
                Some(n) if n > 0. => format!("{}h", n / 60.),
                _ => fallback.to_owned(),
            };
            let resets = entry["resetsAt"]
                .as_i64()
                .filter(|n| *n != 0)
                .and_then(|n| DateTime::from_timestamp(n, 0))
                .map(|d| d.to_rfc3339_opts(SecondsFormat::Millis, true));
            out.push(json!({"label":format!("{name} · {label}"),"remainingPercent":(100.-used).clamp(0.,100.),"resetsAt":resets}));
        }
    }
    Ok(out)
}
impl Runtime {
    pub(in crate::mira) async fn inspect(&self) -> Inspection {
        let _guard = self.account_lock.lock().await;
        let Ok(mut rpc) = self.connect().await else {
            return Inspection::new(&ACCOUNT, "error");
        };
        let result: Result<Inspection, Error> = async {
            let info = read(&mut rpc, true).await?;
            if info["account"]["type"] != "chatgpt" {
                return Ok(Inspection::new(&ACCOUNT, "disconnected"));
            }
            let mut status = Inspection::new(&ACCOUNT, "connected");
            status.session = session(&info);
            let windows = match rpc.request("account/rateLimits/read", json!({})).await {
                Ok(raw) => quota(raw).unwrap_or_default(),
                Err(error) if rpc.authentication_failed => return Err(error),
                Err(_) => vec![],
            };
            status.models = models(&mut rpc).await?;
            status.windows = windows;
            Ok(status)
        }
        .await;
        let rejected = rpc.authentication_failed;
        if rpc.close().await.is_err() {
            return Inspection::new(&ACCOUNT, "error");
        }
        result.unwrap_or_else(|_| {
            Inspection::new(&ACCOUNT, if rejected { "expired" } else { "error" })
        })
    }
    pub(in crate::mira) fn configured_model(&self) -> Option<&str> {
        self.config
            .model
            .as_deref()
            .filter(|s| !s.starts_with("syn:"))
    }
}

fn completed(method: &str, params: &Value) -> Option<(String, bool)> {
    if method != "account/login/completed" {
        return None;
    }
    Some((
        params["loginId"].as_str()?.to_owned(),
        params["success"].as_bool()?,
    ))
}

impl Runtime {
    async fn device_login(
        &self,
        pool: &PgPool,
        id: Uuid,
        worker: Uuid,
        rpc: &mut Connection,
    ) -> Result<(), Error> {
        let mut early = BTreeMap::new();
        let start = rpc
            .request_observing(
                "account/login/start",
                json!({"type":"chatgptDeviceCode"}),
                |m, p| {
                    if let Some((id, ok)) = completed(m, p)
                        && early.len() < 4
                    {
                        early.insert(id, ok);
                    }
                },
            )
            .await?;
        let login = start["loginId"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 512)
            .ok_or_else(invalid)?;
        let result:Result<(),Error>=async{
            let uri=start["verificationUrl"].as_str().filter(|s|s.len()<=2048).ok_or_else(invalid)?;
            let code=start["userCode"].as_str().filter(|s|!s.is_empty()&&s.len()<=64).ok_or_else(invalid)?;
            let url=url::Url::parse(uri).map_err(|_|invalid())?;
            if start["type"]!="chatgptDeviceCode"||url.scheme()!="https"||url.host_str()!=Some("auth.openai.com")||!url.username().is_empty()||url.password().is_some()||url.port().is_some(){return Err(invalid())}
            let valid=sqlx::query("UPDATE mira_chatgpt_login SET state='waiting',verification_url=$3,user_code=$4 WHERE request_id=$1 AND worker_id=$2 AND state='starting' AND expires_at>now()").bind(id).bind(worker).bind(uri).bind(code).execute(pool).await?;
            if valid.rows_affected()==0{return Err(invalid())}
            let mut check=tokio::time::interval(Duration::from_secs(1));
            check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let success=if let Some(success)=early.remove(login){success}else{loop{
                tokio::select!{
                   frame=rpc.receive()=>{
                       let frame=frame?;
                       if let Some(id)=frame.get("id"){
                           rpc.send(json!({"id":id,"error":{"code":-32601,"message":"No active model turn."}})).await?;
                       }else if let Some((key,success))=completed(frame["method"].as_str().unwrap_or_default(),&frame["params"]) && key==login{
                           break success;
                       }
                   },
                   _=check.tick()=>{
                       let allowed=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM mira_chatgpt_login WHERE request_id=$1 AND worker_id=$2 AND state='waiting' AND expires_at>now())").bind(id).bind(worker).fetch_one(pool).await?;
                       if !allowed{return Err(invalid())}
                   },
                }
            }};
            if !success||!account(rpc,true).await?.0{return Err(invalid())}
            models(rpc).await?;
            let saved=sqlx::query("UPDATE mira_chatgpt_login SET state='completed',verification_url=NULL,user_code=NULL,message='ChatGPT sign-in succeeded. Waiting messages will continue automatically.' WHERE request_id=$1 AND worker_id=$2 AND state='waiting' AND expires_at>now()").bind(id).bind(worker).execute(pool).await?;
            if saved.rows_affected()==0{return Err(invalid())}
            Ok(())
        }.await;
        if result.is_err() {
            let _ = rpc
                .request("account/login/cancel", json!({"loginId":login}))
                .await;
        }
        result
    }

    async fn sign_out(
        &self,
        pool: &PgPool,
        id: Uuid,
        worker: Uuid,
        target: &str,
        switch: bool,
    ) -> Result<(), Error> {
        // A token refresh must not overlap logout or replay the old profile.
        let _guard = self.account_lock.lock().await;
        let mut rpc = self.connect().await?;
        let result = async {
            if session(&read(&mut rpc, false).await?).as_deref() != Some(target) {
                return Err(invalid());
            }
            invalidate(pool, id, worker).await?;
            let response = rpc.request("account/logout", Value::Null).await?;
            if !response.is_object() || !read(&mut rpc, false).await?["account"].is_null()
            {
                return Err(invalid());
            }
            Ok(())
        }
        .await;
        rpc.close().await?;
        result?;
        // Never retry a logout. From here only a new device login is allowed.
        let saved=sqlx::query("UPDATE mira_chatgpt_login SET
            state=CASE WHEN $3 THEN 'starting' ELSE 'completed' END,
            message=CASE WHEN $3 THEN NULL ELSE 'ChatGPT signed out.' END,
            expires_at=CASE WHEN $3 THEN clock_timestamp()+interval '10 minutes' ELSE expires_at END
            WHERE request_id=$1 AND worker_id=$2 AND state='starting'")
            .bind(id).bind(worker).bind(switch).execute(pool).await?;
        if saved.rows_affected() != 1 {
            return Err(invalid());
        }
        Ok(())
    }

    pub(in crate::mira) async fn login_next(
        &self,
        pool: &PgPool,
        worker: Uuid,
    ) -> Result<bool, Error> {
        sqlx::query("UPDATE mira_chatgpt_login SET state='failed',verification_url=NULL,user_code=NULL,
            message=CASE WHEN action='login' OR state='waiting' THEN 'The sign-in code expired. Sign in again for a new code.'
            ELSE 'The request expired. Check the ChatGPT connection and try again.' END
            WHERE state IN ('requested','starting','waiting') AND expires_at<=now()").execute(pool).await?;
        let pending=sqlx::query_as::<_,(Uuid,String,Option<String>)>("UPDATE mira_chatgpt_login SET state='starting',worker_id=$1
            WHERE id=1 AND state='requested' AND expires_at>now() AND (action='login' OR worker_id=$1)
            RETURNING request_id,action,target_session")
            .bind(worker).fetch_optional(pool).await?;
        let Some((id, action, target)) = pending else {
            return Ok(false);
        };
        let mut failure = "The account change could not be verified. Check the ChatGPT connection before trying again.";
        let attempt = async {
            if let Some(target) = target {
                self.sign_out(pool, id, worker, &target, action == "switch")
                    .await?;
                if action == "logout" {
                    return Ok(());
                }
            }
            failure = if action == "switch" {
                "ChatGPT signed out. Sign in again to finish switching accounts."
            } else {
                "ChatGPT sign-in could not be verified. Check the connection and try again."
            };
            let mut rpc = self.connect().await?;
            let state = async {
                // A stale sign-in button must never replace an active account.
                match account(&mut rpc, true).await {
                    Ok((false, _)) => {}
                    Err(_) if rpc.authentication_failed => {}
                    _ => return Err(invalid()),
                }
                self.device_login(pool, id, worker, &mut rpc).await
            }
            .await;
            rpc.close().await?;
            state
        }
        .await;
        if attempt.is_err() {
            sqlx::query("UPDATE mira_chatgpt_login SET state='failed',verification_url=NULL,user_code=NULL,message=$3
                WHERE request_id=$1 AND worker_id=$2 AND state IN ('starting','waiting')")
                .bind(id).bind(worker).bind(failure).execute(pool).await?;
        }
        Ok(true)
    }
}

// Commit the barrier before sending the irreversible RPC. Even a lost reply
// must not let another account resume the previous account's provider thread.
async fn invalidate(pool: &PgPool, id: Uuid, worker: Uuid) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    let current = sqlx::query_scalar::<_, Uuid>(
        "SELECT worker_id FROM mira_runtime_status WHERE id=1 FOR UPDATE",
    )
    .fetch_optional(&mut *tx)
    .await?;
    if current != Some(worker)
        || sqlx::query_scalar::<_, Uuid>(crate::mira::executor::DRAIN)
            .fetch_optional(&mut *tx)
            .await?
            .is_some()
    {
        return Err(invalid());
    }
    // Use the later clock so a small difference between Main and DB cannot
    // make a pre-logout inspection or heartbeat look current.
    let locked=sqlx::query("UPDATE mira_chatgpt_login SET invalidated_at=greatest(clock_timestamp(),$3)
        WHERE request_id=$1 AND worker_id=$2 AND state='starting' AND action IN ('logout','switch')
        AND expires_at>clock_timestamp() AND NOT EXISTS(SELECT FROM mira_runs WHERE state='running')")
        .bind(id).bind(worker).bind(chrono::Utc::now()).execute(&mut *tx).await?;
    if locked.rows_affected() != 1 {
        return Err(invalid());
    }
    // The catalog is read independently of connection status. Retire this
    // account's entries immediately, even if the next heartbeat is delayed.
    sqlx::query(
        r#"UPDATE mira_runtime_status SET
            models=jsonb_path_query_array(models, '$[*] ? (@.provider != "chatgpt")'),
            quotas=jsonb_path_query_array(quotas, '$[*] ? (@.provider != "chatgpt")')
            WHERE id=1"#,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE mira_conversations SET provider_context_ready=false
        WHERE provider_thread IS NOT NULL AND provider_context_ready",
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}
