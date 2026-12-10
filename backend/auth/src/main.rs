mod account;
mod activity;
mod admin;
mod challenges;
mod config;
mod crypto;
mod email;
mod factor;
mod forward;
mod http;
use homelab_logging as logging;
mod maintenance;
mod oidc;
mod rotation;
mod sessions;
mod tokens;
mod webauthn;

use std::sync::Arc;

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["contract-schemas"] {
        println!("{}", serde_json::Value::Array(http::contracts::catalog()));
        return std::process::ExitCode::SUCCESS;
    }
    // A configuration error names its setting and never the value. Other error chains,
    // from certificates and SQL, may repeat secret values and stay hidden.
    if args == ["check-config"] {
        // A release runs this with its Auth image before it stops anything. The host
        // reads the reason from the line that starts with `Invalid configuration: `.
        return match config::Configuration::load() {
            Ok(_) => {
                println!("Configuration is valid.");
                std::process::ExitCode::SUCCESS
            }
            Err(invalid) => {
                eprintln!("Invalid configuration: {invalid}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    if !args.is_empty() && args != ["serve"] {
        if let Err(error) = admin::run(&args).await {
            if let Some(invalid) = error.downcast_ref::<config::Invalid>() {
                eprintln!("Invalid configuration: {invalid}");
            }
            eprintln!(
                "Administrative command failed. Use check-config, generate-keys, create-user, recover-user [--reset-mfa], or rotate-data-key --check|--service-stopped. Check scoped configuration and private input."
            );
            return std::process::ExitCode::FAILURE;
        }
    } else if let Err(error) = serve().await {
        if let Some(invalid) = error.downcast_ref::<config::Invalid>() {
            tracing::error!(reason = %invalid, "Identity configuration is invalid");
        } else {
            tracing::error!(
                "Identity service failed. Check listener, database, access policy and scoped credentials."
            );
        }
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

async fn serve() -> Result<(), Box<dyn std::error::Error>> {
    logging::init("auth", env!("CARGO_CRATE_NAME"));
    let config = config::Configuration::load()?;
    let database = sqlx::postgres::PgPoolOptions::new()
        .max_connections(7)
        .connect_with(config.database.clone())
        .await?;
    if !config.development {
        let revisions: serde_json::Value =
            serde_json::from_str(include_str!("../../sql/baseline/signatures.json"))?;
        let expected = revisions["identity"]["revision"]
            .as_i64()
            .ok_or("Missing identity schema revision.")?;
        let adopted: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM homelab_meta.schema_revision
             WHERE singleton AND component='identity' AND version::bigint=$1)",
        )
        .bind(expected)
        .fetch_one(&database)
        .await?;
        if !adopted {
            return Err("Initialize or adopt the identity schema with homelab-db".into());
        }
    }
    let mut data_key_lease = database.acquire().await?;
    sqlx::query(rotation::READER_LOCK)
        .execute(&mut *data_key_lease)
        .await?;
    let bind = config.bind;
    let auth = Arc::new(http::Auth::new(config, database)?);
    let listener = tokio::net::TcpListener::bind(bind).await?;
    // reqwest has no built-in crypto provider here and panics unless one is installed.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
    let background = Arc::clone(&auth);
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(15));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! { _ = interval.tick() => (), _ = background.maintenance_wake.notified() => () }
            if let Err(e) = background.maintenance(&client).await {
                tracing::error!(error = %e.1, "Identity maintenance failed");
            }
        }
    });
    axum::serve(
        listener,
        http::router(auth).into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown())
    .await?;
    Ok(())
}

async fn shutdown() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! { _ = terminate.recv() => (), _ = tokio::signal::ctrl_c() => () }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
