use super::device;
use crate::{Error, browser::host_http::unavailable};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Poll {
    protocol: u8,
    #[serde(default)]
    pub(crate) poll_id: Uuid,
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
        self.protocol == 7 && !self.poll_id.is_nil() && self.check_profiles != Some(false)
    }
}

pub(super) async fn poll(
    pool: &PgPool,
    token: &str,
    input: Value,
    poll_id: Option<Uuid>,
) -> Result<Value, Error> {
    let mut p: Poll = serde_json::from_value(input)?;
    p.poll_id = poll_id.ok_or_else(|| Error::bad("Missing browser poll ID."))?;
    if !p.valid() {
        return Err(Error::bad("Invalid desktop browser protocol."));
    }
    let mut tx = pool.begin().await?;
    let (dev, owner) = device::require(&mut tx, token, Some(p.connection_id)).await?;
    tx.commit().await?;
    let Some(mut reply) = relay(&owner, dev, &p).await? else {
        return Ok(json!({"kind":if p.session_id.is_some(){"close"}else{"idle"}}));
    };
    let mut response = match reply["kind"].as_str() {
        Some("close") => return Ok(json!({"kind":"close"})),
        Some("idle") if p.session_id.is_none() && p.check_profiles.is_none() => {
            return Ok(json!({"kind":"idle"}));
        }
        Some("idle") => json!({"kind":"idle"}),
        Some("work")
            if Uuid::deserialize(&reply["id"]).is_ok()
                && Uuid::deserialize(&reply["sessionId"]).is_ok()
                && reply["body"]["method"].is_string()
                && reply["body"].get("params").is_some() =>
        {
            let mut work = json!({"kind":"work","sessionId":reply["sessionId"],"id":reply["id"],"body":{"method":reply["body"]["method"]}});
            work["body"]["params"] = reply["body"]["params"].take();
            work
        }
        _ => return Err(unavailable()),
    };

    // The connection may have been revoked while the private host was waiting.
    let mut tx = pool.begin().await?;
    device::require(&mut tx, token, Some(p.connection_id)).await?;
    if p.session_id.is_none() && response["kind"] == "idle" {
        let ids:Vec<Uuid>=sqlx::query_scalar("SELECT id FROM mira_browser_profiles WHERE owner=$1 AND state<>'deleted' ORDER BY id LIMIT 5").bind(&owner).fetch_all(&mut *tx).await?;
        if ids.len() <= 4 {
            response["profiles"] = json!({"ownerId":owner,"profileIds":ids});
        }
    }
    tx.commit().await?;
    if let Some(session) = p.session_id
        && let Some(prompt) =
            crate::browser::windows::device_prompt(&owner, session, p.connection_id)
    {
        response["verification"] = prompt;
    }
    Ok(response)
}

pub(super) async fn navigate(
    pool: &PgPool,
    token: &str,
    input: Value,
) -> Result<Value, Error> {
    let command: crate::browser::windows::DeviceCommand = serde_json::from_value(input)?;
    let mut tx = pool.begin().await?;
    let (_, owner) = device::require(&mut tx, token, Some(command.connection_id)).await?;
    tx.commit().await?;
    crate::browser::windows::device(pool, &owner, command).await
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
