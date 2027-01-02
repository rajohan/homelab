mod app_health;
mod apt;
mod backup;
#[cfg(unix)]
mod certificate_distribute;
#[cfg(unix)]
mod certificate_receive;
#[cfg(target_os = "linux")]
mod cleanup;
#[cfg(unix)]
mod code_server;
mod command;
mod compose_file;
#[cfg(unix)]
mod database;
mod digest;
mod docker;
mod doh;
#[cfg(unix)]
mod edge_ddns;
mod edge_security;
#[cfg(unix)]
mod editor_extensions;
#[cfg(unix)]
mod editor_sync;
mod files;
#[cfg(target_os = "linux")]
mod github_cli;
mod ha;
mod host_files;
#[cfg(unix)]
mod host_health;
#[cfg(target_os = "linux")]
mod inspection;
mod inventory;
#[cfg(unix)]
mod local;
#[cfg(unix)]
mod log_delivery;
mod maintenance;
#[cfg(target_os = "linux")]
mod meshnet;
mod metrics;
#[cfg(unix)]
mod monitoring;
mod native;
#[cfg(unix)]
mod network_guard;
mod nft;
#[cfg(unix)]
mod notification_policy;
mod nut;
mod publish;
#[cfg(unix)]
mod python_json;
mod release;
#[cfg(unix)]
mod secrets;
#[cfg(unix)]
mod sentinel_watch;
mod software;
#[cfg(target_os = "linux")]
mod ssh_access;
#[cfg(unix)]
mod stack;
mod stack_pin;
#[cfg(unix)]
mod storage_detail;
#[cfg(unix)]
mod unifi;

use std::{
    error::Error,
    io::{self, Write},
};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

/// Repository host IDs use the first DNS label. Strip the kernel's line ending
/// only. Whitespace must never turn a different name into an approved host.
fn short_hostname() -> io::Result<String> {
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname")?;
    let name = name.strip_suffix('\n').unwrap_or(&name);
    Ok(name.split('.').next().unwrap_or_default().to_owned())
}

fn main() -> std::process::ExitCode {
    // The inspection cannot open sockets, including Tokio's own signal pipe.
    // Enter the child before starting the runtime or initializing any logging.
    #[cfg(target_os = "linux")]
    if std::env::args_os().skip(1).eq(["inspect-command"]) {
        if let Err(error) = inspection::child() {
            eprintln!("Could not start an isolated command: {error}");
        }
        return std::process::ExitCode::from(125);
    }
    host()
}

