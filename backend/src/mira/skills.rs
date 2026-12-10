mod output;
use super::*;
pub(super) use output::output_schema;
use serde::Serialize;
use std::{collections::BTreeMap, sync::OnceLock};

pub(super) const OPS: &[Operation] = &[
    Operation::new::<Empty>(
        "mira_skills_list",
        "List installed skills, versions, compatibility and the owner's enabled state.",
        "mira:skills:read",
    ),
    Operation::new::<Read>(
        "mira_skills_read",
        "Read a verified file from an installed skill by catalog hash.",
        "mira:skills:read",
    ),
];

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Read {
    #[schemars(schema_with = "output::skill_id")]
    id: String,
    #[schemars(regex(pattern = r"^[a-f0-9]{64}$"))]
    package_hash: String,
    file: Option<String>,
    #[serde(default)]
    #[schemars(range(max = 2097152))]
    offset: usize,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    #[schemars(schema_with = "output::skill_id")]
    id: String,
    title: String,
    description: String,
    version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    revision: Option<String>,
    entrypoint: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    integration: Option<String>,
    repository_context: bool,
    sources: Vec<String>,
    tools: Vec<String>,
    controls: Vec<String>,
}
#[derive(Deserialize)]
struct Source {
    #[serde(flatten)]
    meta: Metadata,
    files: BTreeMap<String, String>,
}
struct Package {
    hash: String,
    files: Vec<output::File>,
    source: Source,
}
struct Bundle {
    hash: String,
    packages: Vec<Package>,
}

/// UTF-16 code units of a skill file given in one piece.
pub(super) const PAGE: usize = 24_000;

/// A release-verified package view. The static strings and file map are shared across
/// requests. Resource discovery can inspect names without copying document bodies.
pub(crate) struct SkillPackage {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// The hash `mira_skills_read` is given to read the package.
    pub hash: &'static str,
    pub entrypoint: &'static str,
    pub repository_context: bool,
    pub files: &'static BTreeMap<String, String>,
}

/// Transport checks the caller's personal skills grant before this lookup.
/// Pausing a skill also removes its resources from all external clients.
pub(crate) async fn permitted_packages(
    pool: &PgPool,
    owner: &str,
    external: bool,
) -> Result<Vec<SkillPackage>, Error> {
    let enabled = if external {
        Some(sqlx::query_scalar::<_,String>("SELECT substr(key,7) FROM mira_switches WHERE owner=$1 AND enabled AND key LIKE 'skill:%'")
            .bind(owner).fetch_all(pool).await?.into_iter().collect::<std::collections::BTreeSet<_>>())
    } else {
        None
    };
    Ok(bundle()?
        .packages
        .iter()
        .filter(|p| {
            enabled
                .as_ref()
                .is_none_or(|e| e.contains(&p.source.meta.id))
        })
        .map(|p| SkillPackage {
            id: &p.source.meta.id,
            title: &p.source.meta.title,
            description: &p.source.meta.description,
            hash: &p.hash,
            entrypoint: &p.source.meta.entrypoint,
            repository_context: p.source.meta.repository_context,
            files: &p.source.files,
        })
        .collect())
}

fn hash(bytes: impl AsRef<[u8]>) -> String {
    crate::ops::sha256(bytes.as_ref())
}
pub(super) use super::skill_source::content_hash;
fn sorted(entries: &BTreeMap<String, String>) -> Vec<(&String, &String)> {
    let mut entries: Vec<_> = entries.iter().collect();
    // File paths are restricted to ASCII. Case-fold first and then compare the original bytes.
    entries.sort_by_cached_key(|(path, _)| (path.to_ascii_lowercase(), (*path).clone()));
    entries
}
fn bundle() -> Result<&'static Bundle, Error> {
    static BUNDLE: OnceLock<Result<Bundle, String>> = OnceLock::new();
    BUNDLE
        .get_or_init(build)
        .as_ref()
        .map_err(|_| Error::conflict("The installed skill bundle failed verification."))
}
pub(super) fn catalog_hash() -> Result<&'static str, Error> {
    Ok(&bundle()?.hash)
}
pub(super) fn ids() -> Result<impl Iterator<Item = &'static str>, Error> {
    Ok(bundle()?.packages.iter().map(|p| p.source.meta.id.as_str()))
}
fn build() -> Result<Bundle, String> {
    load_bundle(
        include_str!("../../../package.json"),
        include_str!("../../../apps/mira/src/server/skills/packages.json"),
    )
}

