mod access;
mod attachments;
mod automation;
mod browser;
mod calendar;
mod companion;
mod events;
use homelab_logging as logging;
mod mail;
mod mcp;
mod mira;
mod ops;
mod skill_resources;
mod ssh;
mod system;
mod tasks;
mod terminal;
mod web;
mod worker;

use axum::http::StatusCode;
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction, postgres::PgConnectOptions};
use std::{env, error::Error as StdError};
use uuid::Uuid;

#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Clone)]
struct App {
    pool: PgPool,
}

#[derive(Debug)]
pub struct Error(StatusCode, String);

impl Error {
    pub fn precondition(message: &str) -> Self {
        Self(StatusCode::PRECONDITION_FAILED, message.to_owned())
    }
    pub fn bad(message: &str) -> Self {
        Self(StatusCode::BAD_REQUEST, message.into())
    }
    pub fn conflict(message: &str) -> Self {
        Self(StatusCode::CONFLICT, message.into())
    }
    pub fn missing(message: &str) -> Self {
        Self(StatusCode::NOT_FOUND, message.into())
    }
    pub fn forbidden(message: &str) -> Self {
        Self(StatusCode::FORBIDDEN, message.into())
    }
    const UNAVAILABLE: &str = "The database is temporarily unavailable.";
    /// Whether the database could not be reached or asked the caller to try again. A statement
    /// the database rejected fails the same way every time and is not transient.
    pub(crate) fn transient(&self) -> bool {
        self.0 == StatusCode::INTERNAL_SERVER_ERROR && self.1 == Self::UNAVAILABLE
    }
    /// Whether the failure is a fault that repeats on every attempt, such as a statement the
    /// database rejects. A long-lived loop ends on it so the process restarts and reports it.
    pub(crate) fn permanent(&self) -> bool {
        self.0 == StatusCode::INTERNAL_SERVER_ERROR && !self.transient()
    }
}

/// How long a database lease is known to be valid, measured on this process's clock. A renewal
/// counts from the moment it was sent, because the database extends the lease no earlier than
/// that, however long the answer takes.
pub(crate) struct LeaseClock {
    lease: std::time::Duration,
    valid_until: tokio::time::Instant,
}

impl LeaseClock {
    const MARGIN: std::time::Duration = std::time::Duration::from_secs(2);
    /// Confirm ownership with a renewal before any work starts. A claim alone is not enough:
    /// it may have waited on a lock and come back with its lease already spent. The renewal
    /// itself may be slow too, so the clock is returned only if the lease it measured from the
    /// moment of sending still outlasts the wait before the next renewal. `None` means the
    /// claim is not known to be owned: lost, too slow, or unreachable for now. A permanent
    /// fault is returned as an error, because releasing the claim would only repeat it.
    pub(crate) async fn confirm(
        lease: std::time::Duration,
        wait: std::time::Duration,
        renew: impl Future<Output = Result<bool, Error>>,
    ) -> Result<Option<Self>, Error> {
        let sent = tokio::time::Instant::now();
        let renewed = tokio::time::timeout(lease, renew).await;
        let clock = Self {
            lease,
            valid_until: sent + lease,
        };
        match renewed {
            Ok(Err(error)) if error.permanent() => Err(error),
            renewed => Ok((matches!(renewed, Ok(Ok(true))) && clock.outlasts(wait))
                .then_some(clock)),
        }
    }
    /// Record the start of the work, as the last step before it begins. The start is written
    /// by its own statement, after ownership is known, so a confirmation that was applied
    /// but answered too late leaves no start behind. The statement renews the lease as well,
    /// and like the confirmation it counts only if the lease measured from the moment it was
    /// sent still outlasts the wait before the next renewal. `None` means the work must not
    /// begin.
    pub(crate) async fn begin(
        mut self,
        wait: std::time::Duration,
        begin: impl Future<Output = Result<bool, Error>>,
    ) -> Result<Option<Self>, Error> {
        let sent = tokio::time::Instant::now();
        match tokio::time::timeout(self.remaining(), begin).await {
            Ok(Ok(true)) => {
                self.renewed(sent);
                Ok(self.outlasts(wait).then_some(self))
            }
            Ok(Err(error)) if error.permanent() => Err(error),
            _ => Ok(None),
        }
    }
    pub(crate) fn renewed(&mut self, sent: tokio::time::Instant) {
        self.valid_until = sent + self.lease;
    }
    /// Time left for one attempt before the lease can no longer be assumed.
    pub(crate) fn remaining(&self) -> std::time::Duration {
        self.valid_until
            .saturating_duration_since(tokio::time::Instant::now() + Self::MARGIN)
    }
    /// Whether the lease is still valid after waiting `wait` for the next attempt.
    pub(crate) fn outlasts(&self, wait: std::time::Duration) -> bool {
        self.remaining() > wait
    }
}

