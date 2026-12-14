//! Starts the Compose projects of this homelab with their Doppler values in memory.
//!
//! `dashboard` (Main) and `auth` (Edge) run as root: Doppler puts the whole configuration
//! into the environment of Compose. `services` and `tools` (Main) run as the ordinary
//! Docker user and pass only the keys their project lists.
//!
//! No value, token or Doppler output is printed. A failure is one line of fixed text, at
//! most with the name of the input it is about.
mod identities;
mod project;

use std::{
    fs,
    os::unix::{
        fs::{MetadataExt, PermissionsExt},
        process::CommandExt,
    },
    path::Path,
    process::Command,
};

const DOPPLER: &str = "/usr/bin/doppler";
const DOCKER: &str = "/usr/bin/docker";
const SYSTEMCTL: &str = "/usr/bin/systemctl";

type Outcome<T> = Result<T, String>;

fn fail<T>(reason: &str) -> Outcome<T> {
    Err(reason.to_owned())
}

/// The token of a scoped Doppler configuration. Root owns it; `group` allows the mode
/// that lets the ordinary Docker user read it.
fn token(config: &str, group: bool) -> Outcome<String> {
    let path = format!("/etc/doppler/rajohan-{config}.token");
    let unsafe_file = |_| "Unsafe scoped Doppler credential".to_owned();
    let found = fs::symlink_metadata(&path).map_err(unsafe_file)?;
    let mode = found.mode() & 0o7777;
    if !found.is_file()
        || found.uid() != 0
        || !(mode == 0o600 || (group && mode == 0o640))
    {
        return fail("Unsafe scoped Doppler credential");
    }
    let token = fs::read_to_string(&path).map_err(unsafe_file)?;
    let token = token.trim();
    if token.is_empty() || token.contains(char::is_whitespace) {
        return fail("Invalid credential format");
    }
    Ok(token.to_owned())
}

/// The application whose Compose file root starts on this host.
fn application(name: &str) -> Outcome<()> {
    let host = crate::short_hostname().map_err(|_| "Unknown host".to_owned())?;
    if !crate::local::root()
        || !matches!(
            (name, host.as_str()),
            ("dashboard", "main") | ("auth", "edge")
        )
    {
        return fail("Run as root on the host of this application");
    }
    Ok(())
}

/// Replaces this process with `command`, run by Doppler with the application's whole
/// configuration in its environment. Doppler keeps its encrypted copy for a start without
/// a network.
fn with_secrets(name: &str, command: &[String]) -> Outcome<()> {
    application(name)?;
    let config = format!("apps_homelab_{name}");
    let token = token(&config, false)?;
    // Whatever Doppler writes is private.
    crate::local::private_umask();
    let failed = Command::new(DOPPLER)
        .args(["run", "--project", "rajohan", "--config", &config])
        .args(["--config-dir", &format!("/run/homelab-{name}")])
        .arg("--fallback")
        .arg(format!(
            "/var/lib/homelab-app-secrets/{config}/doppler.encrypted.json"
        ))
        .args(["--no-check-version", "--no-liveness-ping"])
        .args(["--attempts", "1", "--timeout", "8s", "--"])
        .args(command)
        .env("DOPPLER_TOKEN", token)
        .exec();
    Err(format!("Doppler could not be started: {}", failed.kind()))
}

/// What Doppler starts for `compose`: prepare what the project needs beside its
/// environment, then become Compose.
fn compose(name: &str, args: &[String]) -> Outcome<()> {
    application(name)?;
    let directory = format!("/etc/homelab-{name}");
    let mut docker = Command::new(DOCKER);
    docker.arg("compose");
    match std::env::var_os(crate::release::CANDIDATE) {
        // A release resolves its own file before it replaces the installed one. Nothing
        // is started from it.
        Some(file) => {
            if !args.iter().any(|word| word == "config") {
                return fail("A candidate Compose file can only be resolved");
            }
            docker.args(["--project-directory", &directory]);
            docker
                .arg("-f")
                .arg(file)
                .env_remove(crate::release::CANDIDATE);
        }
        None => {
            docker.args(["-f", &format!("{directory}/compose.yaml")]);
        }
    }
    docker.args(args);
    if name == "dashboard" {
        // The worker reads these from files; Compose and the containers never see them.
        for variable in identities::deliver()? {
            docker.env_remove(variable);
        }
    }
    Err(format!(
        "Compose could not be started: {}",
        docker.exec().kind()
    ))
}

