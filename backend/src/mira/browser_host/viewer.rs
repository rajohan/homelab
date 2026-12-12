//! The session actor serializes Windows UI operations with Mira commands, including multipart transfers.
use super::{channel::Channel, lease::Lease, lost};
use crate::{
    Error,
    browser::{live, view_contract},
};
use axum::body::Bytes;
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgPool;
use std::sync::{Arc, Weak};
use tokio::sync::{mpsc, watch};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Request {
    owner: Uuid,
    access_id: Uuid,
    epoch: Option<Uuid>,
    request: Value,
}
type Delivery = watch::Sender<Option<Bytes>>;
pub(super) type ResultReceiver = watch::Receiver<Option<Bytes>>;
type FrameKey = (Option<Uuid>, Option<Uuid>);

pub(super) struct Queue {
    jobs: mpsc::Sender<Pending>,
    preview: Option<(FrameKey, Weak<Delivery>)>,
}
impl Queue {
    pub(super) fn new() -> (Self, mpsc::Receiver<Pending>) {
        let (jobs, inbox) = mpsc::channel(8);
        (
            Self {
                jobs,
                preview: None,
            },
            inbox,
        )
    }
    pub(super) fn submit(
        &mut self,
        request: Arc<Request>,
        initial: &live::Route,
    ) -> Result<ResultReceiver, Error> {
        let key = (request.request["kind"] == "preview").then(|| {
            (
                request.epoch,
                request.request["previousFrame"]
                    .as_str()
                    .and_then(|s| s.parse::<Uuid>().ok()),
            )
        });
        // A session shares only an identical in-flight capture. No completed frame is retained.
        if let (Some(key), Some((active, weak))) = (key, &self.preview)
            && key == *active
            && let Some(delivery) = weak.upgrade()
            && delivery.borrow().is_none()
        {
            return Ok(delivery.subscribe());
        }
        let (delivery, result) = watch::channel(None);
        let done = Arc::new(delivery);
        let preview = key.map(|key| (key, Arc::downgrade(&done)));
        self.jobs
            .try_send(Pending {
                request,
                initial: initial.clone(),
                done,
            })
            .map_err(|_| Error::conflict("The Windows browser is busy."))?;
        self.preview = preview;
        Ok(result)
    }
}
pub(super) struct Pending {
    request: Arc<Request>,
    initial: live::Route,
    done: Arc<Delivery>,
}
impl Request {
    async fn route(&self, db: &PgPool, host: Uuid) -> Result<live::Route, Error> {
        if !view_contract::valid(&self.request) {
            return Err(lost());
        }
        let mut q = live::QueryParams::new(self.access_id, self.epoch);
        // The picture and the console of the tab on show need no input.
        if !matches!(self.request["kind"].as_str(), Some("preview" | "console")) {
            q.set_input(None, false);
        }
        let r = live::route(db, &self.owner.to_string(), &q).await?;
        if r.host != host || r.desktop.is_none() {
            return Err(lost());
        }
        Ok(r)
    }
    pub async fn submit(
        self,
        db: &PgPool,
        host: Uuid,
        displays: &super::display::Displays,
    ) -> Result<Bytes, Error> {
        let request = Arc::new(self);
        let initial = request.route(db, host).await?;
        let mut result = displays.submit(&initial, request.clone())?;
        let bytes = result
            .wait_for(Option::is_some)
            .await
            .ok()
            .and_then(|value| value.clone());
        if request.route(db, host).await? != initial {
            return Err(lost());
        }
        // A missed sample on the same authorized route is transient. The viewer
        // keeps the last frame but suspends input until a fresh one arrives.
        match bytes {
            Some(bytes) => Ok(bytes),
            None if request.request["kind"] == "preview" => Err(Error(
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                "The next browser frame is not ready.".into(),
            )),
            None => Err(lost()),
        }
    }
    fn operation(&self, device: Uuid) -> Result<(&'static str, Value), Error> {
        let mut params = self.request.clone();
        let object = params.as_object_mut().ok_or_else(lost)?;
        let kind = object.remove("kind").ok_or_else(lost)?;
        let method = match kind.as_str() {
            Some("preview") => "preview",
            Some("viewport") => "operatorViewport",
            Some("input") => "operatorInput",
            Some("clipboard") => "operatorClipboard",
            Some("foreground") => "operatorForeground",
            Some("embed")
                if object.remove("computerId") == Some(serde_json::json!(device)) =>
            {
                "operatorEmbed"
            }
            Some("context") => "operatorContext",
            Some("console") => "operatorConsole",
            Some("devtools") => "operatorDevTools",
            _ => return Err(lost()),
        };
        if matches!(
            method,
            "operatorInput" | "operatorForeground" | "operatorEmbed"
        ) {
            params["epoch"] = serde_json::json!(self.epoch.ok_or_else(lost)?);
        }
        Ok((method, params))
    }
}
impl Pending {
    pub async fn run(
        self,
        db: &PgPool,
        lease: &Lease,
        device: Uuid,
        channel: &mut Channel,
    ) {
        // Failure drops the sender; every waiting viewer then gets the same refusal.
        let _ = self.dispatch(db, lease, device, channel).await;
    }
    async fn dispatch(
        &self,
        db: &PgPool,
        lease: &Lease,
        device: Uuid,
        channel: &mut Channel,
    ) -> Result<(), Error> {
        if self.done.is_closed() {
            return Ok(());
        }
        let (method, params) = self.request.operation(device)?;
        let fence = if matches!(method, "preview" | "operatorConsole") {
            None
        } else {
            Some(crate::browser::console::try_input_fence(db, lease.access).await?)
        };
        if self.initial.process != lease.id
            || self.request.route(db, lease.host).await? != self.initial
            || self.done.is_closed()
        {
            return Err(lost());
        }
        let result = channel.request(method, params).await?;
        if let Some(tx) = fence {
            tx.commit().await?;
        }
        let bytes = serde_json::to_vec(&result)?;
        self.done.send(Some(bytes.into())).map_err(|_| lost())
    }
}