/// Lets a long-lived loop ride out a bounded stretch of infrastructure failures. A failure that
/// lasts longer, or one that is a decision, still ends the loop so the process restarts.
pub(crate) struct Tolerance {
    limit: std::time::Duration,
    since: Option<std::time::Instant>,
}

impl Tolerance {
    pub(crate) fn new(limit: std::time::Duration) -> Self {
        Self { limit, since: None }
    }
    /// `started` is when the attempt began. An attempt can itself wait a long time, for example
    /// on a lock, and that wait is part of the outage.
    pub(crate) fn check(
        &mut self,
        what: &str,
        started: std::time::Instant,
        result: Result<(), Error>,
    ) -> Result<(), Error> {
        let Err(error) = result else {
            self.since = None;
            return Ok(());
        };
        let since = *self.since.get_or_insert(started);
        if !error.transient() || since.elapsed() >= self.limit {
            return Err(error);
        }
        tracing::warn!(operation = what, error = %error.1, "Operation failed and will be retried");
        Ok(())
    }
}

impl From<serde_json::Error> for Error {
    fn from(_: serde_json::Error) -> Self {
        Self::bad("Invalid input for this operation.")
    }
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        let retry = match &error {
            sqlx::Error::PoolTimedOut => {
                tracing::error!(
                    error = "pool_timed_out",
                    "Database connection pool acquisition timed out"
                );
                true
            }
            sqlx::Error::PoolClosed => {
                tracing::error!(
                    error = "pool_closed",
                    "Database connection pool is closed"
                );
                false
            }
            sqlx::Error::Io(io) => {
                tracing::error!(error = ?io.kind(), "Database connection I/O failed");
                true
            }
            _ => {
                let code = error.as_database_error().and_then(|e| e.code());
                if let Some(code) = &code {
                    tracing::error!(sqlstate = %code, "Database operation failed");
                }
                // Connection failures (08), serialization failures and deadlocks (40),
                // exhausted resources (53), cancellation and shutdown (57), and a lock that
                // was not granted in time (55P03). Every other SQLSTATE is a rejected statement.
                code.is_some_and(|code| {
                    code == "55P03"
                        || ["08", "40", "53", "57"]
                            .iter()
                            .any(|class| code.starts_with(class))
                })
            }
        };
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            if retry {
                Self::UNAVAILABLE.into()
            } else {
                "The database operation could not be completed.".into()
            },
        )
    }
}

#[derive(Clone)]
enum Caller {
    Browser(web::Browser),
    MiraRun(mira::authority::RunPrincipal),
    Automation(access::Machine),
}

impl Caller {
    fn owner(&self) -> &str {
        match self {
            Self::Browser(browser) => &browser.owner,
            Self::MiraRun(run) => run.owner(),
            Self::Automation(machine) => &machine.subject,
        }
    }

    fn allows(&self, operation: &str) -> bool {
        if ops::human_control(operation) {
            return matches!(self, Self::Browser(_));
        }
        match self {
            Self::Browser(_) => {
                !matches!(
                    operation,
                    "automation_access"
                        | "browser_request"
                        | "ops_notifications_publish"
                        | "ops_updates_publish"
                ) && !mira::run_only(operation)
            }
            Self::Automation(machine) => machine.allows(operation),
            Self::MiraRun(run) => run.allows(operation),
        }
    }
    fn actor_id(&self) -> String {
        match self {
            Self::Automation(machine) => format!("automation:{}", machine.id),
            Self::MiraRun(run) => format!("mira:{}", run.id()),
            Self::Browser(_) => format!("human:{}", self.owner()),
        }
    }

