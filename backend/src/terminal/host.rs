//! The terminal host owns the SSH identities. It verifies every operator with Auth
//! itself, so the dashboard web process alone can never open a shell.
use super::{
    config::{self, Target},
    pty::Pty,
    wire::{
        self, CloseReason, ErrorCode, HostReply, HostRequest, MAX_FRAME, Record,
        ServerMessage, SessionSummary, TargetSummary, frame,
    },
};
use crate::web::OperatorCheck;
use axum::http::StatusCode;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    error::Error as StdError,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tokio::{
    io::BufReader,
    net::{
        UnixStream,
        unix::{OwnedReadHalf, OwnedWriteHalf},
    },
    process::Child,
    sync::{Semaphore, watch},
    task::JoinSet,
    time::timeout,
};
use uuid::Uuid;

/// Output kept for a view that reconnects.
const RETAINED: usize = 256 * 1024;
const CHUNK: usize = 16 * 1024;
/// How long a disconnected shell waits for its view to return.
const GRACE: Duration = Duration::from_secs(120);
const PER_OPERATOR: usize = 8;
const TOTAL: usize = 32;
/// Running shells plus ended ones kept for the reconnection window.
const KEPT: usize = 64;
const LIVENESS: Duration = Duration::from_secs(15);
/// Consecutive unanswered Auth checks before shells are ended.
const OUTAGE: u32 = 4;
/// An attached shell locks when its operator has not used it for this many seconds,
/// unless `HOMELAB_TERMINAL_IDLE_TIMEOUT_SECONDS` says otherwise.
const IDLE: u64 = 15 * 60;
/// Latest audit records available for dashboard collection.
const JOURNAL: usize = 256;

/// What happened to shells, for the dashboard's operations audit. The terminal host
/// has no database, so the dashboard collects these records and stores them.
struct Journal {
    epoch: Uuid,
    records: Mutex<(u64, VecDeque<Record>)>,
}

impl Journal {
    fn new() -> Self {
        Self {
            epoch: Uuid::new_v4(),
            records: Mutex::new((0, VecDeque::new())),
        }
    }

    fn record(&self, session: &Session, action: &str, reason: &str) {
        let mut records = self.records.lock().expect("terminal journal");
        records.0 += 1;
        let sequence = records.0;
        if records.1.len() >= JOURNAL {
            records.1.pop_front();
        }
        records.1.push_back(Record {
            id: Uuid::now_v7(),
            sequence,
            session: session.id,
            owner: session.owner.clone(),
            target: session.target.id.clone(),
            action: action.to_owned(),
            reason: reason.to_owned(),
            at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs() as i64),
        });
    }

    fn after(&self, epoch: Option<Uuid>, after: u64) -> HostReply {
        let after = if epoch == Some(self.epoch) { after } else { 0 };
        let records = self.records.lock().expect("terminal journal");
        HostReply::Journal {
            epoch: self.epoch,
            records: records
                .1
                .iter()
                .filter(|record| record.sequence > after)
                .cloned()
                .collect(),
        }
    }
}

struct Host {
    config: config::Config,
    auth: OperatorCheck,
    sessions: Mutex<HashMap<Uuid, Arc<Session>>>,
    journal: Arc<Journal>,
    /// An attached shell locks when its operator has not used it for this long.
    idle: Duration,
    /// Serializes opening and attaching, so the limits and the one attached shell per
    /// sign-in hold under concurrent requests.
    attaching: Mutex<()>,
}

struct Session {
    id: Uuid,
    owner: String,
    login: String,
    target: Target,
    token: Mutex<String>,
    pty: Pty,
    journal: Arc<Journal>,
    state: Mutex<State>,
    /// Wakes views when output or session state changes.
    changes: watch::Sender<()>,
    /// Wakes the output pump when the attached view catches up.
    drained: watch::Sender<()>,
    /// Asks the output pump to end the SSH client.
    stop: watch::Sender<bool>,
}

/// A browser view and which of its connection attempts this is.
#[derive(Clone, Copy)]
struct Holder {
    view: Uuid,
    attempt: u32,
}

/// The view that took control and the first byte it should receive.
struct Attached {
    session: Arc<Session>,
    generation: u64,
    offset: u64,
    reset: bool,
}

/// What a view sends to attach to a running shell.
struct Resume {
    id: Uuid,
    offset: u64,
    size: (u16, u16),
    take: bool,
    holder: Holder,
}

