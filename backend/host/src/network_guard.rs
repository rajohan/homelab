//! Check or repair consumers that lost the Gluetun network namespace.
//! Never reads secrets or raw logs. Every reported value is a fixed category.
use crate::command;
use serde_json::{Number, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::Path,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const PROVIDER: &str = "gluetun";
const CONSUMERS: [&str; 4] = ["gost", "flaresolverr", "jackett", "bitmagnet"];
const STABLE_SECONDS: f64 = 30.0;
const COOLDOWN_SECONDS: f64 = 120.0;
const WINDOW_SECONDS: f64 = 1800.0;
const MAX_ROUNDS: usize = 3;
const STATE: &str = "/var/lib/homelab-services-network-guard/state.json";
const LOCK: &str = "/run/homelab-services-network-guard/guard.lock";
const COMPOSE_LOCK: &str = "/run/homelab-services/compose.lock";
const FORMAT: &str = concat!(
    r#"{"id":{{json .Id}},"pid":{{json .State.Pid}},"#,
    r#""running":{{json .State.Running}},"paused":{{json .State.Paused}},"#,
    r#""restarting":{{json .State.Restarting}},"dead":{{json .State.Dead}},"#,
    r#""health":{{if .State.Health}}{{json .State.Health.Status}}{{else}}null{{end}},"#,
    r#""started":{{json .State.StartedAt}},"mode":{{json .HostConfig.NetworkMode}},"#,
    r#""project":{{json (index .Config.Labels "com.docker.compose.project")}},"#,
    r#""service":{{json (index .Config.Labels "com.docker.compose.service")}}}"#
);
/// An unexpected failure. It ends the run even inside a per-consumer step.
const FAILED: &str = "guard_failed";

/// A fixed, safe error category, never a subprocess or error payload.
type Checked<T> = std::result::Result<T, &'static str>;

#[derive(Clone, PartialEq)]
struct Container {
    ident: String,
    pid: i64,
    running: bool,
    healthy: bool,
    /// Microseconds since the epoch.
    started: i64,
    network_mode: String,
}

struct Outcome {
    ok: bool,
    events: Vec<String>,
    repaired: Vec<&'static str>,
}

struct Docker {
    deadline: Instant,
}

impl Docker {
    async fn command(&self, args: &[&str]) -> Checked<String> {
        let remaining = self
            .deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_secs(20));
        if remaining.is_zero() {
            return Err("run_deadline");
        }
        let mut docker = command::prepared("/usr/bin/docker", args, false, None)
            .map_err(|_| "docker_unavailable")?;
        docker
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .env("DOCKER_HOST", "unix:///var/run/docker.sock")
            .env_remove("HOME");
        match command::capture_command(docker, None, remaining).await {
            Ok((status, out, _)) if status.success() && out.len() <= 8192 => Ok(out),
            Ok(_) => Err("docker_operation_failed"),
            Err(error) if error.is::<std::string::FromUtf8Error>() => Err(FAILED),
            Err(error) if error.to_string().contains("output limit") => {
                Err("docker_operation_failed")
            }
            Err(_) => Err("docker_unavailable"),
        }
    }

    async fn inspect(&self, service: &str) -> Checked<Container> {
        let name = format!("homelab-services-{service}-1");
        let out = self
            .command(&["inspect", "--format", FORMAT, &name])
            .await?;
        const INVALID: &str = "invalid_docker_metadata";
        let row: Value = serde_json::from_str(&out).map_err(|_| INVALID)?;
        let flag = |key: &str| row.get(key).and_then(Value::as_bool).ok_or(INVALID);
        if row.get("project").ok_or(INVALID)? != "homelab-services"
            || row.get("service").ok_or(INVALID)? != service
        {
            return Err(INVALID);
        }
        let ident = row.get("id").and_then(Value::as_str).ok_or(INVALID)?;
        if !container_id(ident) {
            return Err(INVALID);
        }
        let pid = match row.get("pid").ok_or(INVALID)? {
            Value::Number(pid) => pid.as_i64().filter(|pid| (0..1 << 31).contains(pid)),
            _ => None,
        }
        .ok_or(INVALID)?;
        let (running, paused, restarting, dead) = (
            flag("running")?,
            flag("paused")?,
            flag("restarting")?,
            flag("dead")?,
        );
        let healthy = match row.get("health").ok_or(INVALID)? {
            Value::Null => false,
            Value::String(health) => match health.as_str() {
                "healthy" => true,
                "starting" | "unhealthy" => false,
                _ => return Err(INVALID),
            },
            _ => return Err(INVALID),
        };
        let mode = row
            .get("mode")
            .and_then(Value::as_str)
            .filter(|mode| mode.chars().count() <= 100)
            .ok_or(INVALID)?;
        if paused || restarting || dead {
            return Err("container_transitioning");
        }
        let started = match row.get("started").ok_or(INVALID)? {
            Value::String(started) => chrono::DateTime::parse_from_rfc3339(started)
                .map_err(|_| INVALID)?
                .timestamp_micros(),
            _ => return Err(FAILED),
        };
        if running && pid <= 0 {
            return Err(INVALID);
        }
        Ok(Container {
            ident: ident.to_owned(),
            pid,
            running,
            healthy,
            started,
            network_mode: mode.to_owned(),
        })
    }

    fn namespace(&self, pid: i64) -> Checked<String> {
        let value = fs::read_link(format!("/proc/{pid}/ns/net"))
            .map_err(|_| "namespace_unavailable")?;
        value
            .to_str()
            .filter(|value| {
                value
                    .strip_prefix("net:[")
                    .and_then(|rest| rest.strip_suffix(']'))
                    .is_some_and(|inode| {
                        !inode.is_empty() && inode.bytes().all(|b| b.is_ascii_digit())
                    })
            })
            .map(str::to_owned)
            .ok_or("invalid_namespace")
    }

    async fn restart(&self, ident: &str) -> Checked<()> {
        if !container_id(ident) {
            return Err("invalid_container_id");
        }
        self.command(&["restart", "--time", "10", ident]).await?;
        Ok(())
    }
}

