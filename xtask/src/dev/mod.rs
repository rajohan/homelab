mod database;
mod fixture;
mod network;
mod process;

use database::Database;
use network::Listeners;
use process::{
    Children, Environment, build_programs, isolated, private_temp, program, staged,
};
use serde_json::json;
use std::{
    env,
    error::Error,
    fs,
    future::Future,
    net::{Ipv4Addr, TcpListener},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};
use uuid::Uuid;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

struct Options {
    port: u16,
    computer: Option<u16>,
    postgres: Option<PathBuf>,
    bridge: Option<Ipv4Addr>,
    live: bool,
}
fn port(input: &str) -> Result<u16> {
    let value = input
        .parse::<u16>()
        .ok()
        .filter(|n| *n >= 1024 && n.to_string() == input)
        .ok_or("Choose a private preview port between 1024 and 65535.")?;
    Ok(value)
}
impl Options {
    fn parse(args: &[String]) -> Result<Self> {
        let mut options = Self {
            port: port(
                &env::var("HOMELAB_PREVIEW_PORT").unwrap_or_else(|_| "3100".into()),
            )?,
            computer: None,
            postgres: None,
            bridge: None,
            live: false,
        };
        if options.port == u16::MAX {
            return Err("The preview requires two adjacent ports.".into());
        }
        for arg in args {
            if arg == "--live" {
                options.live = true;
            } else if let Some(value) = arg.strip_prefix("--computer-port=") {
                options.computer = Some(port(value)?);
            } else if let Some(value) = arg.strip_prefix("--postgres-bin=") {
                if !Path::new(value).is_absolute() {
                    return Err("--postgres-bin requires an absolute directory.".into());
                }
                options.postgres = Some(value.into());
            } else if let Some(value) = arg.strip_prefix("--browser-host=") {
                options.bridge = Some(
                    value
                        .parse()
                        .map_err(|_| "Choose a local Docker bridge IPv4 address.")?,
                );
            } else {
                return Err(format!("Unknown development option: {arg}").into());
            }
        }
        if options.bridge.is_some() && (!options.live || options.port != 3100) {
            return Err("Browser preview requires --live, ports 3100/3101/8400 and an explicit Docker bridge gateway.".into());
        }
        Ok(options)
    }
}