#[derive(Default)]
struct State {
    buffer: VecDeque<u8>,
    /// Output offset of the first retained byte.
    start: u64,
    generation: u64,
    viewer: Option<u64>,
    /// The view and attempt that attached last. It holds the shell while `viewer` is set.
    holder: Option<Holder>,
    /// The latest attempt of each view that attached this shell, attached now or not.
    attempts: HashMap<Uuid, u32>,
    /// The view generation that lost input to another shell of the same sign-in, and
    /// the view that took it.
    switched: Option<(u64, Uuid)>,
    /// The view generation that was detached because its operator stopped using the
    /// shell. The shell keeps running and waits for a verified attach.
    locked: Option<u64>,
    /// When the attached operator last used the shell. Output never counts.
    active: Option<Instant>,
    delivered: u64,
    detached: Option<Instant>,
    /// The SSH client exited with this status.
    exit: Option<Option<i32>>,
    /// The host ended the shell.
    closed: Option<CloseReason>,
    /// A view was sent the final event. The shell stays resumable for the
    /// reconnection window in case the browser never received it.
    reported: bool,
    failures: u32,
}

impl State {
    fn running(&self) -> bool {
        self.exit.is_none() && self.closed.is_none()
    }

    fn expired(&self) -> bool {
        self.detached.is_some_and(|at| at.elapsed() > GRACE)
    }

    /// The shell has exited and nothing further can be resumed.
    fn over(&self) -> bool {
        self.exit.is_some() && (self.closed.is_some() || self.expired())
    }

    fn resumable(&self) -> bool {
        self.closed.is_none() && !self.over()
    }

    fn end(&self) -> u64 {
        self.start + self.buffer.len() as u64
    }
}

enum Next {
    Output(Vec<u8>),
    Event(ServerMessage),
    Idle,
}

fn failure(code: ErrorCode, message: &str) -> HostReply {
    HostReply::Error {
        code,
        message: message.to_owned(),
    }
}

