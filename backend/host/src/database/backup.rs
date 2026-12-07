//! Opt-in logical dumps of the selected databases into verified, owned backup sets.
//! Nothing happens without `--run`, and nothing leaves the host.
use super::{
    Checked, Stop,
    plan::{full, integer},
    sync_directory, token, write_new,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    os::unix::{
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const BASE: &str = "/var/lib/homelab-pg-dumps";
const CONFIG: &str = "/etc/homelab-database/backup.json";
const OWNER_MARKER: &str = "homelab-selected-pg-dumps-v1";
const VALUABLE: [&str; 8] = [
    "homelab_dashboard",
    "homelab_auth",
    "nextcloud",
    "shlink",
    "aiometadata",
    "aiostreams",
    "crowdsec",
    "pgadmin_config",
];
const RETIRED_DATABASES: [&str; 4] =
    ["aiomanager", "authelia", "prowlarr", "prowlarr_log"];
const SET_NAME: &str = r"selected-\d{8}T\d{6}Z-[0-9a-f]{16}";
const SAFE_ENV: [(&str, &str); 3] = [
    ("PATH", "/usr/sbin:/usr/bin:/sbin:/bin"),
    ("LANG", "C.UTF-8"),
    ("PGCONNECT_TIMEOUT", "10"),
];
const MIB: u64 = 1024 * 1024;

struct Config {
    expected_hostname: String,
    databases: Vec<String>,
    keep_successful_sets: usize,
    minimum_free_mb: u64,
    max_dump_mb: u64,
    max_set_mb: u64,
}

fn field<'a>(value: &'a Value, key: &str) -> Checked<&'a Value> {
    value
        .as_object()
        .ok_or_else(|| Stop::new("TypeError", ""))?
        .get(key)
        .ok_or_else(|| Stop::new("KeyError", ""))
}
fn validate_config(c: &Value) -> Checked<Config> {
    let expected_hostname = field(c, "expected_hostname")?
        .as_str()
        .ok_or_else(|| Stop::new("TypeError", ""))?;
    if !full("[a-z][a-z0-9-]{0,62}", expected_hostname) {
        return Err(Stop::value("Invalid expected hostname"));
    }
    let mut databases: Vec<String> = Vec::new();
    for value in field(c, "databases")?
        .as_array()
        .map_or(&[][..], |a| a.as_slice())
    {
        match value.as_str() {
            Some(name)
                if VALUABLE.contains(&name) && !databases.iter().any(|d| d == name) =>
            {
                databases.push(name.to_owned())
            }
            _ => return Err(Stop::value("Invalid database selection")),
        }
    }
    if databases.is_empty() {
        return Err(Stop::value("Invalid database selection"));
    }
    let mut bounded = [0u64; 4];
    for (slot, (key, low, high)) in bounded.iter_mut().zip([
        ("keep_successful_sets", 1, 14),
        ("minimum_free_mb", 4096, 32768),
        ("max_dump_mb", 16, 2048),
        ("max_set_mb", 32, 8192),
    ]) {
        *slot = integer(field(c, key)?)
            .filter(|value| (low..=high).contains(value))
            .and_then(|value| u64::try_from(value).ok())
            .ok_or_else(|| Stop::value("Invalid bounded retention/size setting"))?;
    }
    let [keep, minimum_free_mb, max_dump_mb, max_set_mb] = bounded;
    if max_dump_mb > max_set_mb || max_set_mb >= minimum_free_mb {
        return Err(Stop::value(
            "Dump/set limits must leave filesystem headroom",
        ));
    }
    let daily_time = field(c, "daily_time")?
        .as_str()
        .ok_or_else(|| Stop::new("TypeError", ""))?;
    if !full("(?:[01][0-9]|2[0-3]):[0-5][0-9]", daily_time) {
        return Err(Stop::value("Invalid daily local time"));
    }
    Ok(Config {
        expected_hostname: expected_hostname.to_owned(),
        databases,
        keep_successful_sets: keep as usize,
        minimum_free_mb,
        max_dump_mb,
        max_set_mb,
    })
}

fn private_metadata(path: &Path, directory: bool) -> Checked<fs::Metadata> {
    let metadata = fs::symlink_metadata(path)?;
    let kind = if directory {
        metadata.is_dir()
    } else {
        metadata.is_file()
    };
    if !kind || metadata.uid() != 0 || metadata.mode() & 0o077 != 0 {
        return Err(Stop::runtime(
            "Backup path is not a private root-owned regular object",
        ));
    }
    Ok(metadata)
}
fn digest(path: &Path) -> Checked<String> {
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 128 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            return Ok(hex::encode(hash.finalize()));
        }
        hash.update(&buffer[..read]);
    }
}
fn tool(binary: &str) -> Command {
    let mut command = Command::new(format!("/usr/bin/{binary}"));
    command.env_clear().envs(SAFE_ENV).stdin(Stdio::null());
    command
}
fn pg_args(extra: &[&str]) -> Vec<String> {
    [
        "--host=/var/run/postgresql",
        "--port=5432",
        "--username=postgres",
        "--no-password",
    ]
    .iter()
    .chain(extra)
    .map(|s| (*s).to_owned())
    .collect()
}