#[tokio::main(flavor = "current_thread")]
async fn host() -> std::process::ExitCode {
    homelab_logging::init("host", env!("CARGO_CRATE_NAME"));
    match run().await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(error = %e, "Host operation failed");
            std::process::ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    #[cfg(unix)]
    if args.as_slice() == ["unifi-threats"] && short_hostname()? == "monitor" {
        return unifi::listen();
    }
    #[cfg(target_os = "linux")]
    if args.as_slice() == ["inspect-shell"] {
        std::process::exit(inspection::launch()?);
    }
    #[cfg(target_os = "linux")]
    if args.as_slice() == ["github-cli"] {
        match github_cli::run().await {
            Ok(code) => std::process::exit(code),
            Err(_) => {
                eprintln!(
                    "GitHub CLI did not confirm an outcome. Check the managed runtime and the remote state before retrying."
                );
                std::process::exit(125);
            }
        }
    }
    #[cfg(target_os = "linux")]
    if args.as_slice() == ["ssh-access"] {
        ssh_access::run(false)?;
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    if args.as_slice() == ["restore-terminal"] {
        ssh_access::recovery::restore(&short_hostname()?, false)?;
        return Ok(());
    }
    if args.as_slice() == ["--version"] {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if let [verb, database] = args.as_slice()
        && verb == "release-backup"
    {
        return release::backup::dump(database);
    }
    if let [verb, source] = args.as_slice()
        && verb == "publish"
    {
        return publish::under_doppler(source);
    }
    if matches!(args.as_slice(), [verb] if verb=="publish") {
        // A package installation that runs at the same moment leaves the reading
        // incomplete, and the dashboard installs nothing from an incomplete source.
        let mut report = inventory::collect().await?;
        for _ in 0..3 {
            if report["complete"] != false {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_secs(20)).await;
            report = inventory::collect().await?;
        }
        let complete = report["complete"] != false;
        publish::send(report).await?;
        if !complete {
            // The unit starts a failed run again, so the source is not left
            // incomplete until the next day's reading.
            return Err(
                "Update inventory delivered, but the reading was incomplete.".into(),
            );
        }
        println!("Update inventory delivered.");
        return Ok(());
    }
    let result = match args.as_slice() {
        #[cfg(target_os = "linux")]
        [verb, args @ ..] if verb == "cleanup" => cleanup::run(args).await?,
        #[cfg(target_os = "linux")]
        [verb, action] if verb == "meshnet" => {
            meshnet::run(action).await?;
            return Ok(());
        }
        [verb, host, flags @ ..] if verb == "retain-docker-images" => {
            let apply = match flags {
                [] => false,
                [flag] if flag == "--apply" => true,
                _ => return Err("invalid_cleanup_arguments".into()),
            };
            return docker::retention::run(host,apply).await.map_err(|_| "Image cleanup stopped. Check Docker and the configured project files.".into());
        }
        [verb, options @ ..] if backup::VERBS.contains(&verb.as_str()) => {
            return backup::run(verb, options).await;
        }
        [verb, options @ ..] if verb == "native-metrics" => {
            return metrics::collect(options).await;
        }
        [verb, options @ ..] if verb == "app-health" => {
            return app_health::run(options).await;
        }
        [verb] if verb == "nextcloud-ready" => return app_health::ready().await,
        [verb] if verb == "nextcloud-apps" => {
            return native::nextcloud_apps_check().await;
        }
        [verb, check] if verb == "maintenance-check" => {
            return maintenance::check::run(check).await;
        }
        [verb] if verb == "adguard-check" => return doh::check_local().await,
        [verb] if verb == "doh-metrics" => return doh::publish_metrics().await,
        [verb] if verb == "docker-access-health" => {
            return docker::access::publish().await;
        }
        #[cfg(unix)]
        [verb, flags @ ..] if verb == "services-network-guard" => {
            return network_guard::run(flags).await;
        }
        #[cfg(unix)]
        [verb, flags @ ..] if verb == "edge-ddns" => {
            return edge_ddns::run(flags).await;
        }
        [verb, action] if verb == "edge-security" => {
            return edge_security::local(action).await;
        }
        [verb, timer] if verb == "nut-timer" => return nut::timer(timer).await,
        [verb] if verb == "publish-stack-pins" => return stack_pin::publish().await,
        #[cfg(unix)]
        [verb, options @ ..] if verb == "database-provision" => {
            return database::provision::provision(options).await;
        }
        #[cfg(unix)]
        [verb, options @ ..] if verb == "database-activate" => {
            return database::provision::activate(options).await;
        }
        #[cfg(unix)]
        [verb] if verb == "database-extensions" => {
            return database::provision::extensions().await;
        }
        #[cfg(unix)]
        [verb, kind] if verb == "database-render" => {
            return database::provision::render(kind);
        }
        #[cfg(unix)]
        [verb, options @ ..] if verb == "database-backup" => {
            return database::backup::run(options);
        }
        #[cfg(unix)]
        [verb, options @ ..] if verb == "database-backup-health" => {
            return host_health::run_database(options).await;
        }
        #[cfg(unix)]
        [verb] if verb == "database-sizes" => {
            return host_health::database_summary().await;
        }
        #[cfg(unix)]
        [verb, options @ ..] if verb == "host-health" => {
            return host_health::run_verb(options).await;
        }
        #[cfg(unix)]
        [verb, options @ ..] if verb == "storage-detail" => {
            return storage_detail::run_verb(options).await;
        }
        #[cfg(unix)]
        [verb, options @ ..] if verb == "log-delivery" => {
            return log_delivery::run_verb(options).await;
        }
        #[cfg(unix)]
        [verb, options @ ..] if verb == "sentinel-watch" => {
            return sentinel_watch::run_verb(options).await;
        }
        #[cfg(unix)]
        [verb, rest @ ..] if verb == "secrets" => {
            secrets::run(rest).await;
            return Ok(());
        }
        [verb, name, version] if verb == "program-install" => {
            native::first_install(name, version).await?;
            println!(
                "Installed {name} {version}. Start its service when its files are in place."
            );
            return Ok(());
        }
        #[cfg(unix)]
        [verb] if verb == "certificate-receive" => {
            certificate_receive::run().await;
            return Ok(());
        }
        #[cfg(unix)]
        [verb] if verb == "certificates-distribute" => {
            if !certificate_distribute::run().await? {
                std::process::exit(1);
            }
            return Ok(());
        }
        #[cfg(unix)]
        [verb, rest @ ..] if verb == "stack" => {
            stack::run(rest).await;
            return Ok(());
        }
        #[cfg(unix)]
        [verb] if verb == "code-server-sync" => editor_sync::sync()
            .await
            .map_err(|_| "Editor sync failed")?,
        #[cfg(unix)]
        [verb] if verb == "code-server-import" => editor_sync::import()
            .await
            .map_err(|_| "Editor import failed")?,
        #[cfg(unix)]
        [verb] if verb == "code-server-password" => {
            return code_server::set_password().await;
        }
        [verb, hash, id, options @ ..] if verb == "release-recover" => {
            let restored = match options {
                [] => false,
                [flag] if flag == "--database-restored" => true,
                _ => return Err("recovery_invalid".into()),
            };
            release::journal::recover(hash, id, restored).await?;
            return Ok(());
        }
        [verb, hash, id] if verb == "release-run" => {
            release::journal::run(hash, id).await?;
            return Ok(());
        }
        [verb] if verb == "release-submit" => {
            release::journal::submit(read_input()?).await?
        }
        [verb] if verb == "release-inspect" => {
            match release::inspect(read_input()?).await {
                Ok(result) => result,
                Err(e) => {
                    let reason = e.to_string();
                    if matches!(
                        reason.as_str(),
                        "unregistered_release_target"
                            | "ambiguous_release_target"
                            | "release_invalid"
                            | "release_incomplete"
                            | "project_changed"
                            | "path_changed"
                            | "path_permissions"
                            | "file_limit"
                            | "container_changed"
                            | "local_code_override"
                            | "configuration_changed"
                            | "release_not_newer"
                            | "image_verification"
                            | "service_unavailable"
                            | "browser_configuration"
                            | "browser_proxy_mapping"
                            | "browser_proxy_units"
                            | "browser_proxy_verification"
                            | "code_configuration"
                    ) {
                        println!("{}", serde_json::json!({"refused":true,"code":reason}));
                    }
                    return Err(e);
                }
            }
        }
        [verb] if verb == "release-status" => {
            release::journal::status(read_input()?).await?
        }
        [verb] if verb == "release-stop-mira" => {
            release::stop_executor(read_input()?).await?
        }
        #[cfg(unix)]
        [verb] if verb == "notification-policy" => {
            notification_policy::apply(read_bounded(262_144)?).await?
        }
        [verb] if verb == "backup-control" => backup::control::run(read_input()?).await?,
        [verb] if verb == "edge-security-status" => {
            use std::io::IsTerminal;
            let stdin = io::stdin();
            let input = if stdin.is_terminal() {
                Vec::new()
            } else {
                input_bytes(homelab_versions::edge_requests::INPUT_BYTES as usize)?
            };
            if input.is_empty() {
                edge_security::status().await?
            } else {
                edge_security::requests(serde_json::from_slice(&input)?)?
            }
        }
        [verb] if verb == "edge-security-control" => {
            install_result(verb, edge_security::control(read_input()?).await)?
        }
        [verb] if verb == "maintenance-inspect" => {
            maintenance::report::inspect(read_input()?).await?
        }
        [verb] if verb == "ha-maintenance-inspect" => {
            ha::maintenance::inspect(read_input()?).await?
        }
        [verb] if verb == "maintenance-state" => {
            maintenance::local_state(read_input()?).await?
        }
        [verb] if verb == "maintenance-submit" => {
            maintenance::journal::submit(read_input()?).await?
        }
        [verb] if verb == "maintenance-status" => {
            maintenance::journal::status(read_input()?).await?
        }
        [verb, id] if verb == "maintenance-run" => {
            maintenance::journal::run(id).await?;
            return Ok(());
        }
        [verb] if verb == "ha-install" => {
            install_result(verb, ha::update::apply(read_input()?).await)?
        }
        [verb] if verb == "ha-inventory" => ha::observe(read_input()?).await?,
        [verb, id] if verb == "apt-preinstall" => {
            apt::install::preinstall(id)?;
            return Ok(());
        }
        [verb] if verb == "native-install" => {
            install_result(verb, native::install(read_input()?).await)?
        }
        [verb] if verb == "docker-install" => {
            install_result(verb, docker::install(read_input()?).await)?
        }
        [verb] if verb == "apt-install" => {
            install_result(verb, apt::install::apply(read_input()?).await)?
        }
        [verb] if verb == "apt-plan" => {
            serde_json::to_value(apt::plan::inspect(read_input()?).await?)?
        }
        [verb, family, table, file] if verb == "nft-table" => {
            nft::replace(family, table, file).await?
        }
        [verb, flags @ ..] if verb == "host-files" => {
            use host_files::Action;
            let action = match flags {
                [] => Action::Report,
                [flag] if flag == "--apply" => Action::Apply,
                [flag] if flag == "--retry" => Action::Retry,
                [flag, path] if flag == "--apply-guarded" => Action::ApplyGuarded(path),
                [flag, path] if flag == "--restore" => Action::Restore(path),
                [flag, unit] if flag == "--restart" => Action::Restart(unit),
                [flag, name] if flag == "--retire-account" => Action::RetireAccount(name),
                _ => return Err("invalid_host_files_arguments".into()),
            };
            host_files::run(action).await?
        }
        [verb, host] if verb == "bootstrap-plan" => host_files::plan(host)?,
        [verb] if verb == "bootstrap" => {
            host_files::run(host_files::Action::Bootstrap).await?
        }
        [verb] if verb == "host-files-action" => {
            use host_files::Action;
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                host: String,
                catalog: String,
                action: String,
                target: Option<String>,
            }
            let req: Input = read_input()?;
            // The change was confirmed for one host. A connection that reached another
            // one must not make it there.
            let addressed = req.host == short_hostname()?;
            let action = match (req.action.as_str(), req.target.as_deref()) {
                ("apply", None) => Action::Apply,
                ("applyGuarded", Some(path)) => Action::ApplyGuarded(path),
                ("restore", Some(path)) => Action::Restore(path),
                ("restart", Some(unit)) => Action::Restart(unit),
                ("reload", None) => Action::Reload,
                ("retireAccount", Some(name)) => Action::RetireAccount(name),
                _ => return Err("invalid_host_files_arguments".into()),
            };
            // The dashboard explains a failure by its code. What follows the code names
            // files or units and stays on the host.
            let result = if addressed && req.catalog != host_files::catalog(&req.host) {
                Err("host_catalog_changed".into())
            } else if addressed {
                host_files::run(action).await.map_err(|error| {
                    let text = error.to_string();
                    match text.split_once(':') {
                        Some((code, _)) if code.starts_with("host_") => code.into(),
                        _ => error,
                    }
                })
            } else {
                Err("host_not_addressed".into())
            };
            install_result(verb, result)?
        }
        [verb] if verb == "apt-inventory" => serde_json::to_value(apt::observe().await?)?,
        [verb] if verb == "inventory" => inventory::collect().await?,
        [verb] if verb == "software-inventory" => {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                source: String,
            }
            let req: Input = read_input()?;
            inventory::configured_software(&req.source).await?
        }
        _ => return Err("Unknown host operation".into()),
    };
    let mut out = io::stdout().lock();
    serde_json::to_writer(&mut out, &result)?;
    writeln!(out)?;
    Ok(())
}

fn install_result(
    operation: &str,
    result: Result<serde_json::Value>,
) -> Result<serde_json::Value> {
    if let Err(error) = &result {
        let code = error.to_string();
        if homelab_versions::update_failure(operation, &code).is_some() {
            println!("{}", serde_json::json!({"refused":code}));
        }
    }
    result
}

fn read_input<T: serde::de::DeserializeOwned>() -> Result<T> {
    read_bounded(65_536)
}

fn read_bounded<T: serde::de::DeserializeOwned>(limit: usize) -> Result<T> {
    Ok(serde_json::from_slice(&input_bytes(limit)?)?)
}

fn input_bytes(limit: usize) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut data = Vec::new();
    io::stdin().take(limit as u64 + 1).read_to_end(&mut data)?;
    if data.len() > limit {
        return Err("Request exceeds limit".into());
    }
    Ok(data)
}
