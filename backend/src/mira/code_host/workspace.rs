//! Private Unix listener shared with the Mira controller. Each operator run that opens the
//! checkout gets a workspace of its own, up to `WORKSPACES` at once, and the agents it
//! delegates to work in it. Bootstrap, public commands and code checks share the one network slot.
mod access;
mod seat;
mod session;
mod transport;

use super::{Engine, Target, main_binding};
use access::{Grant, Key};
use axum::http::StatusCode;
use homelab_workspace::{
    broker::{Busy, CWD, Holder, Reason, WORKSPACES},
    engine::{Duplex, guest::Guest},
    retained::Store,
};
use session::{Live, Settle};
use sqlx::PgPool;
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch},
    task::{self, JoinError, JoinSet},
    time::{self, Instant},
};
use uuid::Uuid;

const UNAVAILABLE: StatusCode = StatusCode::SERVICE_UNAVAILABLE;
const BUSY: StatusCode = StatusCode::CONFLICT;
/// How many recent closes the broker remembers, for a close repeated after a lost answer.
const REMEMBERED: usize = 16;

#[derive(Clone)]
struct Context {
    pool: PgPool,
    target: Arc<Target>,
    hash: String,
    engine: Engine,
    store: Arc<Store>,
    slot: Arc<Semaphore>,
}
struct Channel {
    stream: Duplex,
    stop: watch::Receiver<bool>,
    /// What to check in the guest before the call's slot is free again.
    settle: Settle,
    _permit: OwnedSemaphorePermit,
}
enum Action {
    Prepare,
    Snapshot(String),
    Network(homelab_workspace::broker::Network),
    /// One Mira checkout tool call.
    Tool,
    Close,
}
enum Reply {
    Json(StatusCode, Vec<u8>),
    Channel(Channel),
    Closed,
}
/// Why the broker refuses a request: a bare status, or a busy answer that says what the
/// request waits for.
enum Refusal {
    Status(StatusCode),
    Busy(Busy),
}
impl From<StatusCode> for Refusal {
    fn from(status: StatusCode) -> Self {
        Self::Status(status)
    }
}
fn busy(reason: Reason, holders: Vec<Holder>) -> Refusal {
    Refusal::Busy(Busy { reason, holders })
}
type ResultReply = Result<Reply, Refusal>;
struct Request {
    key: Key,
    action: Action,
    reply: oneshot::Sender<ResultReply>,
}
/// A request for a workspace, with the grant the broker read for it. A close from the run
/// that opened the workspace comes without one.
type Forwarded = (Request, Option<Grant>);

/// A workspace the host keeps for one operator run.
struct Seat {
    key: Key,
    conversation: Uuid,
    since: Instant,
    task: task::Id,
    queue: mpsc::Sender<Forwarded>,
}
impl Seat {
    fn holder(&self) -> Holder {
        Holder {
            run: self.key.run,
            seconds: self.since.elapsed().as_secs(),
        }
    }
    /// Hand `request` to the workspace's task, which serves its requests in turn.
    fn forward(&self, request: Request, grant: Option<Grant>) {
        if let Err(error) = self.queue.try_send((request, grant)) {
            // Too many requests wait for it, or it is closing.
            let (request, _) = error.into_inner();
            let _ = request.reply.send(Err(UNAVAILABLE.into()));
        }
    }
}

