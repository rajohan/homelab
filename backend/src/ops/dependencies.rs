use super::http::{client, decode, failed, hash_identity};
use crate::Error;
use chrono::{DateTime, Utc};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Executor, PgPool, Postgres, Row};
use std::{
    cmp::Ordering,
    collections::VecDeque,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use tokio::task::JoinSet;
use uuid::Uuid;

pub(super) const DEFINITION: &str = concat!(
    r#"{"key":"homelab.dependencies","label":"Check Homelab source dependencies","#,
    r#""description":"Check bundled skills, Windows tools and runtime versions.","#,
    r#""capability":"updates:refresh","intervalSeconds":3600,"resourceClass":"network","resourceKeys":["snapshot:homelab.dependencies"],"#,
    r#""timeoutMs":30000,"attemptLimit":3,"retrySafe":true}"#
);

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
enum Source {
    Github {
        repository: String,
        tag_prefix: String,
        #[serde(default = "dot")]
        separator: String,
    },
    Nuget {
        package: String,
    },
    Webview2Runtime,
    Rustup,
    Bun,
}
fn dot() -> String {
    ".".into()
}
#[derive(Deserialize)]
struct Pin {
    version: String,
    update: Source,
}
#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum SkillField {
    Text(String),
    List(Vec<String>),
    Map(IndexMap<String, String>),
}
#[derive(Deserialize)]
struct Configuration {
    windows: IndexMap<String, Pin>,
    skills: IndexMap<String, IndexMap<String, SkillField>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    config: Configuration,
    package_manager: String,
}
#[derive(Serialize)]
struct Dependency {
    id: String,
    name: String,
    version: String,
    source: Source,
}
struct Pins {
    entries: Vec<Dependency>,
    fingerprint: String,
}

pub(crate) fn numeric(version: &str) -> Option<[u32; 4]> {
    let mut numbers = [0; 4];
    let mut count = 0;
    for part in version.split('.') {
        if part.is_empty() || part.len() > 9 || !part.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        *numbers.get_mut(count)? = part.parse().ok()?;
        count += 1;
    }
    (count >= 3).then_some(numbers)
}

fn pins() -> Result<&'static Pins, Error> {
    static PINS: OnceLock<Result<Pins, String>> = OnceLock::new();
    PINS.get_or_init(|| build_pins().map_err(|e| e.1))
        .as_ref()
        .map_err(|e| Error::conflict(e))
}

fn build_pins() -> Result<Pins, Error> {
    let manifest: Manifest = serde_json::from_str(include_str!("../../../package.json"))?;
    let mut entries = Vec::new();
    let mut add = |group: &str, id: &str, pin: Pin| -> Result<(), Error> {
        if numeric(&pin.version).is_none() {
            return Err(Error::conflict("Invalid release pin."));
        }
        let slug = |s: &str| {
            !s.is_empty()
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
                && s != "."
                && s != ".."
        };
        match &pin.update {
            Source::Github {
                repository,
                tag_prefix,
                separator,
            } if repository.split('/').count() != 2
                || !repository.split('/').all(slug)
                || tag_prefix.len() > 40
                || !tag_prefix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                || !matches!(separator.as_str(), "." | "_") =>
            {
                return Err(failed());
            }
            Source::Nuget { package } if !slug(package) => return Err(failed()),
            _ => (),
        }
        let name = match id {
            "inno" => "Inno Setup",
            "webview2" => "WebView2 SDK",
            "browserRuntime" => "Mira browser runtime",
            "impeccable" => "Impeccable",
            "intent" => "Intent",
            "bun" => "Bun",
            "rust" => "Rust",
            "rustup" => "Rustup",
            other => other,
        };
        entries.push(Dependency {
            id: format!("{group}:{id}"),
            name: name.into(),
            version: pin.version,
            source: pin.update,
        });
        Ok(())
    };
    for (id, pin) in manifest.config.windows {
        add("windows", &id, pin)?;
    }
    for (id, raw) in &manifest.config.skills {
        add(
            "skills",
            id,
            serde_json::from_value(serde_json::to_value(raw)?)?,
        )?;
    }
    let bun = manifest
        .package_manager
        .strip_prefix("bun@")
        .ok_or_else(failed)?;
    if bun.split('.').count() != 3 {
        return Err(failed());
    }
    add(
        "runtime",
        "bun",
        Pin {
            version: bun.into(),
            update: Source::Bun,
        },
    )?;
    use homelab_workspace::check::{RUST_VERSION, RUSTUP_VERSION};
    add(
        "runtime",
        "rust",
        Pin {
            version: RUST_VERSION.into(),
            update: Source::Github {
                repository: "rust-lang/rust".into(),
                tag_prefix: String::new(),
                separator: dot(),
            },
        },
    )?;
    add(
        "runtime",
        "rustup",
        Pin {
            version: RUSTUP_VERSION.into(),
            update: Source::Rustup,
        },
    )?;
    let fingerprint = hash_identity(&(&entries, &manifest.config.skills))?;
    Ok(Pins {
        fingerprint,
        entries,
    })
}

