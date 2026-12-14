//! The two Compose workspaces on Main that the ordinary Docker user starts. Each lists the
//! Doppler keys it needs in `doppler-keys.txt`; only those reach Compose.
use super::{DOCKER, DOPPLER, Outcome, directory, fail, token, tool};
use crate::{command, local, python_json::quoted};
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
    time::Duration,
};

const SERVICES: &str = "/srv/workspaces/homelab-services";
const TOOLS: &str = "/srv/workspaces/homelab-tools";
const PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";
/// Prefixes that would let a Doppler key steer Compose, Docker or the loader itself.
const FORBIDDEN: [&str; 6] =
    ["COMPOSE_", "DOCKER_", "LD_", "PYTHON", "LOCAL_", "DOPPLER_"];
const TOOLS_KEYS: [&str; 3] = [
    "HOMELAB_TOOLS_DB_SHLINK_PASSWORD",
    "HOMELAB_TOOLS_SHLINK_API_KEY",
    "HOMELAB_TOOLS_VALKEY_PASSWORD",
];

type Environment = BTreeMap<String, String>;

fn key(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_uppercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

fn control(value: &str) -> bool {
    value.contains(['\r', '\n', '\0'])
}

/// A project file that is itself, not a link to something else.
fn own_text(path: &Path) -> Outcome<String> {
    let refused = || format!("Unreadable project file: {}", path.display());
    let found = fs::symlink_metadata(path).map_err(|_| refused())?;
    if !found.is_file() || found.len() > 262_144 {
        return Err(refused());
    }
    fs::read_to_string(path).map_err(|_| refused())
}

/// The words of one shell assignment value, as a POSIX shell splits them: quotes group,
/// a backslash escapes outside quotes and before `"` or `\` inside double quotes.
fn words(raw: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => words.extend(word.take()),
            '\'' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '"' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => match chars.next()? {
                            c @ ('"' | '\\') => word.push(c),
                            c => {
                                word.push('\\');
                                word.push(c);
                            }
                        },
                        c => word.push(c),
                    }
                }
            }
            '\\' => word.get_or_insert_default().push(chars.next()?),
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    Some(words)
}

/// A value as one shell word.
fn shell_quoted(value: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"@%+=:,./-_".contains(&b);
    if !value.is_empty() && value.bytes().all(plain) {
        value.to_owned()
    } else {
        format!("'{}'", value.replace('\'', "'\"'\"'"))
    }
}

/// Every byte outside the unreserved set as `%XX`, for a password inside a URI.
fn uri_encoded(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || b"_.-~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The literal, non-secret assignments of `settings.env`. The file is read, never run.
fn settings(path: &Path) -> Outcome<Environment> {
    let mut result = Environment::new();
    for line in own_text(path)?.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let invalid = || "Invalid nonsecret environment setting".to_owned();
        let (name, raw) = line.split_once('=').ok_or_else(invalid)?;
        let mut values = words(raw).ok_or_else(invalid)?;
        if !key(name)
            || !name.starts_with("HOMELAB_SERVICES_")
            || result.contains_key(name)
            || values.len() != 1
        {
            return Err(invalid());
        }
        let value = values.remove(0);
        if ["PASSWORD", "SECRET", "TOKEN"]
            .iter()
            .any(|word| name.contains(word))
            || control(&value)
        {
            return fail("Secrets do not belong in environment settings files");
        }
        result.insert(name.to_owned(), value);
    }
    Ok(result)
}

/// The keys the project asks Doppler for, one per line.
fn listed(root: &str) -> Outcome<Vec<String>> {
    let names: Vec<String> = own_text(&Path::new(root).join("doppler-keys.txt"))?
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect();
    let mut unique = names.clone();
    unique.sort();
    unique.dedup();
    if unique.len() != names.len() {
        return fail("Duplicate Doppler input");
    }
    if names.iter().any(|name| !key(name)) {
        return fail("Unsafe requested input name");
    }
    Ok(names)
}