pub(super) fn verify_candidate(manifest: &str, source: &str) -> Result<(), Error> {
    let candidate = load_bundle(manifest, source)
        .map_err(|_| Error::bad("The candidate skill bundle failed verification."))?;
    let installed: std::collections::BTreeSet<_> = ids()?.collect();
    if candidate
        .packages
        .iter()
        .map(|p| p.source.meta.id.as_str())
        .collect::<std::collections::BTreeSet<_>>()
        != installed
    {
        return Err(Error::bad(
            "The candidate changed the set of installed skills.",
        ));
    }
    Ok(())
}

fn load_bundle(manifest: &str, source: &str) -> Result<Bundle, String> {
    let config: Value = serde_json::from_str(manifest).map_err(|e| e.to_string())?;
    let sources: Vec<Source> = serde_json::from_str(source).map_err(|e| e.to_string())?;
    let mut seen = std::collections::BTreeSet::new();
    let mut bytes = 0usize;
    let mut packages = Vec::new();
    let mut hashes = Vec::new();
    for mut source in sources {
        if !seen.insert(source.meta.id.clone())
            || !(1..=256).contains(&source.files.len())
            || !source.files.iter().all(|(path, file)| {
                super::source::valid_path(path) && (1..=2_097_152).contains(&file.len())
            })
        {
            return Err("invalid skill package".into());
        }
        bytes += source.files.values().map(String::len).sum::<usize>();
        if bytes > 8_388_608 {
            return Err("skill package sources exceed 8 MiB".into());
        }
        if let Some(pin) = config["config"]["skills"].get(&source.meta.id) {
            let digest = content_hash(&source.files).map_err(|e| e.to_string())?;
            if pin["version"] != source.meta.version
                || pin["revision"].as_str() != source.meta.revision.as_deref()
                || pin["entrypoint"] != source.meta.entrypoint
                || pin["contentHash"] != digest
            {
                return Err("a release pin does not match its skill".into());
            }
            let base = format!(
                "https://github.com/{}",
                pin["update"]["repository"]
                    .as_str()
                    .ok_or("missing repository")?
            );
            let revision = source.meta.revision.as_deref().ok_or("missing revision")?;
            source.meta.sources = vec![format!("{base}/tree/{revision}")];
            for p in pin["paths"].as_array().ok_or("missing source paths")? {
                source.meta.sources.push(format!(
                    "{base}/blob/{revision}/{}",
                    p.as_str().ok_or("invalid source path")?
                ));
            }
        }
        if !source.files.contains_key(&source.meta.entrypoint) {
            return Err("missing skill entrypoint".into());
        }
        let files = sorted(&source.files);
        let package_hash =
            hash(serde_json::to_vec(&(&source.meta, &files)).map_err(|e| e.to_string())?);
        let files = files
            .into_iter()
            .map(|(path, source)| output::File {
                path: path.clone(),
                sha256: hash(source),
                bytes: source.len(),
            })
            .collect();
        hashes.push((source.meta.id.clone(), package_hash.clone()));
        packages.push(Package {
            hash: package_hash,
            files,
            source,
        });
    }
    Ok(Bundle {
        hash: hash(serde_json::to_vec(&hashes).map_err(|e| e.to_string())?),
        packages,
    })
}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let bundle = bundle()?;
    let repository_only = crate::CALLER.with(|caller| match caller {
        crate::Caller::MiraRun(run) => Some(run.repository_skills_only),
        _ => None,
    });
    match op {
        "mira_skills_list" => {
            let _: Empty = serde_json::from_value(input)?;
            if let Some(repo_only) = repository_only {
                let permitted = permitted_packages(pool, owner, true).await?;
                let items: Vec<_> = bundle
                    .packages
                    .iter()
                    .filter(|p| {
                        (!repo_only || p.source.meta.repository_context)
                            && permitted
                                .iter()
                                .any(|allowed| allowed.id == p.source.meta.id)
                    })
                    .map(|p| output::RunSkill {
                        id: &p.source.meta.id,
                        description: &p.source.meta.description,
                        entrypoint: &p.source.meta.entrypoint,
                        package_hash: &p.hash,
                    })
                    .collect();
                return Ok(json!(items));
            }
            let status=sqlx::query_scalar::<_,String>("SELECT CASE WHEN NOT ready OR heartbeat_at<=clock_timestamp()-interval '45 seconds' THEN 'offline'
                WHEN skill_catalog_worker_id=worker_id AND skill_catalog_hash=$1 THEN 'available' ELSE 'update_required' END FROM mira_runtime_status WHERE id=1")
                .bind(&bundle.hash).fetch_optional(pool).await?.unwrap_or_else(||"offline".into());
            let status = serde_json::from_value::<output::Compatibility>(json!(status))?;
            let controls=sqlx::query_as::<_,(String,sqlx::types::Json<output::Control>)>(r#"SELECT key,to_jsonb(s) FROM (SELECT key,enabled,reason,coalesce(skill_resume_at,until)::text AS until,version FROM mira_switches WHERE owner=$1 AND key LIKE 'skill:%') s"#)
                .bind(owner).fetch_all(pool).await?;
            let controls: BTreeMap<_, _> = controls.into_iter().collect();
            let items = bundle
                .packages
                .iter()
                .map(|p| {
                    let key = format!("skill:{}", p.source.meta.id);
                    let control =
                        controls.get(&key).map(|v| v.0.clone()).unwrap_or_else(|| {
                            output::Control {
                                key,
                                enabled: false,
                                reason: Some("Not enabled yet.".into()),
                                until: None,
                                version: 1,
                            }
                        });
                    output::OperatorSkill {
                        metadata: &p.source.meta,
                        package_hash: &p.hash,
                        files: &p.files,
                        compatibility: status,
                        control,
                    }
                })
                .collect::<Vec<_>>();
            Ok(json!(items))
        }
        "mira_skills_read" => {
            let q: Read = serde_json::from_value(input)?;
            let p = bundle
                .packages
                .iter()
                .find(|p| p.source.meta.id == q.id)
                .ok_or_else(|| Error::missing("Skill not found."))?;
            if repository_only == Some(true) && !p.source.meta.repository_context {
                return Err(Error::forbidden(
                    "This skill is unavailable to this automation.",
                ));
            }
            if crate::is_external() {
                let enabled = sqlx::query_scalar::<_, bool>(
                    "SELECT enabled FROM mira_switches WHERE owner=$1 AND key=$2",
                )
                .bind(owner)
                .bind(format!("skill:{}", q.id))
                .fetch_optional(pool)
                .await?
                .unwrap_or(false);
                if !enabled {
                    return Err(Error::forbidden("This skill is paused or not enabled."));
                }
            }
            if p.hash != q.package_hash {
                return Err(Error::conflict(
                    "This skill changed. Refresh the catalog before loading it.",
                ));
            }
            let path = q.file.as_ref().unwrap_or(&p.source.meta.entrypoint);
            let source = p
                .source
                .files
                .get(path)
                .ok_or_else(|| Error::missing("Skill file not found."))?;
            let page = super::text_page::Page::read(source, q.offset, PAGE)
                .ok_or_else(|| Error::bad("Invalid skill file offset."))?;
            Ok(json!(output::Document {
                id: &q.id,
                version: &p.source.meta.version,
                package_hash: &q.package_hash,
                path,
                sha256: hash(source),
                content: page.text,
                offset: q.offset,
                next_offset: page.next,
                total_characters: source.encode_utf16().count(),
                integration: p.source.meta.integration.as_deref()
            }))
        }
        _ => Err(Error::missing("Unknown skill operation.")),
    }
}