fn record_private_error(data: &[u8]) -> Checked<()> {
    let base = Path::new(BASE);
    let target = base.join("last-error.txt");
    if target.exists() {
        private_metadata(&target, false)?;
    }
    let temporary = base.join(format!(".last-error-{}", token()?));
    write_new(&temporary, &data[..data.len().min(1_048_576)])?;
    fs::rename(temporary, target)?;
    sync_directory(base)
}

/// The numeric user and group of the `postgres` account.
fn postgres_account() -> Checked<(u32, u32)> {
    // The entry is read before anything else can replace the static buffer.
    let entry = unsafe { libc::getpwnam(c"postgres".as_ptr()) };
    if entry.is_null() {
        return Err(Stop::new("KeyError", ""));
    }
    Ok(unsafe { ((*entry).pw_uid, (*entry).pw_gid) })
}

fn produce(
    path: &Path,
    binary: &str,
    args: &[String],
    max_bytes: u64,
    account: (u32, u32),
) -> Checked<()> {
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    let mut command = tool(binary);
    command
        .args(args)
        .stdout(file.try_clone()?)
        .stderr(Stdio::piped())
        .uid(account.0)
        .gid(account.1);
    // A child-only file-size limit prevents one unexpectedly large dump filling PG's disk.
    // setrlimit is async-signal-safe, and the closure allocates nothing.
    unsafe {
        command.pre_exec(move || {
            let limit = libc::rlimit {
                rlim_cur: max_bytes,
                rlim_max: max_bytes,
            };
            if libc::setrlimit(libc::RLIMIT_FSIZE, &limit) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let result = command.output()?;
    file.sync_all()?;
    // Keep messages private: server errors can contain SQL and data. Any warning also fails
    // this strict baseline; inspect privately and adjust deliberately instead of ignoring it.
    if !result.status.success()
        || !result.stderr.is_empty()
        || fs::metadata(path)?.len() == 0
    {
        record_private_error(if result.stderr.is_empty() {
            b"Dump failed/empty; inspect exit status and size limit privately.\n"
        } else {
            &result.stderr
        })?;
        return Err(Stop::runtime(
            "Dump failed or emitted a warning; prior successful sets are retained",
        ));
    }
    Ok(())
}

fn check_archive(path: &Path) -> Checked<()> {
    // No --dbname: this only reads/decompresses the full archive, never executes its SQL.
    let result = tool("pg_restore")
        .args(["--exit-on-error", "--file=/dev/null"])
        .arg(path)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()?;
    if !result.status.success() || !result.stderr.is_empty() {
        record_private_error(if result.stderr.is_empty() {
            b"pg_restore archive-read verification failed.\n"
        } else {
            &result.stderr
        })?;
        return Err(Stop::runtime("Full archive read/decompression failed"));
    }
    Ok(())
}

fn names(directory: &Path) -> Checked<Vec<String>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(directory)? {
        found.push(entry?.file_name().to_string_lossy().into_owned());
    }
    Ok(found)
}

/// Validate the entire flat set before allowing any retention deletion.
fn owned_set_files(path: &Path) -> Checked<Vec<PathBuf>> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if path.parent() != Some(Path::new(BASE))
        || !full(SET_NAME, name)
        || fs::canonicalize(path)? != path
    {
        return Err(Stop::runtime("Unexpected retention target"));
    }
    private_metadata(path, true)?;
    let manifest_path = path.join("manifest.json");
    private_metadata(&manifest_path, false)?;
    let manifest: Value = serde_json::from_str(&fs::read_to_string(manifest_path)?)?;
    let manifest = manifest
        .as_object()
        .ok_or_else(|| Stop::new("AttributeError", ""))?;
    if manifest.get("owner").and_then(Value::as_str) != Some(OWNER_MARKER)
        || manifest.get("set").and_then(Value::as_str) != Some(name)
    {
        return Err(Stop::runtime("Unknown backup-set ownership marker"));
    }
    let mut expected: BTreeSet<String> = manifest
        .get("files")
        .and_then(Value::as_object)
        .map(|files| files.keys().cloned().collect())
        .unwrap_or_default();
    let allowed = |file: &String| {
        file == "globals.sql"
            || file.strip_suffix(".dump").is_some_and(|database| {
                VALUABLE.contains(&database) || RETIRED_DATABASES.contains(&database)
            })
    };
    if expected.is_empty()
        || !expected.iter().all(allowed)
        || !expected.contains("globals.sql")
    {
        return Err(Stop::runtime("Unexpected contents in retention set"));
    }
    expected.insert("manifest.json".to_owned());
    let present = names(path)?;
    if present.iter().cloned().collect::<BTreeSet<_>>() != expected {
        return Err(Stop::runtime("Unknown extra file: retention refused"));
    }
    let entries: Vec<PathBuf> = present.iter().map(|file| path.join(file)).collect();
    for item in &entries {
        private_metadata(item, false)?;
    }
    Ok(entries)
}

fn prune(keep: usize) -> Checked<usize> {
    let base = Path::new(BASE);
    let mut candidates: Vec<String> = names(base)?
        .into_iter()
        .filter(|name| full(SET_NAME, name))
        .collect();
    candidates.sort();
    // Validate every candidate before deleting anything; no recursive delete or glob unlink.
    let mut validated = Vec::new();
    for name in &candidates {
        let path = base.join(name);
        let files = owned_set_files(&path)?;
        validated.push((path, files));
    }
    let surplus = validated.len().saturating_sub(keep);
    for (path, files) in &validated[..surplus] {
        for item in files {
            fs::remove_file(item)?;
        }
        fs::remove_dir(path)?;
    }
    sync_directory(base)?;
    Ok(surplus)
}

fn free_bytes(path: &Path) -> Checked<u128> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| Stop::value("Invalid path"))?;
    let mut result = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    if unsafe { libc::statvfs(path.as_ptr(), result.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let space = unsafe { result.assume_init() };
    Ok(u128::from(space.f_bavail) * u128::from(space.f_frsize))
}

/// The major version of the one online cluster `main` on port 5432.
fn active_major() -> Checked<u32> {
    let clusters = tool("pg_lsclusters")
        .arg("--no-header")
        .stderr(Stdio::piped())
        .output()?;
    if !clusters.status.success() {
        return Err(Stop::new("CalledProcessError", ""));
    }
    let mut majors = Vec::new();
    for line in String::from_utf8_lossy(&clusters.stdout).lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() >= 4
            && fields[1] == "main"
            && fields[2] == "5432"
            && fields[3].starts_with("online")
        {
            majors.push(
                fields[0]
                    .parse::<u32>()
                    .map_err(|_| Stop::value("Invalid cluster version"))?,
            );
        }
    }
    match majors[..] {
        [major] => Ok(major),
        _ => Err(Stop::runtime("Cannot identify the active backup cluster")),
    }
}

