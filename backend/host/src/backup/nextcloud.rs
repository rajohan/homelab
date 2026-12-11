//! Prepares Nextcloud for the ordinary backup of its virtual machine and resumes it
//! afterwards. The database dump it writes is part of that backup, not a job of its own.
use super::tools::{Step, Stop, lock, sha256, short_hostname, umask_private};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::{self, Write},
    mem::MaybeUninit,
    os::{fd::AsRawFd, unix::fs::PermissionsExt},
    path::Path,
    process::Stdio,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::process::Command;

const ROOT: &str = "/var/lib/nextcloud-backup";
const STATE: &str = "/var/lib/nextcloud-backup/state.json";
const PENDING: &str = "/var/lib/nextcloud-backup/.nextcloud.dump.pending";
const UNITS: [&str; 7] = [
    "nextcloud-cron.timer",
    "nextcloud-shared-scan.timer",
    "homelab-nextcloud-apps.timer",
    "nextcloud-cron.service",
    "nextcloud-shared-scan.service",
    "homelab-nextcloud-apps.service",
    "php8.4-fpm.service",
];
const FAILED: &str = "Nextcloud backup operation failed; inspect the named local service";
const DATABASE: &str = "Nextcloud does not use the expected database";
const CONFIG: &str = "require '/srv/workspaces/nextcloud/config/config.php'; $base = $CONFIG; require '/srv/workspaces/nextcloud/config/doppler.config.php'; $CONFIG = array_replace($base, $CONFIG); echo json_encode(array_intersect_key($CONFIG,array_flip(['dbhost','dbport','dbname','dbuser','dbpassword'])));";

/// Written before Nextcloud is paused, so that a later run knows what to undo. The
/// script this verb replaced wrote the same file, and either one resumes the other's.
#[derive(Serialize, Deserialize)]
struct State {
    started: f64,
    boot_id: String,
    owns_maintenance: bool,
    restart: Vec<String>,
}

#[derive(Serialize)]
struct Manifest<'a> {
    created: f64,
    database: &'a str,
    file: &'a str,
    sha256: String,
    bytes: u64,
    nextcloud_version: &'a Value,
    external_files_backup: &'a str,
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |time| time.as_secs_f64())
}

fn boot_id() -> io::Result<String> {
    Ok(fs::read_to_string("/proc/sys/kernel/random/boot_id")?
        .trim()
        .to_owned())
}

fn tool(name: &str, args: &[&str]) -> Command {
    let mut command = Command::new(name);
    command.args(args).kill_on_drop(true);
    command
}

fn occ(args: &[&str]) -> Command {
    let mut command = tool(
        "runuser",
        &[
            "-u",
            "www-data",
            "--",
            "php",
            "/srv/workspaces/nextcloud/occ",
        ],
    );
    command.args(args);
    command
}

/// What a step printed. Nothing a step prints is shown, and a step that fails or runs
/// out of time ends with the same message. While a preparation runs, `deadline` is the
/// end of its budget and a step gets at most what is left of it.
async fn step(
    mut command: Command,
    seconds: u64,
    deadline: Option<Instant>,
) -> Step<Vec<u8>> {
    let mut limit = Duration::from_secs(seconds);
    if let Some(deadline) = deadline {
        let left = deadline.saturating_duration_since(Instant::now());
        limit = limit.min(left.max(Duration::from_secs(1)));
    }
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let child = command.spawn().map_err(|_| Stop::new(FAILED))?;
    match tokio::time::timeout(limit, child.wait_with_output()).await {
        Ok(Ok(output)) if output.status.success() => Ok(output.stdout),
        _ => Err(Stop::new(FAILED)),
    }
}

/// Replaces a file in the backup directory with this value, readable by root only.
fn atomic(path: &str, value: &impl Serialize) -> Step<()> {
    let text = serde_json::to_string_pretty(value).map_err(io::Error::from)?;
    let mut file = tempfile::Builder::new()
        .prefix(".backup-")
        .tempfile_in(ROOT)?;
    file.write_all(text.as_bytes())?;
    file.write_all(b"\n")?;
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))?;
    file.persist(path)
        .map_err(|failed| Stop::from(failed.error))?;
    Ok(())
}

