pub mod backup;
mod browser;
mod evidence;
use crate::files;
pub mod journal;
mod runner;
pub(crate) use files::require_space;

use crate::digest::{bytes_hash, json_hash};
use crate::{Result, command};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Duration,
};

const AUTHORITIES: &str = "/etc/homelab-updates/release-targets.json";
/// Names a Compose file for the Compose command to resolve in place of the installed one.
pub(crate) const CANDIDATE: &str = "HOMELAB_COMPOSE_CANDIDATE";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    target_hash: String,
    release: Value,
    #[serde(default)]
    allow_current: bool,
    #[serde(default)]
    drained: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Authority {
    repository: String,
    target: Value,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Recipe {
    id: String,
    mira: bool,
    directory: PathBuf,
    state_directory: PathBuf,
    compose_file: PathBuf,
    /// The site whose Compose file each release carries for this target.
    compose_source: Option<String>,
    project: String,
    compose_command: Vec<String>,
    backup_command: Vec<String>,
    migrate_command: Vec<String>,
    environment_file: Option<PathBuf>,
    services: Vec<Service>,
    units: Vec<String>,
    browser_config_file: Option<PathBuf>,
    local_code_config_file: Option<PathBuf>,
    #[serde(default)]
    browser_proxy_units: Vec<String>,
}
#[derive(Deserialize)]
struct Service {
    name: String,
    app: String,
}

fn hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
fn image_id(s: &str) -> bool {
    s.strip_prefix("sha256:").is_some_and(|s| hex(s, 64))
}
fn version(s: &str) -> Option<[u64; 3]> {
    let parts = s
        .split('.')
        .map(|p| {
            if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) {
                p.parse().ok()
            } else {
                None
            }
        })
        .collect::<Option<Vec<_>>>()?;
    parts.try_into().ok()
}
fn image_version(repo: &str, role: &str, image: &str) -> Option<[u64; 3]> {
    let package = homelab_versions::release_package(role);
    let (tag, digest) = image
        .strip_prefix(&format!("ghcr.io/{}/{package}:", repo.to_ascii_lowercase()))?
        .split_once('@')?;
    if !image_id(digest) {
        return None;
    }
    version(tag)
}

struct Release<'a> {
    value: &'a Value,
    repo: &'a str,
    version: [u64; 3],
    images: BTreeMap<&'a str, &'a str>,
}
impl<'a> Release<'a> {
    fn new(value: &'a Value, repository: &str) -> Result<Self> {
        let repo = value["repository"]
            .as_str()
            .filter(|s| *s == repository)
            .ok_or("release_invalid")?;
        let version = value["version"]
            .as_str()
            .and_then(version)
            .ok_or("release_invalid")?;
        if !value["revision"].as_str().is_some_and(|s| hex(s, 40))
            || ["authSchema", "dashboardSchema"].iter().any(|k| {
                value
                    .get(k)
                    .is_some_and(|v| !v.as_str().is_some_and(|s| hex(s, 64)))
            })
        {
            return Err("release_invalid".into());
        }
        let mut images = BTreeMap::new();
        for im in value["images"].as_array().ok_or("release_invalid")? {
            let role = im["app"].as_str().ok_or("release_invalid")?;
            let role = if role == homelab_versions::LEGACY_CODE_CHECK_ROLE {
                "code-check"
            } else {
                role
            };
            let reference = im["reference"].as_str().ok_or("release_invalid")?;
            if !matches!(
                role,
                "dashboard"
                    | "auth"
                    | "mira"
                    | "mira-browser"
                    | "mira-browser-proxy"
                    | "code-check"
            ) || image_version(repo, role, reference) != Some(version)
                || images.insert(role, reference).is_some()
            {
                return Err("release_invalid".into());
            }
        }
        if !images.contains_key("dashboard") {
            return Err("release_incomplete".into());
        }
        Ok(Self {
            value,
            repo,
            version,
            images,
        })
    }
}
impl Recipe {
    async fn execute(&self, argv: &[String], seconds: u64) -> Result<()> {
        let (path, args) = argv.split_first().ok_or("command_invalid")?;
        let (status, _) = command::capture_in(
            path,
            args,
            false,
            Duration::from_secs(seconds),
            Some(&self.directory),
        )
        .await?;
        if !status.success() {
            return Err("command_failed".into());
        }
        Ok(())
    }
    async fn command(&self, path: &str, args: &[&str]) -> Result<String> {
        let (status, text) = command::capture_in(
            path,
            args,
            false,
            Duration::from_secs(25),
            Some(&self.directory),
        )
        .await?;
        if !status.success() {
            return Err("command_failed".into());
        }
        Ok(text)
    }
    async fn config(&self) -> Result<Value> {
        self.resolved(None).await
    }
    /// The resolved configuration of the installed Compose file, or of `candidate` in
    /// its place: the Compose command reads the file named in `CANDIDATE`.
    async fn resolved(&self, candidate: Option<&Path>) -> Result<Value> {
        let (path, pre) = self
            .compose_command
            .split_first()
            .ok_or("configuration_changed")?;
        let args: Vec<&str> = pre
            .iter()
            .map(String::as_str)
            .chain([
                "--project-name",
                &self.project,
                "config",
                "--format",
                "json",
            ])
            .collect();
        let mut command = command::prepared(path, args, false, Some(&self.directory))?;
        if let Some(file) = candidate {
            command.env(CANDIDATE, file);
        }
        let (status, text, _) =
            command::capture_command(command, None, Duration::from_secs(25)).await?;
        if !status.success() {
            return Err("command_failed".into());
        }
        let value: Value = serde_json::from_str(&text)?;
        if value["name"] != self.project {
            return Err("project_changed".into());
        }
        Ok(value)
    }
}