fn manifest(
    name: &str,
    stamp: &str,
    databases: &[String],
    files: &[(String, u64, String)],
) -> String {
    let databases: Vec<String> =
        databases.iter().map(|d| format!("    \"{d}\"")).collect();
    let files: Vec<String> = files
        .iter()
        .map(|(file, bytes, sha256)| {
            format!(
                "    \"{file}\": {{\n      \"bytes\": {bytes},\n      \"sha256\": \"{sha256}\"\n    }}"
            )
        })
        .collect();
    format!(
        "{{\n  \"owner\": \"{OWNER_MARKER}\",\n  \"set\": \"{name}\",\n  \"created_utc\": \"{stamp}\",\n  \"databases\": [\n{}\n  ],\n  \"files\": {{\n{}\n  }},\n  \"verification\": \"pg_restore full read; not a database restore test\"\n}}\n",
        databases.join(",\n"),
        files.join(",\n")
    )
}

/// Fills the staging directory, publishes it and prunes. `created` lists every file this
/// call attempted to create, and `published` says whether the set reached its final name.
fn build(
    c: &Config,
    name: &str,
    stamp: &str,
    staging: &Path,
    created: &mut Vec<PathBuf>,
    published: &mut bool,
) -> Checked<usize> {
    let base = Path::new(BASE);
    let account = postgres_account()?;
    let mut metadata: Vec<(String, u64, String)> = Vec::new();
    let mut work = vec![(
        "globals.sql".to_owned(),
        "pg_dumpall",
        pg_args(&["--globals-only"]),
    )];
    for database in &c.databases {
        work.push((
            format!("{database}.dump"),
            "pg_dump",
            pg_args(&[
                "--format=custom",
                "--compress=zstd:3",
                "--lock-wait-timeout=60000",
                &format!("--dbname={database}"),
            ]),
        ));
    }
    for (filename, binary, args) in work {
        if free_bytes(base)? < u128::from(c.minimum_free_mb * MIB) {
            return Err(Stop::runtime(
                "Free-space reserve reached; no successful set was pruned",
            ));
        }
        let item = staging.join(&filename);
        created.push(item.clone());
        let used: u64 = metadata.iter().map(|(_, bytes, _)| bytes).sum();
        let limit = (c.max_dump_mb * MIB).min((c.max_set_mb * MIB).saturating_sub(used));
        if limit == 0 {
            return Err(Stop::runtime("Set size limit exceeded"));
        }
        produce(&item, binary, &args, limit, account)?;
        if filename.ends_with(".dump") {
            check_archive(&item)?;
        }
        metadata.push((filename, fs::metadata(&item)?.len(), digest(&item)?));
    }
    let manifest_path = staging.join("manifest.json");
    created.push(manifest_path.clone());
    write_new(
        &manifest_path,
        manifest(name, stamp, &c.databases, &metadata).as_bytes(),
    )?;
    // Read files again after creation and compare to the recorded hashes before publish.
    for (filename, _, sha256) in &metadata {
        if digest(&staging.join(filename))? != *sha256 {
            return Err(Stop::runtime("Checksum mismatch before publication"));
        }
    }
    sync_directory(staging)?;
    let last = base.join(name);
    if last.exists() {
        return Err(Stop::runtime("Unique final set already exists"));
    }
    fs::rename(staging, last)?;
    *published = true;
    sync_directory(base)?;
    prune(c.keep_successful_sets)
}