impl Session {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("terminal session state")
    }

    fn append(&self, bytes: &[u8]) {
        let mut state = self.state();
        state.buffer.extend(bytes);
        let excess = state.buffer.len().saturating_sub(RETAINED);
        if excess > 0 {
            state.buffer.drain(..excess);
            state.start += excess as u64;
        }
        drop(state);
        self.changes.send_replace(());
    }

    /// Hold output while an attached view is behind, as a local terminal would.
    fn lagging(&self) -> bool {
        let state = self.state();
        state.viewer.is_some()
            && state.end().saturating_sub(state.delivered) >= (RETAINED - CHUNK) as u64
    }

    fn finish(&self, code: Option<i32>) {
        {
            let mut state = self.state();
            // A shell the host ended has its reason recorded already.
            if state.running() {
                let reason = match code {
                    Some(code) => format!("The shell exited with status {code}."),
                    None => "The shell was stopped by a signal.".to_owned(),
                };
                self.journal.record(self, "terminal.ended", &reason);
            }
            state.exit = Some(code);
        }
        self.changes.send_replace(());
    }

    /// Whether this call ended a shell that was still running.
    fn end(&self, reason: CloseReason) -> bool {
        let ended = {
            let mut state = self.state();
            // A view may have returned between the supervisor's scan and this lock.
            if matches!(reason, CloseReason::Expired) && !state.expired() {
                return false;
            }
            let running = state.running();
            if running {
                let (action, reason) = match reason {
                    CloseReason::SignedOut => (
                        "terminal.revoked",
                        "The dashboard sign-in ended, was revoked or could not be confirmed.",
                    ),
                    CloseReason::Expired => (
                        "terminal.ended",
                        "No view returned to the shell within the reconnection window.",
                    ),
                    CloseReason::Stopped => {
                        ("terminal.ended", "The terminal host stopped.")
                    }
                    _ => ("terminal.ended", "The operator closed the shell."),
                };
                self.journal.record(self, action, reason);
            }
            state.closed.get_or_insert(reason);
            running
        };
        self.stop.send_replace(true);
        self.changes.send_replace(());
        ended
    }

    /// The operator used the shell through the view that holds it.
    fn used(&self, generation: u64) {
        if let Some(mut state) = self.control(generation) {
            state.active = Some(Instant::now());
        }
    }

    /// Detach the view of an operator who stopped using the shell. The shell keeps
    /// running; attaching again needs a recent security verification.
    fn lock_idle(&self, idle: Duration) {
        let mut state = self.state();
        if !state.running() || !state.active.is_some_and(|at| at.elapsed() > idle) {
            return;
        }
        let Some(generation) = state.viewer.take() else {
            return;
        };
        state.locked = Some(generation);
        state.detached = Some(Instant::now());
        self.journal.record(
            self,
            "terminal.locked",
            &format!(
                "The operator did not use the shell for {} seconds.",
                idle.as_secs()
            ),
        );
        drop(state);
        self.changes.send_replace(());
        self.drained.send_replace(());
    }

    /// Attach a view. Only an attach the operator asked for counts as using the shell
    /// and unlocks it; a view that reconnects by itself keeps the idle time it had and
    /// gets nothing from a locked shell. The decision, the change and its record are made
    /// under one lock, so the journal has them in the order they happened. A shell that
    /// has ended is recorded no further.
    fn attach(
        self: &Arc<Self>,
        offset: u64,
        holder: Holder,
        operator: bool,
        opened: bool,
    ) -> Result<Attached, HostReply> {
        let mut state = self.state();
        if !state.resumable() {
            return Err(failure(
                ErrorCode::NotFound,
                "This terminal session has ended.",
            ));
        }
        let running = state.running();
        let locked = state.locked.is_some() && running;
        if locked && !operator {
            return Err(failure(
                ErrorCode::Locked,
                "This shell is locked. Verify your identity to continue.",
            ));
        }
        if running {
            let (action, reason) = if opened {
                (
                    "terminal.opened",
                    "The operator opened a shell after a recent security verification.",
                )
            } else if locked {
                (
                    "terminal.resumed",
                    "The operator unlocked the shell after a recent security verification.",
                )
            } else if operator {
                (
                    "terminal.resumed",
                    "The operator selected the shell after a recent security verification.",
                )
            } else {
                (
                    "terminal.resumed",
                    "The view reconnected after a recent security verification.",
                )
            };
            self.journal.record(self, action, reason);
        }
        state.generation += 1;
        let generation = state.generation;
        state.viewer = Some(generation);
        state.holder = Some(holder);
        state.attempts.insert(holder.view, holder.attempt);
        state.switched = None;
        state.locked = None;
        if operator || state.active.is_none() {
            state.active = Some(Instant::now());
        }
        state.detached = None;
        let (from, reset) = if offset >= state.start && offset <= state.end() {
            (offset, false)
        } else {
            (state.start, true)
        };
        state.delivered = from;
        drop(state);
        // Wake a previous view so it reports that it was replaced.
        self.changes.send_replace(());
        self.drained.send_replace(());
        Ok(Attached {
            session: self.clone(),
            generation,
            offset: from,
            reset,
        })
    }

    fn detach(&self, generation: u64) {
        let mut state = self.state();
        if state.viewer == Some(generation) {
            state.viewer = None;
            state.detached = Some(Instant::now());
        }
        drop(state);
        self.drained.send_replace(());
    }

    /// Detach the current view because the same sign-in attached another shell.
    fn release(&self, by: Uuid) {
        let mut state = self.state();
        let Some(generation) = state.viewer.take() else {
            return;
        };
        state.switched = Some((generation, by));
        state.detached = Some(Instant::now());
        drop(state);
        self.changes.send_replace(());
        self.drained.send_replace(());
    }

    /// The state, if this view still controls the shell. While it is held, no other
    /// view or shell can take over.
    fn control(&self, generation: u64) -> Option<MutexGuard<'_, State>> {
        let state = self.state();
        (state.running() && state.viewer == Some(generation)).then_some(state)
    }

    fn reported(&self, generation: u64) {
        let mut state = self.state();
        if state.viewer == Some(generation) {
            state.reported = true;
        }
    }

    fn next(&self, generation: u64, offset: u64) -> Next {
        let state = self.state();
        if let Some(reason) = state.closed {
            return Next::Event(ServerMessage::Closed { reason, view: None });
        }
        if state.viewer != Some(generation) {
            let (reason, view) = match state.switched {
                _ if state.locked == Some(generation) => (CloseReason::Locked, None),
                Some((switched, by)) if switched == generation => {
                    (CloseReason::Switched, Some(by))
                }
                _ => (CloseReason::Replaced, None),
            };
            return Next::Event(ServerMessage::Closed { reason, view });
        }
        if offset < state.start {
            return Next::Event(ServerMessage::Error {
                code: ErrorCode::Unavailable,
                message: "Terminal output was lost. Reconnect to continue.".into(),
            });
        }
        let end = state.end();
        if offset < end {
            let from = (offset - state.start) as usize;
            let length = ((end - offset) as usize).min(MAX_FRAME);
            return Next::Output(
                state.buffer.range(from..from + length).copied().collect(),
            );
        }
        if let Some(code) = state.exit {
            return Next::Event(ServerMessage::Exit { code });
        }
        Next::Idle
    }

    fn delivered(&self, generation: u64, offset: u64) {
        let mut state = self.state();
        if state.viewer == Some(generation) {
            state.delivered = offset;
        }
        drop(state);
        self.drained.send_replace(());
    }

    /// An exited shell stays visible until a view sees its exit or the grace period ends.
    fn summary(&self) -> Option<SessionSummary> {
        let state = self.state();
        if !state.resumable() || state.reported {
            return None;
        }
        Some(SessionSummary {
            id: self.id,
            target: self.target.id.clone(),
            label: self.target.label.clone(),
            attached: state.viewer.is_some(),
        })
    }
}