fn authority(hash: &str) -> Result<Authority> {
    let file = Path::new(AUTHORITIES);
    files::trusted_ancestors(file)?;
    let entries: Vec<Authority> = serde_json::from_slice(&files::read(file, 128_000)?)?;
    let mut matches = entries
        .into_iter()
        .filter(|a| json_hash(&a.target).ok().as_deref() == Some(hash));
    let entry = matches.next().ok_or("unregistered_release_target")?;
    if matches.next().is_some() {
        return Err("ambiguous_release_target".into());
    }
    Ok(entry)
}
pub async fn inspect(req: Request) -> Result<Value> {
    let entry = authority(&req.target_hash)?;
    let release = Release::new(&req.release, &entry.repository)?;
    let recipe: Recipe = serde_json::from_value(entry.target)?;
    files::directory(&recipe.directory, false)?;
    files::directory(&recipe.state_directory, true)?;
    let source = files::read(&recipe.compose_file, 2_000_000)?;
    let config = recipe.config().await?;
    let mut containers = Map::new();
    let mut units = Map::new();
    let mut current = true;
    for s in &recipe.services {
        let candidate = release
            .images
            .get(s.app.as_str())
            .ok_or("release_incomplete")?;
        let c = recipe.container(&s.name).await?;
        let image = c["image"].as_str().ok_or("container_changed")?;
        if config["services"][&s.name]["image"] != image {
            return Err("configuration_changed".into());
        }
        let before =
            image_version(release.repo, &s.app, image).ok_or("release_not_newer")?;
        let exact = image == *candidate;
        if !req.allow_current && !exact && before >= release.version {
            return Err("release_not_newer".into());
        }
        if exact && c["imageId"] != recipe.image_identity(candidate, &release).await? {
            return Err("image_verification".into());
        }
        current &= exact && c["running"] == true && c["health"] == "healthy";
        containers.insert(s.name.clone(), c);
    }
    for name in &recipe.units {
        let u = recipe.unit(name).await?;
        current &= u["active"] == "active";
        units.insert(name.clone(), u);
    }
    if !req.allow_current && current && recipe.services.iter().any(|s| s.app != "auth") {
        return Err("release_not_newer".into());
    }
    let mut result = json!({"targetHash":req.target_hash,"composeHash":bytes_hash(&source),"configHash":json_hash(&config)?,"browserHash":null,"containers":containers,"units":units});
    if let Some(file) = &recipe.browser_config_file {
        if !release.images.contains_key("mira-browser")
            || !release.images.contains_key("mira-browser-proxy")
        {
            return Err("release_incomplete".into());
        }
        let bytes = files::read(file, 2_000_000)?;
        let browser: Value = serde_json::from_slice(&bytes)?;
        result["browserHash"] = bytes_hash(&bytes).into();
        let code = if let Some(file) = &recipe.local_code_config_file {
            if !release.images.contains_key("code-check") {
                return Err("release_incomplete".into());
            }
            let bytes = files::read(file, 2_000_000)?;
            result["codeHash"] = bytes_hash(&bytes).into();
            Some(serde_json::from_slice::<Value>(&bytes)?)
        } else {
            None
        };
        let bindings =
            browser::bindings(&recipe, &browser, code.as_ref(), &result["containers"])?;
        if req.drained {
            browser::inspect_slots(&recipe, &bindings, &result["containers"], true)
                .await?;
        }
    }
    Ok(result)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Stop {
    target_hash: String,
    expected: Value,
    deadline: i64,
}
pub async fn stop_executor(req: Stop) -> Result<Value> {
    let now = chrono::Utc::now().timestamp();
    if !(now + 1..=now + 31).contains(&req.deadline)
        || req.expected["targetHash"] != req.target_hash
    {
        return Err("confirmation_changed".into());
    }
    let target: Recipe = serde_json::from_value(authority(&req.target_hash)?.target)?;
    let mut executors = target.services.iter().filter(|s| s.app == "mira");
    let first = executors.next().ok_or("operation_invalid")?;
    let executor = if executors.next().is_some() {
        target
            .services
            .iter()
            .find(|s| s.app == "mira" && s.name == "mira")
            .ok_or("operation_invalid")?
    } else {
        first
    };
    if !target.mira {
        return Err("operation_invalid".into());
    }
    files::directory(&target.directory, false)?;
    let lock = std::fs::File::open(&target.directory)?;
    lock.try_lock().map_err(|_| "operation_busy")?;
    if req.expected["composeHash"]
        != bytes_hash(&files::read(&target.compose_file, 2_000_000)?)
        || req.expected["configHash"] != json_hash(&target.config().await?)?
    {
        return Err("confirmation_changed".into());
    }
    let expected = &req.expected["containers"][&executor.name];
    let current = target.container(&executor.name).await?;
    if expected["running"] != true
        || ["id", "image", "imageId", "running"]
            .iter()
            .any(|k| current[k] != expected[k])
    {
        return Err("confirmation_changed".into());
    }
    let id = expected["id"]
        .as_str()
        .filter(|s| hex(s, 64))
        .ok_or("operation_invalid")?;
    if chrono::Utc::now().timestamp() >= req.deadline {
        return Err("request_expired".into());
    }
    let (status, _) = command::capture_in(
        "/usr/bin/docker",
        ["stop", "--timeout", "10", id],
        false,
        Duration::from_secs(18),
        Some(&target.directory),
    )
    .await?;
    if !status.success() {
        return Err("command_failed".into());
    }
    let after = target.container(&executor.name).await?;
    if after["id"] != id || after["running"] != false {
        return Err("stop_verification".into());
    }
    Ok(json!({"id":id,"stopped":true}))
}
