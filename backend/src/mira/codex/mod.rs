mod activity;
mod generated;
mod history;
pub(in crate::mira) mod images;
mod maintenance;
mod native_skills;
use native_skills::{Installed, Selections};
mod progress;
mod qualification;
pub(crate) use qualification::qualify;
struct ClaimInput {
    items: Vec<Value>,
    _files: Option<tempfile::TempDir>,
}
impl ClaimInput {
    /// The run's input as the items the app server takes. OpenAI models read no animated
    /// GIF, so a GIF goes as a PNG of its first frame, written beside it, or as a note
    /// when that cannot be made. The format never fails the turn.
    async fn new(input: crate::mira::runtime::input::Input) -> Self {
        use crate::mira::runtime::input::Item;
        let mut items = Vec::with_capacity(input.items.len());
        for item in input.items {
            let text = |text: &str| json!({"type":"text","text":text,"text_elements":[]});
            items.push(match item {
                Item::Text(content) => text(&content),
                Item::Image { path, gif: false, .. } => json!({"type":"localImage","path":path}),
                Item::Image { path, gif: true, .. } => match still(&path).await {
                    Some(path) => json!({"type":"localImage","path":path}),
                    None => text(
                        "An attached GIF is not shown here: its first frame could not be read.",
                    ),
                },
            });
        }
        Self {
            items,
            _files: input.files,
        }
    }
}

/// Convert a GIF to a sibling PNG while keeping the original intact.
async fn still(path: &Path) -> Option<PathBuf> {
    let original = tokio::fs::read(path).await.ok()?;
    let png = crate::attachments::thumbnail::still(&original).await?;
    let converted = path.with_extension("png");
    tokio::fs::write(&converted, png).await.ok()?;
    Some(converted)
}
mod config;
mod report;
mod steering;
mod threads;
pub(in crate::mira) use config::read_regular;
mod subscription;
pub(in crate::mira) use subscription::ACCOUNT;
mod summary;
mod transport;
use crate::Error;
use crate::mira::runtime::{Inspection, Reply};
use config::{Config, Manifest, invalid, invalid_skills};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{io::AsyncReadExt, time::timeout};
use transport::Connection;

/// A tool result item as the app server takes it.
fn item(content: crate::mira::runtime::tools::Content) -> Value {
    use crate::mira::runtime::tools::Content;
    match content {
        Content::Text(text) => json!({"type":"inputText","text":text}),
        Content::Image { media_type, data } => {
            json!({"type":"inputImage","imageUrl":format!("data:{media_type};base64,{data}")})
        }
    }
}

fn same_path(value: &Value, expected: &Path) -> bool {
    value
        .as_str()
        .and_then(|p| Path::new(p).canonicalize().ok())
        .as_deref()
        == Some(expected)
}

async fn version(config: &Config, manifest: &Manifest) -> Result<(), Error> {
    let mut child = config
        .process()
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| invalid())?;
    let mut pipe = child.stdout.take().ok_or_else(invalid)?.take(4097);
    timeout(Duration::from_secs(5), async {
        let mut buf = Vec::new();
        pipe.read_to_end(&mut buf).await.map_err(|_| invalid())?;
        if buf.len() > 4096
            || !child.wait().await.map_err(|_| invalid())?.success()
            || std::str::from_utf8(&buf).ok().map(str::trim)
                != Some(&format!("codex-cli {}", manifest.version))
        {
            return Err(invalid());
        }
        Ok(())
    })
    .await
    .map_err(|_| invalid())?
}

fn assert_skill_catalog(
    value: &Value,
    config: &Config,
    manifest: &Manifest,
    installed: &Installed,
) -> Result<Selections, Error> {
    let rows = value["data"].as_array().ok_or_else(invalid_skills)?;
    let [row] = rows.as_slice() else {
        return Err(invalid_skills());
    };
    if !same_path(&row["cwd"], &config.workspace)
        || row["errors"].as_array().is_none_or(|e| !e.is_empty())
    {
        return Err(invalid_skills());
    }
    let mut expected = BTreeSet::new();
    let root = config.codex_home.join("skills").join(".system");
    for name in &manifest.catalog {
        expected.insert((
            root.join(name)
                .join("SKILL.md")
                .canonicalize()
                .map_err(|_| invalid_skills())?,
            name.clone(),
        ));
    }
    let mut unlisted = installed.entries.clone();
    let mut selections = Selections::new();
    for skill in row["skills"].as_array().ok_or_else(invalid_skills)? {
        let key = (
            Path::new(skill["path"].as_str().ok_or_else(invalid_skills)?)
                .canonicalize()
                .map_err(|_| invalid_skills())?,
            skill["name"]
                .as_str()
                .ok_or_else(invalid_skills)?
                .to_owned(),
        );
        if skill["enabled"] != true || !skill["pluginId"].is_null() {
            return Err(invalid_skills());
        }
        match skill["scope"].as_str() {
            Some("system") if expected.remove(&key) => (),
            Some("user") if unlisted.remove(&key.0) => {
                let (path, name) = key;
                if name.is_empty()
                    || !name.bytes().all(|c| {
                        c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b':')
                    })
                    || selections.insert(name, path).is_some()
                {
                    return Err(invalid_skills());
                }
            }
            _ => return Err(invalid_skills()),
        }
    }
    if !expected.is_empty() || !unlisted.is_empty() {
        return Err(invalid_skills());
    }
    Ok(selections)
}

