//! Doppler -> protected tmpfs files, with Doppler's own encrypted offline cache.
//!
//! No secret value, command output or environment content is logged or put into an error:
//! every failure is a [`Fault`], which holds fixed text only. Each host token can read
//! only the keys its host configuration names.
use crate::{
    command,
    local::{self, Fault},
    python_json::{self, Node},
};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt, fchown},
    path::Path,
    time::Duration,
};

const CONFIG: &str = "/etc/homelab-secrets";
const RUN: &str = "/run/homelab-secrets";
const STATE: &str = "/var/lib/homelab-secrets";
const DOPPLER: &str = "/usr/bin/doppler";
const MISSING: Fault = Fault("KeyError");
const MISTYPED: Fault = Fault("TypeError");

type Outcome<T> = Result<T, Fault>;

/// `homelab-host secrets prepare | offline-check | values KEY... | pgadmin`. A failure is one line
/// on standard error and exit code 1.
pub(crate) async fn run(args: &[String]) {
    let result = match args {
        [verb] if verb == "prepare" => prepare().await,
        [verb] if verb == "offline-check" => offline_check().await,
        [verb, keys @ ..] if verb == "values" && !keys.is_empty() => values(keys).await,
        [verb, keys @ ..] if verb == "environment" => environment(keys),
        [verb] if verb == "pgadmin" => pgadmin().await,
        _ => Err(Fault("Use prepare or offline-check")),
    };
    if let Err(fault) = result {
        eprintln!("Secret preparation failed: {fault}");
        std::process::exit(1);
    }
}

/// The file's text, if only root can have written it (`private`: or read it).
pub(crate) fn owned_file(path: &Path, private: bool) -> Outcome<String> {
    let unsafe_metadata = |info: &fs::Metadata| {
        !info.file_type().is_file()
            || info.uid() != 0
            || info.mode() & (if private { 0o077 } else { 0o022 }) != 0
            || info.len() > 524_288
    };
    if unsafe_metadata(&fs::symlink_metadata(path)?) {
        return Err(Fault("Unsafe source metadata"));
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if unsafe_metadata(&file.metadata()?) {
        return Err(Fault("Unsafe source metadata"));
    }
    let mut bytes = Vec::new();
    file.take(524_289).read_to_end(&mut bytes)?;
    if bytes.len() > 524_288 {
        return Err(Fault("Unsafe source metadata"));
    }
    Ok(String::from_utf8(bytes)?)
}

fn directory(path: &str, mode: u32) -> Outcome<()> {
    match fs::DirBuilder::new().mode(mode).create(path) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e.into()),
        _ => (),
    }
    let info = fs::symlink_metadata(path)?;
    if !info.is_dir() || info.uid() != 0 || info.mode() & 0o7777 != mode {
        return Err(Fault("Unsafe directory metadata"));
    }
    Ok(())
}

struct Manifest {
    host: String,
    config: String,
    keys: Vec<String>,
    document: Node,
}

fn manifest() -> Outcome<Manifest> {
    let document: Node = serde_json::from_str(&owned_file(
        &Path::new(CONFIG).join("manifest.json"),
        false,
    )?)?;
    if document.entries().is_none() {
        return Err(MISTYPED);
    }
    let host = crate::short_hostname()?;
    let mut allowed = vec![format!("hosts_{host}")];
    if host == "mesh" {
        allowed.push("apps_mesh".to_owned());
    }
    if matches!(host.as_str(), "main" | "pbs" | "adguard" | "mesh" | "nas") {
        allowed.push("hosts_logging".to_owned());
    }
    let named = document.get("host").ok_or(MISSING)?;
    let config = document.get("config").ok_or(MISSING)?;
    let config = match config.text() {
        Some(config)
            if named.text() == Some(&host) && allowed.iter().any(|a| a == config) =>
        {
            config.to_owned()
        }
        _ => return Err(Fault("Wrong host manifest")),
    };
    let Node::List(listed) = document.get("keys").ok_or(MISSING)? else {
        return Err(MISTYPED);
    };
    let name = |key: &str| {
        key.starts_with(|c: char| c.is_ascii_uppercase())
            && key
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    };
    let mut keys = Vec::new();
    for key in listed {
        let key = key.text().ok_or(MISTYPED)?;
        if !name(key) {
            return Err(Fault("Invalid key names"));
        }
        keys.push(key.to_owned());
    }
    if keys.is_empty() {
        return Err(Fault("Invalid key names"));
    }
    Ok(Manifest {
        host,
        config,
        keys,
        document,
    })
}