/// Read output until every process has closed the terminal, then record the exit.
async fn pump(session: Arc<Session>, mut child: Child) {
    let mut stop = session.stop.subscribe();
    let mut drained = session.drained.subscribe();
    let mut buffer = vec![0; CHUNK];
    let mut stopping = false;
    loop {
        if !stopping && *stop.borrow_and_update() {
            let _ = child.start_kill();
            stopping = true;
        }
        // Mark progress as seen before checking it, so a view that catches up in
        // between still wakes this loop.
        drained.borrow_and_update();
        if !stopping && session.lagging() {
            tokio::select! {
                _ = drained.changed() => {}
                _ = stop.changed() => {}
            }
            continue;
        }
        tokio::select! {
            read = session.pty.read(&mut buffer) => match read {
                Ok(n) if n > 0 => session.append(&buffer[..n]),
                _ => break,
            },
            _ = stop.changed(), if !stopping => {}
        }
    }
    let code = match timeout(Duration::from_secs(5), child.wait()).await {
        Ok(Ok(status)) => status.code(),
        _ => {
            let _ = child.kill().await;
            None
        }
    };
    session.finish(code);
}

/// Apply input and control frames from one view. Returns when the view disconnects.
async fn input(
    session: Arc<Session>,
    generation: u64,
    mut from_web: BufReader<OwnedReadHalf>,
) {
    while let Ok((kind, payload)) = wire::read_frame(&mut from_web).await {
        // A replaced or switched view no longer controls the shell; its view loop
        // reports why. Revocation still applies, because it only takes access away.
        if kind != frame::REVOKE && session.control(generation).is_none() {
            continue;
        }
        match kind {
            frame::INPUT => {
                // Each write checks control under the session lock, so a takeover also
                // stops input the shell has not read yet, such as the rest of a paste.
                if session
                    .pty
                    .write_while(&payload, || session.control(generation))
                    .await
                    .is_err()
                {
                    return;
                }
            }
            frame::RESIZE => match wire::decode_size(&payload) {
                Some((cols, rows)) => {
                    // Under control, like input, so a resize still on its way from a
                    // replaced view cannot follow the size of the view that took over.
                    if let Some(_control) = session.control(generation) {
                        let _ = session.pty.resize(cols, rows);
                    }
                }
                None => return,
            },
            frame::ACTIVITY => session.used(generation),
            frame::REVOKE => {
                session.end(CloseReason::SignedOut);
                return;
            }
            _ => return,
        }
    }
}

async fn view(
    session: Arc<Session>,
    generation: u64,
    mut offset: u64,
    from_web: BufReader<OwnedReadHalf>,
    mut to_web: OwnedWriteHalf,
) {
    let mut changes = session.changes.subscribe();
    // Input runs separately so a shell that is not reading cannot hold back its output.
    let mut input = tokio::spawn(input(session.clone(), generation, from_web));
    loop {
        changes.borrow_and_update();
        match session.next(generation, offset) {
            Next::Output(bytes) => {
                if wire::write_frame(&mut to_web, frame::OUTPUT, &bytes)
                    .await
                    .is_err()
                {
                    break;
                }
                offset += bytes.len() as u64;
                session.delivered(generation, offset);
                continue;
            }
            Next::Event(event) => {
                if let Ok(bytes) = serde_json::to_vec(&event)
                    && wire::write_frame(&mut to_web, frame::EVENT, &bytes)
                        .await
                        .is_ok()
                    && matches!(event, ServerMessage::Exit { .. })
                {
                    session.reported(generation);
                }
                break;
            }
            Next::Idle => {}
        }
        tokio::select! {
            changed = changes.changed() => if changed.is_err() { break },
            _ = &mut input => break,
        }
    }
    input.abort();
    session.detach(generation);
}

