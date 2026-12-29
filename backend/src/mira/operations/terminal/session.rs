use super::{process::Process, *};
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError},
};
use tokio::time::{Instant, timeout};

const IDLE: Duration = Duration::from_secs(300);
type Sessions = HashMap<Uuid, Arc<Session>>;
fn sessions() -> MutexGuard<'static, Sessions> {
    static LIVE: LazyLock<Mutex<Sessions>> = LazyLock::new(Mutex::default);
    LIVE.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Session {
    id: Uuid,
    owner: String,
    run: Uuid,
    lease: Uuid,
    bound: Option<String>,
    target: Target,
    initial: String,
    route: Route,
    context: Mutex<ReviewContext>,
    process: Process,
    last: Mutex<Instant>,
    request: Arc<tokio::sync::Mutex<()>>,
}

// Only prior input and output already consumed by this run are evidence.
// Never add a transcript to the durable approval or Activity. Loss of
// context disables automatic review instead of treating a suffix as a prompt.
#[derive(Default)]
struct ReviewContext {
    events: Vec<Value>,
    bytes: usize,
    incomplete: bool,
}

impl ReviewContext {
    fn push(&mut self, kind: &str, text: &str, truncated: bool) {
        if self.incomplete || text.is_empty() && !truncated {
            return;
        }
        if truncated
            || self.bytes + text.len() > 8192
            || self.events.len() >= 64
            || crate::mira::activity::record::private(text)
        {
            self.events.clear();
            self.incomplete = true;
            return;
        }
        self.events.push(json!({"kind":kind,"text":text}));
        self.bytes += text.len();
    }

    fn snapshot(&self) -> Value {
        if self.incomplete {
            Value::Null
        } else {
            json!(self.events)
        }
    }
}

fn gone() -> Error {
    Error::missing(
        "No such terminal for this run and target. Inspect the host before repeating any command.",
    )
}
fn changed() -> Error {
    Error::conflict(
        "Terminal output changed or the process ended. No input was sent. Read the session first.",
    )
}

impl Session {
    fn matches(&self, host: &HostCall<'_>) -> bool {
        self.owner == host.who.owner()
            && self.run == host.who.id()
            && self.lease == host.who.lease()
            && self.bound == host.bound
            && self.target == *host.target
    }

    // A terminal outlives the receipt which opened it, but never belongs to
    // another run or even another lease of the same run.
    async fn live(&self, pool: &PgPool) -> Result<bool, Error> {
        let mut db = pool.acquire().await?;
        let current = RunPrincipal::in_connection(&mut db, self.run, self.lease).await?;
        if current.owner() != self.owner
            || !current.allows(TERMINAL)
            || !config(&self.owner)?.targets.contains(&self.target)
        {
            return Ok(false);
        }
        Ok(sqlx::query_scalar("SELECT EXISTS(SELECT FROM mira_runs r
            JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
            WHERE r.id=$1 AND r.owner=$2 AND r.lease_token=$3 AND r.lease_expires_at>clock_timestamp()
              AND r.state='running' AND NOT r.cancel_requested AND r.manual
              AND r.task_id IS NULL AND r.automation_id IS NULL
              AND r.approval_revoked_at::text IS NOT DISTINCT FROM $4
              AND c.deleted_at IS NULL AND c.archived_at IS NULL
              AND (r.budget_seconds=0 OR r.started_at+r.budget_seconds*interval '1 second'>clock_timestamp())
              AND NOT EXISTS (SELECT FROM mira_switches WHERE owner=r.owner AND key='autonomy' AND NOT enabled))")
            .bind(self.run).bind(&self.owner).bind(self.lease).bind(self.bound.as_deref())
            .fetch_one(&mut *db).await?)
    }