pub(crate) const WRONG_SOURCE: Fault = Fault("Wrong Doppler source");

/// Read only the named values. The caller verifies the token and cache ownership
/// for its own account. Neither command output nor credentials enter errors.
pub(crate) async fn selected(
    config: &str,
    names: &[String],
    token: &str,
    cache: &Path,
    home: &str,
    offline: bool,
) -> Outcome<BTreeMap<String, String>> {
    let mut keys = names.to_vec();
    keys.extend(["DOPPLER_PROJECT".to_owned(), "DOPPLER_CONFIG".to_owned()]);
    let selected = keys.join(",");
    let tool = local::host_tool();
    let mut args = vec![
        "run",
        "--project",
        "rajohan",
        "--config",
        config,
        "--only-secrets",
        &selected,
        "--fallback",
        cache.to_str().ok_or(Fault("OSError"))?,
        "--config-dir",
        home,
        "--no-check-version",
        "--no-liveness-ping",
        "--attempts",
        "1",
        "--timeout",
        "8s",
        if offline {
            "--fallback-only"
        } else {
            "--no-cache"
        },
        "--",
        &tool,
        "secrets",
        "environment",
    ];
    args.extend(keys.iter().map(String::as_str));
    // Standard error is discarded: Doppler may describe its request there.
    let mut doppler =
        command::prepared(DOPPLER, args, false, None).map_err(|_| Fault("OSError"))?;
    doppler
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", home)
        .env("DOPPLER_TOKEN", token);
    // Whatever Doppler writes, the cache included, is created private.
    let mask = local::private_umask();
    let child = command::capture_command(doppler, None, Duration::from_secs(25)).await;
    local::restore_umask(mask);
    let (status, output, _) = child.map_err(|error| {
        Fault(
            if error.downcast_ref::<command::Limit>() == Some(&command::Limit::Timeout) {
                "TimeoutExpired"
            } else {
                "OSError"
            },
        )
    })?;
    if !status.success() {
        return Err(Fault("Doppler retrieval failed; details withheld"));
    }
    let values: BTreeMap<String, String> = serde_json::from_str(&output)?;
    if values.get("DOPPLER_PROJECT").map(String::as_str) != Some("rajohan")
        || values.get("DOPPLER_CONFIG").map(String::as_str) != Some(config)
    {
        return Err(WRONG_SOURCE);
    }
    Ok(values)
}

fn reader() -> Outcome<String> {
    if !local::root() {
        return Err(Fault("Root required"));
    }
    let token = owned_file(&Path::new(CONFIG).join("doppler.token"), true)?;
    let token = token.trim();
    let format = regex::Regex::new(r"\Adp\.st\.(?:[a-z0-9_-]+\.)?[A-Za-z0-9]{40,44}\z")
        .map_err(|_| Fault("Invalid reader token"))?;
    if !format.is_match(token) {
        return Err(Fault("Invalid reader token"));
    }
    Ok(token.to_owned())
}

