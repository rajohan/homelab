//! Creates the application roles and databases of a fresh PostgreSQL host from a private
//! input file, and starts the staged PgBouncer service once its certificate is in place.
use super::{
    Checked, Stop,
    plan::{self, Plan, ROOT, SERVICE_USER},
};
use crate::{
    certificate_receive::{self, Endpoint},
    command, local,
};
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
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
    if !local::root() {
        return Err(Stop::runtime("Apply requires Linux root"));
    }
    if crate::short_hostname()? != p.expected_hostname {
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
    if key.uid() != 0 || key.mode() & 0o7137 != 0 {
        return Err(Stop::runtime(
            "TLS private key must be root-owned and at most 0640",
        ));
    }
    Ok(())
}
async fn activate_service(p: &Plan) -> Checked<()> {
    let leaf = local::leaf_der(&fs::read(&p.tls_cert_file)?)
        .ok_or_else(|| Stop::new("SSLError", ""))?;
    let endpoints: Vec<_> = p
        .listen_addresses
        .iter()
        .map(|address| Endpoint {
            address: address.clone(),
            name: p.tls_dns_name.clone(),
            port: 6432,
            postgres: true,
        })
        .collect();
    run(SYSTEMCTL, &["enable", "--now", SERVICE]).await?;
    // Type=simple goes active before PgBouncer has read its TLS and access files.
    certificate_receive::wait_verified(&endpoints, &leaf)
        .await
        .map_err(|fault| Stop::new(fault.0, ""))?;
    run(SYSTEMCTL, &["is-active", SERVICE]).await
}

fn write_owned(path: &Path, content: &str, group: &str) -> Checked<()> {
    match fs::symlink_metadata(path) {
        Ok(info) if !info.is_file() => {
            return Err(Stop::runtime("Refusing non-file target"));
        }
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    let gid = local::gid(group).ok_or_else(|| Stop::new("KeyError", "group"))?;
    local::write(path, ".provision-", content.as_bytes(), 0o640, Some(gid))
        .map_err(|fault| Stop::new(fault.0, ""))?;
    super::sync_directory(path.parent().ok_or_else(|| Stop::value("Missing parent"))?)
}

/// Reject repeated role names before a map decoder can discard an entry.
struct Passwords(Vec<(String, String)>);
impl<'de> serde::Deserialize<'de> for Passwords {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        struct Members;
        impl<'de> serde::de::Visitor<'de> for Members {
            type Value = Passwords;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Passwords, A::Error> {
                let mut members: Vec<(String, String)> = Vec::new();
                while let Some((name, value)) = map.next_entry::<String, String>()? {
                    if members.iter().any(|(known, _)| *known == name) {
                        return Err(serde::de::Error::custom("Duplicate database role"));
                    }
                    members.push((name, value));
                }
                Ok(Passwords(members))
            }
        }
        deserializer.deserialize_map(Members)
    }
}
fn read_private_json(path: &str) -> Checked<Vec<(String, String)>> {
    let mut file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file()
        || metadata.uid() != 0
        || !matches!(metadata.mode() & 0o7777, 0o600 | 0o400)
        || metadata.len() > 32_768
    {
        return Err(Stop::runtime(
            "Secret input must be a regular root-owned 0600/0400 file",
        ));
    }
    let mut text = String::new();
    file.read_to_string(&mut text)?;
    Ok(serde_json::from_str::<Passwords>(&text)?.0)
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
    if root.join("phase2-started").try_exists()?
        || root.join("phase2-complete").try_exists()?
    {
        return Err(Stop::runtime(
            "Prior phase 2 attempt exists: inspect; no automatic retry/rotation",
        ));
    }
    // All validation occurs before creating any application role/database.
    let private = read_private_json(secrets)?;
    if fs::canonicalize(HBA)? != Path::new(HBA)
        || sql("SHOW hba_file;", "postgres").await? != HBA
    {
        return Err(Stop::runtime("Unexpected PostgreSQL access file"));
    }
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
    // The plan restricts both identifiers to the application's fixed allowlist.
    let roles = p
        .databases
        .iter()
        .map(|d| format!("'{}'", d.role))
        .collect::<Vec<_>>()
        .join(",");
    let names = p
        .databases
        .iter()
        .map(|d| format!("'{}'", d.name))
        .collect::<Vec<_>>()
        .join(",");
    let found = sql(
        &format!(
            "SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname IN ({roles})) \
             OR EXISTS (SELECT 1 FROM pg_database WHERE datname IN ({names}));"
        ),
        "postgres",
    )
    .await?;
    if found != "f" {
        return Err(Stop::runtime(
            "Pre-existing role/database; no adoption or overwrite",
        ));
    }
    if activate {
        check_tls(&p).await?;
    }
    // Claim the attempt once, even if two operators finished validation together.
    super::write_new(&root.join("phase2-started"), PROVISIONED.as_bytes())?;
    super::sync_directory(root)?;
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
                 NOBYPASSRLS CONNECTION LIMIT {} PASSWORD '{verifier}';\n\
                 CREATE DATABASE {name} OWNER {role} TEMPLATE template0 ENCODING 'UTF8';\n\
                 REVOKE ALL ON DATABASE {name} FROM PUBLIC;\n",
                d.pool_size + 2
            ),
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
    write_owned(&root.join("userlist.txt"), &users, SERVICE_USER)?;
    drop((verifiers, users));
    write_owned(Path::new(HBA), &plan::postgres_hba(&p, true), "postgres")?;
    let errors = sql(
        "SELECT count(*) FROM pg_hba_file_rules WHERE error IS NOT NULL;",
        "postgres",
    )
    .await?;
    if errors != "0" {
        return Err(Stop::runtime("Generated PostgreSQL HBA has errors"));
    }
    if sql("SELECT pg_reload_conf();", "postgres").await? != "t" {
        return Err(Stop::runtime("PostgreSQL rejected the reload request"));
    }
    super::write_new(&root.join("phase2-complete"), PROVISIONED.as_bytes())?;
    super::sync_directory(root)?;
    if activate {
        activate_service(&p).await?;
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
        activate_service(&p).await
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
        "service-unit" => Ok(plan::SERVICE_UNIT.to_owned()),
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