fn denied(status: StatusCode) -> HostReply {
    match status {
        StatusCode::PRECONDITION_FAILED => failure(
            ErrorCode::StepUpRequired,
            "Confirm your identity to use the terminal.",
        ),
        StatusCode::UNAUTHORIZED => {
            failure(ErrorCode::Unauthorized, "Sign in to continue.")
        }
        StatusCode::FORBIDDEN => failure(
            ErrorCode::Forbidden,
            "The dashboard sign-in is not allowed to use the terminal.",
        ),
        _ => failure(
            ErrorCode::Unavailable,
            "The dashboard sign-in could not be verified. Try again.",
        ),
    }
}

impl Host {
    fn sessions(&self) -> MutexGuard<'_, HashMap<Uuid, Arc<Session>>> {
        self.sessions.lock().expect("terminal sessions")
    }

    async fn operator(&self, token: &str, fresh: bool) -> Result<String, HostReply> {
        match timeout(Duration::from_secs(10), self.auth.verify(token, fresh)).await {
            Ok(Ok(owner)) => Ok(owner),
            Ok(Err(error)) => Err(denied(error.0)),
            Err(_) => Err(denied(StatusCode::SERVICE_UNAVAILABLE)),
        }
    }

    fn granted(&self, owner: &str) -> Result<(), HostReply> {
        if self.config.allows(owner) {
            Ok(())
        } else {
            Err(failure(
                ErrorCode::Forbidden,
                "Terminal access is not granted to this account.",
            ))
        }
    }

    async fn ssh_access(
        &self,
        token: &str,
        owner: &str,
        task: super::access::Task,
    ) -> HostReply {
        let verified = match self.operator(token, true).await {
            Ok(account) => account,
            Err(error) => return error,
        };
        if verified != owner || self.granted(&verified).is_err() {
            return failure(
                ErrorCode::Forbidden,
                "SSH access is not granted to this account.",
            );
        }
        match super::access::apply(&self.config, task).await {
            Some(report) => HostReply::SshAccess { report },
            None => failure(
                ErrorCode::BadRequest,
                "Check the SSH request and trusted host list.",
            ),
        }
    }

    /// End one of this sign-in's shells without attaching to it.
    async fn finish(&self, token: &str, login: &str, id: Uuid) -> HostReply {
        let owner = match self.operator(token, false).await {
            Ok(owner) => owner,
            Err(reply) => return reply,
        };
        // Ending waits for an attach in progress, so a shell is either attached before
        // it ends or refused afterwards, and never takes input from another one.
        let _attaching = self.attaching.lock().expect("terminal attach lock");
        let session = self
            .sessions()
            .get(&id)
            .filter(|s| s.owner == owner && s.login == login)
            .cloned();
        match session {
            Some(session) => {
                session.end(CloseReason::Ended);
                HostReply::Ended
            }
            None => failure(ErrorCode::NotFound, "This terminal session has ended."),
        }
    }

    async fn catalog(&self, token: &str, login: &str) -> HostReply {
        let owner = match self.operator(token, false).await {
            Ok(owner) => owner,
            Err(reply) => return reply,
        };
        if !self.config.allows(&owner) {
            return HostReply::Catalog {
                granted: false,
                targets: Vec::new(),
                sessions: Vec::new(),
                idle_seconds: self.idle.as_secs(),
            };
        }
        let mut sessions: Vec<_> = self
            .sessions()
            .values()
            .filter(|s| s.owner == owner && s.login == login)
            .filter_map(|s| s.summary())
            .collect();
        sessions.sort_by_key(|s| s.id);
        HostReply::Catalog {
            granted: true,
            idle_seconds: self.idle.as_secs(),
            targets: self
                .config
                .targets
                .iter()
                .map(|t| TargetSummary {
                    id: t.id.clone(),
                    label: t.label.clone(),
                })
                .collect(),
            sessions,
        }
    }

    /// Call with `attaching` held, so no other shell starts between this check and its insert.
    fn capacity(&self, owner: &str) -> Result<(), HostReply> {
        let sessions = self.sessions();
        let running: Vec<_> = sessions
            .values()
            .filter(|s| s.state().exit.is_none())
            .collect();
        if sessions.len() >= KEPT
            || running.len() >= TOTAL
            || running.iter().filter(|s| s.owner == owner).count() >= PER_OPERATOR
        {
            return Err(failure(
                ErrorCode::Busy,
                "Too many terminals are open. Close one and try again.",
            ));
        }
        Ok(())
    }

    async fn open(
        &self,
        token: String,
        login: String,
        target: &str,
        (cols, rows): (u16, u16),
        holder: Holder,
    ) -> Result<Attached, HostReply> {
        let owner = self.operator(&token, true).await?;
        self.granted(&owner)?;
        let target = self
            .config
            .targets
            .iter()
            .find(|t| t.id == target)
            .cloned()
            .ok_or_else(|| {
                failure(ErrorCode::NotFound, "This host is not configured.")
            })?;
        if !wire::size_ok(cols, rows) {
            return Err(failure(ErrorCode::BadRequest, "Invalid terminal size."));
        }
        // No await from here on: the guard spans the check, the start and the insert.
        let _attaching = self.attaching.lock().expect("terminal attach lock");
        self.capacity(&owner)?;
        let unavailable =
            |_| failure(ErrorCode::Unavailable, "The shell could not be started.");
        let (pty, replica) = Pty::open(cols, rows).map_err(unavailable)?;
        let child = Pty::spawn(
            crate::ssh::interactive(
                &target.host,
                target.port,
                &target.user,
                &target.identity_file,
                &target.known_hosts_file,
            ),
            replica,
        )
        .map_err(unavailable)?;
        let session = Arc::new(Session {
            // Time-ordered, so the catalog lists shells in the order they were opened.
            id: Uuid::now_v7(),
            owner,
            login,
            target,
            token: Mutex::new(token),
            pty,
            journal: self.journal.clone(),
            state: Mutex::new(State::default()),
            changes: watch::Sender::new(()),
            drained: watch::Sender::new(()),
            stop: watch::Sender::new(false),
        });
        // Recorded as opened here, before the shell can be found or its pump runs, so
        // nothing that ends it can be recorded first.
        let attached = session.attach(0, holder, true, true)?;
        self.sessions().insert(session.id, session.clone());
        self.switch(&session, holder.view);
        tokio::spawn(pump(session.clone(), child));
        tracing::info!(
            session = %session.id,
            target = %session.target.id,
            owner = %session.owner,
            "Terminal session opened"
        );
        Ok(attached)
    }

    async fn attach(
        &self,
        token: String,
        login: &str,
        resume: Resume,
    ) -> Result<Attached, HostReply> {
        let owner = self.operator(&token, true).await?;
        self.granted(&owner)?;
        let _attaching = self.attaching.lock().expect("terminal attach lock");
        let session = self
            .sessions()
            .get(&resume.id)
            // A shell being ended is refused at once, before its SSH client exits.
            .filter(|s| s.owner == owner && s.login == login && s.state().resumable())
            .cloned()
            .ok_or_else(|| {
                failure(ErrorCode::NotFound, "This terminal session has ended.")
            })?;
        let (held, stale) = {
            let state = session.state();
            let latest = state.attempts.get(&resume.holder.view);
            (
                state.viewer.and(state.holder),
                latest.is_some_and(|&latest| latest >= resume.holder.attempt),
            )
        };
        // A view's attempts can reach the host out of order. An older one must not
        // follow a newer attempt of the same view, also when that one has detached.
        if stale {
            return Err(failure(
                ErrorCode::InUse,
                "A newer connection of this view replaced this one.",
            ));
        }
        let ours = held.is_some_and(|held| held.view == resume.holder.view);
        // Without the operator's choice, a view takes neither the shell from another
        // view nor input from the shell chosen last. Its own lost connection is not
        // another view, so it reconnects.
        if !resume.take {
            if held.is_some() && !ours {
                return Err(failure(
                    ErrorCode::InUse,
                    "This shell is in use in another view.",
                ));
            }
            if self
                .others(&session)
                .iter()
                .any(|s| s.state().viewer.is_some())
            {
                return Err(failure(
                    ErrorCode::InUse,
                    "Another shell of this sign-in is in use.",
                ));
            }
        }
        // Connection upkeep never unlocks a shell. Only the operator's own choice does,
        // also when the view missed the frame that locked it.
        let attached =
            session.attach(resume.offset, resume.holder, resume.take, false)?;
        *session.token.lock().expect("terminal token") = token;
        // After taking control, so a resize still running for the previous view comes
        // first and later ones from it are ignored.
        let (cols, rows) = resume.size;
        if wire::size_ok(cols, rows)
            && let Some(_control) = session.control(attached.generation)
        {
            let _ = session.pty.resize(cols, rows);
        }
        self.switch(&session, resume.holder.view);
        Ok(attached)
    }

    /// Give input to one shell per dashboard sign-in. Moving to another shell attaches
    /// it again, which needs the same recent verification as opening one. `by` is the
    /// browser view that now holds input.
    fn switch(&self, active: &Session, by: Uuid) {
        for session in self.others(active) {
            session.release(by);
        }
    }

    /// The other shells of the same dashboard sign-in.
    fn others(&self, active: &Session) -> Vec<Arc<Session>> {
        self.sessions()
            .values()
            .filter(|s| s.login == active.login && s.id != active.id)
            .cloned()
            .collect()
    }

    /// End shells whose view did not return or whose dashboard sign-in ended.
    async fn supervise(self: Arc<Self>) {
        let mut tick = tokio::time::interval(Duration::from_secs(5));
        let mut checked = Instant::now();
        loop {
            tick.tick().await;
            let sessions: Vec<_> = self.sessions().values().cloned().collect();
            for session in &sessions {
                session.lock_idle(self.idle);
            }
            // Running shells waiting in another tab stay available while their sign-in
            // has a shell attached or locked. The reconnection window starts once none
            // is, or when the shell exits. A locked shell stays until its operator
            // verifies again or the sign-in ends.
            let attached: HashSet<&str> = sessions
                .iter()
                .filter(|s| {
                    let state = s.state();
                    state.viewer.is_some() || (state.locked.is_some() && state.running())
                })
                .map(|s| s.login.as_str())
                .collect();
            for session in &sessions {
                if attached.contains(session.login.as_str()) {
                    let mut state = session.state();
                    if state.viewer.is_none() && state.running() {
                        state.detached = Some(Instant::now());
                    }
                }
            }
            for session in &sessions {
                if session.state().over() {
                    self.sessions().remove(&session.id);
                    tracing::info!(session = %session.id, "Terminal session closed");
                    continue;
                }
                if session.state().expired() {
                    session.end(CloseReason::Expired);
                }
            }
            if checked.elapsed() < LIVENESS {
                continue;
            }
            checked = Instant::now();
            let mut checks = JoinSet::new();
            for session in sessions {
                let token = session.token.lock().expect("terminal token").clone();
                let host = self.clone();
                checks
                    .spawn(async move { (session, host.operator(&token, false).await) });
            }
            while let Some(check) = checks.join_next().await {
                let Ok((session, result)) = check else {
                    tracing::error!("Terminal sign-in check did not complete");
                    continue;
                };
                match result {
                    Ok(owner) if owner == session.owner && self.config.allows(&owner) => {
                        session.state().failures = 0;
                    }
                    Err(HostReply::Error {
                        code: ErrorCode::Unavailable | ErrorCode::StepUpRequired,
                        ..
                    }) => {
                        let mut state = session.state();
                        state.failures += 1;
                        let exhausted = state.failures >= OUTAGE;
                        drop(state);
                        if exhausted {
                            session.end(CloseReason::SignedOut);
                        }
                    }
                    // Signed out, revoked, or the operator lost terminal access.
                    _ => {
                        session.end(CloseReason::SignedOut);
                    }
                }
            }
        }
    }
}