/// Fetch only for enrollment or recovery. A missing login token must not prevent
/// log delivery or Sentinel's emergency notifications from starting. Never use
/// the shared logging config or leave a second long-lived fallback file behind.
#[cfg(target_os = "linux")]
pub(crate) async fn meshnet_token(home: &Path) -> Outcome<String> {
    const KEY: &str = "HOMELAB_MESHNET_LOGIN_TOKEN";
    let config = match crate::short_hostname()?.as_str() {
        "mesh" => "apps_mesh",
        "sentinel" => "hosts_sentinel",
        _ => return Err(WRONG_SOURCE),
    };
    let token = reader()?;
    if !token.starts_with(&format!("dp.st.{config}.")) {
        return Err(WRONG_SOURCE);
    }
    let temporary = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(home)?;
    let home = temporary.path();
    let mut values = selected(
        config,
        &[KEY.to_owned()],
        &token,
        &home.join("login.encrypted.json"),
        home.to_str().ok_or(Fault("OSError"))?,
        false,
    )
    .await?;
    values
        .remove(KEY)
        .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or(Fault("Invalid Meshnet login credential"))
}

/// The selected values, in memory only. Doppler encrypts the cache itself.
async fn fetch(cfg: &Manifest, offline: bool) -> Outcome<BTreeMap<String, String>> {
    let token = reader()?;
    directory(RUN, 0o755)?;
    directory(STATE, 0o700)?;
    let cache = Path::new(STATE).join("doppler.encrypted.json");
    if cache.exists() {
        owned_file(&cache, true)?;
    }
    let temporary = tempfile::Builder::new()
        .prefix("cli-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(RUN)?;
    let home = temporary.path().to_str().ok_or(Fault("OSError"))?;
    // A release can place the manifest before the operator switches the reader.
    // The shared source is valid only for the single log password on Mesh.
    let config = if cfg.host == "mesh"
        && cfg.config == "apps_mesh"
        && cfg.keys == ["HOMELAB_LOG_INGEST_PASSWORD"]
        && token.starts_with("dp.st.hosts_logging.")
    {
        "hosts_logging"
    } else {
        &cfg.config
    };
    let values = selected(config, &cfg.keys, &token, &cache, home, offline).await?;
    if cfg.keys.iter().any(|key| {
        values
            .get(key)
            .is_none_or(|v| v.is_empty() || v.contains('\0'))
    }) {
        return Err(Fault("Required secret missing or invalid"));
    }
    owned_file(&cache, true)?;
    Ok(values)
}

/// What Doppler runs: print the named variables of this process as one JSON object.
fn environment(keys: &[String]) -> Outcome<()> {
    let mut values = serde_json::Map::new();
    for key in keys {
        let value = std::env::var(key).map_err(|_| MISSING)?;
        values.insert(key.clone(), value.into());
    }
    println!("{}", serde_json::Value::Object(values));
    Ok(())
}

fn resolve(value: &Node, values: &BTreeMap<String, String>) -> Outcome<Node> {
    Ok(match value {
        Node::Map(entries) => {
            if let [(key, name)] = entries.as_slice()
                && key == "$secret"
            {
                let name = name.text().ok_or(MISTYPED)?;
                return Ok(Node::Text(values.get(name).ok_or(MISSING)?.clone()));
            }
            Node::Map(
                entries
                    .iter()
                    .map(|(key, item)| Ok((key.clone(), resolve(item, values)?)))
                    .collect::<Outcome<_>>()?,
            )
        }
        Node::List(items) => Node::List(
            items
                .iter()
                .map(|item| resolve(item, values))
                .collect::<Outcome<_>>()?,
        ),
        other => other.clone(),
    })
}

struct Output {
    name: String,
    content: Vec<u8>,
    mode: u32,
    gid: u32,
}

fn runtime_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-');
    !name.is_empty() && name.chars().all(plain) && !name.starts_with('.')
}

// Inventory only. Never contact Doppler, open a runtime secret, or return
// the names of missing outputs. Presence does not establish validity.
pub(crate) fn runtime_present() -> Option<bool> {
    let cfg = manifest().ok()?;
    let files = cfg.document.get("files")?.entries()?;
    if files.is_empty() {
        return None;
    }
    for (name, item) in files {
        if !runtime_name(name) {
            return None;
        }
        let mode = match item.get("mode")?.text()? {
            "0600" => 0o600,
            "0640" => 0o640,
            _ => return None,
        };
        let group = local::gid(item.get("group")?.text()?)?;
        let meta = match fs::symlink_metadata(Path::new(RUN).join(name)) {
            Ok(meta) => meta,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Some(false),
            Err(_) => return None,
        };
        if !meta.is_file()
            || meta.len() == 0
            || meta.uid() != 0
            || meta.gid() != group
            || meta.mode() & 0o7777 != mode
        {
            return Some(false);
        }
    }
    Some(true)
}