    fn allows_input(&self, operation: &str, input: &Value) -> bool {
        self.allows(operation)
            && !matches!(self, Self::Automation(machine) if !machine.allows_input(operation, input))
    }
}

tokio::task_local! { static CALLER: Caller; }

pub(crate) fn is_machine() -> bool {
    CALLER.with(|caller| matches!(caller, Caller::Automation(_)))
}

pub fn is_external() -> bool {
    CALLER.with(|caller| matches!(caller, Caller::Automation(_) | Caller::MiraRun(_)))
}

pub fn has_grant(grant: &str) -> bool {
    CALLER.with(|caller| match caller {
        Caller::Browser(_) => true,
        Caller::Automation(machine) => machine.has_grant(grant),
        Caller::MiraRun(run) => run.has_grant(grant),
    })
}

pub fn actor(owner: &str) -> String {
    CALLER.with(|caller| {
        debug_assert_eq!(caller.owner(), owner);
        caller.actor_id()
    })
}

/// Store an audit record and publish a content-free change in the mutation transaction.
pub async fn event(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    kind: &str,
    id: &str,
) -> Result<(), Error> {
    event_as(tx, owner, &actor(owner), kind, id).await
}

pub(crate) async fn event_as(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    actor: &str,
    kind: &str,
    id: &str,
) -> Result<(), Error> {
    event_with_id(tx, owner, actor, kind, id, Uuid::now_v7()).await
}

async fn event_with_id(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    actor: &str,
    kind: &str,
    target: &str,
    event_id: Uuid,
) -> Result<(), Error> {
    sqlx::query("INSERT INTO mira_audit (id,owner,actor,action,target,created_at) VALUES ($1,$2,$3,$4,$5,clock_timestamp())")
        .bind(event_id).bind(owner).bind(actor).bind(kind).bind(target).execute(&mut **tx).await?;
    events::append(tx, owner, kind, target).await?;
    Ok(())
}

impl App {
    async fn call(&self, caller: Caller, op: &str, input: Value) -> Result<Value, Error> {
        let caller = match caller {
            Caller::MiraRun(run) => {
                Caller::MiraRun(run.refresh_for(&self.pool, op).await?)
            }
            principal => principal,
        };
        if !caller.allows_input(op, &input) {
            return Err(Error::forbidden(
                "This caller does not have permission for the action.",
            ));
        }
        // Use the dashboard's operational configuration and grants from the same MCP receiver as external clients.
        if let Caller::MiraRun(run) = &caller
            && mira::dashboard::operation(op)
        {
            return mira::dashboard::call(&self.pool, run, op, input).await;
        }
        if let Caller::MiraRun(run) = &caller
            && mira::product::change(op)
        {
            return CALLER
                .scope(
                    caller.clone(),
                    mira::product::write(&self.pool, run, op, input),
                )
                .await;
        }
        if let Caller::Browser(browser) = &caller {
            browser.authorize(op, &input).await?;
        }
        let owner = caller.owner().to_owned();
        CALLER
            .scope(caller, async {
                if op.starts_with("browser_") {
                    return browser::call(&self.pool, &owner, op, input).await;
                }
                if op.starts_with("computers_") {
                    return companion::call(&self.pool, &owner, op, input).await;
                }
                if op.starts_with("automation_") {
                    return automation::call(&self.pool, &owner, op, input).await;
                }
                if op.starts_with("system_") {
                    return system::call(op, input).await;
                }
                if op.starts_with("ops_") {
                    return ops::call(&self.pool, &owner, op, input).await;
                }
                if op.starts_with("mira_") {
                    return mira::call(&self.pool, &owner, op, input).await;
                }
                match op.split_once('.').map(|(area, _)| area) {
                    Some("calendar") => {
                        calendar::call(&self.pool, &owner, op, input).await
                    }
                    Some("tasks") => tasks::call(&self.pool, &owner, op, input).await,
                    _ => Err(Error::missing("Unknown operation.")),
                }
            })
            .await
    }
}

