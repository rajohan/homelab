//! Creates the application roles and databases of a fresh PostgreSQL host from a private
//! input file, and starts the staged PgBouncer service once its certificate is in place.
use super::{
    Checked, Stop,
    plan::{self, Plan, ROOT, SERVICE_USER},
};
use crate::command;
use serde_json::Value;
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    process::Stdio,
    time::Duration,
};

const RUNUSER: &str = "/usr/sbin/runuser";
const OPENSSL: &str = "/usr/bin/openssl";
const SYSTEMCTL: &str = "/usr/bin/systemctl";
const SERVICE: &str = "homelab-pgbouncer.service";
const HBA: &str = "/etc/postgresql/19/main/pg_hba.conf";
const PROVISIONED: &str = "fresh-provision-v1\n";

fn failed(path: &str, code: Option<i32>) -> Stop {
    let name = path.rsplit('/').next().unwrap_or(path);
    // Never pass on the SQL, password or verifier given to a command, or its output.
    Stop::runtime(format!(
        "Command failed: {name} (exit {})",
        code.unwrap_or(-1)
    ))
}
/// Runs a command whose output is not sensitive and leaves that output on the terminal.
async fn run(path: &str, args: &[&str]) -> Checked<()> {
    let mut prepared =
        command::prepared(path, args, false, None).map_err(|_| failed(path, None))?;
    let status = prepared
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .await?;
    if status.success() {
        Ok(())
    } else {
        Err(failed(path, status.code()))
    }
}
/// Runs a command and returns its standard output. Its error output is discarded.
async fn quiet(path: &str, args: &[&str], input: Option<&str>) -> Checked<String> {
    let prepared =
        command::prepared(path, args, false, None).map_err(|_| failed(path, None))?;
    let (status, output, _) = command::capture_command(
        prepared,
        input.map(str::as_bytes),
        Duration::from_secs(600),
    )
    .await
    .map_err(|_| failed(path, None))?;
    if status.success() {
        Ok(output)
    } else {
        Err(failed(path, status.code()))
    }
}
async fn sql(text: &str, database: &str) -> Checked<String> {
    let args = [
        "-u",
        "postgres",
        "--",
        "/usr/bin/psql",
        "-X",
        "-v",
        "ON_ERROR_STOP=1",
        "-At",
        "-d",
        database,
    ];
    Ok(quiet(RUNUSER, &args, Some(text)).await?.trim().to_owned())
}

fn read_plan() -> Checked<Plan> {
    let text = fs::read_to_string(Path::new(ROOT).join("plan.json"))?;
    plan::validate(&serde_json::from_str(&text)?)
}
async fn check_host(p: &Plan) -> Checked<()> {
    if !super::root() {
        return Err(Stop::runtime("Apply requires Linux root"));
    }
    if super::hostname()? != p.expected_hostname {
        return Err(Stop::runtime("Unexpected hostname"));
    }
    let release = fs::read_to_string("/etc/os-release")?;
    let value = |key: &str| {
        // The last assignment of a name is the one that counts.
        release
            .lines()
            .filter_map(|line| line.split_once('='))
            .filter(|(name, _)| *name == key)
            .map(|(_, value)| value.trim_matches('"'))
            .next_back()
            .unwrap_or("")
    };
    if value("ID") != "debian" || value("VERSION_ID") != "13" {
        return Err(Stop::runtime("Only Debian 13 is supported"));
    }
    let architecture = quiet("/usr/bin/dpkg", &["--print-architecture"], None).await?;
    if architecture.trim() != "amd64" {
        return Err(Stop::runtime("Only amd64 is supported"));
    }
    Ok(())
}
async fn check_tls(p: &Plan) -> Checked<()> {
    for file in [&p.tls_cert_file, &p.tls_key_file] {
        run(
            RUNUSER,
            &["-u", SERVICE_USER, "--", "test", "-r", file.as_str()],
        )
        .await?;
    }
    // Confirms the key matches the certificate without exposing either: both must carry
    // the same public key.
    let certificate = quiet(
        OPENSSL,
        &["x509", "-in", p.tls_cert_file.as_str(), "-noout", "-pubkey"],
        None,
    )
    .await;
    let key = quiet(
        OPENSSL,
        &["pkey", "-in", p.tls_key_file.as_str(), "-pubout"],
        None,
    )
    .await;
    match (certificate, key) {
        (Ok(certificate), Ok(key)) if !key.trim().is_empty() && certificate == key => {}
        _ => return Err(Stop::new("SSLError", "")),
    }
    let check = ["x509", "-in", p.tls_cert_file.as_str(), "-noout"];
    quiet(
        OPENSSL,
        &[&check[..], &["-checkhost", p.tls_dns_name.as_str()]].concat(),
        None,
    )
    .await?;
    quiet(
        OPENSSL,
        &[&check[..], &["-checkend", "86400"]].concat(),
        None,
    )
    .await?;
    let key = fs::metadata(&p.tls_key_file)?;
    if key.uid() != 0 || key.mode() & 0o027 != 0 {
        return Err(Stop::runtime(
            "TLS private key must be root-owned and at most 0640",
        ));
    }
    // A valid public/privately trusted chain still needs client-side verification after
    // activation.
    Ok(())
}
async fn activate_service() -> Checked<()> {
    run(SYSTEMCTL, &["enable", "--now", SERVICE]).await?;
    run(SYSTEMCTL, &["is-active", SERVICE]).await
}

