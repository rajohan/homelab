mod client;
mod reference;
use crate::{
    Error,
    ops::{http::failed, updates::regex},
};
use client::{Reader, Response, digest};
use reference::{Source, Tag, tag};
use serde_json::{Value, json};

// GHCR lists every tag, including per-commit builds. Keep the request budget
// bounded and require the last page before choosing a version.
const GHCR_PAGE_SIZE: usize = 1_000;

async fn discover(
    reader: &mut Reader<'_>,
    installed: &str,
    current: Tag,
) -> Result<String, Error> {
    let hub = reader.source.hub;
    let mut selected = current.version.clone();
    let mut chosen = installed.to_owned();
    let mut after = String::new();
    for page in 1..=if hub { 5 } else { 20 } {
        let r = if hub {
            reader.read("hub", &page.to_string()).await?
        } else {
            reader.read("tags", &after).await?
        };
        let tags = if hub {
            let items = r.body["results"]
                .as_array()
                .filter(|v| v.len() <= 100)
                .ok_or_else(failed)?;
            items
                .iter()
                .map(|row| row["name"].as_str().ok_or_else(failed))
                .collect::<Result<Vec<_>, Error>>()?
        } else {
            match &r.body["tags"] {
                Value::Array(v) if v.len() <= GHCR_PAGE_SIZE => v
                    .iter()
                    .map(|row| row.as_str().ok_or_else(failed))
                    .collect::<Result<Vec<_>, Error>>()?,
                Value::Null if r.body.get("tags").is_some() => vec![],
                _ => return Err(failed()),
            }
        };
        for &candidate in &tags {
            if candidate.len() > 128 {
                return Err(failed());
            }
            if let Some(v) = tag(candidate)
                && v.prefix == current.prefix
                && v.flavor == current.flavor
                && v.version > selected
            {
                selected = v.version;
                chosen = candidate.to_string();
            }
        }
        if hub {
            match r.body.get("next") {
                Some(Value::Null) => return Ok(chosen),
                Some(Value::String(_)) if chosen != installed => return Ok(chosen),
                Some(Value::String(_)) if !tags.is_empty() => (),
                _ => return Err(failed()),
            }
        } else if !r.more {
            return Ok(chosen);
        }
        let next = tags.last().copied().ok_or_else(failed)?;
        if after == next {
            return Err(failed());
        }
        after = next.into();
    }
    Err(failed())
}
struct Manifest {
    config: String,
    platform: Option<String>,
}
async fn resolve_platform(
    reader: &mut Reader<'_>,
    top: &Response,
    id: Option<String>,
    platform: &Value,
) -> Result<Manifest, Error> {
    let (manifest, d) = if let Some(entries) = top.body.get("manifests") {
        let list = entries
            .as_array()
            .filter(|v| v.len() <= 100)
            .ok_or_else(failed)?;
        if list
            .iter()
            .any(|entry| !entry["digest"].as_str().is_some_and(digest))
        {
            return Err(failed());
        }
        let mut candidates = list.iter().filter(|entry| {
            entry["platform"]["os"] == platform["os"]
                && entry["platform"]["architecture"] == platform["architecture"]
                && entry["platform"]["variant"].as_str().unwrap_or("")
                    == platform["variant"].as_str().unwrap_or("")
        });
        let child = candidates.next().ok_or_else(failed)?["digest"]
            .as_str()
            .unwrap();
        if candidates.next().is_some() {
            return Err(failed());
        }
        (
            reader.read("manifests", child).await?.body,
            Some(child.to_owned()),
        )
    } else {
        (top.body.clone(), id)
    };
    let config = manifest["config"]["digest"]
        .as_str()
        .filter(|s| digest(s))
        .ok_or_else(failed)?;
    Ok(Manifest {
        config: config.to_string(),
        platform: d,
    })
}
enum Identity {
    Index,
    Manifest,
    Config,
}
// An absent OCI version label is distinct from a failed read or malformed label:
// only successfully observed absence qualifies both sides for digest-only updates.
async fn label(reader: &mut Reader<'_>, identity: &str) -> Result<Option<String>, Error> {
    let d = reader.read("blobs", identity).await?.body;
    let config = d["config"].as_object().ok_or_else(failed)?;
    let labels = config.get("Labels");
    if labels.is_some_and(|v| !v.is_null() && !v.is_object()) {
        return Err(failed());
    }
    let v = labels.and_then(|m| m.get("org.opencontainers.image.version"));
    if v.is_none_or(Value::is_null) || v.is_some_and(|v| v == "") {
        return Ok(None);
    }
    let s = v.and_then(Value::as_str).ok_or_else(failed)?;
    if reader.source.repo.starts_with("linuxserver/")
        && regex!(r"^v?[0-9]+\.[0-9]+\.[0-9]+-ls[0-9]+$").is_match(s)
    {
        return Ok(Some(s.trim_start_matches('v').into()));
    }
    tag(s)
        .map(|t| Some(t.version.to_string()))
        .ok_or_else(failed)
}
pub(super) async fn update(item: &Value) -> Result<Value, Error> {
    let image = item["image"].as_str().ok_or_else(failed)?;
    let stored = Source::parse(image, None).ok_or_else(failed)?;
    let source = Source::parse(image, item["imageTag"].as_str()).ok_or_else(failed)?;
    let platform = &item["platform"];
    if !platform["os"].is_string() || !platform["architecture"].is_string() {
        return Err(failed());
    }
    let installed = item["installed"]
        .as_str()
        .filter(|s| digest(s))
        .ok_or_else(failed)?;
    let mut reader = Reader::new(&source);
    let mut chosen = if item["imageTag"].is_null()
        && let Some(current) = tag(&source.tag)
    {
        discover(&mut reader, &source.tag, current).await?
    } else {
        source.tag.clone()
    };
    let top = reader.read("manifests", &chosen).await?;
    let manifest =
        resolve_platform(&mut reader, &top, top.digest.clone(), platform).await?;
    let (local, kind) = if installed == manifest.config {
        (installed.to_owned(), Identity::Config)
    } else if Some(installed) == manifest.platform.as_deref() {
        (manifest.config.clone(), Identity::Manifest)
    } else if Some(installed) == top.digest.as_deref() {
        (manifest.config.clone(), Identity::Index)
    } else if reader.read("blobs", installed).await.ok().is_some_and(|b| {
        b.body["os"] == platform["os"]
            && b.body["architecture"] == platform["architecture"]
            && b.body["config"].is_object()
    }) {
        (installed.to_owned(), Identity::Config)
    } else {
        let old = reader.read("manifests", installed).await?;
        let p =
            resolve_platform(&mut reader, &old, Some(installed.into()), platform).await?;
        (
            p.config,
            if old.body.get("manifests").is_some() {
                Identity::Index
            } else {
                Identity::Manifest
            },
        )
    };
    let image_id = match kind {
        Identity::Index => top.digest.as_ref(),
        Identity::Manifest => manifest.platform.as_ref(),
        Identity::Config => Some(&manifest.config),
    }
    .ok_or_else(failed)?;
    let pull = if matches!(kind, Identity::Manifest) {
        &manifest.platform
    } else {
        &top.digest
    };
    let linux = source.repo.starts_with("linuxserver/");
    let local_tag = tag(&stored.tag).map(|t| t.version.to_string());
    let remote_tag = tag(&chosen).map(|t| t.version.to_string());
    let original_label = if local_tag.is_none() || linux {
        label(&mut reader, &local).await.ok()
    } else {
        None
    };
    let new_label = if remote_tag.is_none() || linux {
        label(&mut reader, &manifest.config).await.ok()
    } else {
        None
    };
    let digest_only = stored.tag == "latest"
        && chosen == "latest"
        && original_label == Some(None)
        && new_label == Some(None);
    let from = original_label.flatten().or(local_tag);
    let to = new_label.flatten().or(remote_tag);
    let current = local == manifest.config;
    if !current
        && chosen == "latest"
        && let (Some(ver), Some(expected)) = (&to, &top.digest)
    {
        let numeric = regex!(r"-ls[0-9]+$").replace(ver, "");
        for alias in [numeric.to_string(), format!("v{numeric}")] {
            if reader
                .read("manifests", &alias)
                .await
                .ok()
                .is_some_and(|r| r.digest.as_ref() == Some(expected))
            {
                chosen = alias;
                break;
            }
        }
    }
    let mut data = json!({"available":image_id,"availableImage":source.pin(&chosen,pull.as_deref()),"status":if current{"current"}else{"available"},"candidateVerified":true});
    if image.contains('@') {
        data["pinned"] = true.into();
        if item.get("pinned").is_none() {
            data["held"] = false.into();
        }
    }
    if let Some(v) = from {
        data["installedVersion"] = v.into();
    }
    if let Some(v) = to {
        data["availableVersion"] = v.into();
    }
    if digest_only {
        data["digestOnly"] = true.into();
    }
    Ok(data)
}