fn container_id(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn clock() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(f64::NAN, |now| now.as_secs_f64())
}

fn read_state() -> Checked<Vec<Number>> {
    const INVALID: &str = "invalid_recovery_state";
    let path = Path::new(STATE);
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => return Err(INVALID),
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(_) => return Err(INVALID),
    }
    if fs::metadata(path).map_err(|_| INVALID)?.len() > 1024 {
        return Err(INVALID);
    }
    let data: Value = serde_json::from_slice(&fs::read(path).map_err(|_| INVALID)?)
        .map_err(|_| INVALID)?;
    let values = data
        .get("attempts")
        .and_then(Value::as_array)
        .filter(|values| values.len() <= MAX_ROUNDS)
        .ok_or(INVALID)?;
    if data.get("version").and_then(Value::as_f64) != Some(1.0) {
        return Err(INVALID);
    }
    let mut attempts = Vec::new();
    let mut last = 0.0;
    for value in values {
        let Value::Number(number) = value else {
            return Err(INVALID);
        };
        let stamp = number
            .as_f64()
            .filter(|stamp| stamp.is_finite() && *stamp >= last)
            .ok_or(INVALID)?;
        last = stamp;
        attempts.push(number.clone());
    }
    Ok(attempts)
}

fn write_state(attempts: &[Number]) -> Checked<()> {
    const FAILURE: &str = "recovery_state_write_failed";
    let path = Path::new(STATE);
    let parent = path.parent().ok_or(FAILURE)?;
    let link = |path: &Path| {
        fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
    };
    if link(path) || link(parent) || !parent.is_dir() {
        return Err(FAILURE);
    }
    let body = format!(
        r#"{{"version": 1, "attempts": [{}]}}"#,
        attempts
            .iter()
            .map(Number::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    );
    // The temporary file is created with mode 0600 and removed if any step fails.
    let mut temp = tempfile::Builder::new()
        .prefix(".guard-")
        .tempfile_in(parent)
        .map_err(|_| FAILURE)?;
    temp.write_all(body.as_bytes()).map_err(|_| FAILURE)?;
    temp.as_file().sync_all().map_err(|_| FAILURE)?;
    temp.persist(path).map_err(|_| FAILURE)?;
    Ok(())
}

async fn provider(docker: &Docker) -> Checked<(Container, String)> {
    let row = docker.inspect(PROVIDER).await?;
    if !row.running || !row.healthy {
        return Err("provider_not_ready");
    }
    let age = clock() - row.started as f64 / 1e6;
    if !age.is_finite() || age < STABLE_SECONDS {
        return Err("provider_unstable");
    }
    let namespace = docker.namespace(row.pid)?;
    Ok((row, namespace))
}

async fn same_provider(docker: &Docker, expected: &(Container, String)) -> Checked<()> {
    if provider(docker).await? != *expected {
        return Err("provider_changed");
    }
    Ok(())
}

fn valid_reference(row: &Container, vpn: &Container) -> Checked<()> {
    if row.network_mode != format!("container:{}", vpn.ident) {
        return Err("provider_reference_mismatch");
    }
    Ok(())
}

struct Run {
    events: Vec<String>,
    repaired: Vec<&'static str>,
    unresolved: bool,
}

impl Run {
    /// One crash-looping or missing consumer must not block other repairs.
    fn consumer<T>(&mut self, service: &str, result: Checked<T>) -> Checked<Option<T>> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(FAILED) => Err(FAILED),
            Err(condition) => {
                self.unresolved = true;
                self.events.push(format!("{service}:{condition}"));
                Ok(None)
            }
        }
    }

    fn finish(&mut self) -> bool {
        if !self.unresolved {
            self.events.push("namespaces_match".into());
        }
        !self.unresolved
    }
}