fn render(cfg: &Manifest, values: &BTreeMap<String, String>) -> Outcome<Vec<Output>> {
    let files = cfg.document.get("files").ok_or(MISSING)?;
    let mut result = Vec::new();
    for (name, item) in files.entries().ok_or(MISTYPED)? {
        if !runtime_name(name) {
            return Err(Fault("Unsafe runtime filename"));
        }
        let fields = item.entries().ok_or(MISTYPED)?;
        let known = ["secret", "object", "group", "mode", "newline"];
        let (secret, object) = (item.get("secret"), item.get("object"));
        if fields.iter().any(|(key, _)| !known.contains(&key.as_str()))
            || secret.is_some() == object.is_some()
        {
            return Err(Fault("Invalid output specification"));
        }
        let mode = match item.get("mode").ok_or(MISSING)?.text() {
            Some("0600") => 0o600,
            Some("0640") => 0o640,
            _ => return Err(Fault("Unsafe output mode")),
        };
        let newline = match item.get("newline") {
            None => true,
            Some(Node::Bool(newline)) if secret.is_some() => *newline,
            Some(_) => return Err(Fault("Invalid newline specification")),
        };
        let content = match (secret, object) {
            (Some(secret), _) => {
                let key = secret.text().ok_or(MISTYPED)?;
                let mut content = values.get(key).ok_or(MISSING)?.clone();
                if newline {
                    content.push('\n');
                }
                content
            }
            (None, Some(object)) => {
                let mut content = python_json::indented(&resolve(object, values)?)
                    .ok_or(Fault("Unsupported number in object"))?;
                content.push('\n');
                content
            }
            (None, None) => return Err(Fault("Invalid output specification")),
        };
        let group = item.get("group").ok_or(MISSING)?.text().ok_or(MISTYPED)?;
        result.push(Output {
            name: name.clone(),
            content: content.into_bytes(),
            mode,
            gid: local::gid(group).ok_or(MISSING)?,
        });
    }
    Ok(result)
}

async fn prepare() -> Outcome<()> {
    directory(RUN, 0o755)?;
    let run = Path::new(RUN);
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(run.join(".lock"))?;
    lock.lock()?;
    let cfg = manifest()?;
    let values = fetch(&cfg, false).await?;
    let outputs = render(&cfg, &values)?;
    for output in &outputs {
        let target = run.join(&output.name);
        if fs::symlink_metadata(&target).is_ok() {
            let current = owned_file(&target, false)?;
            let info = fs::metadata(&target)?;
            if current.as_bytes() == output.content
                && info.mode() & 0o7777 == output.mode
                && info.gid() == output.gid
            {
                continue;
            }
        }
        local::write(
            &target,
            ".new-",
            &output.content,
            output.mode,
            Some(output.gid),
        )?;
    }
    // A file dropped from the manifest would otherwise stay readable until the next reboot.
    // Dot files and directories belong to this runtime itself (lock, Doppler's working
    // directory).
    let mut removed = 0;
    for entry in fs::read_dir(run)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.')
            || outputs.iter().any(|output| output.name == name)
            || entry.file_type()?.is_dir()
        {
            continue;
        }
        fs::remove_file(entry.path())?;
        removed += 1;
    }
    println!(
        "{{\"host\": {}, \"prepared_files\": {}, \"removed_files\": {removed}, \
         \"offline\": false, \"values_disclosed\": false}}",
        python_json::quoted(&cfg.host),
        outputs.len(),
    );
    Ok(())
}