/// The named values of one application configuration, in memory only. Doppler keeps its
/// own encrypted copy in a directory that belongs to this user.
async fn fetch(config: &str, names: &[String]) -> Outcome<Environment> {
    let token = token(config, true)?;
    // geteuid has no preconditions.
    let user = unsafe { libc::geteuid() };
    let cache_dir = Path::new("/var/lib/homelab-app-secrets").join(config);
    if !directory(&cache_dir, user, 0o700) {
        return fail("Unsafe application cache directory");
    }
    let cache = cache_dir.join("doppler.encrypted.json");
    if let Ok(found) = fs::symlink_metadata(&cache)
        && (!found.is_file()
            || found.uid() != user
            || !matches!(found.permissions().mode() & 0o7777, 0o400 | 0o600))
    {
        return fail("Unsafe encrypted fallback");
    }
    let unavailable =
        || "App credentials unavailable; private details withheld".to_owned();
    let mut keys = names.to_vec();
    keys.extend(["DOPPLER_PROJECT".to_owned(), "DOPPLER_CONFIG".to_owned()]);
    let selected = keys.join(",");
    let home = tempfile::Builder::new()
        .prefix(&format!("{config}-doppler-"))
        .tempdir()
        .map_err(|_| unavailable())?;
    let home_path = home.path().to_str().ok_or_else(unavailable)?;
    let tool = tool();
    let mut args = vec![
        "run",
        "--project",
        "rajohan",
        "--config",
        config,
        "--only-secrets",
        &selected,
        "--fallback",
        cache.to_str().ok_or_else(unavailable)?,
        "--config-dir",
        home_path,
        "--no-check-version",
        "--no-liveness-ping",
        "--attempts",
        "1",
        "--timeout",
        "8s",
        "--no-cache",
        "--",
        &tool,
        "secrets",
        "environment",
    ];
    args.extend(keys.iter().map(String::as_str));
    // Standard error is discarded: Doppler may describe its request there.
    let mut doppler =
        command::prepared(DOPPLER, args, false, None).map_err(|_| unavailable())?;
    doppler
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", home_path)
        .env("DOPPLER_TOKEN", token);
    let mask = local::private_umask();
    let child = command::capture_command(doppler, None, Duration::from_secs(25)).await;
    local::restore_umask(mask);
    drop(home);
    let (status, output, _) = child.map_err(|_| unavailable())?;
    if !status.success() {
        return Err(unavailable());
    }
    let values: Environment = serde_json::from_str(&output).map_err(|_| unavailable())?;
    if values.get("DOPPLER_PROJECT").map(String::as_str) != Some("rajohan")
        || values.get("DOPPLER_CONFIG").map(String::as_str) != Some(config)
    {
        return fail("Doppler app identity mismatch");
    }
    Ok(values)
}

async fn services_environment() -> Outcome<Environment> {
    let root = Path::new(SERVICES);
    let settings = settings(&root.join("settings.env"))?;
    let names = listed(SERVICES)?;
    if !names.iter().all(|name| {
        name.starts_with("HOMELAB_SERVICES_")
            || matches!(
                name.as_str(),
                "HOMELAB_WEB_USERNAME" | "HOMELAB_WEB_PASSWORD"
            )
    }) {
        return fail("Unexpected scoped Doppler input name");
    }
    let values = fetch("apps_homelab_services", &names).await?;
    let mut result = Environment::new();
    for name in &names {
        if FORBIDDEN.iter().any(|prefix| name.starts_with(prefix)) {
            return fail("Unsafe requested input name");
        }
        let value = values
            .get(name)
            .filter(|value| !control(value) && !value.contains("${"))
            .ok_or_else(|| format!("Missing or unresolved Doppler input: {name}"))?;
        if (name.contains("_PASSWORD") || name.ends_with("_SECRET_KEY"))
            && value.is_empty()
        {
            return Err(format!("Empty required credential: {name}"));
        }
        result.insert(name.clone(), value.clone());
        if (name.starts_with("HOMELAB_SERVICES_DB_")
            || name.starts_with("HOMELAB_SERVICES_VALKEY_"))
            && name.ends_with("_PASSWORD")
        {
            result.insert(format!("{name}_URIENCODED"), uri_encoded(value));
        }
    }
    if settings.keys().any(|name| result.contains_key(name)) {
        return fail("Nonsecret settings overlap Doppler credentials");
    }
    let project = settings
        .get("HOMELAB_SERVICES_PROJECT_NAME")
        .ok_or("Invalid nonsecret environment setting")?
        .clone();
    result.extend(settings);
    result.extend([
        ("COMPOSE_PROJECT_NAME".to_owned(), project),
        (
            "COMPOSE_FILE".to_owned(),
            format!("{SERVICES}/compose.yaml"),
        ),
        ("COMPOSE_PROFILES".to_owned(), String::new()),
        ("COMPOSE_ENV_FILES".to_owned(), format!("{SERVICES}/.env")),
    ]);
    Ok(result)
}