fn state() -> Step<Option<State>> {
    if !Path::new(STATE).exists() {
        return Ok(None);
    }
    let state = serde_json::from_slice(&fs::read(STATE)?).map_err(io::Error::from)?;
    Ok(Some(state))
}

async fn resume() -> Step<()> {
    let Some(state) = state()? else {
        return Ok(());
    };
    // Never clear maintenance mode that was already on before the preparation.
    if state.owns_maintenance {
        step(occ(&["maintenance:mode", "--off"]), 60, None).await?;
    }
    for unit in &state.restart {
        step(tool("systemctl", &["start", unit]), 60, None).await?;
    }
    fs::remove_file(STATE)?;
    println!("Nextcloud resumed after PBS preparation/backup.");
    Ok(())
}

fn free_bytes() -> io::Result<u128> {
    let directory = fs::File::open(ROOT)?;
    let mut stat = MaybeUninit::<libc::statvfs>::uninit();
    if unsafe { libc::fstatvfs(directory.as_raw_fd(), stat.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let stat = unsafe { stat.assume_init() };
    Ok(u128::from(stat.f_bavail) * u128::from(stat.f_frsize))
}

/// Pauses Nextcloud and writes the verified database dump. The caller resumes Nextcloud
/// if any of this fails.
async fn quiesce(status: &Value, deadline: Instant) -> Step<()> {
    let deadline = Some(deadline);
    step(occ(&["maintenance:mode", "--on"]), 60, deadline).await?;
    let mut stop = tool("systemctl", &["stop"]);
    stop.args(UNITS);
    step(stop, 120, deadline).await?;

    let config = step(tool("php", &["-r", CONFIG]), 60, deadline).await?;
    let db: Value = serde_json::from_slice(&config).map_err(|_| Stop::new(FAILED))?;
    let text = |key: &str| {
        db.get(key)
            .and_then(Value::as_str)
            .ok_or(Stop::new(DATABASE))
    };
    let (name, user, address) = (text("dbname")?, text("dbuser")?, text("dbhost")?);
    if name != "nextcloud" || user != "nextcloud_app" {
        return Err(Stop::new(DATABASE));
    }
    let (host, embedded) = address.rsplit_once(':').unwrap_or((address, ""));
    let port = match db.get("dbport") {
        Some(Value::Number(port)) if port.as_f64() != Some(0.0) => port.to_string(),
        Some(Value::String(port)) if !port.is_empty() => port.clone(),
        _ if !embedded.is_empty() => embedded.to_owned(),
        _ => "5432".to_owned(),
    };
    if host != "db.home.rajohan.no" || port.trim() != "6432" {
        return Err(Stop::new(DATABASE));
    }

    let file = format!("--file={PENDING}");
    let mut dump = tool(
        "/usr/bin/pg_dump",
        &[
            "-h",
            host,
            "-p",
            "6432",
            "-U",
            user,
            "-d",
            name,
            "--format=custom",
            &file,
        ],
    );
    dump.env("PGPASSWORD", text("dbpassword")?)
        .env("PGSSLMODE", "verify-full")
        .env("PGSSLROOTCERT", "/etc/ssl/certs/ca-certificates.crt")
        .env("PGCONNECT_TIMEOUT", "10");
    // A dump that grows past this is cut off by the kernel, and the dump fails.
    unsafe {
        dump.pre_exec(|| {
            let limit = libc::rlimit {
                rlim_cur: 2 << 30,
                rlim_max: 2 << 30,
            };
            if libc::setrlimit(libc::RLIMIT_FSIZE, &limit) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    umask_private();
    step(dump, 180, deadline).await?;
    // This reads every data block and not only the table of contents, so a dump that
    // is cut off or damaged fails here.
    let restore = tool("/usr/bin/pg_restore", &["--file=/dev/null", PENDING]);
    step(restore, 180, deadline).await?;
    let checksum = sha256(Path::new(PENDING))?;
    let stored = format!("{ROOT}/nextcloud.dump");
    fs::rename(PENDING, &stored)?;
    let manifest = Manifest {
        created: now(),
        database: "nextcloud",
        file: "nextcloud.dump",
        sha256: checksum,
        bytes: fs::metadata(&stored)?.len(),
        nextcloud_version: status.get("versionstring").ok_or(Stop::new(FAILED))?,
        external_files_backup: "PBS vm/108",
    };
    atomic(&format!("{ROOT}/manifest.json"), &manifest)?;
    println!(
        "Nextcloud quiesced; verified database dump included in the upcoming PBS VM snapshot."
    );
    Ok(())
}

async fn prepare() -> Step<()> {
    if Path::new(STATE).exists() {
        return Err(Stop::new("Existing backup preparation requires review"));
    }
    if free_bytes()? <= 1 << 30 {
        return Err(Stop::new("Insufficient free space for backup preparation"));
    }
    // The vzdump hook on the Proxmox host waits 240 seconds for the whole preparation.
    let deadline = Instant::now() + Duration::from_secs(200);
    let status = step(occ(&["status", "--output=json"]), 60, Some(deadline)).await?;
    let status: Value = serde_json::from_slice(&status).map_err(|_| Stop::new(FAILED))?;
    if status.get("installed") != Some(&Value::Bool(true))
        || status.get("maintenance") != Some(&Value::Bool(false))
        || status.get("needsDbUpgrade") != Some(&Value::Bool(false))
    {
        return Err(Stop::new(
            "Nextcloud is not in a state that can be backed up",
        ));
    }
    let mut active = Vec::new();
    for unit in UNITS {
        let left = deadline.saturating_duration_since(Instant::now());
        let limit = left.clamp(Duration::from_secs(1), Duration::from_secs(10));
        let mut check = tool("systemctl", &["is-active", "--quiet", unit]);
        let mut child = check.spawn().map_err(|_| Stop::new(FAILED))?;
        match tokio::time::timeout(limit, child.wait()).await {
            Ok(Ok(status)) if status.success() => active.push(unit),
            Ok(_) => {}
            Err(_) => return Err(Stop::new(FAILED)),
        }
    }
    // Restart the timers and FPM, not the scans that have finished. The timers start
    // those as usual.
    let state = State {
        started: now(),
        boot_id: boot_id()?,
        owns_maintenance: true,
        restart: active
            .into_iter()
            .filter(|unit| unit.ends_with(".timer") || *unit == "php8.4-fpm.service")
            .map(str::to_owned)
            .collect(),
    };
    atomic(STATE, &state)?;
    let outcome = quiesce(&status, deadline).await;
    if outcome.is_err() {
        match fs::remove_file(PENDING) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(error.into());
            }
            _ => {}
        }
        // Resuming must not be cut short by a budget the preparation has already spent.
        resume().await?;
    }
    outcome
}

pub(super) async fn run(mode: &str) -> Step<()> {
    if unsafe { libc::geteuid() } != 0 || short_hostname()? != "nextcloud" {
        return Err(Stop::new("Run as root on the Nextcloud host only"));
    }
    match fs::create_dir(ROOT) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => {
            return Err(error.into());
        }
        _ => {}
    }
    fs::set_permissions(ROOT, fs::Permissions::from_mode(0o700))?;
    let Some(_lock) = lock(&Path::new(ROOT).join("lock"))? else {
        return Err(Stop::new("Another Nextcloud backup operation is running"));
    };
    match mode {
        "recover" => {
            // Only a pause that a restart or a lost backup left behind is resumed.
            if let Some(state) = state()?
                && (state.boot_id != boot_id()? || now() - state.started > 900.0)
            {
                resume().await?;
            }
            Ok(())
        }
        "resume" => resume().await,
        "prepare" => prepare().await,
        _ => Err(Stop::new("Unknown Nextcloud backup operation")),
    }
}