async fn reconcile(docker: &Docker, repair: bool, run: &mut Run) -> Checked<bool> {
    let baseline = provider(docker).await?;
    let (vpn, namespace) = &baseline;
    let mut stale = Vec::new();
    for service in CONSUMERS {
        let found = async {
            let row = docker.inspect(service).await?;
            if !row.running {
                return Ok(None);
            }
            valid_reference(&row, vpn)?;
            Ok(Some((docker.namespace(row.pid)? != *namespace, row)))
        }
        .await;
        match run.consumer(service, found)? {
            Some(None) => run.events.push(format!("{service}:stopped_preserved")),
            Some(Some((true, row))) => stale.push((service, row)),
            Some(Some((false, _))) | None => {}
        }
    }
    same_provider(docker, &baseline).await?;
    if stale.is_empty() {
        return Ok(run.finish());
    }
    if !repair {
        run.events.extend(
            stale
                .iter()
                .map(|(service, _)| format!("{service}:namespace_mismatch")),
        );
        return Ok(false);
    }
    let now = clock();
    let mut attempts = read_state()?;
    let stamp = |number: &Number| number.as_f64().unwrap_or(f64::INFINITY);
    if attempts.iter().any(|attempt| stamp(attempt) > now) {
        return Err("recovery_clock_moved_backwards");
    }
    attempts.retain(|attempt| now - stamp(attempt) < WINDOW_SECONDS);
    if attempts.len() >= MAX_ROUNDS {
        return Err("recovery_rate_limited");
    }
    if attempts
        .last()
        .is_some_and(|last| now - stamp(last) < COOLDOWN_SECONDS)
    {
        return Err("recovery_cooldown");
    }
    // Count before mutation so crashes and failed attempts cannot reset the budget.
    attempts.push(Number::from_f64(now).ok_or(FAILED)?);
    write_state(&attempts)?;
    for (service, original) in stale {
        same_provider(docker, &baseline).await?;
        let pending = async {
            let current = docker.inspect(service).await?;
            if !current.running {
                return Ok(None);
            }
            if current != original {
                return Err("consumer_changed");
            }
            valid_reference(&current, vpn)?;
            Ok(Some((
                docker.namespace(current.pid)? == *namespace,
                current,
            )))
        }
        .await;
        let current = match run.consumer(service, pending)? {
            Some(None) => {
                run.events.push(format!("{service}:stopped_preserved"));
                continue;
            }
            Some(Some((false, current))) => current,
            Some(Some((true, _))) | None => continue,
        };
        // Inspect the provider again immediately before the state-changing call.
        same_provider(docker, &baseline).await?;
        let restarted = docker.restart(&current.ident).await;
        let restarted = run.consumer(service, restarted)?.is_some();
        // A provider failure remains global even when the consumer call failed.
        same_provider(docker, &baseline).await?;
        if !restarted {
            continue;
        }
        let converged = async {
            let after = docker.inspect(service).await?;
            valid_reference(&after, vpn)?;
            if after.ident != current.ident
                || !after.running
                || docker.namespace(after.pid)? != *namespace
            {
                return Err("repair_not_converged");
            }
            Ok(())
        }
        .await;
        if run.consumer(service, converged)?.is_some() {
            run.repaired.push(service);
            run.events.push(format!("{service}:namespace_rejoined"));
        }
    }
    same_provider(docker, &baseline).await?;
    Ok(run.finish())
}

