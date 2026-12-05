//! Transfer only the bytes selected in this conversation and this browser observation.
use super::{channel::Channel, lease::Lease, lost, unavailable};
use crate::{
    Error, attachments,
    browser::{commands::confirm_element, grants},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use tokio::time::{Duration, Instant};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    size: usize,
    sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    offset: usize,
    data: String,
}
pub(super) struct Observation {
    epoch: Uuid,
    expires: Instant,
    frame: Value,
}
#[derive(Default)]
pub(super) struct Transfers {
    observation: Option<Observation>,
    downloads: u8,
    bytes: usize,
}
impl Transfers {
    pub fn pending_gesture(&self) -> bool {
        self.observation
            .as_ref()
            .is_some_and(|o| o.frame.get("fileRequest").is_some())
    }
    pub fn preview(
        &mut self,
        epoch: Uuid,
        human: bool,
        frame: Value,
        notice: Option<Uuid>,
        start: Instant,
    ) -> Result<Value, Error> {
        if let Some(o) = &self.observation
            && o.frame.get("fileRequest").is_some()
            && o.frame["observationId"] == frame["observationId"]
        {
            let request = &o.frame["fileRequest"];
            if !human
                || o.epoch != epoch
                || Instant::now() >= o.expires
                || notice.is_none()
                || request["id"] != json!(notice)
                || request["expiresAt"]
                    .as_str()
                    .and_then(|s| s.parse::<chrono::DateTime<chrono::Utc>>().ok())
                    .is_none_or(|t| t <= chrono::Utc::now())
                || o.frame["url"] != frame["url"]
                || o.frame["refs"] != frame["refs"]
            {
                return Err(lost());
            }
            // Keep the server-bound recipient and both original expiration times.
            return Ok(o.frame.clone());
        }
        if notice.is_some() {
            return Err(lost());
        }
        self.observed(epoch, human, frame.clone(), start);
        Ok(frame)
    }
    pub fn observed(&mut self, epoch: Uuid, human: bool, frame: Value, start: Instant) {
        self.observation = Some(Observation {
            epoch,
            expires: start + Duration::from_secs(if human { 60 } else { 10 }),
            frame,
        })
    }
    pub fn clear_gesture(&mut self, id: Uuid) {
        if self
            .observation
            .as_ref()
            .is_some_and(|o| o.frame["fileRequest"]["id"] == json!(id))
        {
            self.clear();
        }
    }
    pub fn clear(&mut self) {
        self.observation = None;
    }
    pub fn consume(
        &mut self,
        l: &Lease,
        epoch: Uuid,
        payload: &Value,
        method: &str,
    ) -> Result<Instant, Error> {
        let o = self.observation.take().ok_or_else(lost)?;
        let origin = payload["origin"].as_str().ok_or_else(lost)?;
        if o.epoch != epoch || Instant::now() >= o.expires || origin.len() > 2048 {
            return Err(lost());
        }
        if let Some(grant) = o.frame.get("downloadGrant")
            && (grant["approval"] != payload["approval"] || grant["origin"] != origin)
        {
            return Err(lost());
        }
        confirm_element(
            &o.frame,
            &l.grant(),
            origin,
            &serde_json::from_value(payload["input"].clone())?,
            method,
        )?;
        Ok(o.expires)
    }
    pub async fn download(
        &mut self,
        io: &mut Channel,
        input: Value,
    ) -> Result<Vec<u8>, Error> {
        if self.downloads >= 16 {
            return Err(Error::precondition(
                "The browser download limit was reached.",
            ));
        }
        self.downloads += 1;
        let grant = if let Some(approval) = input.get("chatApproval") {
            json!({"chatOrigin":input["chatOrigin"],"chatApproval":approval})
        } else {
            json!({})
        };
        let head: Header = serde_json::from_value(
            io.request("downloadBegin", input)
                .await
                .map_err(unavailable)?,
        )?;
        if !(1..=attachments::LIMIT).contains(&head.size)
            || !homelab_workspace::valid_hash(&head.sha256)
            || self.bytes + head.size > 100 * 1024 * 1024
        {
            return Err(lost());
        }
        self.bytes += head.size;
        let mut bytes = Vec::with_capacity(head.size);
        while bytes.len() < head.size {
            let mut params = grant.clone();
            params["offset"] = json!(bytes.len());
            let part: Part = serde_json::from_value(
                io.request("downloadPart", params)
                    .await
                    .map_err(unavailable)?,
            )?;
            if part.offset != bytes.len()
                || part.data.len() > io.chunk_size().div_ceil(3) * 4
            {
                return Err(lost());
            }
            let chunk = STANDARD.decode(part.data).map_err(|_| lost())?;
            if chunk.is_empty()
                || chunk.len() > io.chunk_size()
                || bytes.len() + chunk.len() > head.size
            {
                return Err(lost());
            }
            bytes.extend_from_slice(&chunk);
        }
        if crate::ops::sha256(&bytes) != head.sha256 {
            return Err(lost());
        }
        accepted(io, "downloadFinish", grant).await?;
        Ok(bytes)
    }
}
async fn accepted(io: &mut Channel, method: &str, value: Value) -> Result<(), Error> {
    if io.request(method, value).await.map_err(unavailable)? != json!({"accepted":true}) {
        return Err(lost());
    }
    Ok(())
}
pub(super) async fn permitted_site(
    db: &mut PgConnection,
    l: &Lease,
) -> Result<Option<Value>, Error> {
    let found: Option<(String,Uuid)> = sqlx::query_as("SELECT g.download_origin,g.download_approval FROM mira_browser_access g JOIN mira_runs r ON r.id=g.run_id AND r.owner=g.owner AND r.lease_token=g.run_lease WHERE g.id=$1 AND g.owner=$2 AND g.download_origin IS NOT NULL AND g.download_approval IS NOT NULL AND g.state='active' AND g.mode='control' AND r.manual AND r.automation_id IS NULL AND r.state='running' AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp()")
        .bind(l.access).bind(&l.owner).fetch_optional(db).await?;
    Ok(found.map(|(origin, approval)| json!({"origin":origin,"approval":approval})))
}
pub(super) async fn approval(
    db: &mut PgConnection,
    l: &Lease,
    payload: &Value,
) -> Result<(), Error> {
    let origin = payload["origin"].as_str().ok_or_else(lost)?;
    let approval: Uuid = serde_json::from_value(payload["approval"].clone())?;
    if permitted_site(db, l).await? != Some(json!({"origin":origin,"approval":approval}))
    {
        return Err(lost());
    }
    Ok(())
}
pub(super) async fn upload(
    pool: &PgPool,
    l: &Lease,
    io: &mut Channel,
    payload: &Value,
    expires: Instant,
) -> Result<Value, Error> {
    let file = &payload["file"];
    let mut tx = pool.begin().await?;
    l.authority(&mut tx).await?;
    if !grants::choices(&mut tx, &l.owner, l.chat)
        .await?
        .contains(file)
    {
        return Err(lost());
    }
    tx.commit().await?;
    let id: Uuid = serde_json::from_value(file["id"].clone())?;
    let size: i32 = serde_json::from_value(file["size"].clone())?;
    let hash = file["sha256"].as_str().ok_or_else(lost)?;
    let bytes = attachments::verified_bytes(id, size, hash).await?;
    accepted(io,"uploadBegin",json!({"input":payload["input"],"file":{"name":file["name"],"size":size,"sha256":hash}})).await?;
    for (i, part) in bytes.chunks(io.chunk_size()).enumerate() {
        accepted(
            io,
            "uploadPart",
            json!({"offset":i*io.chunk_size(),"data":STANDARD.encode(part)}),
        )
        .await?;
    }
    if Instant::now() >= expires {
        return Err(lost());
    }
    let result = io
        .request("uploadFinish", json!({}))
        .await
        .map_err(unavailable)?;
    if result != json!({"effect":"unverified"}) {
        return Err(lost());
    }
    Ok(result)
}
