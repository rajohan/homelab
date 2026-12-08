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
/// Where this tool is installed, for the second stage that Doppler starts.
const TOOL: &str = "/usr/local/libexec/homelab-host";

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

/// This tool's own file, or where it is installed when that file was replaced meanwhile.
fn tool() -> String {
    std::env::current_exe()
        .ok()
        .filter(|path| path.is_file())
        .and_then(|path| path.to_str().map(str::to_owned))
        .unwrap_or_else(|| TOOL.to_owned())
}

/// The application whose Compose file root starts on this host.
fn application(name: &str) -> Outcome<()> {
    let host = crate::local::host().map_err(|_| "Unknown host".to_owned())?;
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
    let mut docker = Command::new(DOCKER);
    docker.args([
        "compose",
        "-f",
        &format!("/etc/homelab-{name}/compose.yaml"),
    ]);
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

/// `homelab-host stack NAME ...`:
/// - `dashboard|auth compose ARGS...` runs `docker compose` on the application's file.
/// - `dashboard|auth with-secrets COMMAND...` runs any command with the configuration.
/// - `services validate|up|status [SERVICE...]` and `tools validate|up`.
/// - `services|tools environment shell|json` prints the project's environment, values
///   included, for a shell that keeps it in memory. `services environment compose` adds
///   what Compose reads from the project's `.env`.
pub(crate) async fn run(args: &[String]) {
    let rest = |from: usize| args.get(from..).unwrap_or_default();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        [name @ ("dashboard" | "auth"), "with-secrets", _, ..] => {
            with_secrets(name, rest(2))
        }
        [name @ ("dashboard" | "auth"), "compose", ..] => {
            let mut inner = vec![tool(), "stack".to_owned(), (*name).to_owned()];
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
        _ => fail(
            "Use dashboard|auth compose ARGS, dashboard|auth with-secrets COMMAND, services validate|up|status, tools validate|up, services|tools environment shell|json, or services environment compose",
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
