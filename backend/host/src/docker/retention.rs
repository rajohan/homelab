//! Release-aware cleanup of superseded digest-only images in managed projects.
mod pins;
use super::{digest, engine::docker, image::repository};
use crate::Result;
use chrono::{DateTime, Datelike, Duration, Utc};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{File, OpenOptions, TryLockError},
    path::Path,
};

type Names = BTreeSet<String>;
const IMAGES: &str = "{{json .Id}},{{json .RepoTags}},{{json .RepoDigests}},{{json .Created}},{{json .Metadata.LastTagTime}}";
const CONTAINERS: &str = "{{json .Image}},{{json .Config.Image}},{{json .State.Running}}";

#[derive(Deserialize)]
struct Image {
    id: String,
    tags: Option<Vec<String>>,
    digests: Option<Vec<String>>,
    #[serde(deserialize_with = "timestamp")]
    created: Option<DateTime<Utc>>,
    #[serde(deserialize_with = "timestamp")]
    tagged: Option<DateTime<Utc>>,
}

fn timestamp<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> std::result::Result<Option<DateTime<Utc>>, D::Error> {
    Option::<String>::deserialize(input)?
        .filter(|value| !value.is_empty())
        .map(|value| value.parse())
        .transpose()
        .map_err(serde::de::Error::custom)
}
type Container = (String, String, bool);

impl Image {
    fn reference(&self) -> Option<&str> {
        let [reference] = self.digests.as_deref()? else {
            return None;
        };
        reference
            .split_once('@')
            .filter(|(_, pin)| digest(pin))
            .map(|_| reference.as_str())
    }
    fn digest_only(&self, reference: &str, cutoff: DateTime<Utc>) -> bool {
        self.reference() == Some(reference)
            && self.tags.iter().flatten().all(|t| t == reference)
            && self.tagged.is_some_and(|t| t.year() > 1 && t < cutoff)
    }
}

async fn inspect<T: serde::de::DeserializeOwned>(
    kind: &str,
    ids: Names,
    fields: &str,
) -> Result<Vec<T>> {
    let ids: Vec<_> = ids.into_iter().collect();
    let mut result = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(64) {
        if !chunk.iter().all(|id| {
            if kind == "image" {
                digest(id)
            } else {
                super::id(id)
            }
        }) {
            return Err("invalid_engine_id".into());
        }
        let mut args = vec![kind, "inspect", "--format", fields];
        args.extend(chunk.iter().map(String::as_str));
        let out = docker(&args, 120).await?;
        if out.lines().count() != chunk.len() {
            return Err("incomplete_docker_inspection".into());
        }
        for row in out.lines() {
            result.push(serde_json::from_str(&format!("[{row}]"))?);
        }
    }
    Ok(result)
}
async fn ids(args: &[&str]) -> Result<Names> {
    Ok(docker(args, 120)
        .await?
        .lines()
        .map(str::to_owned)
        .collect())
}
fn select(
    images: &[Image],
    containers: Vec<Container>,
    mut managed: Names,
    code: Option<&str>,
    mut protected: Names,
    cutoff: DateTime<Utc>,
) -> Vec<(String, String)> {
    let mut running: BTreeMap<String, Names> = BTreeMap::new();
    // Code guests exit between jobs. The host starts the next one by image
    // ID. Only recognize the release package beside a pinned dashboard.
    if let Some(id) = code
        && let Some(reference) = images
            .iter()
            .find(|i| i.id == id)
            .and_then(Image::reference)
        && let Some(prefix) = repository(reference).strip_suffix("/code-check")
        && prefix.starts_with("ghcr.io/")
        && managed.contains(&format!("{prefix}/dashboard"))
    {
        let repo = repository(reference);
        managed.insert(repo.clone());
        running.entry(repo).or_default().insert(id.to_owned());
    }
    for (id, name, active) in containers {
        pins::collect(&name, &mut protected);
        protected.insert(id.clone());
        if active {
            running.entry(repository(&name)).or_default().insert(id);
        }
    }
    let built: BTreeMap<_, _> = images
        .iter()
        .filter_map(|i| Some((&i.id, i.created?)))
        .collect();
    let mut groups: BTreeMap<String, Vec<_>> = BTreeMap::new();
    for i in images {
        if let (Some(created), Some(reference)) = (i.created, i.reference()) {
            let repo = repository(reference);
            if managed.contains(&repo) {
                groups
                    .entry(repo)
                    .or_default()
                    .push((created, i, reference));
            }
        }
    }
    let mut result = Vec::new();
    for (repo, items) in groups {
        let Some(active) = running.get(&repo) else {
            continue;
        };
        // A disappearing image or a newly recreated container invalidates this group's baseline.
        if active.iter().any(|id| !built.contains_key(id)) {
            continue;
        }
        let Some(first) = active.iter().map(|id| built[id]).min() else {
            continue;
        };
        let Some(previous) = items
            .iter()
            .map(|(created, _, _)| *created)
            .filter(|t| *t < first)
            .max()
        else {
            continue;
        };
        for (created, i, reference) in items {
            let Some((_, pin)) = reference.split_once('@') else {
                continue;
            };
            if created < previous
                && created < cutoff
                && i.digest_only(reference, cutoff)
                && !protected.contains(&i.id)
                && !protected.contains(pin)
            {
                result.push((i.id.clone(), reference.into()));
            }
        }
    }
    result.sort();
    result
}

