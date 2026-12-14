//! Restricted TLS receiver: fixed local destinations, validated material, no shell API.
//!
//! Edge sends `{certificate, private_key}` on standard input over SSH. The pair is staged
//! privately, validated, installed, and put back if the service does not present it.
//! Neither the material nor a command's output reaches a log: a failure is a [`Fault`].
//!
//! This file is also the whole of `homelab-certificate-receive`, the static program for a
//! recipient that cannot run the host tool. Only the local helpers are shared.
use crate::local::{self, Fault};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const ROOT: &str = "/etc/homelab-certificates";
/// Where Home Assistant keeps the receiver's files: its `/etc` does not outlive an update.
const SHARED: &str = "/share/homelab-certificates";
const HA: &str = "/usr/bin/ha";
const OPENSSL: &str = "/usr/bin/openssl";
const SYSTEMCTL: &str = "/usr/bin/systemctl";
const NGINX: &str = "/usr/sbin/nginx";
const PVENODE: &str = "/usr/bin/pvenode";
const REFUSED: Fault = Fault("ValueError");
const FAILED: Fault = Fault("RuntimeError");

type Outcome<T> = Result<T, Fault>;

#[derive(Deserialize)]
struct Config {
    role: String,
    service: Option<String>,
    certificate: PathBuf,
    private_key: PathBuf,
    group: Option<String>,
    endpoints: Vec<Endpoint>,
}

#[derive(Deserialize)]
pub(crate) struct Endpoint {
    pub(crate) address: String,
    pub(crate) port: u16,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) postgres: bool,
}

/// What a target held before it was replaced: content, mode, group and, for a symbolic
/// link, where it pointed.
type Saved = (String, u32, u32, Option<String>);

#[derive(Deserialize, Serialize)]
struct Journal {
    old: Vec<Saved>,
}

/// `homelab-host certificate-receive`: one JSON line, exit code 1 when refused.
pub(crate) async fn run() {
    match receive().await {
        Ok(line) => println!("{line}"),
        Err(fault) => {
            println!(
                "{}",
                json!({
                    "ok":false, "error":fault.0,
                    "message":"TLS deployment rejected or rolled back. Inspect local service status."
                })
            );
            std::process::exit(1);
        }
    }
}

/// The receiver's directory on this recipient.
fn root() -> &'static Path {
    if Path::new(SHARED).join("receiver.json").exists() {
        Path::new(SHARED)
    } else {
        Path::new(ROOT)
    }
}

/// Runs a fixed program with a fixed environment and returns its standard output. Its
/// whole process group is ended when it outlives `seconds`.
async fn tool(path: &str, args: &[&str], seconds: u64) -> Outcome<String> {
    let mut command = tokio::process::Command::new(path);
    command
        .args(args)
        .env_clear()
        .envs([
            ("LC_ALL", "C"),
            ("PATH", "/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"),
            ("HOME", "/nonexistent"),
        ])
        .process_group(0)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if path == HA
        && let Some(token) = std::env::var_os("SUPERVISOR_TOKEN")
    {
        // The Supervisor accepts its command line only with the token of this session.
        command.env("SUPERVISOR_TOKEN", token);
    }
    let child = command.spawn().map_err(|_| Fault("OSError"))?;
    let group = child.id();
    let run =
        tokio::time::timeout(Duration::from_secs(seconds), child.wait_with_output());
    match run.await {
        Ok(Ok(output)) if output.status.success() => {
            String::from_utf8(output.stdout).map_err(|_| Fault("OSError"))
        }
        Ok(Ok(_)) => Err(FAILED),
        Ok(Err(_)) => Err(Fault("OSError")),
        Err(_) => {
            if let Some(group) = group.and_then(|id| libc::pid_t::try_from(id).ok()) {
                // The group was created for this child alone and it is still unreaped.
                unsafe { libc::kill(-group, libc::SIGKILL) };
            }
            Err(Fault("TimeoutExpired"))
        }
    }
}

/// The group's number from `/etc/group`, for a recipient whose C library cannot look it
/// up for a static program.
fn listed_group(name: &str) -> Option<u32> {
    let groups = fs::read_to_string("/etc/group").ok()?;
    groups.lines().find_map(|line| {
        let mut fields = line.split(':');
        (fields.next() == Some(name)).then(|| fields.nth(1)?.parse().ok())?
    })
}

