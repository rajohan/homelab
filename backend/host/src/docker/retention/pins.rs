use super::{Names, Result};
use crate::{
    digest::json_hash,
    docker::{digest, image::repository},
};
use regex::Regex;
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs::{self, OpenOptions},
    io::Read,
    path::{Component, Path, PathBuf},
    sync::LazyLock,
};

static DIGEST: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"sha256:[a-f0-9]{64}").expect("digest regex"));

pub(super) fn collect(text: &str, protected: &mut Names) {
    protected.extend(DIGEST.find_iter(text).map(|m| m.as_str().to_owned()));
}
fn read(root: &Path, file: &Path) -> Result<String> {
    let path = file.canonicalize()?;
    if !path.starts_with(root) {
        return Err("cleanup_config_outside_project".into());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let f = options.open(path)?;
    let meta = f.metadata()?;
    if !meta.is_file() || meta.len() > 2_000_000 {
        return Err("cleanup_config_changed".into());
    }
    let mut text = String::new();
    f.take(2_000_001).read_to_string(&mut text)?;
    if text.len() > 2_000_000 {
        return Err("cleanup_config_changed".into());
    }
    Ok(text)
}

pub(super) fn compose(
    root: &Path,
    protected: &mut Names,
    managed: &mut Names,
) -> Result<()> {
    let mut pending = vec![root.join("compose.yaml")];
    let mut seen = BTreeSet::new();
    let mut environments = BTreeSet::new();
    while let Some(path) = pending.pop() {
        let dir = path.parent().ok_or("missing_compose_directory")?;
        if !seen.insert(path.canonicalize()?) {
            continue;
        }
        let text = read(root, &path)?;
        collect(&text, protected);
        let doc: Value =
            serde_saphyr::from_str(&text).map_err(|_| "invalid_compose_document")?;
        let doc = doc.as_object().ok_or("invalid_compose_document")?;
        if let Some(includes) = doc.get("include") {
            for include in includes.as_array().ok_or("unsupported_compose_include")? {
                let s = include.as_str().ok_or("unsupported_compose_include")?;
                let child = Path::new(s);
                if s.is_empty()
                    || s.contains('$')
                    || child
                        .components()
                        .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
                {
                    return Err("unsupported_compose_include".into());
                }
                pending.push(dir.join(child));
            }
        }
        if let Some(services) = doc.get("services") {
            for service in services
                .as_object()
                .ok_or("invalid_compose_services")?
                .values()
            {
                let body = service.as_object().ok_or("invalid_compose_service")?;
                if body.contains_key("extends") {
                    return Err("unsupported_compose_extends".into());
                }
                if let Some(image) = body.get("image") {
                    let image = image
                        .as_str()
                        .filter(|s| !s.contains('$'))
                        .ok_or("unresolved_compose_image")?;
                    if image.split_once('@').is_some_and(|(_, d)| digest(d)) {
                        managed.insert(repository(image));
                    }
                }
            }
        }
        if environments.insert(dir.to_owned()) {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if name == ".env" || name.starts_with(".env.") || name.ends_with(".env") {
                    collect(&read(root, &entry.path())?, protected);
                }
            }
        }
    }
    Ok(())
}

pub(super) fn runtime(host: &str) -> Result<(Names, Option<String>)> {
    let mut set = Names::new();
    let mut code = None;
    if host == "main" {
        let root = Path::new("/etc/homelab-mira");
        for name in ["browser.json", "code.json", "runtime.json"] {
            let text = read(root, &root.join(name))?;
            let v: Value = serde_json::from_str(&text)?;
            if !v.is_object()
                || name != "runtime.json" && !v["imageId"].as_str().is_some_and(digest)
            {
                return Err("missing_mira_configuration".into());
            }
            collect(&text, &mut set);
            if name == "code.json" {
                code = v["imageId"].as_str().map(str::to_owned);
            }
        }
    }
    Ok((set, code))
}
// The release journal writes `updatedAt` as seconds since the epoch.
fn complete(root: &Path, dir: &Path, id: &str) -> Result<Option<f64>> {
    let intent = dir.join("intent.json");
    let status = dir.join("status.json");
    if !intent.try_exists()? || !status.try_exists()? {
        return Ok(None);
    }
    let i: Value = serde_json::from_str(&read(root, &intent)?)?;
    let s: Value = serde_json::from_str(&read(root, &status)?)?;
    if s["id"] != id
        || i["id"] != id
        || s["requestHash"] != json_hash(&i)?
        || s["state"] != "succeeded"
        || s["phase"] != "complete"
        || s["migrationStarted"] != true
        || !s["version"].is_string()
        || s["version"] != i["release"]["version"]
        || !s["revision"].is_string()
        || s["revision"] != i["release"]["revision"]
    {
        return Ok(None);
    }
    Ok(Some(
        s["updatedAt"].as_f64().ok_or("invalid_receipt_timestamp")?,
    ))
}
pub(super) fn deployments(protected: &mut Names) -> Result<()> {
    let root = Path::new("/var/lib/homelab-releases");
    let mut retained = Vec::new();
    let mut latest: Option<(f64, PathBuf)> = None;
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.len() != 36
            || !name
                .bytes()
                .all(|b| b == b'-' || b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            continue;
        }
        let path = entry.path();
        if !entry.file_type()?.is_dir() {
            return Err("unexpected_release_entry".into());
        }
        if let Some(when) = complete(root, &path, &name)? {
            let release = (when, path);
            if latest.as_ref().is_none_or(|old| old < &release) {
                latest = Some(release);
            }
        } else {
            retained.push(path);
        }
    }
    if let Some((_, dir)) = latest {
        retained.push(dir);
    }
    for dir in retained {
        for name in [
            "intent.json",
            "status.json",
            "compose.before",
            "browser.before",
            "code.before",
        ] {
            let path = dir.join(name);
            if path.try_exists()? {
                collect(&read(root, &path)?, protected);
            }
        }
    }
    Ok(())
}
