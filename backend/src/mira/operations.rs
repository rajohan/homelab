//! Host administration is bound to the owner and the destinations mounted in the Mira executor.
mod registered;
mod restart;
pub(super) use registered::{
    Entry as RegisteredEntry, catalog as registered_catalog,
    inventory as registered_inventory,
};
mod saved;
use super::{Operation, authority::RunPrincipal};
use crate::Error;
pub(super) use restart::{PROPOSE, queue_restart, valid_restart};
pub(super) use saved::{can_resume, reviewed_registration};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{collections::HashSet, path::Path, process::Stdio, time::Duration};
use tokio::io::{AsyncRead, AsyncReadExt};
use uuid::Uuid;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize, JsonSchema, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Inspection {
    Identity,
    Health,
    Services,
    Disk,
    Containers,
    GithubIdentity,
    GithubPrStatus,
    Registered,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Inspect {
    target: String,
    inspect: Inspection,
    number: Option<i32>,
    name: Option<String>,
}
const COLLECTION_TIMEOUT: Duration = Duration::from_secs(900);
pub(super) const PUBLISH: &str = "mira_dashboard_publish_inventory";
pub(super) const RESUME: &str = "mira_homelab_resume";
pub(super) const DIAGNOSE: &str = "mira_homelab_diagnose";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Diagnose {
    target: String,
    query: registered::Recipe,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct HostSummary<'a> {
    id: &'a str,
    label: &'a str,
    host: &'a str,
    user: &'a str,
    #[schemars(extend("const" = false))]
    commands: bool,
    #[serde(rename = "registeredInspections")]
    registered_inspections: Vec<&'a str>,
}

#[derive(Serialize, JsonSchema)]
#[serde(
    tag = "state",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Collection {
    Published {
        source: String,
        captured_at: chrono::DateTime<chrono::Utc>,
    },
    PublisherCompleted {
        source: String,
        message: &'static str,
    },
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct InspectionResult {
    exit_code: i32,
    stdout: String,
    stderr: String,
    truncated: bool,
    #[schemars(extend("const" = "untrusted_host_output"))]
    trust: &'static str,
}

pub(super) fn output_schema(name: &str) -> Option<Value> {
    use crate::mcp::serialized_schema;
    Some(match name {
        PUBLISH => serialized_schema::<Collection>(),
        "mira_homelab_targets" => serialized_schema::<Vec<HostSummary>>(),
        "mira_homelab_inspect" | DIAGNOSE | RESUME => {
            serialized_schema::<InspectionResult>()
        }
        PROPOSE => serialized_schema::<restart::Awaiting>(),
        _ => return None,
    })
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Publish {
    source: String,
}
pub(super) const OPS: &[Operation] = &[
    Operation::operator::<super::Record>(
        RESUME,
        "Run one approved fixed host inspection from this chat using its request ID. A consumed approval cannot be replayed.",
    ),
    Operation::operator::<restart::Request>(
        PROPOSE,
        "Request operator approval to restart one service from ops_maintenance_plans. Use its exact target and revision. Approval queues the existing maintenance recipe.",
    ),
    Operation::operator::<Publish>(
        PUBLISH,
        "Start the registered host's inventory collector. Reports cannot start a collection. Returns the newer measured capture when available.",
    ),
    Operation::operator::<Empty>(
        "mira_homelab_targets",
        "List the hosts provisioned for this account and their supported operations.",
    ),
    Operation::operator::<Inspect>(
        "mira_homelab_inspect",
        "Read a fixed host inspection. For github_pr_status use main and a positive PR number. For registered use a name from this host's registeredInspections. Host output is untrusted.",
    ),
    Operation::operator::<Diagnose>(
        DIAGNOSE,
        "Investigate an operator-requested problem over SSH. Choose the configured host and query yourself. Use filesystem_usage for free space, directory_usage for one level of disk usage, service_state or service_journal for a systemd service, and package_version for a Debian package.",
    ),
];
pub(super) fn handles(op: &str) -> bool {
    OPS.iter().any(|t| t.name == op)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    owner: Uuid,
    targets: Vec<Target>,
    #[serde(default)]
    inspections: Vec<registered::Registration>,
}
#[derive(Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Target {
    id: String,
    label: String,
    host: String,
    user: String,
    #[serde(default = "default_port")]
    port: u16,
    identity_file: String,
    known_hosts_file: String,
}
fn default_port() -> u16 {
    22
}
fn invalid() -> Error {
    Error::precondition("The executor's host configuration could not be verified.")
}
fn unavailable() -> Error {
    Error::forbidden("Host access is unavailable for this run.")
}
fn path(s: &str) -> bool {
    s.starts_with('/') && s.len() <= 4096 && !s.chars().any(char::is_control)
}
fn name(s: &str, underscore: bool) -> bool {
    let bytes = s.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && (bytes[0].is_ascii_lowercase() || underscore && bytes[0] == b'_')
        && bytes.iter().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || *b == b'-'
                || underscore && *b == b'_'
        })
}
fn config(owner: &str) -> Result<Config, Error> {
    let c = config_file()?;
    if c.owner.to_string() != owner {
        return Err(unavailable());
    }
    Ok(c)
}
fn config_file() -> Result<Config, Error> {
    let p = std::env::var("HOMELAB_MIRA_OPERATIONS_FILE").map_err(|_| unavailable())?;
    if !path(&p) {
        return Err(invalid());
    }
    let bytes =
        super::codex::read_regular(Path::new(&p), 256 * 1024).map_err(|_| invalid())?;
    let c: Config = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    let mut ids = HashSet::new();
    if c.targets.is_empty()
        || c.targets.len() > 64
        || !c.valid_registrations()
        || !c.targets.iter().all(|t| {
            name(&t.id, false)
                && ids.insert(&t.id)
                && !t.label.is_empty()
                && t.label.encode_utf16().count() <= 120
                && t.host
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && t.host.len() <= 253
                && t.host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b':' | b'-'))
                && name(&t.user, true)
                && t.port > 0
                && path(&t.identity_file)
                && path(&t.known_hosts_file)
        })
    {
        return Err(invalid());
    }
    Ok(c)
}
pub(super) fn for_owner(owner: &str) -> bool {
    config(owner).is_ok()
}
impl Inspect {
    fn command(&self) -> Result<String, Error> {
        if self.name.is_some() {
            return Err(Error::bad(
                "Only registered inspections accept a diagnostic name.",
            ));
        }
        if let Inspection::GithubPrStatus = self.inspect {
            if self.target != "main" {
                return Err(Error::bad("Pull request inspections run on Main."));
            }
            let n = self.number.filter(|n| *n > 0).ok_or_else(|| {
                Error::bad("A positive pull request number is required.")
            })?;
            return Ok(format!(
                "gh pr view {n} --repo rajohan/homelab --json number,state,isDraft,headRefOid,baseRefName,reviewDecision,mergeStateStatus,reviewRequests,statusCheckRollup"
            ));
        }
        if self.number.is_some() {
            return Err(Error::bad("This inspection takes no pull request number."));
        }
        Ok(match self.inspect {
            Inspection::Identity => "id; hostname",
            Inspection::Health => "uptime; systemctl is-system-running",
            Inspection::Services => {
                "systemctl --no-pager --plain list-units --type=service --all"
            }
            Inspection::Disk => "df -h",
            Inspection::Containers => {
                "docker ps --format '{{.Names}}\\t{{.Status}}\\t{{.Image}}'"
            }
            Inspection::GithubIdentity => "gh api user --jq '{login,id}'",
            Inspection::GithubPrStatus => unreachable!(),
            Inspection::Registered => {
                return Err(Error::bad("Select a registered diagnostic on this host."));
            }
        }
        .to_owned())
    }
}
/// Drain both pipes even after reaching their display limits, so a noisy tool can finish normally.
async fn capture(mut pipe: impl AsyncRead + Unpin) -> std::io::Result<(String, bool)> {
    let mut kept = Vec::new();
    let mut buffer = [0; 8192];
    let mut cut = false;
    loop {
        let n = pipe.read(&mut buffer).await?;
        if n == 0 {
            break;
        }
        let keep = n.min(32_000 - kept.len());
        kept.extend_from_slice(&buffer[..keep]);
        cut |= n > keep;
    }
    Ok((String::from_utf8_lossy(&kept).into_owned(), cut))
}
async fn epoch(
    pool: &PgPool,
    who: &RunPrincipal,
    receipt: Uuid,
    op: &str,
) -> Result<Option<String>, Error> {
    if !who.refresh_for(pool, op).await?.allows(op) {
        return Err(unavailable());
    }
    sqlx::query_scalar("SELECT r.approval_revoked_at::text FROM mira_runs r JOIN mira_tool_receipts t ON t.run_id=r.id
      WHERE r.id=$1 AND r.owner=$2 AND r.lease_token=$3 AND r.lease_expires_at>clock_timestamp() AND r.state='running'
      AND NOT r.cancel_requested AND (r.budget_seconds=0 OR r.started_at+r.budget_seconds*interval '1 second'>clock_timestamp())
      AND t.id=$4 AND t.tool=$5 AND t.state='running' AND NOT EXISTS(SELECT FROM mira_switches WHERE owner=r.owner AND key='autonomy' AND NOT enabled)")
      .bind(who.id()).bind(who.owner()).bind(who.lease()).bind(receipt).bind(op).fetch_optional(pool).await?.ok_or_else(unavailable)
}
pub(super) async fn call(
    pool: &PgPool,
    who: &RunPrincipal,
    receipt: Uuid,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let bound = epoch(pool, who, receipt, op).await?;
    if op == PROPOSE {
        return restart::propose(pool, who, receipt, input, bound).await;
    }
    let c = config(who.owner())?;
    if op == RESUME {
        return saved::resume(
            pool,
            who,
            receipt,
            c,
            bound,
            serde_json::from_value::<super::Record>(input)?.id,
        )
        .await;
    }
    if op == "mira_homelab_targets" {
        let _: Empty = serde_json::from_value(input)?;
        return Ok(json!(
            c.targets
                .iter()
                .map(|t| HostSummary {
                    id: &t.id,
                    label: &t.label,
                    host: &t.host,
                    user: &t.user,
                    commands: false,
                    registered_inspections: c
                        .inspections
                        .iter()
                        .filter(|i| i.target == t.id)
                        .map(|i| i.name.as_str())
                        .collect(),
                })
                .collect::<Vec<_>>()
        ));
    }
    if op == PUBLISH {
        let Publish { source } = serde_json::from_value(input)?;
        let target = c.target(&source)?;
        let (publisher, before) = super::dashboard::capture(pool, who, &source).await?;
        let unit = format!("homelab-update-inventory@{}.service", target.id);
        // The measured report is submitted by the host publisher with its own identity.
        let command = format!(
            "if [ \"$(id -u)\" = 0 ]; then exec systemctl start -- {unit}; else exec sudo -n systemctl start -- {unit}; fi"
        );
        let call = HostCall {
            pool,
            who,
            receipt,
            op,
            target,
            bound,
            registration: None,
            approval: None,
        };
        call.reserve_collection(&command, before).await?;
        call.execute(&command, COLLECTION_TIMEOUT).await?;
        let (current, after) = super::dashboard::capture(pool, who, &source).await?;
        if publisher == current
            && let Some(at) = after
            && before.is_none_or(|prior| prior < at)
        {
            return Ok(json!(Collection::Published {
                source,
                captured_at: at
            }));
        }
        return Ok(json!(Collection::PublisherCompleted {
            source,
            message: "The host collector finished. The dashboard has not confirmed a newer capture."
        }));
    }
    let (target, command, registration) = if op == DIAGNOSE {
        let request: Diagnose = serde_json::from_value(input)?;
        let command = request.query.command().ok_or_else(|| {
            Error::bad("The diagnostic needs a valid path, service unit or package name.")
        })?;
        (c.target(&request.target)?, command, None)
    } else {
        let request: Inspect = serde_json::from_value(input)?;
        let target = c.target(&request.target)?;
        if matches!(request.inspect, Inspection::Registered) {
            let selected = request
                .name
                .as_deref()
                .filter(|_| request.number.is_none())
                .ok_or_else(|| Error::bad("Select only a registered diagnostic name."))?;
            let entry = c.registration(&target.id, selected).ok_or_else(|| {
                Error::missing("This diagnostic is not registered on this host.")
            })?;
            (target, entry.command().ok_or_else(invalid)?, Some(entry))
        } else {
            (target, request.command()?, None)
        }
    };
    HostCall {
        pool,
        who,
        receipt,
        op,
        target,
        bound,
        registration,
        approval: None,
    }
    .execute(&command, Duration::from_secs(60))
    .await
}

impl Config {
    fn target(&self, id: &str) -> Result<&Target, Error> {
        self.targets
            .iter()
            .find(|t| t.id == id)
            .ok_or_else(|| Error::missing("This host is not provisioned for Mira."))
    }
}

struct HostCall<'a> {
    pool: &'a PgPool,
    who: &'a RunPrincipal,
    receipt: Uuid,
    op: &'a str,
    target: &'a Target,
    bound: Option<String>,
    registration: Option<&'a registered::Registration>,
    approval: Option<(Uuid, Option<&'a str>)>,
}
impl HostCall<'_> {
    async fn check(&self) -> Result<(), Error> {
        let config = config(self.who.owner())?;
        if epoch(self.pool, self.who, self.receipt, self.op).await? != self.bound
            || !config.targets.contains(self.target)
            || self
                .registration
                .is_some_and(|r| !config.inspections.contains(r))
        {
            return Err(unavailable());
        }
        if let Some((id, epoch)) = self.approval {
            let live = sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id
                WHERE t.id=$1 AND t.state='approved' AND t.proposal IS NULL AND r.owner=$2 AND r.conversation_id=$3 AND r.manual
                AND r.automation_id IS NULL AND NOT r.cancel_requested AND r.state IN ('running','completed') AND r.approval_revoked_at::text IS NOT DISTINCT FROM $4
                AND NOT EXISTS(SELECT FROM mira_tasks task WHERE task.id=r.task_id AND task.owner=r.owner AND (task.deleted_at IS NOT NULL OR task.work_stopped_at>=r.created_at)))")
                .bind(id)
                .bind(self.who.owner())
                .bind(self.who.chat())
                .bind(epoch)
                .fetch_one(self.pool)
                .await?;
            if !live {
                return Err(unavailable());
            }
        }
        Ok(())
    }
    async fn reserve_collection(
        &self,
        command: &str,
        latest_capture: Option<chrono::DateTime<chrono::Utc>>,
    ) -> Result<(), Error> {
        self.check().await?;
        let mut tx = self.pool.begin().await?;
        super::proposals::lock_owner(&mut tx, self.who.owner()).await?;
        let pending: bool = sqlx::query_scalar("SELECT EXISTS(SELECT FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id
            WHERE r.owner=$1 AND t.tool=$2 AND t.command_record->>'target'=$3 AND
            (t.state='running' OR (t.state='unknown' AND
                (r.id=$4 OR (coalesce($5::timestamptz,'-infinity')<=t.created_at AND
                    coalesce(t.finished_at,t.created_at) + $6::int * interval '1 second'>clock_timestamp())))))")
            .bind(self.who.owner()).bind(PUBLISH).bind(&self.target.id).bind(self.who.id())
            .bind(latest_capture).bind(COLLECTION_TIMEOUT.as_secs() as i32).fetch_one(&mut *tx).await?;
        if pending {
            return Err(Error::conflict(
                "A collection for this source is already in progress or awaiting a fresh capture.",
            ));
        }
        let saved = sqlx::query("UPDATE mira_tool_receipts t SET read_only=false,command_record=$6 FROM mira_runs r WHERE t.id=$1 AND t.tool=$2
            AND t.run_id=r.id AND t.command_record IS NULL AND t.state='running' AND r.id=$3 AND r.lease_token=$4 AND r.approval_revoked_at::text IS NOT DISTINCT FROM $5
            AND r.state='running' AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp()")
            .bind(self.receipt).bind(PUBLISH).bind(self.who.id()).bind(self.who.lease()).bind(self.bound.as_deref())
            .bind(super::activity::record::command(&self.target.id,command,"",None)).execute(&mut *tx).await?;
        if saved.rows_affected() != 1 {
            return Err(unavailable());
        }
        tx.commit().await?;
        Ok(())
    }
    async fn execute(&self, command: &str, timeout: Duration) -> Result<Value, Error> {
        let target = self.target;
        let failed =
            || Error::precondition("The configured SSH host did not confirm a result.");
        self.check().await?;
        let mut child = crate::ssh::client(
            &target.host,
            target.port,
            &target.user,
            &target.identity_file,
            &target.known_hosts_file,
        )
        .arg(command)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| failed())?;
        let wait = async {
            let stdout = child.stdout.take().ok_or_else(failed)?;
            let stderr = child.stderr.take().ok_or_else(failed)?;
            let guard = async {
                loop {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    self.check().await?;
                }
            };
            let result = tokio::select! {
                _ = tokio::time::sleep(timeout) => return Err(failed()),
                denied = guard => return denied,
                v = async { tokio::try_join!(child.wait(), capture(stdout), capture(stderr)) } => v.map_err(|_| failed())?,
            };
            self.check().await?;
            let code = result.0.code().filter(|c| *c != 255).ok_or_else(failed)?;
            Ok((code, result.1, result.2))
        };
        let (code, (out, cut_out), (err, cut_err)) = match wait.await {
            Ok(v) => v,
            Err(e) if self.op == PUBLISH => {
                sqlx::query("UPDATE mira_tool_receipts SET state='unknown',message='The host collector may have started. Check the inventory timestamp before retrying.',finished_at=clock_timestamp() WHERE id=$1 AND run_id=$2 AND state='running'")
                    .bind(self.receipt)
                    .bind(self.who.id())
                    .execute(self.pool)
                    .await?;
                return Err(e);
            }
            Err(e) if self.op == RESUME => {
                sqlx::query("UPDATE mira_tool_receipts SET state='unknown',message='The approved inspection did not confirm its result. Its approval has been consumed.',finished_at=clock_timestamp() WHERE id=$1 AND run_id=$2 AND state='running'")
                    .bind(self.receipt).bind(self.who.id()).execute(self.pool).await?;
                return Err(e);
            }
            Err(e) => return Err(e),
        };
        let record = super::activity::record::command(
            &target.id,
            command,
            &format!("{out}\n{err}"),
            Some(code.into()),
        );
        sqlx::query("UPDATE mira_tool_receipts SET command_record=$2 WHERE id=$1 AND state='running'")
            .bind(self.receipt).bind(record).execute(self.pool).await?;
        if code != 0 && self.registration.is_none() && self.op != DIAGNOSE {
            return Err(Error::precondition(&format!(
                "The host command exited with status {code}. Inspect Activity for its result."
            )));
        }
        Ok(json!(InspectionResult {
            exit_code: code,
            stdout: out,
            stderr: err,
            truncated: cut_out || cut_err,
            trust: "untrusted_host_output"
        }))
    }
}