/// Resolve an operator-selected version against the same manifest used by the Updates page.
pub(crate) async fn package_hash(
    dependency: &str,
    version: &str,
) -> Result<Value, Error> {
    use sha2::{Digest, Sha256};

    let Some(Source::Nuget { package }) = pins()?
        .entries
        .iter()
        .find(|entry| entry.id == dependency)
        .map(|entry| &entry.source)
    else {
        return Err(Error::bad(
            "Choose a NuGet dependency registered in the Homelab manifest.",
        ));
    };
    if numeric(version).is_none() {
        return Err(Error::bad("Choose a numeric release version."));
    }
    let url = format!(
        "https://api.nuget.org/v3-flatcontainer/{package}/{version}/{package}.{version}.nupkg"
    );
    let unavailable =
        || Error::precondition("The selected NuGet archive could not be retrieved.");
    let mut response = client()?
        .get(&url)
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|_| unavailable())?;
    if !response.status().is_success() {
        return Err(unavailable());
    }
    let mut hash = Sha256::new();
    let mut bytes = 0_u64;
    let max = 64 * 1024 * 1024;
    let oversized = || Error::bad("The NuGet archive exceeds the download limit.");
    if response.content_length().is_some_and(|s| s > max) {
        return Err(oversized());
    }
    while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
        bytes += chunk.len() as u64;
        if bytes > max {
            return Err(oversized());
        }
        hash.update(chunk);
    }
    if bytes == 0 {
        return Err(Error::precondition("The NuGet archive was empty."));
    }
    Ok(
        json!({"dependency":dependency,"version":version,"url":url,"bytes":bytes,"sha256":hex::encode(hash.finalize())}),
    )
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Item {
    pub id: String,
    pub name: String,
    pub pinned: String,
    pub url: String,
    pub available: Option<String>,
    pub status: String,
}
impl Dependency {
    fn item(&self) -> Item {
        let url = match &self.source {
            Source::Github { repository, .. } => {
                format!("https://github.com/{repository}/releases")
            }
            Source::Nuget { package } => {
                format!("https://www.nuget.org/packages/{package}")
            }
            Source::Webview2Runtime => {
                "https://developer.microsoft.com/microsoft-edge/webview2/".into()
            }
            Source::Rustup => "https://rust-lang.github.io/rustup/".into(),
            Source::Bun => "https://www.npmjs.com/package/bun?activeTab=versions".into(),
        };
        Item {
            id: self.id.clone(),
            name: self.name.clone(),
            pinned: self.version.clone(),
            url,
            available: None,
            status: "unknown".into(),
        }
    }
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Observation {
    pub fingerprint: String,
    pub items: Vec<Item>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Snapshot {
    pub value: Observation,
    pub captured_at: String,
    pub fresh: bool,
}

pub(crate) async fn snapshot<'e, E: Executor<'e, Database = Postgres>>(
    db: E,
) -> Result<Option<Snapshot>, Error> {
    let row=sqlx::query("SELECT value,captured_at::text,captured_at>now()-interval '2 hours' AND coalesce((SELECT state='succeeded' FROM job_runs WHERE action='homelab.dependencies' AND state NOT IN ('running','queued') ORDER BY id DESC LIMIT 1),true) AS fresh FROM operation_snapshots WHERE key='homelab.dependencies' AND value->>'fingerprint'=$1")
        .bind(&pins()?.fingerprint).fetch_optional(db).await?;
    row.map(|r| {
        Ok(Snapshot {
            value: serde_json::from_value(r.try_get("value")?)?,
            captured_at: r.try_get("captured_at")?,
            fresh: r.try_get("fresh")?,
        })
    })
    .transpose()
}

pub(super) async fn overview(pool: &PgPool) -> Result<Value, Error> {
    let snapshot = snapshot(pool).await?;
    let pending = if snapshot.is_none() {
        pins()?.entries.iter().map(Dependency::item).collect()
    } else {
        Vec::new()
    };
    Ok(json!({"configured":true,"snapshot":snapshot,"pending":pending}))
}

pub(super) async fn reconcile(
    pool: &PgPool,
    definition: &super::registry::Definition,
    startup: bool,
) -> Result<bool, Error> {
    let key = "homelab.dependencies";
    let pins = pins()?;
    let mut tx = pool.begin().await?;
    super::lock_queue(&mut tx).await?;
    let eligible:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM job_schedules WHERE action=$1 AND enabled) AND NOT EXISTS(SELECT 1 FROM worker_control WHERE id=1 AND paused) AND NOT EXISTS(SELECT 1 FROM job_runs WHERE action=$1 AND state IN('queued','running')) AND NOT EXISTS(SELECT 1 FROM release_deployments WHERE finished_at IS NULL) AND NOT EXISTS(SELECT 1 FROM operation_snapshots WHERE key='maintenance.proxmox.active')")
        .bind(key).fetch_one(&mut *tx).await?;
    if !eligible {
        return Ok(false);
    }
    let observed:Option<(bool,bool)>=sqlx::query_as(r#"SELECT captured_at>now()-interval '2 hours', value->'items' @> '[{"status":"unknown"}]'::jsonb FROM operation_snapshots WHERE key=$1 AND value->>'fingerprint'=$2"#).bind(key).bind(&pins.fingerprint).fetch_optional(&mut *tx).await?;
    let last:Option<(Uuid,String,String,bool)>=sqlx::query_as("SELECT id,state,idempotency_key,coalesce(finished_at>now()-interval '5 minutes',false) FROM job_runs WHERE action=$1 ORDER BY id DESC LIMIT 1")
        .bind(key).fetch_optional(&mut *tx).await?;
    if observed.is_some_and(|(fresh, partial)| (!startup || fresh) && !partial)
        && last
            .as_ref()
            .is_none_or(|(_, state, _, _)| state == "succeeded")
    {
        return Ok(true);
    }
    let prefix = format!("dependency-refresh:{}:", pins.fingerprint);
    if last.as_ref().is_some_and(|(_, _, last_key, recent)| {
        *recent && (observed.is_some() || last_key.starts_with(&prefix))
    }) {
        return Ok(false);
    }
    let id = last
        .map(|(id, _, _, _)| id.to_string())
        .unwrap_or_else(|| "initial".into());
    match super::registry::enqueue(
        &mut tx,
        definition,
        DEFINITION,
        "system:scheduler",
        &format!("{prefix}{id}"),
        json!({}),
    )
    .await
    {
        Ok(_) => {
            tx.commit().await?;
            Ok(true)
        }
        Err(err) if err.0 == axum::http::StatusCode::TOO_MANY_REQUESTS => Ok(false),
        Err(err) => Err(err),
    }
}

/// Only code-created upstream URLs are accepted here. Bearer credentials are attached
/// exclusively to official GitHub release queries.
pub(super) async fn upstream(url: &str, limit: usize) -> Result<Value, Error> {
    if !url.starts_with("https://api.github.com/repos/") {
        let request = client()?.get(url).header("Accept", "application/json");
        return decode(request.send().await.map_err(|_| failed())?, limit).await;
    }
    struct Cache {
        entries: VecDeque<(String, Instant, Value)>,
        blocked: Option<Instant>,
    }
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        Mutex::new(Cache {
            entries: VecDeque::new(),
            blocked: None,
        })
    });
    let now = Instant::now();
    {
        let state = cache.lock().map_err(|_| failed())?;
        if let Some((_, _, body)) = state
            .entries
            .iter()
            .find(|(k, until, _)| k == url && *until > now)
        {
            return Ok(body.clone());
        }
        if state.blocked.is_some_and(|until| until > now) {
            return Err(failed());
        }
    }
    let request = super::http::github_request(url, "application/json").await?;
    let response = request.send().await.map_err(|_| failed())?;
    if matches!(response.status().as_u16(), 403 | 429) {
        let header =
            |name: &str| response.headers().get(name).and_then(|h| h.to_str().ok());
        let now = Utc::now().timestamp();
        let reset = header("x-ratelimit-reset")
            .and_then(|s| s.parse::<i64>().ok())
            .filter(|t| *t > now && header("x-ratelimit-remaining") == Some("0"))
            .map(|t| t - now);
        let retry = header("retry-after").and_then(|s| {
            s.parse::<i64>().ok().or_else(|| {
                DateTime::parse_from_rfc2822(s)
                    .ok()
                    .map(|d| d.timestamp() - now)
            })
        });
        let until = Instant::now()
            + Duration::from_secs(reset.or(retry).unwrap_or(60).clamp(60, 3600) as u64);
        cache.lock().map_err(|_| failed())?.blocked = Some(until);
        return Err(failed());
    }
    let body: Value = decode(response, limit).await?;
    let mut state = cache.lock().map_err(|_| failed())?;
    state.entries.retain(|(k, t, _)| k != url && *t > now);
    if state.entries.len() >= 32 {
        state.entries.pop_front();
    }
    state.entries.push_back((
        url.to_owned(),
        now + Duration::from_secs(600),
        body.clone(),
    ));
    Ok(body)
}

