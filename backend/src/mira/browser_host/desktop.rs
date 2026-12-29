//! Outbound-only Windows transport. A dispatched operation can receive one reply on the same connection.
use super::lost;
use crate::{Error, companion::browser::Poll};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex},
};
use tokio::sync::{Notify, oneshot};
use tokio::time::{Duration, Instant, timeout, timeout_at};
use uuid::Uuid;

struct Work {
    id: Uuid,
    body: Value,
    delivered_to: Option<Uuid>,
    reply: oneshot::Sender<Option<Value>>,
}
struct Session {
    access: Uuid,
    pending: Option<Work>,
    last_receipt: Option<(Uuid, Uuid)>,
}
struct State {
    seen: Instant,
    ready: bool,
    polling: bool,
    session: Option<Session>,
}
struct Device {
    owner: String,
    device: Uuid,
    connection: Uuid,
    state: Mutex<State>,
    wake: Notify,
}
impl Device {
    fn retire(&self) {
        let mut state = self.state.lock().expect("device state");
        state.ready = false;
        state.session = None;
        self.wake.notify_one();
    }
    fn exchange(&self, state: &mut State, poll: &mut Poll) -> Option<Value> {
        let Some(session) = state.session.as_mut() else {
            return (poll.session_id.is_some() || poll.reply.is_some())
                .then(|| json!({"kind":"close"}));
        };
        if !poll.ready || poll.session_id.is_some_and(|s| s != session.access) {
            state.session = None;
            state.ready = false;
            return Some(json!({"kind":"close"}));
        }
        if let Some(reply) = poll.reply.take()
            && !(poll.session_id == Some(session.access)
                && session.last_receipt == Some((poll.poll_id, reply.id)))
        {
            if !session
                .pending
                .as_ref()
                .is_some_and(|w| w.id == reply.id && w.delivered_to.is_some())
                || poll.session_id != Some(session.access)
            {
                state.session = None;
                state.ready = false;
                return Some(json!({"kind":"close"}));
            }
            let work = session.pending.take().expect("matched outstanding command");
            session.last_receipt = Some((poll.poll_id, reply.id));
            // A matching negative reply settles this command. A stale viewer may refresh its
            // frame while the same authorized session continues serving other requests.
            let result = reply.ok.then(|| reply.result.unwrap_or(Value::Null));
            if work.reply.send(result).is_err() {
                state.session = None;
                state.ready = false;
                return Some(json!({"kind":"close"}));
            }
            return None;
        }
        let work = session.pending.as_mut()?;
        if !work.reply.is_closed()
            && work.delivered_to.is_none_or(|id| id == poll.poll_id)
            && (poll.session_id == Some(session.access)
                || work.body["method"] == "initialize")
        {
            // A transport retry receives the same dispatch only for the same poll.
            // A new poll must acknowledge the command before another can be issued.
            work.delivered_to = Some(poll.poll_id);
            state.seen = Instant::now();
            return Some(
                json!({"kind":"work","id":work.id,"sessionId":session.access,"body":work.body}),
            );
        }
        // A second poll without the result cannot establish whether the command ran.
        state.session = None;
        state.ready = false;
        Some(json!({"kind":"close"}))
    }
}