/// Stops every running container when the host is shutting down, each with its own
/// grace period and all at once. At any other time it stops nothing, so stopping the
/// unit that calls this never takes the applications down.
fn stop_for_shutdown() -> Outcome<()> {
    // A stopping systemd returns a nonzero exit status. Its state is authoritative.
    let state = Command::new(SYSTEMCTL)
        .arg("is-system-running")
        .output()
        .map_err(|_| "Could not check shutdown state")?;
    if state.stdout.trim_ascii() != b"stopping" {
        return Ok(());
    }

    let running = || -> Outcome<Vec<String>> {
        let output = Command::new(DOCKER)
            .args(["ps", "--quiet", "--no-trunc"])
            .output()
            .map_err(|_| "Could not list running containers")?;
        if !output.status.success() {
            return fail("Could not list running containers");
        }
        let ids =
            std::str::from_utf8(&output.stdout).map_err(|_| "Invalid container list")?;
        Ok(ids.split_whitespace().map(str::to_owned).collect())
    };
    let containers = running()?;
    if containers.is_empty() {
        return Ok(());
    }
    // Start all stops before waiting so every container gets its own grace period.
    let stops = containers
        .iter()
        .filter_map(|id| Command::new(DOCKER).args(["stop", id]).spawn().ok())
        .collect::<Vec<_>>();
    for mut stop in stops {
        let _ = stop.wait();
    }
    // A container can disappear before its stop command runs. Check the final
    // state even if a command failed to start or returned a successful status.
    if !running()?.is_empty() {
        return fail("Some containers are still running after the shutdown request");
    }
    Ok(())
}

/// `homelab-host stack NAME ...`:
/// - `dashboard|auth compose ARGS...` runs `docker compose` on the application's file.
/// - `dashboard|auth with-secrets COMMAND...` runs any command with the configuration.
/// - `services validate|up|status [SERVICE...]` and `tools validate|up`.
/// - `services|tools environment shell|json` prints the project's environment, values
///   included, for a shell that keeps it in memory. `services environment compose` adds
///   what Compose reads from the project's `.env`.
/// - `containers stop-for-shutdown` stops every container while the host shuts down.
pub(crate) async fn run(args: &[String]) {
    let rest = |from: usize| args.get(from..).unwrap_or_default();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        [name @ ("dashboard" | "auth"), "with-secrets", _, ..] => {
            with_secrets(name, rest(2))
        }
        [name @ ("dashboard" | "auth"), "compose", ..] => {
            let mut inner = vec![
                crate::local::host_tool(),
                "stack".to_owned(),
                (*name).to_owned(),
            ];
            inner.push("compose-with-environment".to_owned());
            inner.extend_from_slice(rest(2));
            with_secrets(name, &inner)
        }
        [
            name @ ("dashboard" | "auth"),
            "compose-with-environment",
            ..,
        ] => compose(name, rest(2)),
        [
            name @ ("services" | "tools"),
            "environment",
            format @ ("shell" | "json"),
        ] => project::print(name, format).await,
        ["services", "environment", "compose"] => project::resolved().await,
        ["services", operation @ ("validate" | "up" | "status"), ..] => {
            project::services(operation, rest(2)).await
        }
        ["tools", operation @ ("validate" | "up")] => project::tools(operation).await,
        ["containers", "stop-for-shutdown"] => stop_for_shutdown(),
        _ => fail(
            "Use dashboard|auth compose ARGS, dashboard|auth with-secrets COMMAND, services validate|up|status, tools validate|up, services|tools environment shell|json, services environment compose, or containers stop-for-shutdown",
        ),
    };
    if let Err(reason) = result {
        eprintln!("Stack operation failed: {reason}");
        std::process::exit(1);
    }
}

/// Whether the path is a real directory that `owner` owns with exactly `mode`.
fn directory(path: &Path, owner: u32, mode: u32) -> bool {
    fs::symlink_metadata(path).is_ok_and(|found| {
        found.is_dir()
            && found.uid() == owner
            && found.permissions().mode() & 0o7777 == mode
    })
}
