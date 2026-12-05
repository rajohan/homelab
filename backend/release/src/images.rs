use super::*;
use serde_json::json;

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
    roles: &["code-check"],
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
    manifest: String,
}

async fn verify(
    r: &Release,
    repo: &str,
    spec: &'static Image,
    metadata: &Value,
) -> Result<Built> {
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
    let digest = metadata["containerimage.digest"]
        .as_str()
        .filter(|id| id.strip_prefix("sha256:").is_some_and(|h| hex(h, 64)))
        .ok_or("BuildKit did not report a release manifest digest.")?;
    Ok(Built {
        spec,
        labels: labels.clone(),
        tag: format!("ghcr.io/{repo}/{}:{}", spec.package, r.version),
        manifest: digest.to_owned(),
    })
}
async fn manifest(tag: &str, attempts: u32) -> Result<Option<String>> {
    for attempt in 0..attempts {
        let result =
            output("docker", &["buildx", "imagetools", "inspect", "--raw", tag]).await?;
        if result.status.success() {
            return Ok(Some(format!("sha256:{}", sum(result.stdout.as_slice())?)));
        }
        let reason = String::from_utf8_lossy(&result.stderr);
        if reason.trim().strip_prefix("ERROR: ") != Some(&format!("{tag}: not found"))
            && !["manifest unknown", "no such manifest", "NAME_UNKNOWN"]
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
    if remote != image.manifest {
        return Err(format!(
            "Manifest mismatch for {}: BuildKit reported {}, registry returned {remote}.",
            image.tag, image.manifest
        )
        .into());
    }
    let repo = image.tag.rsplit_once(':').ok_or("Invalid registry tag.")?.0;
    let reference = format!("{repo}@{remote}");
    if manifest(&reference, 6).await?.as_ref() != Some(&remote) {
        return Err(format!(
            "Cannot confirm the immutable release manifest for {}.",
            image.tag
        )
        .into());
    }
    let published = read_json(
        "docker",
        &[
            "buildx",
            "imagetools",
            "inspect",
            "--format",
            "{{json .Image}}",
            &reference,
        ],
    )
    .await?;
    let config = &published["config"];
    if published["os"] != "linux"
        || published["architecture"] != "amd64"
        || config["User"] != image.spec.user
        || config["Entrypoint"] != json!([image.spec.entrypoint])
        || config["Labels"] != image.labels
    {
        return Err(format!(
            "Published configuration does not match the qualified {} image.",
            image.spec.package
        )
        .into());
    }
    Ok(image.spec.roles.iter().map(|role|json!({"app":role,"tag":image.tag,"reference":format!("{}@{remote}",image.tag)})).collect())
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
    let builds: Value = serde_json::from_str(&env::var("BUILD_METADATA")?)?;
    let (auth, dashboard, check, proxy) = tokio::try_join!(
        verify(r, &repo, &AUTH, &builds["auth"]),
        verify(r, &repo, &MAIN, &builds["dashboard"]),
        verify(r, &repo, &CHECK, &builds["code-check"]),
        verify(r, &repo, &PROXY, &builds["proxy"])
    )?;
    let auth_schema = fingerprint(&auth.labels, "io.homelab.auth-schema")?;
    let dashboard_schema = fingerprint(&dashboard.labels, "io.homelab.dashboard-schema")?;
    let (mut auth_images, main_images, check_images, proxy_images) =
        tokio::try_join!(push(&auth), push(&dashboard), push(&check), push(&proxy))?;
    let mut browser_images = vec![main_images[2].clone()];
    browser_images.extend(proxy_images);
    auth_images.extend(main_images[..2].iter().cloned());
    // 1.0.1 requires the original asset, role and workflow evidence to deploy this release.
    // Both documents describe the same verified digest from the single push above.
    let mut legacy_check_images = check_images.clone();
    for image in &mut legacy_check_images {
        image["app"] = json!("daytona-check");
    }
    let mut assets = Vec::new();
    for (file, evidence, images) in [
        ("container-images.json", "release", auth_images),
        ("browser-image.json", "browser", browser_images),
        ("code-check-image.json", "code-check", check_images),
        ("daytona-image.json", "daytona", legacy_check_images),
    ] {
        let mut doc = json!({"version":r.version,"revision":r.revision,"platform":"linux/amd64","images":images});
        if evidence == "release" {
            doc["dashboardSchema"] = json!(dashboard_schema);
            doc["authSchema"] = json!(auth_schema);
        }
        let text = serde_json::to_string_pretty(&doc)? + "\n";
        fs::write(file, &text)?;
        fs::write(format!("{evidence}-manifest-{attempt}.json"), text)?;
        assets.push(PathBuf::from(file));
    }
    publish_assets(r, &assets).await
}