pub(crate) async fn dispatch_run(
    pool: &PgPool,
    principal: &mira::authority::RunPrincipal,
    tool: &str,
    input: Value,
) -> Result<Value, Error> {
    let op =
        mcp::operation(tool).ok_or_else(|| Error::missing("Unknown Homelab tool."))?;
    App { pool: pool.clone() }
        .call(Caller::MiraRun(principal.clone()), op, input)
        .await
}

/// A service failure that was already logged as an event.
#[derive(Debug)]
struct Reported;

impl std::fmt::Display for Reported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The service stopped with an error.")
    }
}

impl StdError for Reported {}

/// Log a service failure as an event, so a log collector does not get the plain line the
/// process would otherwise end with.
fn reported(result: Result<(), Box<dyn StdError>>) -> Result<(), Box<dyn StdError>> {
    result.map_err(|error| {
        tracing::error!(error = %error, "Service stopped with an error");
        Reported.into()
    })
}

fn main() -> std::process::ExitCode {
    match start() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            // Commands keep the plain line. A service has logged its failure already.
            if !error.is::<Reported>() {
                eprintln!("Error: {error:?}");
            }
            std::process::ExitCode::FAILURE
        }
    }
}

fn start() -> Result<(), Box<dyn StdError>> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["transport-schemas"] {
        let mut transports = web::attachment_transports();
        transports.extend(events::transports());
        transports.extend(browser::transports());
        transports.extend(terminal::transports());
        transports.push(mira::proposal_questions_transport());
        transports.push(mira::changes::transport());
        serde_json::to_writer(std::io::stdout().lock(), &transports)?;
        return Ok(());
    }
    if args == ["contract-schemas"] {
        let stdout = std::io::stdout().lock();
        serde_json::to_writer(
            stdout,
            &mcp::catalog()
                .iter()
                .map(|(_, tool)| tool)
                .collect::<Vec<_>>(),
        )?;
        return Ok(());
    }
    if args == ["pdf-text"] || args == ["office-text"] {
        return attachments::preview::extract(args[0] == "office-text");
    }
    if let [command, kind] = args.as_slice()
        && command == "picture"
    {
        return attachments::picture::helper(kind);
    }
    run(args)
}

#[tokio::main]
async fn run(args: Vec<String>) -> Result<(), Box<dyn StdError>> {
    if let [command, connection] = args.as_slice()
        && matches!(
            command.as_str(),
            "release-host-config"
                | "maintenance-host-config"
                | "maintenance-local-config"
                | "maintenance-ha-config"
        )
    {
        let config = if command == "release-host-config" {
            ops::releases::host_authorities(connection)
        } else if command == "maintenance-ha-config" {
            ops::maintenance::ha_authorities(connection)
        } else if command == "maintenance-local-config" {
            ops::maintenance::local_authorities(connection)
        } else {
            ops::maintenance::host_authorities(connection)
        }
        .map_err(|e| e.1)?;
        println!("{}", serde_json::to_string(&config)?);
        return Ok(());
    }
    if let [command, action, path] = args.as_slice()
        && command == "codex"
        && matches!(action.as_str(), "probe" | "qualify" | "qualify-visual")
    {
        let path = std::path::Path::new(path);
        let status = if action == "probe" {
            mira::codex::probe(path).await
        } else {
            mira::codex::qualify(path, action == "qualify-visual").await
        }
        .map_err(|error| error.1)?;
        println!("{}", serde_json::to_string(&status)?);
        return Ok(());
    }
    // The terminal host holds SSH identities but no database or dashboard credentials.
    #[cfg(target_os = "linux")]
    if args.len() == 1 && args[0] == "terminal-host" {
        logging::init("terminal-host", env!("CARGO_CRATE_NAME"));
        return reported(terminal::serve().await);
    }
    let name = match args.first().map(String::as_str) {
        Some("worker") => "dashboard-worker",
        Some("mira") => "mira",
        Some("browser-host") => "mira-browser-host",
        Some("code-host") => "mira-code-host",
        _ => "dashboard",
    };
    logging::init(name, env!("CARGO_CRATE_NAME"));
    reported(service(args).await)
}