struct HostState {
    ctx: Context,
    /// By the run that opened each workspace.
    seats: HashMap<Uuid, Seat>,
    running: JoinSet<Option<bool>>,
    /// Whether each recently closed workspace saved and closed cleanly.
    closed: VecDeque<(Key, bool)>,
}
impl HostState {
    fn new(ctx: Context) -> Self {
        Self {
            ctx,
            seats: HashMap::new(),
            running: JoinSet::new(),
            closed: VecDeque::new(),
        }
    }
    async fn route(&mut self, request: Request, stop: &watch::Receiver<bool>) {
        let key = request.key;
        if matches!(&request.action, Action::Close) {
            // Finishing or blocking the task revokes permission to work. The same
            // lease can still close its own guest or collect its cleanup receipt.
            if let Some(seat) = self.seats.values().find(|seat| seat.key == key) {
                return seat.forward(request, None);
            }
            if let Some(&(_, saved)) =
                self.closed.iter().rev().find(|(closed, _)| *closed == key)
            {
                let result = saved.then_some(Reply::Closed).ok_or(UNAVAILABLE);
                let _ = request.reply.send(result.map_err(Refusal::from));
                return;
            }
        }
        let grant =
            match time::timeout(Duration::from_secs(10), access::grant(&self.ctx, key))
                .await
            {
                Ok(Ok(grant)) => grant,
                Ok(Err(status)) => return refuse(request, status.into()),
                Err(_) => return refuse(request, UNAVAILABLE.into()),
            };
        if matches!(&request.action, Action::Close) {
            // A prepare that failed before opening a guest has nothing to release.
            let result = if self.seats.contains_key(&key.run) {
                Err(BUSY.into())
            } else {
                Ok(Reply::Closed)
            };
            let _ = request.reply.send(result);
            return;
        }
        // A delegated run works in the workspace of the run its assignment came from.
        if let Some(seat) = self.seats.get(&grant.workspace.run) {
            return seat.forward(request, Some(grant));
        }
        let refusal = if !matches!(&request.action, Action::Prepare) {
            BUSY.into()
        } else if grant.workspace != key {
            busy(Reason::Unopened, vec![])
        } else {
            match self.admit(&grant).await {
                Ok(()) => return self.open(request, grant, stop),
                Err(refusal) => refusal,
            }
        };
        refuse(request, refusal);
    }
    /// Whether a workspace may open for `grant`'s run now.
    async fn admit(&self, grant: &Grant) -> Result<(), Refusal> {
        if sqlx::query_scalar::<_, Uuid>(crate::mira::executor::DRAIN)
            .fetch_optional(&self.ctx.pool)
            .await
            .map_err(|_| UNAVAILABLE)?
            .is_some()
        {
            return Err(busy(Reason::Draining, vec![]));
        }
        let mut seats = self.seats.values().collect::<Vec<_>>();
        seats.sort_by_key(|seat| seat.since);
        // A workspace saves the conversation's edits when it closes, so another one on the
        // conversation would start without them.
        if let Some(seat) = seats.iter().find(|s| s.conversation == grant.conversation) {
            return Err(busy(Reason::Conversation, vec![seat.holder()]));
        }
        if seats.len() >= WORKSPACES {
            let holders = seats.iter().map(|seat| seat.holder()).collect();
            return Err(busy(Reason::Full, holders));
        }
        Ok(())
    }
    fn open(&mut self, request: Request, grant: Grant, stop: &watch::Receiver<bool>) {
        let key = request.key;
        let conversation = grant.conversation;
        let (queue, incoming) = mpsc::channel(16);
        let task = self
            .running
            .spawn(seat::serve(
                self.ctx.clone(),
                grant,
                request,
                incoming,
                stop.clone(),
            ))
            .id();
        self.seats.insert(
            key.run,
            Seat {
                key,
                conversation,
                since: Instant::now(),
                task,
                queue,
            },
        );
    }
    fn ended(&mut self, joined: Result<(task::Id, Option<bool>), JoinError>) {
        let task = match &joined {
            Ok((task, _)) => *task,
            Err(error) => error.id(),
        };
        let Some(run) = self
            .seats
            .iter()
            .find_map(|(run, seat)| (seat.task == task).then_some(*run))
        else {
            return;
        };
        let Some(seat) = self.seats.remove(&run) else {
            return;
        };
        match joined {
            Ok((_, Some(saved))) => {
                if self.closed.len() >= REMEMBERED {
                    self.closed.pop_front();
                }
                self.closed.push_back((seat.key, saved));
            }
            Ok((_, None)) => {}
            Err(_) => tracing::error!("A Main workspace stopped unexpectedly"),
        }
    }
    async fn run(
        mut self,
        mut incoming: mpsc::Receiver<Request>,
        mut stop: watch::Receiver<bool>,
    ) {
        // Every workspace stops with the broker, however it stops.
        let (halt, halted) = watch::channel(false);
        let mut sweep = time::interval(Duration::from_secs(3600));
        loop {
            tokio::select! {
                biased;
                _=async {let _=stop.wait_for(|s|*s).await;}=>break,
                Some(joined)=self.running.join_next_with_id()=>self.ended(joined),
                item=incoming.recv()=>{
                    let Some(request)=item else {break};
                    if !request.reply.is_closed(){
                        self.route(request,&halted).await;
                    }
                },
                _=sweep.tick()=>{if self.seats.is_empty() && self.ctx.store.sweep().is_err(){tracing::warn!("Main workspace retention sweep failed")}},
            }
        }
        halt.send_replace(true);
        // Requests that wait now are answered as unavailable rather than after every close.
        drop(incoming);
        while let Some(joined) = self.running.join_next_with_id().await {
            self.ended(joined);
        }
    }
}
fn refuse(request: Request, refusal: Refusal) {
    let _ = request.reply.send(Err(refusal));
}
pub(super) use transport::Broker;
