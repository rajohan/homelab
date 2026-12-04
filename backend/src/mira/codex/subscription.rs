use super::super::settings::provider_model;
use super::*;
use chrono::{DateTime, SecondsFormat, Utc};
use sqlx::PgPool;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub(super) async fn account(
    rpc: &mut Connection,
    refresh: bool,
) -> Result<(bool, Option<String>), Error> {
    let info = rpc
        .request("account/read", json!({"refreshToken":refresh}))
        .await?;
    let account = info.get("account").ok_or_else(invalid)?;
    let authenticated = account["type"] == "chatgpt";
    if !account.is_null() && !account["type"].is_string() {
        return Err(invalid());
    }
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
            out.push(provider_model(row.clone())?)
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
pub(in crate::mira) struct Inspection {
    pub state: &'static str,
    pub at: DateTime<Utc>,
    pub models: Vec<Value>,
    pub quotas: Vec<Value>,
}
impl Inspection {
    fn new(state: &'static str) -> Self {
        Self {
            state,
            at: Utc::now(),
            models: vec![],
            quotas: vec![],
        }
    }
}
impl Runtime {
    pub(in crate::mira) async fn inspect(&self) -> Inspection {
        let Ok(mut rpc) = self.connect().await else {
            return Inspection::new("error");
        };
        let result:Result<Inspection,Error>=async{
            if !account(&mut rpc,true).await?.0{return Ok(Inspection::new("disconnected"))}
            let mut status=Inspection::new("connected");
            let windows=match rpc.request("account/rateLimits/read",json!({})).await{
                Ok(raw)=>quota(raw).unwrap_or_default(),
                Err(error) if rpc.authentication_failed=>return Err(error),
                Err(_)=>vec![],
            };
            status.models=models(&mut rpc).await?;
            status.quotas.push(json!({"provider":"chatgpt","observedAt":status.at.to_rfc3339_opts(SecondsFormat::Millis,true),"windows":windows}));
            Ok(status)
        }.await;
        let rejected = rpc.authentication_failed;
        if rpc.close().await.is_err() {
            return Inspection::new("error");
        }
        result.unwrap_or_else(|_| {
            Inspection::new(if rejected { "expired" } else { "error" })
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

    pub(in crate::mira) async fn login_next(
        &self,
        pool: &PgPool,
        worker: Uuid,
    ) -> Result<bool, Error> {
        sqlx::query("UPDATE mira_chatgpt_login SET state='failed',verification_url=NULL,user_code=NULL,message='The sign-in code expired. Sign in again for a new code.' WHERE state IN ('requested','starting','waiting') AND expires_at<=now()").execute(pool).await?;
        let id=sqlx::query_scalar::<_,Uuid>("UPDATE mira_chatgpt_login SET state='starting',worker_id=$1 WHERE id=1 AND state='requested' AND expires_at>now() RETURNING request_id").bind(worker).fetch_optional(pool).await?;
        let Some(id) = id else { return Ok(false) };
        let attempt = async {
            let mut rpc = self.connect().await?;
            let state = self.device_login(pool, id, worker, &mut rpc).await;
            rpc.close().await?;
            state
        }
        .await;
        if attempt.is_err() {
            sqlx::query("UPDATE mira_chatgpt_login SET state='failed',verification_url=NULL,user_code=NULL,message='ChatGPT sign-in could not be verified or the code expired. Try signing in again.' WHERE request_id=$1 AND worker_id=$2 AND state IN ('starting','waiting')").bind(id).bind(worker).execute(pool).await?;
        }
        Ok(true)
    }
}
