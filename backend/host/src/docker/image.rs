use super::{Mode, Result, engine::docker};
use regex::Regex;
use std::sync::LazyLock;

pub(super) fn repository(reference: &str) -> String {
    let name = reference.split('@').next().unwrap_or("");
    let name = if name
        .rsplit('/')
        .next()
        .is_some_and(|last| last.contains(':'))
    {
        name.rsplit_once(':').map_or(name, |v| v.0)
    } else {
        name
    };
    if let Some((registry, _)) = name.split_once('/')
        && (registry.contains(['.', ':']) || registry == "localhost")
        && !matches!(
            registry,
            "registry-1.docker.io" | "index.docker.io" | "docker.io"
        )
    {
        return name.into();
    }
    let name = ["registry-1.docker.io/", "index.docker.io/", "docker.io/"]
        .iter()
        .find_map(|p| name.strip_prefix(p))
        .unwrap_or(name);
    if name.contains('/') {
        format!("docker.io/{name}")
    } else {
        format!("docker.io/library/{name}")
    }
}

pub(super) fn validate(old: &str, new: &str) -> Result<()> {
    static PIN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\A(?:docker\.io|ghcr\.io)/(?:[a-z0-9][a-z0-9_.-]*/)*[a-z0-9][a-z0-9_.-]*:[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}@sha256:[0-9a-f]{64}\z").unwrap()
    });
    if new.len() > 300
        || !PIN.is_match(new)
        || old.len() > 300
        || repository(old) != repository(new)
    {
        return Err("invalid_container_update".into());
    }
    Ok(())
}

type Version = [u64; 4];
async fn version(reference: &str, digest: &str) -> Result<(Option<Version>, bool)> {
    static STABLE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\Av?([0-9]+)\.([0-9]+)\.([0-9]+)(?:-(?:alpine|bookworm|bullseye|trixie|slim)[0-9.-]*)?\z").unwrap()
    });
    static LS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\Av?([0-9]+)\.([0-9]+)\.([0-9]+)-ls([0-9]+)\z").unwrap()
    });
    let parts = |s: &str| -> Option<Version> {
        let caps = STABLE.captures(s).or_else(|| {
            repository(reference)
                .starts_with("docker.io/linuxserver/")
                .then(|| LS.captures(s))
                .flatten()
        })?;
        Some([
            caps[1].parse().ok()?,
            caps[2].parse().ok()?,
            caps[3].parse().ok()?,
            caps.get(4).map_or(Some(0), |v| v.as_str().parse().ok())?,
        ])
    };
    let label:Option<String>=serde_json::from_str(&docker(&["image","inspect","--format",r#"{{if .Config.Labels}}{{json (index .Config.Labels "org.opencontainers.image.version")}}{{else}}null{{end}}"#,digest],30).await?)?;
    let base = reference.split('@').next().unwrap_or("");
    let tag = base
        .rsplit('/')
        .next()
        .and_then(|s| s.split_once(':'))
        .map_or("latest", |v| v.1);
    let tagged = parts(tag);
    let labelled = label.as_deref().and_then(parts);
    if tagged.zip(labelled).is_some_and(|(a, b)| a[..3] != b[..3]) {
        return Err("conflicting_image_version".into());
    }
    Ok((
        labelled.or(tagged),
        tag == "latest" && label.as_deref().unwrap_or("").is_empty(),
    ))
}

pub(super) async fn confirm(
    mode: Mode,
    tag: Option<&str>,
    item: &super::Item,
) -> Result<()> {
    if mode == Mode::Manual {
        return Ok(());
    }
    let (old, unversioned) = version(&item.image, &item.installed).await?;
    let (new, new_unversioned) = version(&item.available_image, &item.available).await?;
    let eligible = match mode {
        Mode::Digest => {
            unversioned && new_unversioned && tag.unwrap_or("latest") == "latest"
        }
        Mode::Automatic => old.zip(new).is_some_and(|(a, b)| a[0] == b[0] && b >= a),
        Mode::Manual => true,
    };
    if eligible {
        Ok(())
    } else {
        Err("image_change_requires_manual_confirmation".into())
    }
}