async fn shutdown() -> Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate())?;
        tokio::select! { _=term.recv()=>{}, ctrl=tokio::signal::ctrl_c()=>ctrl? }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await?;
    Ok(())
}
fn interruptible(task: impl Future<Output = Result<()>>) -> Result<()> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?
        .block_on(async {
            tokio::select! {biased; signal=shutdown()=>signal, result=task=>result}
        })
}
async fn wait_ready(children: &mut Children, endpoint: &str) -> Result<()> {
    // reqwest has no built-in crypto provider here and panics unless one is installed.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(600))
        .build()?;
    for _ in 0..100 {
        if let Some((name, status)) = children.exited()? {
            return Err(format!("{name} exited before readiness ({status}).").into());
        }
        if client
            .get(endpoint)
            .send()
            .await
            .is_ok_and(|r| r.status().is_success())
        {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err(format!("The disposable preview did not become ready at {endpoint}.").into())
}

async fn preview(opts: Options) -> Result<()> {
    let auth_port = opts.port + 1;
    let dashboard_origin = format!("http://localhost:{}", opts.port);
    let auth_origin = format!("http://localhost:{auth_port}");
    // Refuse an occupied port before a health call can reach a different process.
    let ports = [
        TcpListener::bind((Ipv4Addr::LOCALHOST, opts.port))?,
        TcpListener::bind((Ipv4Addr::LOCALHOST, auth_port))?,
    ];
    drop(ports);
    build_programs(&["homelab-auth", "homelab-db", "homelab-backend"])?;
    let web = env::var_os("HOMELAB_DASHBOARD_WEB_DIST");
    if web.is_none() {
        crate::web::build_dashboard()?;
    }
    let auth_ui = env::current_dir()?.join(".cache/auth-ui");
    crate::web::build_auth(&auth_ui)?;
    let mut db = Database::start(opts.postgres.as_deref(), &fixture::secret()?).await?;
    let files = private_temp("homelab-dev-files-")?;
    let auth = staged("homelab-auth", files.path())?;
    let backend = staged("homelab-backend", files.path())?;
    let mut keys = fixture::keys(&auth)?;
    let session = keys
        .remove("HOMELAB_DASHBOARD_SESSION_KEY")
        .ok_or("Missing disposable dashboard session key.")?;
    let user = Uuid::now_v7();
    let password = fixture::secret()?;
    let client = json!([{"client_id":"dashboard","client_secret":password,"client_name":"Development dashboard","redirect_uris":[format!("{dashboard_origin}/auth/callback")],"token_endpoint_auth_method":"client_secret_post"}]);
    let mut listeners = Listeners::new();
    let mail = network::mail(&mut listeners).await?;
    let mut auth_env = Environment::from([
        ("NODE_ENV".into(), "development".into()),
        ("HOMELAB_AUTH_DEVELOPMENT".into(), "true".into()),
        ("HOMELAB_AUTH_ISSUER".into(), auth_origin.clone()),
        (
            "HOMELAB_AUTH_DASHBOARD_ORIGIN".into(),
            dashboard_origin.clone(),
        ),
        ("HOMELAB_AUTH_RP_ID".into(), "localhost".into()),
        ("HOMELAB_AUTH_DATABASE_URL".into(), db.identity.to_string()),
        ("HOMELAB_AUTH_CLIENTS".into(), client.to_string()),
        (
            "HOMELAB_AUTH_DASHBOARD_CLIENT_ID".into(),
            "dashboard".into(),
        ),
        (
            "HOMELAB_AUTH_EMAIL_FROM".into(),
            "Development <noreply@example.test>".into(),
        ),
        ("HOMELAB_AUTH_PORT".into(), auth_port.to_string()),
        (
            "HOMELAB_AUTH_UI_DIR".into(),
            auth_ui.to_string_lossy().into_owned(),
        ),
        ("HOMELAB_AUTH_DEVELOPMENT_MAIL_ORIGIN".into(), mail),
    ]);
    auth_env.extend(keys);
    fixture::identity(&auth_env, user).await?;
    let token = fixture::dashboard(
        db.dashboard.as_str(),
        user,
        env::var_os("HOMELAB_PREVIEW_MCP_TOKEN_FILE").map(PathBuf::from),
        opts.computer.is_some(),
    )
    .await?;
    // Share only the temporary files and database with the worker. Browser session,
    // OIDC client and identity secrets belong only to their respective services.
    let worker_env = Environment::from([
        ("DATABASE_URL".into(), db.dashboard.to_string()),
        (
            "HOMELAB_MIRA_FILES_DIR".into(),
            files.path().join("files").to_string_lossy().into_owned(),
        ),
    ]);
    fs::create_dir(files.path().join("files"))?;
    let mut dashboard_env = worker_env.clone();
    dashboard_env.extend(Environment::from([
        ("NODE_ENV".into(), "development".into()),
        ("HOMELAB_DASHBOARD_AUTH_DEVELOPMENT".into(), "true".into()),
        ("HOMELAB_DASHBOARD_AUTH_ISSUER".into(), auth_origin.clone()),
        ("HOMELAB_DASHBOARD_ORIGIN".into(), dashboard_origin.clone()),
        (
            "HOMELAB_DASHBOARD_OIDC_CLIENT_ID".into(),
            "dashboard".into(),
        ),
        ("HOMELAB_DASHBOARD_OIDC_CLIENT_SECRET".into(), password),
        ("HOMELAB_DASHBOARD_SESSION_KEY".into(), session),
        ("HOMELAB_DASHBOARD_PORT".into(), opts.port.to_string()),
    ]));
    if let Some(web) = web {
        dashboard_env.insert(
            "HOMELAB_DASHBOARD_WEB_DIST".into(),
            web.into_string()
                .map_err(|_| "Invalid dashboard assets path.")?,
        );
    }
    if opts.live {
        dashboard_env.insert("HOMELAB_PREVIEW_IMPECCABLE".into(), "true".into());
    }
    if let Some(port) = opts.computer {
        dashboard_env.extend([
            ("HOMELAB_MIRA_COMPUTER_HOST".into(), "127.0.0.1".into()),
            ("HOMELAB_MIRA_COMPUTER_PORT".into(), port.to_string()),
        ]);
    }
    let mut children = Children::new();
    for (label, exe, arg, env) in [
        ("Auth", &auth, "serve", &auth_env),
        ("Dashboard", &backend, "web", &dashboard_env),
        ("Worker", &backend, "worker", &worker_env),
    ] {
        let mut command = isolated(exe, env);
        command
            .arg(arg)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        children.start(label, command)?;
    }
    wait_ready(&mut children, &format!("{auth_origin}/health/ready")).await?;
    wait_ready(&mut children, &format!("{dashboard_origin}/health/live")).await?;
    if let Some(bridge) = opts.bridge {
        network::bridge(bridge, &mut listeners).await?;
    }
    println!("Disposable identity and operations preview: {dashboard_origin}");
    println!("Synthetic account: developer / {}", fixture::PASSWORD);
    println!("Preview authenticator code: bun run dev --code");
    println!(
        "Use synthetic data only. Ctrl+C removes the temporary database and identities."
    );
    loop {
        tokio::select! {
            joined=listeners.join_next()=>{
                if let Some(result)=joined {result??;}
                return Err("A preview listener stopped unexpectedly.".into());
            }
            _=tokio::time::sleep(Duration::from_millis(300))=>{
                if token.as_ref().is_some_and(fixture::TokenFile::stopped){break;}
                if let Some((name,status))=children.exited()? {return Err(format!("{name} stopped unexpectedly ({status}).").into());}
            }
        }
    }
    drop(children);
    drop(token);
    db.close()
}

/// Run the disposable Auth/Dashboard preview, or print the fixture's current TOTP.
pub fn run(args: &[String]) -> Result<()> {
    if args == ["--code"] {
        println!("{}", fixture::code()?);
        return Ok(());
    }
    interruptible(preview(Options::parse(args)?))
}

/// Start the selected services against the developer's explicitly supplied configuration.
pub fn services(args: &[String]) -> Result<()> {
    let apps = if args.is_empty() {
        vec!["auth", "dashboard"]
    } else {
        args.iter().map(String::as_str).collect()
    };
    if apps
        .iter()
        .any(|a| !matches!(*a, "auth" | "dashboard" | "worker" | "mira"))
    {
        return Err("Usage: dev-services [auth|dashboard|worker|mira]".into());
    }
    interruptible(async {
        let mut programs = Vec::new();
        if apps.contains(&"auth") {
            programs.push("homelab-auth");
        }
        if apps.iter().any(|a| *a != "auth") {
            programs.push("homelab-backend");
        }
        build_programs(&programs)?;
        let ui = env::current_dir()?.join(".cache/auth-ui");
        if apps.contains(&"auth") {
            crate::web::build_auth(&ui)?;
        }
        if apps.contains(&"dashboard") {
            crate::web::build_dashboard()?;
        }
        let mut children = Children::new();
        for app in apps {
            let auth = app == "auth";
            let mut command = Command::new(program(if auth {
                "homelab-auth"
            } else {
                "homelab-backend"
            })?);
            command.env("NODE_ENV", "development").arg(match app {
                "auth" => "serve",
                "dashboard" => "web",
                app => app,
            });
            if auth {
                command.env("HOMELAB_AUTH_UI_DIR", &ui);
            }
            children.start(app, command)?;
        }
        loop {
            if let Some((name, status)) = children.exited()? {
                if status.success() {
                    return Ok(());
                }
                return Err(format!("{name} exited with {status}.").into());
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
}

/// Verify the pinned Bun build and install development hooks only in this checkout.
pub fn setup(args: &[String]) -> Result<()> {
    if !args.is_empty() {
        return Err("Usage: setup".into());
    }
    super::check_bun()?;
    let git = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()?;
    if git.status.success()
        && fs::canonicalize(String::from_utf8(git.stdout)?.trim())?
            == env::current_dir()?.canonicalize()?
    {
        // This is lefthook's installed upstream launcher; it selects its native binary.
        if !crate::bun()
            .args([
                "--no-env-file",
                "node_modules/lefthook/bin/index.js",
                "install",
            ])
            .status()?
            .success()
        {
            return Err("Could not install repository hooks.".into());
        }
    } else {
        println!(
            "This folder is not its own Git checkout; Git hooks were not installed."
        );
    }
    println!(
        "Foundation ready. Run bun run dev to start the loopback-only applications."
    );
    Ok(())
}