async fn tools_environment() -> Outcome<Environment> {
    let mut names = listed(TOOLS)?;
    names.sort();
    if names != TOOLS_KEYS {
        return fail("Tools input inventory differs");
    }
    let values = fetch("apps_homelab_tools", &names).await?;
    let mut result = Environment::new();
    for name in TOOLS_KEYS {
        let value = values
            .get(name)
            .filter(|value| {
                (32..=256).contains(&value.len())
                    && value.bytes().all(|b| b.is_ascii_graphic())
            })
            .ok_or_else(|| format!("Invalid or missing required input: {name}"))?;
        // The official web client's entrypoint writes this value into JSON with a shell echo.
        if name.ends_with("API_KEY") && value.contains(['\\', '"']) {
            return fail(
                "The official web client requires an API key without quotes or backslashes",
            );
        }
        if result.values().any(|other| other == value) {
            return fail("Machine credentials must be distinct");
        }
        result.insert(name.to_owned(), value.clone());
    }
    let valkey = uri_encoded(&result["HOMELAB_TOOLS_VALKEY_PASSWORD"]);
    result.extend([
        (
            "HOMELAB_TOOLS_VALKEY_PASSWORD_URIENCODED".to_owned(),
            valkey,
        ),
        (
            "COMPOSE_PROJECT_NAME".to_owned(),
            "homelab-tools".to_owned(),
        ),
        ("COMPOSE_FILE".to_owned(), format!("{TOOLS}/compose.yaml")),
        ("COMPOSE_PROFILES".to_owned(), String::new()),
        ("COMPOSE_DISABLE_ENV_FILE".to_owned(), "1".to_owned()),
    ]);
    Ok(result)
}

fn ordinary_user() -> Outcome<()> {
    if local::root() || crate::short_hostname().ok().as_deref() != Some("main") {
        return fail("Run as the ordinary Docker user on Main, not root");
    }
    Ok(())
}

/// `environment shell|json`: the project's environment on standard output. It holds the
/// credentials, so the caller keeps it in memory.
pub(super) async fn print(name: &str, format: &str) -> Outcome<()> {
    ordinary_user()?;
    let values = if name == "services" {
        services_environment().await?
    } else {
        tools_environment().await?
    };
    // The formats of the projects' Python helpers. Tools kept its controls last.
    let mut ordered: Vec<(&String, &String)> = values.iter().collect();
    if name == "tools" {
        let last = [
            "COMPOSE_PROJECT_NAME",
            "COMPOSE_FILE",
            "COMPOSE_PROFILES",
            "COMPOSE_DISABLE_ENV_FILE",
        ];
        ordered.sort_by_key(|(name, _)| last.iter().position(|control| control == name));
    }
    if format == "json" {
        let fields = ordered
            .iter()
            .map(|(name, value)| format!("{}: {}", quoted(name), quoted(value)))
            .collect::<Vec<_>>();
        let end = if name == "tools" { "\n" } else { "" };
        print!("{{{}}}{end}", fields.join(", "));
        return Ok(());
    }
    let controls = [
        "COMPOSE_PROJECT_NAME",
        "COMPOSE_FILE",
        "COMPOSE_PROFILES",
        "COMPOSE_ENV_FILES",
        "COMPOSE_DISABLE_ENV_FILE",
    ];
    let mut text = String::new();
    for (name, value) in ordered {
        if !key(name)
            || (FORBIDDEN.iter().any(|prefix| name.starts_with(prefix))
                && !controls.contains(&name.as_str()))
            || control(value)
        {
            return fail("Unsafe environment output");
        }
        text.push_str(&format!("export {name}={}\n", shell_quoted(value)));
    }
    print!("{text}");
    Ok(())
}

/// Runs Docker in the project directory and returns its standard output if it succeeded.
async fn docker(
    root: &str,
    args: &[&str],
    environment: &Environment,
    seconds: u64,
) -> Option<String> {
    let mut docker = command::prepared(DOCKER, args, false, None).ok()?;
    docker.env_clear().envs(environment).current_dir(root);
    let (status, output, _) =
        command::capture_command(docker, None, Duration::from_secs(seconds))
            .await
            .ok()?;
    status.success().then_some(output)
}