async fn latest(source: &Source) -> Result<String, Error> {
    let versions: Vec<String> = match source {
        Source::Github {
            repository,
            tag_prefix,
            separator,
        } => {
            #[derive(Deserialize)]
            struct Release {
                tag_name: String,
                draft: bool,
                prerelease: bool,
            }
            let rows: Vec<Release> = serde_json::from_value(
                upstream(
                    &format!(
                        "https://api.github.com/repos/{repository}/releases?per_page=100"
                    ),
                    2_000_000,
                )
                .await?,
            )?;
            if rows.len() > 100 {
                return Err(failed());
            }
            rows.into_iter()
                .filter(|r| !r.draft && !r.prerelease)
                .filter_map(|r| {
                    r.tag_name
                        .strip_prefix(tag_prefix)
                        .map(|s| s.replace(separator, "."))
                })
                .collect()
        }
        Source::Nuget { package } => {
            #[derive(Deserialize)]
            struct Catalog {
                versions: Vec<String>,
            }
            let catalog: Catalog = serde_json::from_value(
                upstream(
                    &format!(
                        "https://api.nuget.org/v3-flatcontainer/{package}/index.json"
                    ),
                    262_144,
                )
                .await?,
            )?;
            if catalog.versions.len() > 10_000
                || catalog.versions.iter().any(|s| s.len() > 100)
            {
                return Err(failed());
            }
            catalog.versions
        }
        Source::Webview2Runtime => {
            #[derive(Deserialize)]
            struct Build {
                architecture: String,
            }
            #[derive(Deserialize)]
            struct Runtime {
                version: String,
                builds: Vec<Build>,
            }
            let rows: Vec<Runtime> = serde_json::from_value(
                upstream(
                    "https://developer.microsoft.com/microsoft-edge/api/webview2",
                    262_144,
                )
                .await?,
            )?;
            if rows.iter().any(|r| numeric(&r.version).is_none()) {
                return Err(failed());
            }
            rows.into_iter()
                .filter(|r| r.builds.iter().any(|b| b.architecture == "x64"))
                .map(|r| r.version)
                .collect()
        }
        Source::Rustup => {
            let response = client()?
                .get("https://static.rust-lang.org/rustup/release-stable.toml")
                .send()
                .await
                .map_err(|_| failed())?;
            let bytes = super::http::body(response, 4096).await?;
            let manifest = std::str::from_utf8(&bytes).map_err(|_| failed())?;
            // The stable-channel manifest is a flat pair of quoted scalar fields.
            let field = |key| {
                let mut values = manifest.lines().filter_map(|line| {
                    let (name, value) = line.split_once('=')?;
                    let value = value.trim();
                    (name.trim() == key)
                        .then(|| {
                            value
                                .strip_prefix('\'')
                                .and_then(|s| s.strip_suffix('\''))
                                .or_else(|| {
                                    value
                                        .strip_prefix('"')
                                        .and_then(|s| s.strip_suffix('"'))
                                })
                        })
                        .flatten()
                });
                values.next().filter(|_| values.next().is_none())
            };
            if field("schema-version") != Some("1") {
                return Err(failed());
            }
            vec![field("version").ok_or_else(failed)?.into()]
        }
        Source::Bun => {
            let (a, b) = tokio::try_join!(
                upstream(
                    "https://registry.npmjs.org/@oven/bun-linux-x64/latest",
                    262_144
                ),
                upstream(
                    "https://registry.npmjs.org/@oven/bun-windows-x64/latest",
                    262_144
                )
            )?;
            let version = a["version"].as_str().ok_or_else(failed)?;
            if b["version"] != version || version.split('.').count() != 3 {
                return Err(failed());
            }
            vec![version.into()]
        }
    };
    versions
        .into_iter()
        .filter_map(|s| numeric(&s).map(|n| (n, s)))
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, s)| s)
        .ok_or_else(failed)
}

pub(super) async fn collect() -> Result<Value, Error> {
    let pins = pins()?;
    let mut tasks = JoinSet::new();
    let mut rows: Vec<_> = pins.entries.iter().map(Dependency::item).collect();
    for (index, dep) in pins.entries.iter().enumerate() {
        tasks.spawn(async move {
            (
                index,
                tokio::time::timeout(Duration::from_secs(12), latest(&dep.source))
                    .await
                    .ok()
                    .and_then(Result::ok),
            )
        });
    }
    while let Some(result) = tasks.join_next().await {
        let (index, version) = result.map_err(|_| failed())?;
        if let Some(version) = version {
            let row = &mut rows[index];
            row.status =
                if numeric(&version).cmp(&numeric(&row.pinned)) == Ordering::Greater {
                    "available"
                } else {
                    "current"
                }
                .into();
            row.available = Some(version);
        }
    }
    Ok(json!({"fingerprint":pins.fingerprint,"items":rows}))
}
