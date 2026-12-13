//! Opt-in logical dumps of the selected databases into verified, owned backup sets.
//! Nothing happens without `--run`, and nothing leaves the host.
use super::{
    Checked, Stop,
    plan::{field, full},
    sync_directory, token, write_new,
};
use crate::digest::file_hash;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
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
const SET_NAME: &str = r"selected-[0-9]{8}T[0-9]{6}Z-[0-9a-f]{16}";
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

fn read_config() -> Checked<Config> {
    if private_metadata(Path::new(CONFIG), false)?.len() > 16384 {
        return Err(Stop::runtime("Oversized backup configuration"));
    }
    validate_config(&serde_json::from_slice(&fs::read(CONFIG)?)?)
}

fn check_selection(databases: &[String]) -> Checked<()> {
    if databases.is_empty()
        || databases.iter().enumerate().any(|(i, name)| {
            !VALUABLE.contains(&name.as_str()) || databases[..i].contains(name)
        })
    {
        return Err(Stop::value("Invalid database selection"));
    }
    Ok(())
}

fn validate_config(c: &Value) -> Checked<Config> {
    let expected_hostname = field(c, "expected_hostname")?
        .as_str()
        .ok_or_else(|| Stop::new("TypeError", ""))?;
    if !full("[a-z][a-z0-9-]{0,62}", expected_hostname) {
        return Err(Stop::value("Invalid expected hostname"));
    }
    let databases: Vec<String> = serde_json::from_value(field(c, "databases")?.clone())?;
    check_selection(&databases)?;
    let mut bounded = [0u64; 4];
    for (slot, (key, low, high)) in bounded.iter_mut().zip([
        ("keep_successful_sets", 1, 14),
        ("minimum_free_mb", 4096, 32768),
        ("max_dump_mb", 16, 2048),
        ("max_set_mb", 32, 8192),
    ]) {
        *slot = field(c, key)?
            .as_i64()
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
    let mode = if directory { 0o700 } else { 0o600 };
    if !kind
        || metadata.uid() != 0
        || metadata.mode() & 0o7777 != mode
        || fs::canonicalize(path)? != path
    {
        return Err(Stop::runtime(
            "Backup path is not a private root-owned regular object",
        ));
    }
    Ok(metadata)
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

fn names(directory: &Path) -> Checked<BTreeSet<String>> {
    fs::read_dir(directory)?
        .map(|entry| {
            entry?
                .file_name()
                .into_string()
                .map_err(|_| Stop::runtime("Invalid backup filename"))
        })
        .collect()
}

fn owned_base() -> Checked<&'static Path> {
    let base = Path::new(BASE);
    private_metadata(base, true)?;
    let owner = base.join(".owner");
    if private_metadata(&owner, false)?.len() > 100
        || fs::read_to_string(owner)?.trim() != OWNER_MARKER
    {
        return Err(Stop::runtime("Backup directory ownership marker missing"));
    }
    Ok(base)
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Dump {
    bytes: u64,
    sha256: String,
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    owner: String,
    set: String,
    created_utc: String,
    databases: Vec<String>,
    files: BTreeMap<String, Dump>,
    verification: String,
}

struct OwnedSet {
    directory: PathBuf,
    files: Vec<PathBuf>,
    created: f64,
    manifest: Manifest,
}

/// Health and retention accept the same flat, private sets. Read only metadata here.
/// Full decompression and a second hash pass run before publication.
fn owned_set(name: &str, now: f64) -> Checked<OwnedSet> {
    if !full(SET_NAME, name) {
        return Err(Stop::runtime("Unexpected backup set name"));
    }
    let directory = Path::new(BASE).join(name);
    private_metadata(&directory, true)?;
    let manifest = directory.join("manifest.json");
    if private_metadata(&manifest, false)?.len() > 16384 {
        return Err(Stop::runtime("Oversized backup manifest"));
    }
    let data: Manifest = serde_json::from_slice(&fs::read(&manifest)?)?;
    let stamp = &name[9..25];
    if data.owner != OWNER_MARKER || data.set != name || data.created_utc != stamp {
        return Err(Stop::runtime("Unexpected backup-set ownership or time"));
    }
    let created = chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%dT%H%M%SZ")
        .map_err(|_| Stop::runtime("Invalid backup timestamp"))?
        .and_utc()
        .timestamp() as f64;
    if created <= 0.0 || created > now + 300.0 {
        return Err(Stop::runtime("Unexpected backup timestamp"));
    }
    check_selection(&data.databases)?;
    let mut expected: BTreeSet<_> = data
        .databases
        .iter()
        .map(|db| format!("{db}.dump"))
        .collect();
    expected.insert("globals.sql".to_owned());
    if !data.files.keys().eq(expected.iter()) {
        return Err(Stop::runtime("Unexpected files in backup manifest"));
    }
    expected.insert("manifest.json".to_owned());
    if names(&directory)? != expected {
        return Err(Stop::runtime("Unexpected contents of backup set"));
    }
    let mut files = Vec::new();
    for (file, dump) in &data.files {
        let path = directory.join(file);
        if dump.bytes == 0
            || dump.bytes != private_metadata(&path, false)?.len()
            || !full("[0-9a-f]{64}", &dump.sha256)
        {
            return Err(Stop::runtime("Invalid backup file metadata"));
        }
        files.push(path);
    }
    files.push(manifest);
    Ok(OwnedSet {
        directory,
        files,
        created,
        manifest: data,
    })
}

fn owned_sets(base: &Path, now: f64) -> Checked<Vec<OwnedSet>> {
    let entries = names(base)?;
    if entries.len() > 64 {
        return Err(Stop::runtime("Too many entries in backup directory"));
    }
    entries
        .iter()
        .filter(|name| name.starts_with("selected-"))
        .map(|name| owned_set(name, now))
        .collect()
}

/// Size and limit in bytes for each file and the entire logical backup.
pub(crate) struct Latest {
    pub(crate) created: f64,
    pub(crate) sizes: BTreeMap<String, (u64, u64)>,
}

/// A successful read can precede the first complete set.
pub(crate) fn latest(now: f64) -> Checked<Option<Latest>> {
    let config = read_config()?;
    // The directory names are ordered by their validated UTC timestamps.
    let Some(set) = owned_sets(owned_base()?, now)?
        .into_iter()
        .rev()
        .find(|set| {
            config
                .databases
                .iter()
                .all(|db| set.manifest.databases.contains(db))
        })
    else {
        return Ok(None);
    };
    let mut sizes = BTreeMap::new();
    let mut total = 0u64;
    for (name, dump) in set.manifest.files {
        total = total
            .checked_add(dump.bytes)
            .ok_or_else(|| Stop::value("Invalid backup size"))?;
        sizes.insert(name, (dump.bytes, config.max_dump_mb * MIB));
    }
    sizes.insert("set".into(), (total, config.max_set_mb * MIB));
    Ok(Some(Latest {
        created: set.created,
        sizes,
    }))
}

fn prune(keep: usize) -> Checked<usize> {
    let base = owned_base()?;
    // Names sort by UTC stamp. Validate every candidate before deleting anything.
    let validated = owned_sets(base, chrono::Utc::now().timestamp() as f64)?;
    let surplus = validated.len().saturating_sub(keep);
    for set in &validated[..surplus] {
        for item in &set.files {
            fs::remove_file(item)?;
        }
        fs::remove_dir(&set.directory)?;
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
    let mut metadata = BTreeMap::<String, Dump>::new();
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
        let used: u64 = metadata.values().map(|dump| dump.bytes).sum();
        let limit = (c.max_dump_mb * MIB).min((c.max_set_mb * MIB).saturating_sub(used));
        if limit == 0 {
            return Err(Stop::runtime("Set size limit exceeded"));
        }
        produce(&item, binary, &args, limit, account)?;
        if filename.ends_with(".dump") {
            check_archive(&item)?;
        }
        metadata.insert(
            filename,
            Dump {
                bytes: private_metadata(&item, false)?.len(),
                sha256: file_hash(&item)?,
            },
        );
    }
    let manifest_path = staging.join("manifest.json");
    created.push(manifest_path.clone());
    let manifest = Manifest {
        owner: OWNER_MARKER.into(),
        set: name.into(),
        created_utc: stamp.into(),
        databases: c.databases.clone(),
        files: metadata,
        verification: "pg_restore full read; not a database restore test".into(),
    };
    write_new(&manifest_path, &serde_json::to_vec_pretty(&manifest)?)?;
    // Re-read each file before publishing the entire set.
    for (filename, dump) in &manifest.files {
        if file_hash(&staging.join(filename))? != dump.sha256 {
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
    if !crate::local::root() || crate::short_hostname()? != c.expected_hostname {
        return Err(Stop::runtime(
            "Run only as root on the configured database VM",
        ));
    }
    let base = owned_base()?;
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
    read_config().and_then(|config|run_backup(&config)).map_err(|stop| {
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