/// The lock is released when the returned file is closed.
fn locked(path: &str, create: bool) -> Checked<File> {
    let mut options = OpenOptions::new();
    options.read(true).custom_flags(libc::O_NOFOLLOW);
    if create {
        options.write(true).create(true).mode(0o600);
    }
    let file = options.open(path).map_err(|_| "guard_lock_unavailable")?;
    file.try_lock().map_err(|_| "guard_lock_busy")?;
    Ok(file)
}

fn approved() -> bool {
    // SAFETY: geteuid has no preconditions and cannot fail.
    let root = unsafe { libc::geteuid() } == 0;
    root && fs::read_to_string("/proc/sys/kernel/hostname")
        .is_ok_and(|name| name.trim_end_matches('\n').split('.').next() == Some("main"))
}

async fn guarded(repair: bool) -> Outcome {
    let mut run = Run {
        events: Vec::new(),
        repaired: Vec::new(),
        unresolved: false,
    };
    let result = async {
        if !approved() {
            return Err("approved_main_root_only");
        }
        let _guard = locked(LOCK, true)?;
        // Existing owner-created Compose lock: never create it as root.
        let _compose = locked(COMPOSE_LOCK, false)?;
        let docker = Docker {
            deadline: Instant::now() + Duration::from_secs(150),
        };
        reconcile(&docker, repair, &mut run).await
    }
    .await;
    let ok = match result {
        Ok(ok) => ok,
        Err(condition) => {
            run.events.push(condition.into());
            false
        }
    };
    Outcome {
        ok,
        events: run.events,
        repaired: run.repaired,
    }
}

/// Prints one JSON line. Exits with status 1 unless every consumer is resolved.
pub async fn run(flags: &[String]) -> crate::Result<()> {
    let repair = match flags {
        [] => false,
        [flag] if flag == "--check" => false,
        [flag] if flag == "--repair" => true,
        _ => return Err("invalid_network_guard_arguments".into()),
    };
    let outcome = guarded(repair).await;
    println!(
        r#"{{"ok":{},"mode":"{}","events":{},"repaired":{}}}"#,
        outcome.ok,
        if repair { "repair" } else { "check" },
        serde_json::to_string(&outcome.events)?,
        serde_json::to_string(&outcome.repaired)?,
    );
    if !outcome.ok {
        std::process::exit(1);
    }
    Ok(())
}
