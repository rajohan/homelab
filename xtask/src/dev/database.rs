use super::{
    Result,
    process::{Environment, isolated, private_output, private_temp, program, quiet},
};
use sqlx::{Connection, PgConnection};
use std::{
    fs,
    io::Write,
    net::{Ipv4Addr, TcpListener},
    path::Path,
    process::Command,
    time::Duration,
};
use tempfile::TempDir;
use url::Url;
use uuid::Uuid;

enum Backend {
    Portable {
        pgctl: std::path::PathBuf,
        root: TempDir,
    },
    Docker(String),
}
pub(super) struct Database {
    backend: Option<Backend>,
    pub identity: Url,
    pub dashboard: Url,
}
fn compose(project: &str) -> Command {
    let mut command = Command::new("docker");
    command.args([
        "compose",
        "-f",
        "deploy/development/compose.yaml",
        "-p",
        project,
    ]);
    command
}
fn postgres_url(port: u16, password: &str, name: &str) -> Result<Url> {
    let mut url = Url::parse(&format!("postgres://homelab_dev@127.0.0.1:{port}/{name}"))?;
    url.set_password(Some(password))
        .map_err(|()| "Invalid preview password.")?;
    Ok(url)
}

impl Database {
    pub async fn start(bin: Option<&Path>, password: &str) -> Result<Self> {
        let mut state = Self {
            backend: None,
            identity: postgres_url(5432, password, "homelab_auth_dev")?,
            dashboard: postgres_url(5432, password, "homelab_dashboard_dev")?,
        };
        let port = if let Some(bin) = bin {
            if !bin.is_absolute() {
                return Err("--postgres-bin requires an absolute directory.".into());
            }
            let root = private_temp("homelab-dev-pg-")?;
            let pgctl = bin.join(format!("pg_ctl{}", std::env::consts::EXE_SUFFIX));
            let init = bin.join(format!("initdb{}", std::env::consts::EXE_SUFFIX));
            let data = root.path().join("data");
            let passwd = root.path().join("init-password");
            let mut options = fs::OpenOptions::new();
            options.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            writeln!(options.open(&passwd)?, "{password}")?;
            let mut init_command = Command::new(init);
            init_command
                .arg("-D")
                .arg(&data)
                .args([
                    "--auth=scram-sha-256",
                    "--encoding=UTF8",
                    "--locale=C",
                    "--username=homelab_dev",
                    "--no-instructions",
                    "--pwfile",
                ])
                .arg(&passwd);
            quiet(init_command, "PostgreSQL initialization")?;
            fs::remove_file(passwd)?;
            let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
                .local_addr()?
                .port();
            let mut start = Command::new(&pgctl);
            #[cfg(windows)]
            super::process::separate_console(&mut start);
            start
                .arg("-D")
                .arg(&data)
                .arg("-l")
                .arg(root.path().join("postgres.log"))
                .args([
                    "-w",
                    "-t",
                    "30",
                    "-o",
                    &format!("-h 127.0.0.1 -p {port} -c unix_socket_directories="),
                    "start",
                ]);
            state.backend = Some(Backend::Portable { pgctl, root });
            quiet(start, "PostgreSQL startup")?;
            port
        } else {
            let name = format!("homelab-identity-dev-{}", Uuid::now_v7());
            let mut run = compose(&name);
            // Pass the random password through this subprocess's environment, never argv.
            run.env("POSTGRES_PASSWORD", password)
                .args(["up", "--detach"]);
            state.backend = Some(Backend::Docker(name.clone()));
            quiet(run, "Disposable PostgreSQL container startup")?;
            let mut inspect = compose(&name);
            inspect.args(["port", "postgres", "5432"]);
            let binding = private_output(inspect, "Docker loopback port discovery")?;
            binding
                .trim()
                .strip_prefix("127.0.0.1:")
                .ok_or("Expected a loopback-only PostgreSQL port.")?
                .parse()?
        };
        state
            .identity
            .set_port(Some(port))
            .map_err(|()| "Invalid database port.")?;
        state
            .dashboard
            .set_port(Some(port))
            .map_err(|()| "Invalid database port.")?;
        let mut initial = state.identity.clone();
        if bin.is_some() {
            initial.set_path("/postgres");
        }
        let mut connection = tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                if let Ok(db) = PgConnection::connect(initial.as_str()).await {
                    return db;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        })
        .await
        .map_err(|_| "Disposable PostgreSQL did not become ready.")?;
        if bin.is_some() {
            sqlx::query("CREATE DATABASE homelab_auth_dev")
                .execute(&mut connection)
                .await?;
        }
        sqlx::query("CREATE DATABASE homelab_dashboard_dev")
            .execute(&mut connection)
            .await?;
        connection.close().await?;
        for (component, url) in [
            ("identity", &state.identity),
            ("dashboard", &state.dashboard),
        ] {
            let mut init = isolated(
                &program("homelab-db")?,
                &Environment::from([("DATABASE_URL".into(), url.to_string())]),
            );
            init.args([component, "init"]);
            quiet(init, &format!("Initialize {component} schema"))?;
        }
        Ok(state)
    }
    pub fn close(&mut self) -> Result<()> {
        match self.backend.take() {
            Some(Backend::Portable { pgctl, root }) => {
                let data = root.path().join("data");
                if data.join("postmaster.pid").try_exists().unwrap_or(true) {
                    let mut stop = Command::new(pgctl);
                    stop.arg("-D")
                        .arg(data)
                        .args(["-m", "fast", "-w", "-t", "30", "stop"]);
                    if let Err(error) = quiet(stop, "PostgreSQL shutdown") {
                        // A still-running cluster must retain its files for recovery.
                        let keep = root.keep();
                        eprintln!(
                            "Could not stop the disposable cluster in {}.",
                            keep.display()
                        );
                        return Err(error);
                    }
                }
                root.close()?;
            }
            Some(Backend::Docker(name)) => {
                let mut stop = compose(&name);
                stop.args(["down", "--timeout", "5", "--volumes"]);
                quiet(stop, "Disposable PostgreSQL container shutdown")?;
            }
            None => {}
        }
        Ok(())
    }
}
impl Drop for Database {
    fn drop(&mut self) {
        if let Err(error) = self.close() {
            eprintln!("{error}")
        }
    }
}