#[derive(Default, Clone)]
pub(super) struct Devices(Arc<Mutex<HashMap<Uuid, Arc<Device>>>>);
struct Polling(Arc<Device>);
impl Drop for Polling {
    fn drop(&mut self) {
        self.0.state.lock().expect("device state").polling = false;
    }
}
impl Devices {
    fn connection(
        &self,
        owner: &str,
        device: Uuid,
        connection: Uuid,
    ) -> Result<Arc<Device>, Error> {
        let mut entries = self.0.lock().expect("desktop connections");
        if let Some(found) = entries.get(&connection) {
            if found.owner != owner || found.device != device {
                return Err(lost());
            }
            return Ok(found.clone());
        }
        entries.retain(|_, v| {
            if v.device == device {
                v.retire();
                false
            } else {
                true
            }
        });
        let d = Arc::new(Device {
            owner: owner.into(),
            device,
            connection,
            wake: Notify::new(),
            state: Mutex::new(State {
                seen: Instant::now(),
                ready: false,
                polling: false,
                session: None,
            }),
        });
        entries.insert(connection, d.clone());
        Ok(d)
    }
    pub async fn poll(
        &self,
        owner: &str,
        device: Uuid,
        mut poll: Poll,
    ) -> Result<Value, Error> {
        if !poll.valid() {
            return Err(lost());
        }
        let d = self.connection(owner, device, poll.connection_id)?;
        {
            let mut state = d.state.lock().expect("device state");
            if state.polling {
                return Err(lost());
            }
            state.seen = Instant::now();
            state.ready = poll.ready
                && poll.session_id.is_none_or(|id| {
                    state.session.as_ref().is_some_and(|s| s.access == id)
                });
            if let Some(dispatch) = d.exchange(&mut state, &mut poll) {
                return Ok(dispatch);
            }
            state.polling = true;
        }
        let _waiting = Polling(d.clone());
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let elapsed = timeout_at(deadline, d.wake.notified()).await.is_err();
            let mut state = d.state.lock().expect("device state");
            if let Some(dispatch) = d.exchange(&mut state, &mut poll) {
                return Ok(dispatch);
            }
            // A previous poll may have picked up work before consuming its notification.
            // Keep this poll available for the next command instead of sending the PC to sleep.
            if elapsed {
                return Ok(json!({"kind":"idle"}));
            }
        }
    }
    fn available(&self, owner: &str) -> Option<Arc<Device>> {
        let entries = self.0.lock().expect("desktop connections");
        let mut ready = entries.values().filter(|d| {
            let s = d.state.lock().expect("device state");
            d.owner == owner
                && s.ready
                && s.session.is_none()
                && s.seen.elapsed() < Duration::from_secs(6)
        });
        let device = ready.next()?.clone();
        if ready.next().is_some() {
            return None;
        }
        Some(device)
    }
    pub fn available_pc(&self, owner: &str) -> Option<Uuid> {
        self.available(owner).map(|d| d.device)
    }
    pub fn reserve(
        &self,
        owner: &str,
        access: Uuid,
        target: Option<Uuid>,
    ) -> Option<Link> {
        let device = self.available(owner)?;
        if target.is_some_and(|id| device.device != id) {
            return None;
        }
        let mut s = device.state.lock().expect("device state");
        if !s.ready || s.session.is_some() || s.seen.elapsed() >= Duration::from_secs(6) {
            return None;
        }
        s.session = Some(Session {
            access,
            pending: None,
            last_receipt: None,
        });
        drop(s);
        Some(Link {
            device,
            access,
            late_sample: None,
        })
    }
    pub fn expire(&self) {
        self.0.lock().expect("desktop connections").retain(|_, d| {
            let mut state = d.state.lock().expect("device state");
            // The PC cannot poll while handling a dispatch. Link::send owns its
            // response deadline and retires the device if the reply never arrives.
            let awaiting_reply = state
                .session
                .as_ref()
                .and_then(|session| session.pending.as_ref())
                .is_some_and(|work| {
                    work.delivered_to.is_some() && !work.reply.is_closed()
                });
            if state.seen.elapsed() < Duration::from_secs(15) || awaiting_reply {
                return true;
            }
            state.ready = false;
            state.session = None;
            d.wake.notify_one();
            false
        });
    }
}
/// The session task owns this handle. Cancelling it fences pending work and tells the PC to close its window.
pub(super) struct Link {
    device: Arc<Device>,
    access: Uuid,
    // Keep at most one delayed sample in flight. A retry can acknowledge its
    // original poll without dispatching it again or racing a later command.
    late_sample: Option<(Instant, oneshot::Receiver<Option<Value>>)>,
}
impl Link {
    pub fn device_id(&self) -> Uuid {
        self.device.device
    }
    pub fn connection(&self) -> Uuid {
        self.device.connection
    }
    pub fn alive(&self) -> bool {
        self.device
            .state
            .lock()
            .expect("device state")
            .session
            .as_ref()
            .is_some_and(|s| s.access == self.access)
    }
    // Drain a late observation before admitting another RPC, including control
    // changes made by the periodic poll. Never reuse the old payload.
    pub fn ready(&mut self) -> io::Result<bool> {
        if let Some((deadline, rx)) = &mut self.late_sample {
            use oneshot::error::TryRecvError;
            match rx.try_recv() {
                Ok(_) => self.late_sample = None,
                Err(TryRecvError::Closed) => return Err(io::ErrorKind::BrokenPipe.into()),
                Err(TryRecvError::Empty) if Instant::now() < *deadline => {
                    return Ok(false);
                }
                Err(TryRecvError::Empty) => {
                    self.device.retire();
                    return Err(io::ErrorKind::TimedOut.into());
                }
            }
        }
        Ok(true)
    }
    pub async fn send(
        &mut self,
        method: &str,
        params: Value,
        limit: Duration,
    ) -> io::Result<Option<Value>> {
        if !self.ready()? {
            return Ok(None);
        }
        let sample = method == "preview"
            || (method == "workspace" && params.get("input").is_none());
        let (tx, mut rx) = oneshot::channel();
        {
            let mut state = self.device.state.lock().expect("device state");
            let s = state
                .session
                .as_mut()
                .filter(|s| s.access == self.access && s.pending.is_none())
                .ok_or(io::ErrorKind::NotConnected)?;
            s.pending = Some(Work {
                id: Uuid::new_v4(),
                body: json!({"method":method,"params":params}),
                delivered_to: None,
                reply: tx,
            });
        }
        self.device.wake.notify_one();
        match timeout(limit, &mut rx).await {
            Ok(Ok(result)) => Ok(result),
            Ok(Err(_)) => Err(io::ErrorKind::BrokenPipe.into()),
            Err(_) if sample => {
                // Allow the companion's bounded transport retry to finish. Never
                // replay input or extend the underlying session/authorization.
                self.late_sample = Some((Instant::now() + Duration::from_secs(14), rx));
                Ok(None)
            }
            Err(_) => {
                tracing::warn!(method = %method, "Windows browser companion timed out");
                self.device.retire();
                Err(io::ErrorKind::TimedOut.into())
            }
        }
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        let mut state = self.device.state.lock().expect("device state");
        if state
            .session
            .as_ref()
            .is_some_and(|s| s.access == self.access)
        {
            state.session = None;
            state.ready = false;
            self.device.wake.notify_one();
        }
    }
}