async fn initialize(
    rpc: &mut Connection,
    config: &Config,
    manifest: &Manifest,
    installed: &Installed,
) -> Result<Selections, Error> {
    let initial=rpc.request("initialize",json!({"clientInfo":{"name":"homelab_mira","title":"Homelab Mira","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":true}})).await?;
    if !same_path(&initial["codexHome"], &config.codex_home) {
        return Err(invalid());
    }
    config.verify_cache(manifest)?;
    rpc.send(json!({"method":"initialized","params":{}}))
        .await?;
    config::safe_config(
        &rpc.request(
            "config/read",
            json!({"includeLayers":false,"cwd":config.workspace}),
        )
        .await?,
    )?;
    rpc.request(
        "skills/extraRoots/set",
        json!({"extraRoots":installed.roots}),
    )
    .await?;
    let selections = assert_skill_catalog(
        &rpc.request(
            "skills/list",
            json!({"cwds":[config.workspace],"forceReload":true}),
        )
        .await?,
        config,
        manifest,
        installed,
    )?;
    config.verify_cache(manifest)?;
    Ok(selections)
}

pub(super) struct Runtime {
    config: Config,
    manifest: Manifest,
    account_lock: tokio::sync::Mutex<()>,
}
impl Runtime {
    pub(super) async fn load(path: &Path) -> Result<Self, Error> {
        let path = PathBuf::from(path);
        let (config, manifest) = tokio::task::spawn_blocking(move || Config::load(&path))
            .await
            .map_err(|_| invalid())??;
        version(&config, &manifest).await?;
        Ok(Self {
            config,
            manifest,
            account_lock: tokio::sync::Mutex::new(()),
        })
    }
    async fn connect(&self) -> Result<Connection, Error> {
        self.connect_with(&Installed::default())
            .await
            .map(|(rpc, _)| rpc)
    }

    async fn connect_with(
        &self,
        installed: &Installed,
    ) -> Result<(Connection, Selections), Error> {
        let mut rpc = Connection::open(&self.config)?;
        match initialize(&mut rpc, &self.config, &self.manifest, installed).await {
            Ok(skills) => Ok((rpc, skills)),
            Err(error) => {
                rpc.close().await?;
                Err(error)
            }
        }
    }
}

/// An operator-owned, private diagnostic. No thread, inference or account identifiers are exposed.
pub(crate) async fn probe(path: &Path) -> Result<Value, Error> {
    let runtime = Runtime::load(path).await?;
    let mut rpc = runtime.connect().await?;
    let result=async{
        let (signed_in,plan)=subscription::account(&mut rpc,false).await?;
        Ok(json!({"available":true,"authenticated":signed_in,"plan":plan,"version":runtime.manifest.version}))
    }.await;
    rpc.close().await?;
    result
}

impl crate::mira::runtime::Runtime for Runtime {
    fn configured_model(&self) -> Option<&str> {
        Self::configured_model(self)
    }
    async fn inspect(&self, publish: &impl Fn(Inspection)) {
        publish(Self::inspect(self).await);
    }
    fn account(&self, _: &str) -> &'static crate::mira::runtime::Account {
        &ACCOUNT
    }
    async fn login_next(
        &self,
        pool: &sqlx::PgPool,
        worker: uuid::Uuid,
    ) -> Result<bool, Error> {
        Self::login_next(self, pool, worker).await
    }
    async fn report(
        &self,
        pool: &sqlx::PgPool,
        claim: &crate::mira::executor::leases::Claim,
        reply: &mut Reply,
    ) -> Result<crate::mira::executor::leases::Outcome, Error> {
        Self::report(self, pool, claim, reply).await
    }
    async fn review(
        &self,
        provider: &str,
        model: &str,
        instructions: &str,
        request: &str,
    ) -> Result<String, Error> {
        if provider != ACCOUNT.id {
            return Err(Error::precondition(
                "The selected review provider is unavailable.",
            ));
        }
        self.isolated(model, instructions, request).await
    }
    async fn cleanup(&self, pool: &sqlx::PgPool) -> Result<(), Error> {
        let (threads, scratch) = tokio::join!(
            self.purge_threads(pool),
            crate::mira::runtime::scratch::sweep(pool, &self.config.codex_home)
        );
        threads?;
        scratch
    }
}