fn lock_project(path: &Path) -> Result<Option<File>> {
    if path.canonicalize()? != path {
        return Err("unexpected_compose_path".into());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW);
    }
    let dir = options.open(path)?;
    if !dir.metadata()?.is_dir() {
        return Err("invalid_compose_directory".into());
    }
    match dir.try_lock() {
        Ok(()) => Ok(Some(dir)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}
pub(crate) async fn run(host: &str, apply: bool) -> Result<()> {
    let projects: &[&str] = match host {
        "main" => &[
            "/etc/homelab-dashboard",
            "/srv/workspaces/homelab-services",
            "/srv/workspaces/homelab-tools",
        ],
        "edge" => &["/etc/homelab-auth"],
        _ => return Err("unknown_cleanup_host".into()),
    };
    let mut locks = Vec::new();
    for p in projects {
        let Some(lock) = lock_project(Path::new(p))? else {
            tracing::info!(
                "Image cleanup skipped while a deployment or update holds a project lock"
            );
            return Ok(());
        };
        locks.push(lock);
    }
    let (mut protected, code) = pins::runtime(host)?;
    let mut managed = Names::new();
    for p in projects {
        pins::compose(Path::new(p), &mut protected, &mut managed)?;
    }
    pins::deployments(&mut protected)?;
    let containers = inspect(
        "container",
        ids(&["ps", "-aq", "--no-trunc"]).await?,
        CONTAINERS,
    )
    .await?;
    let images = inspect(
        "image",
        ids(&["image", "ls", "-aq", "--no-trunc"]).await?,
        IMAGES,
    )
    .await?;
    let selected = select(
        &images,
        containers,
        managed,
        code.as_deref(),
        protected,
        Utc::now() - Duration::days(7),
    );
    println!("{} superseded images eligible", selected.len());
    for (id, reference) in selected {
        println!("{reference}");
        if !apply {
            continue;
        }
        let (current_pins, current_code) = pins::runtime(host)?;
        if current_code != code {
            return Err("cleanup_config_changed".into());
        }
        let (_, pin) = reference
            .split_once('@')
            .ok_or("invalid_digest_reference")?;
        if current_pins.contains(&id) || current_pins.contains(pin) {
            continue;
        }
        let current =
            inspect::<Image>("image", Names::from([id.clone()]), IMAGES).await?;
        if current[0].id == id
            && current[0].digest_only(&reference, Utc::now() - Duration::days(7))
        {
            docker(&["image", "rm", "--no-prune", &id], 120).await?;
        }
    }
    Ok(())
}
