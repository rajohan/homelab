pub(crate) mod access;
mod engine;
mod image;
pub(crate) mod retention;
mod source;
mod topology;
use crate::{Result, software, stack_pin::Reservation};
use engine::{Compose, docker};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs::File, path::PathBuf};

#[derive(Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Manual,
    Automatic,
    Digest,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Item {
    id: String,
    image: String,
    installed: String,
    available: String,
    available_image: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    recipe: String,
    item: Item,
    mode: Mode,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Environment {
    command: Vec<String>,
    variables: Vec<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Recipe {
    name: String,
    project: String,
    service: String,
    directory: PathBuf,
    file: PathBuf,
    image_file: PathBuf,
    tracking_tag: Option<String>,
    #[serde(default)]
    namespace_dependents: Vec<String>,
    #[serde(default)]
    health_checks: Vec<Vec<String>>,
    environment: Option<Environment>,
}
impl Recipe {
    async fn health(&self) -> Result<()> {
        for check in &self.health_checks {
            let (program, args) = check.split_first().ok_or("invalid_software_probe")?;
            engine::shell(
                program,
                &args.iter().map(String::as_str).collect::<Vec<_>>(),
                30,
            )
            .await?;
        }
        Ok(())
    }
    fn lock(&self) -> Result<File> {
        for p in [&self.directory, &self.file, &self.image_file] {
            if !p.is_absolute()
                || p.canonicalize()?.as_path() != p
                || !p.starts_with(&self.directory)
            {
                return Err("compose_path_changed".into());
            }
        }
        let dir = File::open(&self.directory)?;
        if !dir.metadata()?.is_dir() || !self.file.is_file() {
            return Err("compose_path_changed".into());
        }
        dir.try_lock()?;
        Ok(dir)
    }
}
fn id(s: &str) -> bool {
    software::hex(s, 64)
}
fn digest(s: &str) -> bool {
    s.strip_prefix("sha256:").is_some_and(id)
}

pub(crate) async fn install(req: Request) -> Result<Value> {
    let r: Recipe = software::recipe(&req.recipe, "docker")?;
    let item = req.item;
    if !item.id.strip_prefix("docker:").is_some_and(id)
        || !digest(&item.installed)
        || !digest(&item.available)
        || item.installed == item.available
    {
        return Err("invalid_container_update".into());
    }
    image::validate(&item.image, &item.available_image)?;
    let _lock = r.lock()?;
    let original = source::Source::open(&r.image_file)?;
    let c = Compose::load(&r).await?;
    let config = c.config().await?;
    let plan = topology::Plan::prepare(&c, &config).await?;
    let before = plan.member(&r.service)?;
    if before.name != format!("/{}", r.name)
        || before.image != item.image
        || before.installed != item.installed
    {
        return Err("container_changed".into());
    }
    if before.running() {
        r.health().await?;
    }
    let candidate = item.available_image.as_str();
    let replacement = crate::compose_file::replace_images(
        &original.bytes,
        BTreeMap::from([(item.image.as_str(), (candidate, 1, 0))]),
    )?;
    docker(&["pull", candidate], 600).await?;
    if docker(&["image", "inspect", "--format", "{{.Id}}", candidate], 30).await?
        != item.available
    {
        return Err("platform_image_mismatch".into());
    }
    image::confirm(req.mode, r.tracking_tag.as_deref(), &item).await?;
    if c.config().await? != config {
        return Err("compose_configuration_changed".into());
    }
    plan.verify().await?;
    let publication = Reservation::prepare(
        &r.directory,
        &r.project,
        &r.service,
        &r.image_file,
        &item.image,
        candidate,
    )?;
    let written = original.replace(&r.image_file, &replacement)?;
    let mut expected = config;
    expected["services"][&r.service]["image"] = candidate.into();
    if !c.config().await.is_ok_and(|config| config == expected) {
        written.replace(&r.image_file, &original.bytes)?;
        if let Some(p) = publication {
            p.finish(false)?;
        }
        return Err("compose_configuration_changed".into());
    }
    plan.stop_dependents(&c).await?;
    c.up(&r.service, before.running(), false).await?;
    let (installed, peers, health) = plan.restore(&c, candidate, &item.available).await?;
    if installed.running() {
        r.health().await?;
    }
    if let Some(p) = publication {
        p.finish(true)?;
    }
    Ok(
        json!({"installed":installed.installed,"rebootRequired":std::path::Path::new("/var/run/reboot-required").try_exists().ok(),"previousId":before.id,"containerId":installed.id,"health":if !installed.running(){"preserved-stopped"}else if health||!r.health_checks.is_empty(){"passed"}else{"not-checked"},"recreatedContainers":peers}),
    )
}