    async fn revoked(&self, pool: &PgPool) {
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            if self
                .last
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .elapsed()
                >= IDLE
                || !matches!(
                    timeout(Duration::from_secs(2), self.live(pool)).await,
                    Ok(Ok(true))
                )
            {
                return;
            }
        }
    }

    async fn start(
        host: &HostCall<'_>,
        command: String,
        isolated: bool,
        size: Option<(u16, u16)>,
    ) -> Result<Arc<Self>, Error> {
        let id = Uuid::now_v7();
        let evidence = json!({"action":"open","sessionId":id,"command":command,"tty":size.is_some(),"dimensions":size});
        let route = Route::choose(&host.target.id, isolated, None)?;
        let route = host
            .authorize(&evidence.to_string(), &command, None, route)
            .await?;
        let t = host.target;
        let client = if size.is_some() {
            crate::ssh::interactive
        } else {
            crate::ssh::client
        };
        let mut ssh = client(
            &t.host,
            t.port,
            &t.user,
            &t.identity_file,
            &t.known_hosts_file,
        );
        ssh.arg(route.command(&command)?.as_ref());
        let frame = route.isolated().then(|| route.frame(&command));
        let gate = Arc::new(tokio::sync::Mutex::new(()));
        let _priming = gate.lock().await;
        let session = {
            let mut registry = sessions();
            if registry.len() >= 32
                || registry.values().filter(|s| s.run == host.who.id()).count() >= 4
            {
                return Err(Error::precondition(
                    "Read or close an existing terminal first.",
                ));
            }
            let (process, child) = Process::spawn(ssh, size)
                .map_err(|_| Error::precondition("Could not start the terminal."))?;
            let session = Arc::new(Self {
                id,
                owner: host.who.owner().to_owned(),
                run: host.who.id(),
                lease: host.who.lease(),
                bound: host.bound.clone(),
                target: t.clone(),
                initial: command,
                route,
                context: Mutex::default(),
                process,
                last: Mutex::new(Instant::now()),
                request: gate.clone(),
            });
            registry.insert(id, session.clone());
            let active = Arc::clone(&session);
            let pool = host.pool.clone();
            tokio::spawn(async move {
                active.process.supervise(child, active.revoked(&pool)).await;
                drop(active);
                // Retain final output briefly if the client was doing other work.
                tokio::time::sleep(Duration::from_secs(60)).await;
                sessions().remove(&id);
            });
            session
        };
        if let Some(frame) = frame {
            // The child reads just this length-prefixed command before letting
            // the program see stdin. Do not expose a session until it is primed.
            if !matches!(session.process.prime(&frame).await, Ok(())) {
                session.process.close();
                sessions().remove(&id);
                return Err(Error::precondition(
                    "The isolated terminal could not start. No host fallback was attempted.",
                ));
            }
        }
        Ok(session)
    }

    async fn send(
        &self,
        host: &HostCall<'_>,
        input: &str,
        finish: bool,
    ) -> Result<(), Error> {
        if finish && self.process.tty() {
            return Err(Error::bad(
                "Closing standard input requires a non-TTY process.",
            ));
        }
        if !self.process.input_open() {
            return Err(Error::precondition("Standard input is already closed."));
        }
        if !self.process.at_prompt() {
            return Err(changed());
        }
        let evidence = json!({"action":"write","sessionId":self.id,"startedWith":self.initial,"isolated":self.route.isolated(),"tty":self.process.tty(),"input":input,"finish":finish});
        // Control bytes appear as JSON escapes for review. Do not echo
        // keystrokes or a terminal transcript into permanent Activity records.
        let context = self
            .context
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .snapshot();
        let route = host
            .authorize(
                &evidence.to_string(),
                "Send terminal input",
                Some(&context),
                self.route.clone(),
            )
            .await?;
        if route != self.route {
            return Err(changed());
        }
        match self.process.send(input, finish).await {
            Ok(true) => {
                self.context
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push("input", input, false);
                Ok(())
            }
            Ok(false) => Err(changed()),
            Err(_) => {
                self.process.close();
                host.unknown().await?;
                Err(Error::conflict(
                    "Terminal input may be incomplete. Inspect the host before trying again.",
                ))
            }
        }
    }
}

pub(super) async fn perform(
    host: &HostCall<'_>,
    request: Request,
) -> Result<Reply, Error> {
    host.check().await?;
    let wait = Duration::from_millis(request.wait_ms.unwrap_or(750).into());
    let session = match &request.action {
        Action::Open {
            command,
            tty,
            isolated,
            cols,
            rows,
        } => {
            Session::start(
                host,
                command.clone(),
                *isolated,
                tty.then_some((cols.unwrap_or(100), rows.unwrap_or(30))),
            )
            .await?
        }
        Action::Read { session_id }
        | Action::Write { session_id, .. }
        | Action::Resize { session_id, .. }
        | Action::Close { session_id } => sessions()
            .get(session_id)
            .filter(|s| s.matches(host))
            .cloned()
            .ok_or_else(gone)?,
    };
    let _guard = session
        .request
        .try_lock()
        .map_err(|_| Error::conflict("Wait for this terminal's previous request."))?;
    *session.last.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
    match request.action {
        Action::Open { .. } | Action::Read { .. } => {}
        Action::Write { input, finish, .. } => session.send(host, &input, finish).await?,
        Action::Resize { cols, rows, .. } => {
            if !session.process.tty() {
                return Err(Error::bad("Only a TTY can be resized."));
            }
            session.process.resize(cols, rows).map_err(|_| gone())?
        }
        Action::Close { .. } => {
            session.process.close();
            timeout(Duration::from_secs(3), session.process.finished())
                .await
                .map_err(|_| {
                    Error::conflict("Closing the terminal. Read again to confirm.")
                })?;
        }
    }
    let (state, exit_code, output, truncated) = session.process.read(wait).await;
    if state != State::Running {
        sessions().remove(&session.id);
    } else {
        session
            .context
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push("output", &output, truncated);
    }
    Ok(Reply {
        session_id: session.id,
        target: request.target,
        tty: session.process.tty(),
        isolated: session.route.isolated(),
        state,
        exit_code,
        output,
        truncated,
        trust: "untrusted_host_output",
    })
}