fn write_owned(
    path: &Path,
    content: &str,
    mode: u32,
    group: Option<&str>,
) -> Checked<()> {
    if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(Stop::runtime("Refusing symlink"));
    }
    let group = match group {
        None => 0,
        Some(name) => {
            let name = std::ffi::CString::new(name)
                .map_err(|_| Stop::value("Invalid group name"))?;
            // The entry is read before anything else can replace the static buffer.
            let entry = unsafe { libc::getgrnam(name.as_ptr()) };
            if entry.is_null() {
                return Err(Stop::new("KeyError", "group"));
            }
            unsafe { (*entry).gr_gid }
        }
    };
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(mode)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    file.set_permissions(fs::Permissions::from_mode(mode))?;
    std::os::unix::fs::fchown(&file, Some(0), Some(group))?;
    file.write_all(content.as_bytes())?;
    file.sync_all()?;
    Ok(())
}

/// The members of a JSON object in the order the file gives them. A repeated name keeps
/// its first position and its last value.
struct Ordered(Vec<(String, Value)>);
impl<'de> serde::Deserialize<'de> for Ordered {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        struct Members;
        impl<'de> serde::de::Visitor<'de> for Members {
            type Value = Ordered;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Ordered, A::Error> {
                let mut members: Vec<(String, Value)> = Vec::new();
                while let Some((name, value)) = map.next_entry::<String, Value>()? {
                    match members.iter_mut().find(|(known, _)| *known == name) {
                        Some(member) => member.1 = value,
                        None => members.push((name, value)),
                    }
                }
                Ok(Ordered(members))
            }
        }
        deserializer.deserialize_map(Members)
    }
}
fn read_private_json(path: &str) -> Checked<Vec<(String, Value)>> {
    let mut file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.uid() != 0 || metadata.mode() & 0o077 != 0 {
        return Err(Stop::runtime(
            "Secret input must be a regular root-owned 0600/0400 file",
        ));
    }
    let mut text = String::new();
    file.read_to_string(&mut text)?;
    Ok(serde_json::from_str::<Ordered>(&text)?.0)
}