fn text(path: &Path) -> Outcome<&str> {
    path.to_str().ok_or(REFUSED)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// When the first certificate of the file expires, in seconds since the epoch.
async fn not_after(certificate: &Path) -> Outcome<i64> {
    let args = ["x509", "-in", text(certificate)?, "-noout", "-enddate"];
    let output = tool(OPENSSL, &args, 35).await?;
    let date = output.trim().strip_prefix("notAfter=").ok_or(REFUSED)?;
    let date = date.split_whitespace().collect::<Vec<_>>().join(" ");
    chrono::NaiveDateTime::parse_from_str(&date, "%b %d %H:%M:%S %Y GMT")
        .map(|time| time.and_utc().timestamp())
        .map_err(|_| REFUSED)
}

/// Stage and validate the received pair. Returns the leaf as DER and its expiry.
async fn material(payload: &[u8], directory: &Path) -> Outcome<(Vec<u8>, i64)> {
    let serde_json::Value::Object(payload) = serde_json::from_slice(payload)? else {
        return Err(REFUSED);
    };
    let (Some(certificate), Some(private_key), 2) = (
        payload.get("certificate"),
        payload.get("private_key"),
        payload.len(),
    ) else {
        return Err(REFUSED);
    };
    let field = |value: &serde_json::Value| match value.as_str() {
        Some(value) if value.chars().count() > 20_000 => Err(REFUSED),
        Some(value) if value.is_ascii() => Ok(value.as_bytes().to_vec()),
        Some(_) => Err(Fault("UnicodeEncodeError")),
        None => Err(REFUSED),
    };
    let (certificate, private_key) = (field(certificate)?, field(private_key)?);
    let cert = directory.join("fullchain.pem");
    let key = directory.join("privkey.pem");
    local::write(&cert, ".tls-", &certificate, 0o600, Some(0))?;
    local::write(&key, ".tls-", &private_key, 0o600, Some(0))?;
    // The key belongs to the certificate when both yield the same public key.
    let mismatch = |_| Fault("SSLError");
    let public = tool(
        OPENSSL,
        &["x509", "-in", text(&cert)?, "-noout", "-pubkey"],
        35,
    )
    .await
    .map_err(mismatch)?;
    let derived = tool(
        OPENSSL,
        &["pkey", "-in", text(&key)?, "-pubout", "-passin", "pass:"],
        35,
    )
    .await
    .map_err(mismatch)?;
    if public.trim().is_empty() || public.trim() != derived.trim() {
        return Err(Fault("SSLError"));
    }
    let names = tool(
        OPENSSL,
        &[
            "x509",
            "-in",
            text(&cert)?,
            "-noout",
            "-ext",
            "subjectAltName",
        ],
        35,
    )
    .await?;
    let names = names
        .lines()
        .skip(1)
        .flat_map(|line| line.split(','))
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect::<BTreeSet<_>>();
    if names != BTreeSet::from(["DNS:home.rajohan.no", "DNS:*.home.rajohan.no"]) {
        return Err(REFUSED);
    }
    let expires = not_after(&cert).await?;
    if expires < now() + 14 * 86_400 {
        return Err(REFUSED);
    }
    let blocks = local::certificates(&certificate);
    if blocks.len() < 2 {
        return Err(REFUSED);
    }
    let leaf = directory.join("leaf.pem");
    let chain = directory.join("chain.pem");
    local::write(&leaf, ".tls-", &[blocks[0], b"\n"].concat(), 0o600, Some(0))?;
    local::write(
        &chain,
        ".tls-",
        &[blocks[1..].join(&b"\n"[..]).as_slice(), b"\n"].concat(),
        0o600,
        Some(0),
    )?;
    tool(
        OPENSSL,
        &[
            "verify",
            "-purpose",
            "sslserver",
            "-verify_hostname",
            "dns.home.rajohan.no",
            "-CApath",
            "/etc/ssl/certs",
            "-untrusted",
            text(&chain)?,
            text(&leaf)?,
        ],
        35,
    )
    .await?;
    Ok((local::leaf_der(&certificate).ok_or(REFUSED)?, expires))
}

/// Every endpoint must present exactly the expected leaf, on a connection that the
/// system trust store and the endpoint's name accept.
async fn verify(endpoints: &[Endpoint], expected: &[u8]) -> Outcome<()> {
    for endpoint in endpoints {
        let connect = if endpoint.address.contains(':') {
            format!("[{}]:{}", endpoint.address, endpoint.port)
        } else {
            format!("{}:{}", endpoint.address, endpoint.port)
        };
        let mut args = vec![
            "s_client",
            "-connect",
            &connect,
            "-servername",
            &endpoint.name,
            "-verify_hostname",
            &endpoint.name,
            "-verify_return_error",
        ];
        if endpoint.postgres {
            args.extend(["-starttls", "postgres"]);
        }
        // Standard input is closed, so the client leaves once the handshake is done.
        let output = tool(OPENSSL, &args, 6).await.map_err(|fault| {
            if fault == FAILED {
                Fault("OSError")
            } else {
                fault
            }
        })?;
        if local::leaf_der(output.as_bytes()).as_deref() != Some(expected) {
            return Err(FAILED);
        }
    }
    Ok(())
}

async fn reload_service(config: &Config) -> Outcome<()> {
    if config.role == "adguard" {
        let args = [
            "kill",
            "--kill-whom=main",
            "--signal=HUP",
            "AdGuardHome.service",
        ];
        tool(SYSTEMCTL, &args, 35).await?;
        return Ok(());
    }
    if config.role == "ha" {
        tool(HA, &["apps", "restart", "core_nginx_proxy"], 75).await?;
        return Ok(());
    }
    if config.role == "nginx" {
        tool(NGINX, &["-t"], 35).await?;
    }
    let service = config.service.as_deref().ok_or(Fault("KeyError"))?;
    tool(SYSTEMCTL, &["reload", service], 35).await?;
    Ok(())
}

/// Wait for each listener to serve the trusted leaf after startup or reload.
pub(crate) async fn wait_verified(
    endpoints: &[Endpoint],
    expected: &[u8],
) -> Outcome<()> {
    if endpoints.is_empty() {
        return Err(REFUSED);
    }
    for attempt in 0..15 {
        match verify(endpoints, expected).await {
            Ok(()) => return Ok(()),
            Err(fault) if attempt == 14 => return Err(fault),
            Err(_) => tokio::time::sleep(Duration::from_secs(1)).await,
        }
    }
    Ok(())
}

async fn install_pve(certificate: &Path, key: &Path) -> Outcome<()> {
    let args = [
        "cert",
        "set",
        text(certificate)?,
        text(key)?,
        "--force",
        "1",
    ];
    tool(PVENODE, &args, 35).await?;
    Ok(())
}

/// Put back what the targets held and wait until the service presents it again.
async fn restore(config: &Config, targets: &[PathBuf; 2], old: &[Saved]) -> Outcome<()> {
    let [first, second] = old else {
        return Err(REFUSED);
    };
    if config.role == "pve" {
        let staging = tempfile::Builder::new()
            .prefix(".restore-")
            .tempdir_in(root())?;
        let pair = [
            staging.path().join("cert.pem"),
            staging.path().join("key.pem"),
        ];
        local::write(&pair[0], ".tls-", first.0.as_bytes(), 0o600, Some(0))?;
        local::write(&pair[1], ".tls-", second.0.as_bytes(), 0o600, Some(0))?;
        install_pve(&pair[0], &pair[1]).await?;
    } else {
        for (target, (data, mode, gid, link)) in targets.iter().zip([first, second]) {
            if let Some(link) = link {
                let name = target.file_name().ok_or(REFUSED)?.to_string_lossy();
                let temporary = target.with_file_name(format!(".{name}.restore"));
                std::os::unix::fs::symlink(link, &temporary)?;
                fs::rename(&temporary, target)?;
            } else {
                local::write(target, ".tls-", data.as_bytes(), *mode, Some(*gid))?;
            }
        }
    }
    reload_service(config).await?;
    let leaf = local::leaf_der(first.0.as_bytes()).ok_or(REFUSED)?;
    wait_verified(&config.endpoints, &leaf).await
}

async fn receive() -> Outcome<String> {
    local::private_umask();
    if !local::root()
        || std::env::var_os("SSH_ORIGINAL_COMMAND")
            .is_some_and(|command| !command.is_empty())
    {
        return Err(REFUSED);
    }
    let root = root();
    let config_path = root.join("receiver.json");
    let info = fs::metadata(&config_path)?;
    if fs::symlink_metadata(&config_path)?.is_symlink()
        || info.uid() != 0
        || info.mode() & 0o022 != 0
    {
        return Err(REFUSED);
    }
    let config: Config = serde_json::from_slice(&fs::read(&config_path)?)?;
    if config.certificate == config.private_key
        || config.endpoints.is_empty()
        || config
            .endpoints
            .iter()
            .any(|e| e.address.is_empty() || e.name.is_empty() || e.port == 0)
    {
        return Err(REFUSED);
    }
    let lock = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(root.join("receiver.lock"))?;
    lock.try_lock().map_err(|_| Fault("BlockingIOError"))?;
    let targets = [config.certificate.clone(), config.private_key.clone()];
    let journal = root.join("pending.json");
    if journal.exists() {
        // A run that was killed between the journal and its removal: undo it first.
        let saved: Journal = serde_json::from_slice(&fs::read(&journal)?)?;
        restore(&config, &targets, &saved.old).await?;
        fs::remove_file(&journal)?;
    }
    let mut payload = Vec::new();
    std::io::stdin().take(45_001).read_to_end(&mut payload)?;
    if payload.len() > 45_000 {
        return Err(REFUSED);
    }
    // Private staging is removed even when validation fails; no secrets enter logs.
    let staging = tempfile::Builder::new()
        .prefix(".candidate-")
        .tempdir_in(root)?;
    let candidate = staging.path();
    let (expected, expires) = material(&payload, candidate).await?;
    let fingerprint = {
        use sha2::Digest;
        hex::encode(sha2::Sha256::digest(&expected))
    };
    let mut old = Vec::new();
    for target in &targets {
        let data = fs::read(target)?;
        let info = fs::metadata(target)?;
        let link = match fs::symlink_metadata(target)?.is_symlink() {
            true => Some(text(&fs::read_link(target)?)?.to_owned()),
            false => None,
        };
        old.push((data, info.mode() & 0o777, info.gid(), link));
    }
    if expires < not_after(&targets[0]).await? {
        return Err(REFUSED);
    }
    let pair = [
        candidate.join("fullchain.pem"),
        candidate.join("privkey.pem"),
    ];
    let mut changed = false;
    for (saved, staged) in old.iter().zip(&pair) {
        changed |= saved.0 != fs::read(staged)?;
    }
    if !changed {
        if verify(&config.endpoints, &expected).await.is_err() {
            reload_service(&config).await?;
            wait_verified(&config.endpoints, &expected).await?;
        }
    } else {
        // Persist recovery material before replacing the two service files.
        // A killed process is recovered before accepting the next request.
        let mut saved = Vec::new();
        for (data, mode, gid, link) in old {
            if !data.is_ascii() {
                return Err(Fault("UnicodeDecodeError"));
            }
            saved.push((String::from_utf8(data)?, mode, gid, link));
        }
        let pending = Journal { old: saved };
        local::write(
            &journal,
            ".tls-",
            &serde_json::to_vec(&pending)?,
            0o600,
            Some(0),
        )?;
        let installed = async {
            if config.role == "pve" {
                install_pve(&pair[0], &pair[1]).await?;
            } else {
                let group = config.group.as_deref().ok_or(Fault("KeyError"))?;
                let gid = local::gid(group)
                    .or_else(|| listed_group(group))
                    .ok_or(Fault("KeyError"))?;
                for (target, source) in targets.iter().zip(&pair) {
                    local::write(target, ".tls-", &fs::read(source)?, 0o640, Some(gid))?;
                }
            }
            reload_service(&config).await?;
            wait_verified(&config.endpoints, &expected).await
        }
        .await;
        if let Err(fault) = installed {
            restore(&config, &targets, &pending.old).await?;
            fs::remove_file(&journal)?;
            return Err(fault);
        }
        fs::remove_file(&journal)?;
    }
    let status = json!({
        "fingerprint":fingerprint, "expires":expires, "last_verified":now(), "changed":changed
    });
    local::write(
        &root.join("status.json"),
        ".tls-",
        &serde_json::to_vec(&status)?,
        0o600,
        Some(0),
    )?;
    // Edge monitors the deployed version independently of the update inventory.
    Ok(json!({
        "ok":true, "changed":changed, "fingerprint":fingerprint,
        "expires":expires, "version":env!("CARGO_PKG_VERSION")
    })
    .to_string())
}
