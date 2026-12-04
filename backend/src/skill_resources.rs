use crate::{
    App, Caller,
    mira::skills::{SkillPackage, permitted_packages},
};
use rmcp::{ErrorData, model::*};
use std::{
    collections::BTreeMap,
    sync::{Arc, LazyLock, Mutex},
};
use url::Url;

struct Published {
    skill: Skill,
    root: String,
    files: BTreeMap<String, &'static str>,
}

fn failure() -> ErrorData {
    ErrorData::internal_error("Invalid installed skill package.", None)
}
fn unavailable() -> ErrorData {
    ErrorData::invalid_params("Unknown skill resource.", None)
}

fn make(package: SkillPackage) -> Result<Published, ErrorData> {
    let entry = package.files.get(package.entrypoint).ok_or_else(failure)?;
    let mut lines = entry.lines();
    if lines.next() != Some("---") {
        return Err(failure());
    }
    let yaml = lines
        .take_while(|line| *line != "---")
        .collect::<Vec<_>>()
        .join("\n");
    let meta: SkillFrontmatter = serde_saphyr::from_str(&yaml).map_err(|_| failure())?;
    let mut url = Url::parse("homelab://skills/").map_err(|_| failure())?;
    url.path_segments_mut()
        .map_err(|_| failure())?
        .pop_if_empty()
        .push(package.id)
        .push(&meta.name);
    let root = url.to_string();
    let prefix = package
        .entrypoint
        .strip_suffix("SKILL.md")
        .ok_or_else(failure)?;
    let mut files = BTreeMap::new();
    let mut manifest = Vec::new();
    for (path, contents) in package.files {
        let mut file_url = url.clone();
        let mut parts = file_url.path_segments_mut().map_err(|_| failure())?;
        let relative = match path.strip_prefix(prefix) {
            Some(value) => value,
            None => {
                parts.push("_package");
                path
            }
        };
        for segment in relative.split('/') {
            if matches!(segment, "" | "." | "..") {
                return Err(failure());
            }
            parts.push(segment);
        }
        drop(parts);
        let uri = file_url.to_string();
        manifest.push(SkillResource::from_bytes(uri.clone(), contents.as_bytes()));
        if files.insert(uri, contents.as_str()).is_some() {
            return Err(failure());
        }
    }
    let skill = Skill::new(
        format!("{root}/SKILL.md"),
        meta,
        SkillResources::Files(manifest),
    );
    skill.validate().map_err(|_| failure())?;
    Ok(Published { skill, root, files })
}

async fn selected(app: &App, caller: &Caller) -> Result<Vec<Arc<Published>>, ErrorData> {
    if !caller.allows("mira_skills_list") {
        return Ok(Vec::new());
    }
    let packages = permitted_packages(
        &app.pool,
        caller.owner(),
        matches!(caller, Caller::Automation(_)),
    )
    .await
    .map_err(|_| failure())?;
    // File contents are immutable for the life of a release. Recheck permission on every read.
    static CACHE: LazyLock<Mutex<BTreeMap<&'static str, Arc<Published>>>> =
        LazyLock::new(Default::default);
    let mut cache = CACHE.lock().map_err(|_| failure())?;
    let mut selected = Vec::with_capacity(packages.len());
    for package in packages {
        let entry = cache.entry(package.id);
        let item = match entry {
            std::collections::btree_map::Entry::Occupied(e) => e.get().clone(),
            std::collections::btree_map::Entry::Vacant(e) => {
                e.insert(Arc::new(make(package)?)).clone()
            }
        };
        selected.push(item);
    }
    Ok(selected)
}

pub async fn list(app: &App, caller: &Caller) -> Result<ListSkillsResult, ErrorData> {
    let skills = selected(app, caller)
        .await?
        .into_iter()
        .map(|p| p.skill.clone())
        .collect();
    Ok(ListSkillsResult::with_all_items(skills)
        .with_ttl_ms(0)
        .with_cache_scope(CacheScope::Private))
}
pub async fn get(
    app: &App,
    caller: &Caller,
    uri: &str,
) -> Result<GetSkillResult, ErrorData> {
    let p = selected(app, caller)
        .await?
        .into_iter()
        .find(|p| p.skill.uri == uri)
        .ok_or_else(unavailable)?;
    Ok(GetSkillResult::new(p.skill.clone())
        .with_ttl_ms(0)
        .with_cache_scope(CacheScope::Private))
}
fn resource(uri: String, name: &str, directory: bool) -> Resource {
    let r = Resource::new(uri, name);
    if directory {
        r.with_mime_type(DIRECTORY_MIME_TYPE)
    } else {
        r
    }
}
pub async fn roots(app: &App, caller: &Caller) -> Result<ListResourcesResult, ErrorData> {
    let dirs = selected(app, caller)
        .await?
        .into_iter()
        .map(|p| resource(p.root.clone(), p.skill.name(), true))
        .collect();
    Ok(ListResourcesResult::with_all_items(dirs)
        .with_ttl_ms(0)
        .with_cache_scope(CacheScope::Private))
}
pub async fn directory(
    app: &App,
    caller: &Caller,
    uri: &str,
) -> Result<ReadResourceDirectoryResult, ErrorData> {
    let prefix = format!("{}/", uri.trim_end_matches('/'));
    let mut children = BTreeMap::new();
    for pkg in selected(app, caller).await? {
        if !prefix.starts_with(&format!("{}/", pkg.root)) {
            continue;
        }
        for key in pkg.files.keys() {
            let Some(tail) = key.strip_prefix(&prefix) else {
                continue;
            };
            let (name, directory) = tail
                .split_once('/')
                .map_or((tail, false), |(folder, _)| (folder, true));
            children
                .entry(name.to_owned())
                .or_insert_with(|| resource(format!("{prefix}{name}"), name, directory));
        }
    }
    if children.is_empty() {
        return Err(unavailable());
    }
    Ok(
        ListResourcesResult::with_all_items(children.into_values().collect())
            .with_ttl_ms(0)
            .with_cache_scope(CacheScope::Private),
    )
}
pub async fn read(
    app: &App,
    caller: &Caller,
    uri: &str,
) -> Result<ReadResourceResult, ErrorData> {
    for p in selected(app, caller).await? {
        if let Some(text) = p.files.get(uri) {
            let kind = if uri.ends_with(".md") {
                "text/markdown"
            } else {
                "text/plain"
            };
            return Ok(ReadResourceResult::new(vec![
                ResourceContents::text(*text, uri).with_mime_type(kind),
            ])
            .with_ttl_ms(0)
            .with_cache_scope(CacheScope::Private));
        }
    }
    Err(unavailable())
}
