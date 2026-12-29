//! Volatile display state. Only this host's running process can publish to its console.
use super::{lease::Lease, stream::Endpoint};
use crate::{Error, browser::live, mira::socket};
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgPool;
use std::{
    collections::HashMap,
    fs, io,
    os::unix::fs::DirBuilderExt,
    sync::{Arc, Mutex},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::UnixStream,
    sync::Semaphore,
    time::{Duration, Instant, timeout},
};
use uuid::Uuid;

struct View {
    windows: Option<super::viewer::Queue>,
    human: Option<Uuid>,
    endpoint: Arc<Endpoint>,
    epoch: Option<Uuid>,
    read: Option<Instant>,
    tabs: Option<Value>,
    seen: Option<Instant>,
}
#[derive(Clone, Default)]
pub(super) struct Displays(Arc<Mutex<HashMap<Uuid, Arc<Mutex<View>>>>>);
pub(super) struct SessionView {
    process: Uuid,
    displays: Displays,
    view: Arc<Mutex<View>>,
}
impl Drop for SessionView {
    fn drop(&mut self) {
        self.view.lock().expect("display view").endpoint.retire();
        self.displays
            .0
            .lock()
            .expect("display registry")
            .remove(&self.process);
    }
}
impl Displays {
    pub(super) fn submit(
        &self,
        initial: &live::Route,
        request: Arc<super::viewer::Request>,
    ) -> Result<super::viewer::ResultReceiver, Error> {
        let entries = self.0.lock().expect("display registry");
        let mut view = entries
            .get(&initial.process)
            .ok_or_else(super::lost)?
            .lock()
            .expect("display view");
        view.windows
            .as_mut()
            .ok_or_else(super::lost)?
            .submit(request, initial)
    }
    pub(super) fn register(
        &self,
        l: &Lease,
        endpoint: Arc<Endpoint>,
        windows: Option<super::viewer::Queue>,
    ) -> SessionView {
        let view = Arc::new(Mutex::new(View {
            windows,
            human: None,
            endpoint,
            epoch: None,
            read: None,
            tabs: None,
            seen: None,
        }));
        self.0
            .lock()
            .expect("display registry")
            .insert(l.id, view.clone());
        SessionView {
            process: l.id,
            displays: self.clone(),
            view,
        }
    }
}
impl SessionView {
    pub(super) fn operator(&self) -> Option<super::operator::Viewer> {
        let v = self.view.lock().expect("display view");
        if v.windows.is_some() {
            let epoch = v.human?;
            if v.seen.is_none_or(|t| t.elapsed() >= Duration::from_secs(3)) {
                return None;
            }
            Some(super::operator::Viewer {
                id: epoch,
                epoch,
                recipient: None,
            })
        } else {
            v.endpoint.control.current()
        }
    }
    pub(super) fn requested(&self) -> bool {
        let v = self.view.lock().expect("display view");
        v.endpoint.viewing()
            || v.seen.is_some_and(|t| t.elapsed() < Duration::from_secs(3))
    }
    pub(super) fn publish(
        &self,
        strip: crate::browser::console::Tabs,
        epoch: Option<Uuid>,
    ) {
        let mut v = self.view.lock().expect("display view");
        v.epoch = epoch;
        v.read = Some(Instant::now());
        v.tabs = Some(serde_json::json!(strip));
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    owner: String,
    access_id: Uuid,
    epoch: Option<Uuid>,
    workspace: Option<bool>,
    clipboard: Option<crate::browser::Clipboard>,
    input_only: Option<bool>,
    claim_input: Option<bool>,
    recipient: Option<Uuid>,
}
async fn respond(
    sock: UnixStream,
    db: &PgPool,
    host: Uuid,
    displays: Displays,
    devices: super::desktop::Devices,
) -> Result<(), Error> {
    let mut sock = BufReader::new(sock);
    let mut line = vec![];
    let n = timeout(
        Duration::from_secs(2),
        (&mut sock).take(65537).read_until(b'\n', &mut line),
    )
    .await
    .map_err(|_| super::lost())?
    .map_err(super::unavailable)?;
    if n > 65_536 || line.last() != Some(&b'\n') || !sock.buffer().is_empty() {
        return Err(super::lost());
    }
    let req: Request = serde_json::from_slice(&line)?;
    if req.workspace == Some(false)
        || req.owner.is_empty()
        || req.input_only == Some(false)
        || (req.claim_input.is_some() && req.input_only != Some(true))
        || req.input_only.is_some() && req.workspace.is_some()
        || req.recipient.is_some() && req.input_only.is_none()
        || req.workspace.is_some() && req.clipboard.is_some()
    {
        return Err(super::lost());
    }
    let mut q = live::QueryParams::new(req.access_id, req.epoch);
    if req.input_only == Some(true) {
        q.set_input(req.recipient, req.claim_input == Some(true));
    }
    let route = timeout(Duration::from_secs(2), live::route(db, &req.owner, &q))
        .await
        .map_err(|_| super::lost())??;
    if route.host != host {
        return Err(super::lost());
    }
    let entry = displays
        .0
        .lock()
        .expect("display registry")
        .get(&route.process)
        .cloned()
        .ok_or_else(super::lost)?;
    let endpoint = entry.lock().expect("display view").endpoint.clone();
    let reply = if let Some(command) = req.clipboard {
        if !route.input {
            return Err(super::lost());
        }
        let epoch = req.epoch.ok_or_else(super::lost)?;
        tokio::select! {
            biased;
            _=sock.read_u8()=>return Err(super::lost()),
            result=endpoint.control.clipboard(epoch,command)=>result?,
        }
    } else if req.workspace.is_none() {
        return endpoint.view(sock, db, &req.owner, &q, &route).await;
    } else {
        let mut v = entry.lock().expect("display view");
        v.seen = Some(Instant::now());
        // The operator of a Windows session has file controls beside Mira's work too.
        v.human = if route.input { req.epoch } else { None };
        if v.epoch == req.epoch
            && v.read.is_some_and(|t| t.elapsed() < Duration::from_secs(3))
        {
            let mut tabs = v.tabs.clone().unwrap_or(Value::Null);
            if route.control
                && route.desktop.is_none()
                && tabs.is_object()
                && let Some(id) = devices.available_pc(&req.owner)
            {
                tabs["readyComputerId"] = serde_json::json!(id);
            }
            tabs
        } else {
            Value::Null
        }
    };
    if timeout(Duration::from_secs(2), live::route(db, &req.owner, &q))
        .await
        .map_err(|_| super::lost())??
        != route
    {
        return Err(super::lost());
    }
    let mut reply = serde_json::to_vec(&reply)?;
    reply.push(b'\n');
    timeout(Duration::from_secs(2), sock.get_mut().write_all(&reply))
        .await
        .map_err(|_| super::lost())?
        .map_err(super::unavailable)?;
    Ok(())
}
pub(super) struct Listener {
    socket: tokio::net::UnixListener,
    _file: socket::SocketFile,
}
impl Listener {
    pub(super) async fn bind(host: Uuid) -> Result<Self, Error> {
        let root = live::root()?;
        let dir = root.join(".browser-live");
        match fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(super::unavailable(e)),
        }
        let (socket, file) = socket::listen(&dir.join(format!("{host}.sock")))
            .await
            .map_err(super::unavailable)?;
        Ok(Self {
            socket,
            _file: file,
        })
    }
    pub(super) async fn serve(
        &self,
        pool: &PgPool,
        host: Uuid,
        views: &Displays,
        devices: &super::desktop::Devices,
    ) -> Result<(), Error> {
        let slots = Arc::new(Semaphore::new(16));
        let mut clients = tokio::task::JoinSet::new();
        loop {
            let (sock, _) = self.socket.accept().await.map_err(super::unavailable)?;
            while clients.try_join_next().is_some() {}
            if let Ok(permit) = slots.clone().try_acquire_owned() {
                let db = pool.clone();
                let views = views.clone();
                let devices = devices.clone();
                clients.spawn(async move {
                    let _permit = permit;
                    let _ = respond(sock, &db, host, views, devices).await;
                });
            }
        }
    }
}