/// `services environment compose`: the environment as Compose resolves it with the
/// project's `.env`, as JSON. The updater runs Compose without that file.
pub(super) async fn resolved() -> Outcome<()> {
    ordinary_user()?;
    let mut environment = services_environment().await?;
    environment.insert("PATH".to_owned(), "/usr/bin:/bin".to_owned());
    let file = format!("{SERVICES}/.env");
    let args = ["compose", "--env-file", &file, "config", "--environment"];
    let listed = docker(SERVICES, &args, &environment, 25)
        .await
        .ok_or("Compose environment unavailable")?;
    let values: Environment = listed
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    print!(
        "{}",
        serde_json::to_string(&values).map_err(|e| e.to_string())?
    );
    Ok(())
}

/// `services validate|up|status [SERVICE...]`. Startup never pulls an image and never
/// removes a container.
pub(super) async fn services(operation: &str, names: &[String]) -> Outcome<()> {
    ordinary_user()?;
    let service = |name: &String| {
        name.starts_with(|c: char| c.is_ascii_lowercase())
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    if !names.iter().all(service) {
        return fail("Invalid service name");
    }
    let base: Environment = [
        ("PATH", PATH.to_owned()),
        ("HOME", std::env::var("HOME").unwrap_or_default()),
        ("LC_ALL", "C".to_owned()),
        ("DOCKER_HOST", "unix:///var/run/docker.sock".to_owned()),
    ]
    .map(|(name, value)| (name.to_owned(), value))
    .into();
    let mut environment = base.clone();
    environment.extend(services_environment().await?);
    if operation == "status" {
        let project = format!(
            "label=com.docker.compose.project={}",
            environment["COMPOSE_PROJECT_NAME"]
        );
        let args = [
            "ps",
            "--all",
            "--filter",
            &project,
            "--format",
            "{{.Names}}: {{.Status}}",
        ];
        let status = docker(SERVICES, &args, &base, 20)
            .await
            .ok_or("Docker status failed")?;
        print!("{status}");
        return Ok(());
    }
    // The unit provides the directory. One start at a time.
    let lock = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open("/run/homelab-services/compose.lock")
        .map_err(|_| "Compose lock unavailable")?;
    if lock.try_lock().is_err() {
        return fail("Another Compose operation is running");
    }
    let compose = ["compose", "--project-directory", SERVICES];
    let checked = [&compose[..], &["config", "--quiet"]].concat();
    if docker(SERVICES, &checked, &environment, 45).await.is_none() {
        return fail("Compose validation failed; private diagnostics withheld");
    }
    if operation == "validate" {
        println!("Fresh Doppler inputs loaded; Compose validates. No runtime changes.");
        return Ok(());
    }
    let mut up = compose.to_vec();
    up.extend([
        "up",
        "--detach",
        "--wait",
        "--wait-timeout",
        "300",
        "--pull",
        "never",
    ]);
    up.extend(names.iter().map(String::as_str));
    if docker(SERVICES, &up, &environment, 420).await.is_none() {
        return fail("Compose startup failed; inspect private diagnostics locally");
    }
    println!("Compose started with fresh inputs; no image pulls or orphan removal.");
    Ok(())
}

/// `tools validate|up`.
pub(super) async fn tools(operation: &str) -> Outcome<()> {
    ordinary_user()?;
    let mut environment: Environment = std::env::vars().collect();
    environment.extend(tools_environment().await?);
    let compose = ["compose", "--project-directory", TOOLS];
    let checked = [&compose[..], &["config", "--quiet"]].concat();
    if docker(TOOLS, &checked, &environment, 30).await.is_none() {
        return fail("Compose validation failed");
    }
    if operation == "up" {
        let mut up = compose.to_vec();
        up.extend([
            "up",
            "-d",
            "--wait",
            "--wait-timeout",
            "180",
            "--pull",
            "never",
        ]);
        if docker(TOOLS, &up, &environment, 240).await.is_none() {
            return fail("Startup failed; inspect bounded local Docker health results");
        }
    }
    println!("Tools Compose operation completed successfully");
    Ok(())
}