async fn respond(host: Arc<Host>, stream: UnixStream) {
    let (read, mut write) = stream.into_split();
    let mut read = BufReader::new(read);
    let Ok(Ok(request)) = timeout(
        Duration::from_secs(5),
        wire::read_line::<_, HostRequest>(&mut read, 16 * 1024),
    )
    .await
    else {
        return;
    };
    let opened = match request {
        HostRequest::SshAccess { token, owner, task } => {
            let reply = host.ssh_access(&token, &owner, *task).await;
            let _ = wire::write_line(&mut write, &reply).await;
            return;
        }
        HostRequest::Journal { epoch, after } => {
            let reply = host.journal.after(epoch, after);
            let _ = wire::write_line(&mut write, &reply).await;
            return;
        }
        HostRequest::Catalog { token, login } => {
            let reply = host.catalog(&token, &login).await;
            let _ = wire::write_line(&mut write, &reply).await;
            return;
        }
        HostRequest::End {
            token,
            login,
            session,
        } => {
            let reply = host.finish(&token, &login, session).await;
            let _ = wire::write_line(&mut write, &reply).await;
            return;
        }
        HostRequest::Open {
            token,
            login,
            target,
            cols,
            rows,
            view,
            attempt,
        } => {
            host.open(
                token,
                login,
                &target,
                (cols, rows),
                Holder { view, attempt },
            )
            .await
        }
        HostRequest::Attach {
            token,
            login,
            session,
            offset,
            cols,
            rows,
            take,
            view,
            attempt,
        } => {
            let resume = Resume {
                id: session,
                offset,
                size: (cols, rows),
                take,
                holder: Holder { view, attempt },
            };
            host.attach(token, &login, resume).await
        }
    };
    match opened {
        Ok(Attached {
            session,
            generation,
            offset,
            reset,
        }) => {
            let ready = HostReply::Ready {
                session: session.id,
                target: session.target.id.clone(),
                label: session.target.label.clone(),
                offset,
                reset,
            };
            if wire::write_line(&mut write, &ready).await.is_err() {
                session.detach(generation);
                return;
            }
            view(session, generation, offset, read, write).await;
        }
        Err(reply) => {
            let _ = wire::write_line(&mut write, &reply).await;
        }
    }
}