/// Compare every runtime file with the offline cache, without a network request.
async fn offline_check() -> Outcome<()> {
    let cfg = manifest()?;
    let values = fetch(&cfg, true).await?;
    for output in render(&cfg, &values)? {
        if fs::read(Path::new(RUN).join(&output.name))? != output.content {
            return Err(Fault("Offline content differs"));
        }
    }
    println!("Offline cache matches every active runtime file; no network request sent.");
    Ok(())
}

/// The named values as one JSON object on standard output, for a root caller that keeps
/// them in memory. Only keys of this host's manifest can be named.
async fn values(keys: &[String]) -> Outcome<()> {
    if !local::root() {
        return Err(Fault("Root required"));
    }
    let cfg = manifest()?;
    if keys.iter().any(|key| !cfg.keys.contains(key)) {
        return Err(MISSING);
    }
    let values = fetch(&cfg, false).await?;
    let mut selected = serde_json::Map::new();
    for key in keys {
        selected.insert(key.clone(), values.get(key).ok_or(MISSING)?.clone().into());
    }
    println!("{}", serde_json::Value::Object(selected));
    Ok(())
}

/// What `homelab-pgadmin.service` on db runs as root before pgAdmin starts: the two
/// database passwords as a libpq password file that only the `pgadmin` account can read.
async fn pgadmin() -> Outcome<()> {
    const ENTRIES: [(&str, &str); 2] = [
        (
            "HOMELAB_PGADMIN_CONFIG_DB_PASSWORD",
            "db.home.rajohan.no:6432:pgadmin_config:pgadmin_config_app:",
        ),
        (
            "HOMELAB_PGADMIN_MAINT_DB_PASSWORD",
            "db.home.rajohan.no:6432:*:pgadmin_maint:",
        ),
    ];
    if !local::root() || crate::short_hostname()? != "db" {
        return Err(Fault("Root on db required"));
    }
    // The entry is read before anything else can replace the static buffer.
    let entry = unsafe { libc::getpwnam(c"pgadmin".as_ptr()) };
    if entry.is_null() {
        return Err(MISSING);
    }
    let (uid, gid) = unsafe { ((*entry).pw_uid, (*entry).pw_gid) };
    // systemd creates the directory for the unit, owned by its account.
    let runtime = Path::new("/run/homelab-pgadmin");
    let info = fs::symlink_metadata(runtime)?;
    if !info.is_dir() || info.uid() != uid {
        return Err(Fault("Unsafe directory metadata"));
    }
    let cfg = manifest()?;
    if ENTRIES
        .iter()
        .any(|(key, _)| !cfg.keys.iter().any(|k| k == key))
    {
        return Err(MISSING);
    }
    let values = fetch(&cfg, false).await?;
    let mut content = String::new();
    for (key, prefix) in ENTRIES {
        let value = values.get(key).ok_or(MISSING)?;
        if value.chars().count() < 32 || value.contains(['\r', '\n', '\0']) {
            return Err(Fault("Invalid database credential"));
        }
        content.push_str(prefix);
        // A password file separates fields with colons and escapes with backslashes.
        content.push_str(&value.replace('\\', r"\\").replace(':', r"\:"));
        content.push('\n');
    }
    let target = runtime.join("pgpass");
    match fs::symlink_metadata(&target) {
        Ok(info)
            if !info.is_file() || info.uid() != uid || info.mode() & 0o7777 != 0o600 =>
        {
            return Err(Fault("Unsafe output metadata"));
        }
        Ok(_) => (),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    let mut staged = tempfile::Builder::new()
        .prefix(".pgpass-")
        .permissions(fs::Permissions::from_mode(0o600))
        .tempfile_in(runtime)?;
    fchown(staged.as_file(), Some(uid), Some(gid))?;
    staged.write_all(content.as_bytes())?;
    staged.as_file().sync_all()?;
    staged.persist(&target).map_err(|e| Fault::from(e.error))?;
    Ok(())
}
