use super::*;
use serde::Deserialize;
use serde_json::json;
use std::fs::File;

const AUTH: Image = Image {
    local: "homelab-release/auth:built",
    package: "auth",
    roles: &["auth"],
    entrypoint: "homelab-auth",
    user: "1000:1000",
};
const MAIN: Image = Image {
    local: "homelab-release/homelab:built",
    package: "dashboard",
    roles: &["dashboard", "mira", "mira-browser"],
    entrypoint: "homelab-backend",
    user: "1000:1000",
};
const CHECK: Image = Image {
    local: "homelab-release/code-check:built",
    package: "code-check",
    roles: &["daytona-check"],
    entrypoint: "/opt/homelab/check",
    user: "65534:65534",
};
const PROXY: Image = Image {
    local: "homelab-release/mira-browser-proxy:built",
    package: "mira-browser-proxy",
    roles: &["mira-browser-proxy"],
    entrypoint: "/usr/local/bin/mira-egress",
    user: "0:0",
};
struct Image {
    local: &'static str,
    package: &'static str,
    roles: &'static [&'static str],
    user: &'static str,
    entrypoint: &'static str,
}
struct Built {
    spec: &'static Image,
    labels: Value,
    tag: String,
    config: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Saved {
    config: String,
    repo_tags: Option<Vec<String>>,
}
fn entry<T>(
    archive: &Path,
    member: &Path,
    limit: u64,
    read: impl FnOnce(tar::Entry<'_, File>) -> Result<T>,
) -> Result<T> {
    let mut tar = tar::Archive::new(File::open(archive)?);
    for entry in tar.entries_with_seek()? {
        let entry = entry?;
        if entry.path()?.as_ref() == member {
            if !entry.header().entry_type().is_file() || entry.size() > limit {
                return Err("Invalid member in saved image.".into());
            }
            return read(entry);
        }
    }
    Err("Missing member in saved image.".into())
}
fn saved_config(archive: &Path, local: &str) -> Result<String> {
    let records: Vec<Saved> =
        entry(archive, Path::new("manifest.json"), 8 << 20, |file| {
            Ok(serde_json::from_reader(file)?)
        })?;
    let item = records
        .into_iter()
        .find(|i| {
            i.repo_tags
                .as_ref()
                .is_some_and(|tags| tags.iter().any(|s| s == local))
        })
        .ok_or("Image tag missing from saved archive.")?;
    let hash = entry(archive, Path::new(&item.config), 32 << 20, |file| {
        Ok(sum(file)?)
    })?;
    Ok(format!("sha256:{hash}"))
}
async fn verify(r: &Release, repo: &str, spec: &'static Image) -> Result<Built> {
    let native = read_json("docker", &["image", "inspect", spec.local]).await?;
    let config = &native[0]["Config"];
    let labels = &config["Labels"];
    if config["User"] != spec.user
        || config["Entrypoint"] != json!([spec.entrypoint])
        || labels["org.opencontainers.image.version"] != r.version
        || labels["org.opencontainers.image.revision"] != r.revision
        || !labels["org.opencontainers.image.source"]
            .as_str()
            .is_some_and(|v| {
                v.eq_ignore_ascii_case(&format!("https://github.com/{repo}"))
            })
    {
        return Err("Built image identity does not match the release.".into());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("image.tar");
    run("docker", &["save", "--output", arg(&path)?, spec.local]).await?;
    Ok(Built {
        spec,
        labels: labels.clone(),
        tag: format!("ghcr.io/{repo}/{}:{}", spec.package, r.version),
        config: saved_config(&path, spec.local)?,
    })
}
async fn manifest(tag: &str, attempts: u32) -> Result<Option<Value>> {
    for attempt in 0..attempts {
        let result = output("docker", &["manifest", "inspect", tag]).await?;
        if result.status.success() {
            return Ok(Some(json(&result.stdout)?));
        }
        let reason = String::from_utf8_lossy(&result.stderr);
        if !["manifest unknown", "no such manifest", "NAME_UNKNOWN"]
            .iter()
            .any(|s| reason.contains(s))
        {
            return Err("Cannot confirm image registry state.".into());
        }
        if attempt + 1 < attempts {
            tokio::time::sleep(Duration::from_secs(1 << attempt)).await;
        }
    }
    Ok(None)
}
async fn push(image: &Built) -> Result<Vec<Value>> {
    let remote = match manifest(&image.tag, 1).await? {
        Some(remote) => remote,
        None => {
            run("docker", &["tag", image.spec.local, &image.tag]).await?;
            run("docker", &["push", &image.tag]).await?;
            manifest(&image.tag, 6)
                .await?
                .ok_or("Pushed manifest is not yet visible.")?
        }
    };
    if remote["config"]["digest"] != image.config {
        return Err("Published release image config differs.".into());
    }
    run("docker", &["pull", &image.tag]).await?;
    let pulled = read_json("docker", &["image", "inspect", &image.tag]).await?;
    let repo = image.tag.rsplit_once(':').ok_or("Invalid registry tag.")?.0;
    let refs = pulled[0]["RepoDigests"]
        .as_array()
        .ok_or("Missing image digests.")?;
    for value in refs {
        let Some((package, digest)) = value.as_str().and_then(|s| s.split_once('@'))
        else {
            continue;
        };
        if repo != package || !digest.strip_prefix("sha256:").is_some_and(|h| hex(h, 64))
        {
            continue;
        }
        // A mutable tag can move between inspect and pull. Bind the release only to
        // a registry digest whose immutable manifest contains the verified config.
        if manifest(value.as_str().unwrap(), 1)
            .await?
            .is_some_and(|r| r["config"]["digest"] == image.config)
        {
            return Ok(image.spec.roles.iter().map(|role|json!({"app":role,"tag":image.tag,"reference":format!("{}@{digest}",image.tag)})).collect());
        }
    }
    Err("Pulled digest does not refer to the qualified release image.".into())
}
fn fingerprint<'a>(labels: &'a Value, key: &str) -> Result<&'a str> {
    labels[key]
        .as_str()
        .filter(|s| hex(s, 64))
        .ok_or_else(|| "Missing schema fingerprint.".into())
}

pub(super) async fn publish(r: &Release) -> Result<()> {
    let repo = env::var("GH_REPO")?.to_ascii_lowercase();
    if repo.split('/').count() != 2
        || !repo.split('/').all(|s| {
            !s.is_empty()
                && s.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || b"-._".contains(&b)
                })
        })
    {
        return Err("Invalid GitHub repository.".into());
    }
    let attempt = env::var("GITHUB_RUN_ATTEMPT")?;
    if !digits(&attempt) {
        return Err("Invalid release attempt.".into());
    }
    let auth = verify(r, &repo, &AUTH).await?;
    let dashboard = verify(r, &repo, &MAIN).await?;
    let check = verify(r, &repo, &CHECK).await?;
    let proxy = verify(r, &repo, &PROXY).await?;
    let auth_schema = fingerprint(&auth.labels, "io.homelab.auth-schema")?;
    let dashboard_schema = fingerprint(&dashboard.labels, "io.homelab.dashboard-schema")?;
    let mut auth_images = push(&auth).await?;
    let main_images = push(&dashboard).await?;
    let mut browser_images = vec![main_images[2].clone()];
    browser_images.extend(push(&proxy).await?);
    auth_images.extend(main_images[..2].iter().cloned());
    for (file, evidence, images) in [
        ("container-images.json", "release", auth_images),
        ("browser-image.json", "browser", browser_images),
        ("daytona-image.json", "daytona", push(&check).await?),
    ] {
        let mut doc = json!({"version":r.version,"revision":r.revision,"platform":"linux/amd64","images":images});
        if evidence == "release" {
            doc["dashboardSchema"] = json!(dashboard_schema);
            doc["authSchema"] = json!(auth_schema);
        }
        let text = serde_json::to_string_pretty(&doc)? + "\n";
        fs::write(file, &text)?;
        fs::write(format!("{evidence}-manifest-{attempt}.json"), text)?;
        run("gh", &["release", "upload", &r.tag, file, "--clobber"]).await?;
    }
    Ok(())
}