/// Read `HOMELAB_TERMINAL_IDLE_TIMEOUT_SECONDS`, the time without use after which an
/// attached shell locks. An invalid value stops the terminal host.
fn idle() -> Result<Duration, &'static str> {
    const INVALID: &str = "Set HOMELAB_TERMINAL_IDLE_TIMEOUT_SECONDS to a whole number of seconds from 60 to 86400.";
    match std::env::var("HOMELAB_TERMINAL_IDLE_TIMEOUT_SECONDS") {
        Err(std::env::VarError::NotPresent) => Ok(Duration::from_secs(IDLE)),
        Ok(value) => value
            .parse()
            .ok()
            .filter(|seconds| (60..=86_400).contains(seconds))
            .map(Duration::from_secs)
            .ok_or(INVALID),
        Err(_) => Err(INVALID),
    }
}

/// Run `homelab-backend terminal-host`.
pub(crate) async fn serve() -> Result<(), Box<dyn StdError>> {
    let config = config::load()?;
    let auth = OperatorCheck::load()?;
    let path = super::socket()
        .ok_or("Set HOMELAB_TERMINAL_SOCKET to an absolute socket path.")?;
    let (listener, _file) = crate::mira::socket::listen(&path).await?;
    let host = Arc::new(Host {
        config,
        auth,
        sessions: Mutex::new(HashMap::new()),
        journal: Arc::new(Journal::new()),
        idle: idle()?,
        attaching: Mutex::new(()),
    });
    tracing::info!(targets = host.config.targets.len(), "Terminal host ready");
    let supervisor = tokio::spawn(host.clone().supervise());
    let slots = Arc::new(Semaphore::new(64));
    let mut clients = JoinSet::new();
    let shutdown = crate::worker::shutdown();
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            _ = &mut shutdown => break,
            accepted = listener.accept() => {
                let Ok((stream, _)) = accepted else { continue };
                while clients.try_join_next().is_some() {}
                if let Ok(permit) = slots.clone().try_acquire_owned() {
                    let host = host.clone();
                    clients.spawn(async move {
                        let _permit = permit;
                        respond(host, stream).await;
                    });
                }
            }
        }
    }
    supervisor.abort();
    let sessions: Vec<_> = host.sessions().values().cloned().collect();
    for session in &sessions {
        // Nothing collects the journal after this point, so the host's log keeps the record.
        if session.end(CloseReason::Stopped) {
            tracing::info!(
                session = %session.id,
                target = %session.target.id,
                owner = %session.owner,
                "Terminal session ended because the terminal host stopped"
            );
        }
    }
    // Let views report the stop before the SSH clients are killed on exit.
    let _ = timeout(Duration::from_secs(2), async {
        while clients.join_next().await.is_some() {}
    })
    .await;
    Ok(())
}