fn run_backup(c: &Config) -> Checked<()> {
    use std::os::fd::AsRawFd;
    let base = Path::new(BASE);
    if !super::root() || super::hostname()? != c.expected_hostname {
        return Err(Stop::runtime(
            "Run only as root on the configured database VM",
        ));
    }
    private_metadata(base, true)?;
    private_metadata(&base.join(".owner"), false)?;
    if fs::read_to_string(base.join(".owner"))?.trim() != OWNER_MARKER {
        return Err(Stop::runtime("Backup directory ownership marker missing"));
    }
    let lock_path = base.join(".backup.lock");
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&lock_path)?;
    private_metadata(&lock_path, false)?;
    // The lock is held until `lock` closes when this function returns.
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if names(base)?
        .iter()
        .any(|name| name.starts_with(".partial-selected-"))
    {
        return Err(Stop::runtime(
            "Interrupted partial set exists; inspect exact files before another attempt",
        ));
    }
    let active = active_major()?;
    let version = regex::Regex::new(r"\(PostgreSQL\) (\d+)\.")
        .map_err(|_| Stop::value("Invalid version pattern"))?;
    for binary in ["pg_dump", "pg_dumpall", "pg_restore"] {
        let result = tool(binary)
            .arg("--version")
            .stderr(Stdio::piped())
            .output()?;
        let text = String::from_utf8_lossy(&result.stdout);
        let major = version
            .captures(&text)
            .and_then(|found| found.get(1)?.as_str().parse::<u32>().ok());
        if !result.status.success() || major.is_none_or(|major| major < active) {
            return Err(Stop::runtime(
                "PostgreSQL backup tools must support the active cluster major",
            ));
        }
    }
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let name = format!("selected-{stamp}-{}", token()?);
    let staging = base.join(format!(".partial-{name}"));
    fs::DirBuilder::new().mode(0o700).create(&staging)?;
    let mut created = Vec::new();
    let mut published = false;
    let result = build(c, &name, &stamp, &staging, &mut created, &mut published);
    if !published {
        // Clean only files this process attempted to create, in its private unique dir.
        for item in &created {
            if item.exists() {
                private_metadata(item, false)?;
                fs::remove_file(item)?;
            }
        }
        // Refuses unknown/nonempty directories; never recursive.
        fs::remove_dir(&staging)?;
    }
    let removed = result?;
    println!(
        "Selected logical backup verified: {} databases; {removed} old owned sets pruned.",
        c.databases.len()
    );
    Ok(())
}

/// `database-backup [--run]`
pub(crate) fn run(args: &[String]) -> crate::Result<()> {
    match args {
        [] => {
            println!(
                "No action. Install and review the selected-backup configuration before --run."
            );
            return Ok(());
        }
        [flag] if flag == "--run" => {}
        _ => return Err("invalid_database_arguments".into()),
    }
    let attempt = || {
        private_metadata(Path::new(CONFIG), false)?;
        let config: Value = serde_json::from_str(&fs::read_to_string(CONFIG)?)?;
        run_backup(&validate_config(&config)?)
    };
    attempt().map_err(|stop| {
        let detail = if stop.kind == "RuntimeError" {
            stop.detail.as_str()
        } else {
            stop.kind
        };
        eprintln!(
            "Selected backup failed: {detail}. Inspect privately; subprocess details, if any, are in the root-only last-error.txt. Previous successful sets retained unless retention had already begun."
        );
        "database_backup_failed".into()
    })
}