async fn phase2(secrets: Option<&str>, activate: bool) -> Checked<()> {
    let secrets =
        secrets.ok_or_else(|| Stop::value("A root-private secrets file is required"))?;
    let p = read_plan()?;
    check_host(&p).await?;
    let root = Path::new(ROOT);
    if fs::read_to_string(root.join("phase1-complete"))? != "fresh-bootstrap-v1\n" {
        return Err(Stop::runtime("Fresh phase 1 marker missing"));
    }
    if root.join("phase2-started").exists() || root.join("phase2-complete").exists() {
        return Err(Stop::runtime(
            "Prior phase 2 attempt exists: inspect; no automatic retry/rotation",
        ));
    }
    // All validation occurs before creating any application role/database.
    let private = read_private_json(secrets)?;
    let named = |role: &str| private.iter().any(|(name, _)| name == role);
    if private.len() != p.databases.len() || !p.databases.iter().all(|d| named(&d.role)) {
        return Err(Stop::value(
            "Secret input must contain exactly the plan's distinct app roles",
        ));
    }
    let repeated = private.iter().enumerate().any(|(index, (_, value))| {
        private[..index].iter().any(|(_, other)| other == value)
    });
    if repeated {
        return Err(Stop::value("Each app must have a different password"));
    }
    let mut verifiers = Vec::new();
    for (role, password) in private {
        let mut salt = [0u8; 16];
        getrandom::fill(&mut salt).map_err(|_| Stop::new("OSError", ""))?;
        verifiers.push((role, plan::scram_verifier(&password, &salt)?));
    }
    for d in &p.databases {
        // Names were strict allow-listed, so neither identifier nor literal can inject SQL.
        let found = sql(
            &format!(
                "SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname='{}') \
                 OR EXISTS (SELECT 1 FROM pg_database WHERE datname='{}');",
                d.role, d.name
            ),
            "postgres",
        )
        .await?;
        if found != "f" {
            return Err(Stop::runtime(
                "Pre-existing role/database; no adoption or overwrite",
            ));
        }
    }
    if activate {
        check_tls(&p).await?;
    }
    write_owned(&root.join("phase2-started"), PROVISIONED, 0o600, None)?;
    for d in &p.databases {
        let (role, name) = (&d.role, &d.name);
        let verifier = verifiers
            .iter()
            .find(|(known, _)| known == role)
            .map(|(_, verifier)| verifier)
            .ok_or_else(|| Stop::new("KeyError", "role"))?;
        sql(
            &format!(
                "CREATE ROLE {role} LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION \
                 NOBYPASSRLS CONNECTION LIMIT {} PASSWORD '{verifier}';\n",
                d.pool_size + 2
            ),
            "postgres",
        )
        .await?;
        sql(
            &format!(
                "CREATE DATABASE {name} OWNER {role} TEMPLATE template0 ENCODING 'UTF8';\n"
            ),
            "postgres",
        )
        .await?;
        sql(
            &format!("REVOKE ALL ON DATABASE {name} FROM PUBLIC;\n"),
            "postgres",
        )
        .await?;
        sql("REVOKE CREATE ON SCHEMA public FROM PUBLIC;\n", name).await?;
    }
    // Identical SCRAM verifiers support SCRAM backend pass-through without
    // auth_user/superuser.
    let users: String = verifiers
        .iter()
        .map(|(role, verifier)| format!("\"{role}\" \"{verifier}\"\n"))
        .collect();
    write_owned(
        &root.join("userlist.txt"),
        &users,
        0o640,
        Some(SERVICE_USER),
    )?;
    drop((verifiers, users));
    write_owned(
        Path::new(HBA),
        &plan::postgres_hba(&p, true),
        0o640,
        Some("postgres"),
    )?;
    let errors = sql(
        "SELECT count(*) FROM pg_hba_file_rules WHERE error IS NOT NULL;",
        "postgres",
    )
    .await?;
    if errors != "0" {
        return Err(Stop::runtime("Generated PostgreSQL HBA has errors"));
    }
    sql("SELECT pg_reload_conf();", "postgres").await?;
    write_owned(&root.join("phase2-complete"), PROVISIONED, 0o600, None)?;
    if activate {
        activate_service().await?;
    }
    println!(
        "App databases/roles provisioned. Input file retained privately; no secret values printed."
    );
    println!(
        "Required next: client TLS/SCRAM positive+negative tests, app migrations, PBS and logical-dump jobs."
    );
    Ok(())
}