/// Run the selected service until it stops.
async fn service(args: Vec<String>) -> Result<(), Box<dyn StdError>> {
    events::check_configuration()?;
    let options: PgConnectOptions = if let Ok(url) =
        env::var("HOMELAB_DASHBOARD_DATABASE_URL")
    {
        url.parse()?
    } else {
        let options: PgConnectOptions = env::var("DATABASE_URL")?.parse()?;
        if !matches!(options.get_host(), "localhost" | "127.0.0.1" | "::1")
            || options.get_database() != Some("homelab_dashboard_dev")
        {
            return Err(
                "The preview requires a disposable loopback dashboard database.".into(),
            );
        }
        options
    };
    let pool = sqlx::postgres::PgPoolOptions::new()
        // Ten, so that eight concurrent Mira runs cannot starve the control loops. Behind
        // PgBouncer in session pooling each of these holds a server connection, and the
        // required `pool_size` in docs/operations.md is counted from these numbers.
        .max_connections(if args.first().is_some_and(|s| s == "browser-host") {
            8
        } else {
            10
        })
        .acquire_timeout(std::time::Duration::from_secs(10))
        .idle_timeout(std::time::Duration::from_secs(20))
        // A lock that is never released becomes an error the caller can retry, not a stuck
        // process. Set on the session: PgBouncer refuses a setting in the startup options.
        .after_connect(|connection, _| {
            Box::pin(async move {
                sqlx::raw_sql("SET lock_timeout = '60s'")
                    .execute(connection)
                    .await?;
                Ok(())
            })
        })
        .connect_with(options)
        .await?;
    {
        let revisions: serde_json::Value =
            serde_json::from_str(include_str!("../sql/baseline/signatures.json"))?;
        let expected = revisions["dashboard"]["revision"]
            .as_i64()
            .ok_or("Missing dashboard schema revision.")?;
        let ready:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM homelab_meta.schema_revision WHERE singleton AND component='dashboard' AND version::bigint=$1)").bind(expected).fetch_one(&pool).await?;
        if !ready {
            return Err(
                "The dashboard requires the schema revision shipped with this release."
                    .into(),
            );
        }
    }
    match args.first().map(String::as_str) {
        #[cfg(unix)]
        Some("browser-host") if args.get(1).is_some_and(|arg| arg == "recover") && args.len() == 2 => {
            mira::browser_host::recover(&pool).await.map_err(|e| e.1.into())
        }
        #[cfg(unix)]
        Some("browser-host") if args.len()==1 || (args.len()==2 && args[1]=="--once") => {
            if args.len()==1 { return mira::host::serve(&pool).await.map_err(|e|e.1.into()); }
            mira::browser_host::serve(&pool,true,worker::shutdown(),None).await.map_err(|e|e.1.into())
        }
        #[cfg(unix)]
        Some("code-host") if args.len() == 1 || (args.len() == 2 && args[1] == "--once") => {
            mira::code_host::serve(&pool,args.len()==2,worker::shutdown(),None).await.map_err(|e|e.1.into())
        }
        Some("mira") => {
            let (path, once) = match &args[1..] {
                [] => (env::var("HOMELAB_MIRA_CONFIG")?, false),
                [flag] if flag == "--once" => (env::var("HOMELAB_MIRA_CONFIG")?, true),
                [path] => (path.clone(), false),
                [path, flag] if flag == "--once" => (path.clone(), true),
                _ => return Err("Usage: homelab-backend mira [CONFIG] [--once]".into()),
            };
            mira::executor::run(&pool, std::path::Path::new(&path), once).await.map_err(|error|error.1)?;
            Ok(())
        }
        Some("worker") if args.len() == 1 || (args.len() == 2 && args[1] == "--once") => worker::run(&pool, args.len()==2).await,
        Some("web") if args.len() == 1 => web::serve(pool).await,
        _ => Err("Usage: homelab-backend [web | worker [--once] | browser-host [recover|--once] | code-host [--once] | terminal-host | mira [CONFIG] [--once] | codex {probe|qualify|qualify-visual} CONFIG]".into()),
    }
}
