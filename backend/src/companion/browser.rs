use super::device;
use crate::Error;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Poll {
    pub(crate) protocol: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) poll_id: Option<Uuid>,
    pub(crate) connection_id: Uuid,
    pub(crate) ready: bool,
    #[serde(deserialize_with = "session")]
    pub(crate) session_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) check_profiles: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) reply: Option<Reply>,
}
fn session<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Uuid>, D::Error> {
    Option::<Uuid>::deserialize(d)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reply {
    pub(crate) id: Uuid,
    pub(crate) ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) result: Option<Value>,
}

impl Poll {
    pub(crate) fn valid(&self) -> bool {
        matches!(self.protocol, 6 | 7) && self.check_profiles != Some(false)
    }
}

pub(super) async fn poll(
    pool: &PgPool,
    token: &str,
    input: Value,
    poll_id: Option<Uuid>,
) -> Result<Value, Error> {
    let mut p: Poll = serde_json::from_value(input)?;
    p.poll_id = poll_id;
    if !p.valid() {
        return Err(Error::bad("Invalid desktop browser protocol."));
    }
    let mut tx = pool.begin().await?;
    let (dev, owner) = device::require(&mut tx, token, Some(p.connection_id)).await?;
    tx.commit().await?;
    let Some(reply) = relay(&owner, dev, &p).await? else {
        return Ok(json!({"kind":if p.session_id.is_some(){"close"}else{"idle"}}));
    };
    if !matches!(reply["kind"].as_str(), Some("work" | "idle" | "close")) {
        return Err(unavailable());
    }
    if reply["kind"] == "work" {
        if serde_json::from_value::<Uuid>(reply["id"].clone()).is_err()
            || serde_json::from_value::<Uuid>(reply["sessionId"].clone()).is_err()
            || !reply["body"]["method"].is_string()
            || reply["body"].get("params").is_none()
        {
            return Err(unavailable());
        }
        let mut tx = pool.begin().await?;
        device::require(&mut tx, token, Some(p.connection_id)).await?;
        tx.commit().await?;
        let mut work = json!({"kind":"work","sessionId":reply["sessionId"],"id":reply["id"],"body":{"method":reply["body"]["method"],"params":reply["body"]["params"]}});
        if let Some(session) = p.session_id
            && let Some(prompt) =
                crate::browser::windows::device_prompt(&owner, session, p.connection_id)
        {
            work["verification"] = prompt;
        }
        return Ok(work);
    }
    if reply["kind"] == "close" {
        return Ok(json!({"kind":"close"}));
    }
    let mut idle = json!({"kind":"idle"});
    if let Some(session) = p.session_id {
        let mut tx = pool.begin().await?;
        device::require(&mut tx, token, Some(p.connection_id)).await?;
        tx.commit().await?;
        if let Some(prompt) =
            crate::browser::windows::device_prompt(&owner, session, p.connection_id)
        {
            idle["verification"] = prompt;
        }
    }
    if p.check_profiles == Some(true) && p.session_id.is_none() {
        let mut tx = pool.begin().await?;
        device::require(&mut tx, token, Some(p.connection_id)).await?;
        let ids:Vec<Uuid>=sqlx::query_scalar("SELECT id FROM mira_browser_profiles WHERE owner=$1 AND state<>'deleted' ORDER BY id LIMIT 5").bind(&owner).fetch_all(&mut *tx).await?;
        tx.commit().await?;
        if ids.len() <= 4 {
            idle["profiles"] = json!({"ownerId":owner,"profileIds":ids});
        }
    }
    Ok(idle)
}

fn unavailable() -> Error {
    Error(
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
        "Private browser host unavailable.".into(),
    )
}

pub(super) async fn navigate(
    pool: &PgPool,
    token: &str,
    input: Value,
) -> Result<Value, Error> {
    let connection = crate::browser::windows::device_connection(&input)?;
    let mut tx = pool.begin().await?;
    let (_, owner) = device::require(&mut tx, token, Some(connection)).await?;
    tx.commit().await?;
    crate::browser::windows::device(pool, &owner, input).await
}

async fn relay(owner: &str, dev: Uuid, p: &Poll) -> Result<Option<Value>, Error> {
    let Some(host) = crate::browser::host_http::find().await? else {
        return Ok(None);
    };
    crate::browser::host_http::json_request(
        host,
        "/device",
        json!({"owner":owner,"deviceId":dev,"poll":p}),
        3 * 1024 * 1024,
        std::time::Duration::from_millis(6500),
    )
    .await
    .map(Some)
}
