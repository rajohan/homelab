//! Device-only downloads belong to the waiting HTTP request and never enter chat storage.
use super::{lease::Lease, lost};
use crate::{
    Error,
    browser::{commands, live},
    mira::socket,
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::{
    net::UnixListener,
    sync::oneshot,
    time::{Duration, timeout},
};
use uuid::Uuid;

struct Binding {
    process: Uuid,
    access: Uuid,
    epoch: Uuid,
}
impl Binding {
    fn matches(&self, lease: &Lease, epoch: Uuid) -> bool {
        self.process == lease.id && self.access == lease.access && self.epoch == epoch
    }
}
#[derive(Clone, Default)]
pub(super) struct Downloads(Arc<Mutex<HashMap<Uuid, Waiting>>>);
struct Waiting {
    binding: Binding,
    reply: oneshot::Sender<Vec<u8>>,
}
struct Pending(Downloads, Uuid);
impl Drop for Pending {
    fn drop(&mut self) {
        self.0.0.lock().expect("browser downloads").remove(&self.1);
    }
}
impl Downloads {
    fn reserve(
        &self,
        binding: Binding,
    ) -> Result<(Pending, oneshot::Receiver<Vec<u8>>), Error> {
        let mut map = self.0.lock().expect("browser downloads");
        if map.len() >= 8 {
            return Err(lost());
        }
        let id = Uuid::new_v4();
        let (reply, rx) = oneshot::channel();
        map.insert(id, Waiting { binding, reply });
        Ok((Pending(self.clone(), id), rx))
    }
    pub(super) fn waiting(&self, id: Uuid, l: &Lease, epoch: Uuid) -> bool {
        self.0
            .lock()
            .expect("browser downloads")
            .get(&id)
            .is_some_and(|w| !w.reply.is_closed() && w.binding.matches(l, epoch))
    }
    pub(super) fn deliver(&self, id: Uuid, l: &Lease, epoch: Uuid, bytes: Vec<u8>) {
        let mut map = self.0.lock().expect("browser downloads");
        if map.get(&id).is_some_and(|w| w.binding.matches(l, epoch))
            && let Some(w) = map.remove(&id)
        {
            let _ = w.reply.send(bytes);
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct File {
    name: String,
    origin: String,
    observation_id: Uuid,
    #[serde(rename = "ref")]
    reference: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Request {
    owner: Uuid,
    access_id: Uuid,
    process_id: Uuid,
    epoch: Uuid,
    download: File,
}
#[derive(Clone)]
struct Host {
    db: PgPool,
    host: Uuid,
    downloads: Downloads,
    devices: super::desktop::Devices,
    displays: super::display::Displays,
}
impl Host {
    async fn download(self, req: Request) -> Result<Vec<u8>, Error> {
        let owner = req.owner.to_string();
        let q = live::QueryParams::new(req.access_id, Some(req.epoch));
        let route = live::route(&self.db, &owner, &q).await?;
        if !route.input || route.host != self.host || route.process != req.process_id {
            return Err(lost());
        }
        let binding = Binding {
            process: req.process_id,
            access: req.access_id,
            epoch: req.epoch,
        };
        let (pending, rx) = self.downloads.reserve(binding)?;
        let d = req.download;
        commands::enqueue_device(&self.db,&owner,req.access_id,req.epoch,pending.1,json!({"method":"download","name":d.name,"origin":d.origin,"input":{"ref":d.reference,"observationId":d.observation_id}})).await?;
        let bytes = rx.await.map_err(|_| lost())?;
        if live::route(&self.db, &owner, &q).await? != route {
            return Err(lost());
        }
        Ok(bytes)
    }
}
async fn download(State(host): State<Host>, Json(req): Json<Request>) -> Response {
    match timeout(Duration::from_secs(30), host.download(req)).await {
        Ok(Ok(bytes)) => (
            [
                (header::CACHE_CONTROL, "no-store"),
                (header::CONTENT_TYPE, "application/octet-stream"),
            ],
            bytes,
        )
            .into_response(),
        _ => StatusCode::CONFLICT.into_response(),
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DevicePoll {
    owner: Uuid,
    device_id: Uuid,
    poll: crate::companion::browser::Poll,
}
async fn poll(State(host): State<Host>, Json(req): Json<DevicePoll>) -> Response {
    let connection = req.poll.connection_id;
    let owner = req.owner.to_string();
    let live = || async {
        sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM mira_computers WHERE owner=$1 AND id=$2 AND connection_id=$3 AND state='paired' AND expires_at>clock_timestamp() AND connection_expires_at>clock_timestamp())")
            .bind(&owner).bind(req.device_id).bind(connection).fetch_one(&host.db).await
    };
    let exchange = async {
        if !live().await? {
            return Err(lost());
        }
        let response = host.devices.poll(&owner, req.device_id, req.poll).await?;
        if response["kind"] == "work" && !live().await? {
            return Err(lost());
        }
        Ok(response)
    };
    match timeout(Duration::from_secs(5), exchange).await {
        Ok(Ok(response)) => Json(response).into_response(),
        _ => StatusCode::CONFLICT.into_response(),
    }
}
async fn observation(
    State(host): State<Host>,
    Json(key): Json<crate::browser::preview::Binding>,
) -> Response {
    crate::browser::preview::from_host(&host.db, host.host, key).await
}

async fn viewer(
    State(host): State<Host>,
    Json(request): Json<super::viewer::Request>,
) -> Response {
    match timeout(
        crate::browser::viewer::RESPONSE_TIMEOUT,
        request.submit(&host.db, host.host, &host.displays),
    )
    .await
    {
        Ok(Ok(bytes)) => (
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            bytes,
        )
            .into_response(),
        Ok(Err(e)) => e.0.into_response(),
        Err(_) => StatusCode::GATEWAY_TIMEOUT.into_response(),
    }
}
pub(super) async fn serve(
    db: &PgPool,
    host: Uuid,
    downloads: Downloads,
    devices: super::desktop::Devices,
    displays: super::display::Displays,
) -> Result<(), Error> {
    let path = live::root()?
        .join(".browser-live")
        .join(format!("{host}.pc"));
    let (listener, _file): (UnixListener, _) =
        socket::listen(&path).await.map_err(super::unavailable)?;
    let router = Router::new()
        .route(
            "/device-download",
            post(download).layer(DefaultBodyLimit::max(8192)),
        )
        .route("/viewer", post(viewer).layer(DefaultBodyLimit::max(65536)))
        .route(
            "/observation",
            post(observation).layer(DefaultBodyLimit::max(2048)),
        )
        .route("/device", post(poll).layer(DefaultBodyLimit::max(3 << 20)))
        .layer(axum::middleware::from_fn(crate::logging::request))
        .with_state(Host {
            db: db.clone(),
            host,
            downloads,
            devices,
            displays,
        });
    axum::serve(listener, router)
        .await
        .map_err(super::unavailable)
}