/// `database-provision [--secrets-file FILE] [--apply] [--activate]`
pub(crate) async fn provision(args: &[String]) -> crate::Result<()> {
    let mut secrets = None;
    let mut apply = false;
    let mut activate = false;
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        match arg {
            "--apply" => apply = true,
            "--activate" => activate = true,
            "--secrets-file" => {
                secrets = Some(args.next().ok_or("invalid_database_arguments")?)
            }
            _ => match arg.strip_prefix("--secrets-file=") {
                Some(path) => secrets = Some(path),
                None => return Err("invalid_database_arguments".into()),
            },
        }
    }
    if !apply {
        println!(
            "No action. --apply plus a private input file is required; secrets were not read."
        );
        return Ok(());
    }
    phase2(secrets, activate).await.map_err(|stop| {
        // Do not display JSON decoder context, SQL/verifiers, or certificate contents.
        eprintln!(
            "Stopped ({}): provisioning incomplete; inspect locally. No deletion attempted.",
            stop.kind
        );
        "database_provisioning_stopped".into()
    })
}

/// `database-activate [--apply]`
pub(crate) async fn activate(args: &[String]) -> crate::Result<()> {
    match args {
        [] => {
            println!(
                "No action. --apply required after both provisioning phases and TLS installation."
            );
            return Ok(());
        }
        [flag] if flag == "--apply" => {}
        _ => return Err("invalid_database_arguments".into()),
    }
    let staged = async {
        let p = read_plan()?;
        check_host(&p).await?;
        if fs::read_to_string(Path::new(ROOT).join("phase2-complete"))? != PROVISIONED {
            return Err(Stop::runtime("Completed phase 2 required"));
        }
        check_tls(&p).await?;
        activate_service().await
    };
    staged.await.map_err(|stop| {
        eprintln!(
            "Activation stopped ({}); no secret details printed.",
            stop.kind
        );
        "database_activation_stopped"
    })?;
    println!(
        "PgBouncer active. Client certificate-validation and positive/negative authentication tests remain required."
    );
    Ok(())
}

/// The extensions whose SQL objects follow their package: an update of these is the
/// extension's own upgrade script and needs no change in the applications.
const EXTENSIONS: &[&str] = &["vector"];

/// `database-extensions` brings each of [`EXTENSIONS`], in every database that has it, to
/// the version its installed package provides. A database that is already there is left
/// alone. It prints one line for each extension it updated.
pub(crate) async fn extensions() -> crate::Result<()> {
    let stopped = |stop: Stop| {
        eprintln!("Extension update stopped ({}).", stop.kind);
        "database_extensions_stopped"
    };
    let databases = sql(
        "SELECT datname FROM pg_database WHERE datallowconn AND NOT datistemplate ORDER BY datname;",
        "postgres",
    )
    .await
    .map_err(stopped)?;
    for database in databases.lines() {
        for extension in EXTENSIONS {
            let outdated = sql(
                &format!(
                    "SELECT a.default_version FROM pg_extension e JOIN pg_available_extensions a \
                     ON a.name=e.extname WHERE e.extname='{extension}' \
                     AND e.extversion<>a.default_version;"
                ),
                database,
            )
            .await
            .map_err(stopped)?;
            if outdated.is_empty() {
                continue;
            }
            sql(&format!("ALTER EXTENSION {extension} UPDATE;"), database)
                .await
                .map_err(stopped)?;
            println!("{database}: {extension} {outdated}");
        }
    }
    Ok(())
}

/// `database-render KIND` prints one configuration file as the plan defines it.
pub(crate) fn render(kind: &str) -> crate::Result<()> {
    let rendered = match kind {
        "service-unit" => Ok(plan::service_unit()),
        "postgres-config" => read_plan().map(|p| plan::postgres_config(&p)),
        "postgres-hba" => read_plan().map(|p| plan::postgres_hba(&p, false)),
        "postgres-hba-provisioned" => read_plan().map(|p| plan::postgres_hba(&p, true)),
        "pgbouncer-hba" => read_plan().map(|p| plan::pgbouncer_hba(&p)),
        "pgbouncer-config" => read_plan().map(|p| plan::pgbouncer_config(&p)),
        _ => return Err("invalid_database_arguments".into()),
    };
    let text = rendered.map_err(|stop| {
        eprintln!("Render stopped ({}).", stop.kind);
        "database_render_stopped"
    })?;
    std::io::stdout().lock().write_all(text.as_bytes())?;
    Ok(())
}
