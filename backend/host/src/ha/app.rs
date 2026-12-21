//! Homelab's own Home Assistant app: Grafana Alloy sending selected HAOS journal logs
//! to Loki. Its files are `deploy/home-assistant/alloy-app` in the repository and part
//! of this tool, and Home Assistant builds the app's image from them. The image carries
//! the revision of the files it was built from, so the app is current when the running
//! image has this release's revision.
use super::{
    Guest, Session,
    update::{rejected, start_once},
    valid_version,
};
use crate::{Result, digest::bytes_hash};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::{Instant, sleep_until};

pub(super) const ID: &str = "ha:app:homelab-alloy";
const NAME: &str = "Homelab Alloy Logs";
const SLUG: &str = "local_homelab_alloy";
const CONTAINER: &str = "app_local_homelab_alloy";
const DIRECTORY: &str = "/mnt/data/supervisor/apps/local/homelab_alloy";
const STAGE: &str = "/mnt/data/supervisor/tmp/homelab-alloy-app";
const DOCKERFILE: &[u8] =
    include_bytes!("../../../../deploy/home-assistant/alloy-app/Dockerfile");
const CONFIG: &[u8] =
    include_bytes!("../../../../deploy/home-assistant/alloy-app/config.yaml");
const ALLOY: &[u8] =
    include_bytes!("../../../../deploy/home-assistant/alloy-app/config.alloy");
const RUN: &[u8] = include_bytes!("../../../../deploy/home-assistant/alloy-app/run.sh");

/// The files of this release as Home Assistant gets them, and what they build.
struct Release {
    /// The Alloy release the Dockerfile names, which is the app's version.
    version: String,
    /// The SHA-256 of the files the image is built from.
    revision: String,
    files: Vec<(&'static str, &'static str, Vec<u8>)>,
}
impl Release {
    fn label(&self) -> String {
        format!("{}+{}", self.version, &self.revision[..8])
    }

    async fn files_match(&self, session: &Session) -> Result<bool> {
        let mut args = vec!["/bin/sh", "-c", CHECK, "ha-app", DIRECTORY];
        let hashes = self
            .files
            .iter()
            .map(|(_, _, body)| bytes_hash(body))
            .collect::<Vec<_>>();
        for ((name, _, _), hash) in self.files.iter().zip(&hashes) {
            args.extend([*name, hash]);
        }
        Ok(session.guest(&args).await?.trim() == "verified")
    }
}
fn release() -> Result<Release> {
    let docker = std::str::from_utf8(DOCKERFILE)?;
    let (version, digest) = docker
        .lines()
        .next()
        .and_then(|l| l.strip_prefix("FROM grafana/alloy:v"))
        .and_then(|l| l.split_once("@sha256:"))
        .ok_or("invalid_ha_app_image")?;
    if version.split('.').count() != 3
        || !version
            .split('.')
            .all(|p| p.bytes().all(|b| b.is_ascii_digit()) && !p.is_empty())
        || !super::card::digest(digest)
    {
        return Err("invalid_ha_app_image".into());
    }
    let config = [format!("version: \"{version}\"\n").as_bytes(), CONFIG].concat();
    let mut built = Vec::new();
    for file in [DOCKERFILE, &config, ALLOY, RUN] {
        built.extend((file.len() as u64).to_be_bytes());
        built.extend(file);
    }
    let revision = bytes_hash(&built);
    let build = format!("args:\n  HOMELAB_REVISION: \"{revision}\"\n").into_bytes();
    Ok(Release {
        version: version.to_owned(),
        revision,
        files: vec![
            ("Dockerfile", "444", DOCKERFILE.to_vec()),
            ("config.yaml", "444", config),
            ("build.yaml", "444", build),
            ("config.alloy", "444", ALLOY.to_vec()),
            ("run.sh", "555", RUN.to_vec()),
        ],
    })
}

/// The app as Supervisor and Docker report it.
#[derive(PartialEq)]
struct Installed {
    version: String,
    state: String,
    /// The image Supervisor built for this version, and the revision of the files it was
    /// built from. A stopped app keeps its image but may have no container.
    image: Option<String>,
    revision: Option<String>,
}
impl Installed {
    fn label(&self) -> String {
        match &self.revision {
            Some(r) => format!("{}+{}", self.version, &r[..8]),
            None => self.version.clone(),
        }
    }
}
/// The installed app, or `None` when Home Assistant has no such app installed.
async fn installed(session: &Session) -> Result<Option<Installed>> {
    let info = session.cli(&["apps", "info", SLUG]).await?;
    installed_from(session, &info).await
}
async fn installed_from(session: &Session, info: &Value) -> Result<Option<Installed>> {
    let Some(version) = info["version"].as_str().filter(|v| valid_version(v)) else {
        return Ok(None);
    };
    if info["slug"] != SLUG {
        return Err("ha_app_changed".into());
    }
    let state = info["state"].as_str().ok_or("ha_app_changed")?.to_owned();
    // Supervisor tags a local app's image `local/<arch>-addon-<name>:<version>`.
    let reference = format!("reference=local/*-addon-{}:{version}", &SLUG[6..]);
    let images = session
        .guest(&[
            "/usr/bin/docker",
            "image",
            "ls",
            "--no-trunc",
            "--filter",
            &reference,
            "--format",
            "{{.ID}}",
        ])
        .await?;
    let (image, revision) = match images.split_whitespace().collect::<Vec<_>>()[..] {
        [] => (None, None),
        [id] if id.starts_with("sha256:") => {
            let label = session
                .guest(&[
                    "/usr/bin/docker",
                    "image",
                    "inspect",
                    "--format",
                    "{{index .Config.Labels \"homelab.revision\"}}",
                    id,
                ])
                .await?;
            let label = label.trim();
            (
                Some(id.to_owned()),
                super::card::digest(label).then(|| label.to_owned()),
            )
        }
        _ => return Err("ha_app_changed".into()),
    };
    // A running app counts as built from these files only when its container runs that
    // image.
    let revision = if state == "started" {
        let container = session
            .guest(&[
                "/usr/bin/docker",
                "inspect",
                "--format",
                "{{.Image}}",
                CONTAINER,
            ])
            .await
            .ok()
            .map(|out| out.trim().to_owned());
        revision.filter(|_| container.is_some() && container == image)
    } else {
        revision
    };
    Ok(Some(Installed {
        version: version.to_owned(),
        state,
        image,
        revision,
    }))
}

pub(super) async fn observe(session: &Session) -> Option<Value> {
    let mut item = json!({"id":ID,"name":NAME,"kind":"application","installed":"Unknown","available":null,"status":"unknown","candidateVerified":false});
    match (release(), installed(session).await) {
        (_, Ok(None)) => return None,
        (Ok(release), Ok(Some(app))) => {
            item["installed"] = app.label().into();
            item["available"] = release.label().into();
            item["status"] = if app.revision.as_deref() == Some(&release.revision) {
                "current"
            } else {
                "available"
            }
            .into();
            item["candidateVerified"] = true.into();
            item["availableChecksum"] = release.revision.into();
        }
        _ => {}
    }
    Some(item)
}

// The guest owns the filesystem. Every file arrives as its own argument with its mode
// and SHA-256, is checked in a staging directory and only then moved into the app.
const WRITE: &str = r#"
set -eu
directory=$1; stage=$2
shift 2
[ -d "$directory" ] && [ ! -L "$directory" ] || exit 1
rm -rf "$stage"
mkdir -m 0755 "$stage"
trap 'rm -rf "$stage"' EXIT
names=
while [ $# -gt 0 ]; do
    name=$1; mode=$2; body=$3; sum=$4
    shift 4
    printf '%s' "$body" | base64 -d > "$stage/$name"
    got=$(sha256sum "$stage/$name")
    [ "${got%% *}" = "$sum" ] || exit 1
    chmod "$mode" "$stage/$name"
    names="$names $name"
done
sync
for name in $names; do
    mv -f "$stage/$name" "$directory/$name"
done
sync
"#;

const CHECK: &str = r#"
set -eu
directory=$1; shift
[ -d "$directory" ] && [ ! -L "$directory" ] || exit 1
while [ $# -gt 0 ]; do
    file=$directory/$1
    [ -f "$file" ] && [ ! -L "$file" ] || exit 0
    got=$(sha256sum "$file")
    [ "${got%% *}" = "$2" ] || exit 0
    shift 2
done
echo verified
"#;

fn ready(info: &Value, release: &Release, rebuild: bool) -> bool {
    info["available"] == true
        && info["version_latest"] == release.version
        && info["update_available"] == !rebuild
}

/// The CLI can time out while Supervisor is still refreshing other repositories.
/// Poll only for a new offer. A cached offer or a same-version rebuild cannot
/// prove that Supervisor read changed files after a lost reply.
async fn confirm_store(
    session: impl Fn() -> Result<Session>,
    app: &Installed,
    release: &Release,
    previous: &Value,
    staged: bool,
) -> Result<&'static str> {
    let rebuild = app.version == release.version;
    if staged {
        let reload = session()?;
        reload.verify_guest().await?;
        if reload.cli(&["store", "reload"]).await.is_err()
            && (rebuild || previous["version_latest"] == release.version)
        {
            return Err("ha_app_store_unverified".into());
        }
    }
    loop {
        let check = session()?;
        check.verify_guest().await?;
        if let Ok(info) = check.cli(&["apps", "info", SLUG]).await {
            if info["slug"] != SLUG
                || !local(&info)
                || info["version"] != app.version
                || info["state"] != app.state
            {
                return Err("ha_app_candidate_changed".into());
            }
            if ready(&info, release, rebuild) {
                if installed_from(&check, &info).await?.as_ref() != Some(app)
                    || !release.files_match(&check).await?
                {
                    return Err("ha_app_candidate_changed".into());
                }
                return Ok(if rebuild { "rebuild" } else { "update" });
            }
            if info["version_latest"] != previous["version_latest"]
                && info["version_latest"] != release.version
            {
                return Err("ha_app_candidate_changed".into());
            }
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

/// Writes this release's files into the app and has Supervisor build and start the
/// image from them, as an update when the Alloy release changes and as a rebuild when
/// only the files do.
pub(super) async fn install(
    guest: Guest,
    installed: &str,
    available: &str,
    checksum: &str,
    automatic: bool,
) -> Result<Value> {
    let deadline = Instant::now() + Duration::from_secs(20 * 60);
    let session = || {
        Session::new(
            guest.clone(),
            deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_secs(60)),
        )
    };
    let release = release()?;
    let first = session()?;
    first.verify_guest().await?;
    let previous = first.cli(&["apps", "info", SLUG]).await?;
    let app = installed_from(&first, &previous)
        .await?
        .ok_or("ha_app_missing")?;
    let item = json!({"kind":"application","installed":installed,"available":available});
    if !local(&previous)
        || release.revision != checksum
        || release.label() != available
        || app.label() != installed
        || app.revision.as_deref() == Some(&release.revision)
        || !matches!(app.state.as_str(), "started" | "stopped")
        || automatic && !matches!(homelab_versions::change(&item), "minor" | "patch")
    {
        return Err("ha_app_candidate_changed".into());
    }
    first.verify_guest().await?;
    let staged = app.version == release.version
        || !ready(&previous, &release, false)
        || !release.files_match(&first).await?;
    if staged {
        let mut args = vec![
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            WRITE.to_owned(),
            "ha-app".to_owned(),
            DIRECTORY.to_owned(),
            STAGE.to_owned(),
        ];
        for (name, mode, body) in &release.files {
            args.extend([
                (*name).to_owned(),
                (*mode).to_owned(),
                STANDARD.encode(body),
                bytes_hash(body),
            ]);
        }
        first.verify_guest().await?;
        first
            .guest(&args.iter().map(String::as_str).collect::<Vec<_>>())
            .await?;
    }
    let command = tokio::time::timeout_at(
        deadline.min(Instant::now() + Duration::from_secs(180)),
        confirm_store(session, &app, &release, &previous, staged),
    )
    .await
    .map_err(|_| "ha_app_store_unverified")??;
    let pid = start_once(&session()?, &["apps", command, SLUG]).await?;
    while Instant::now() < deadline {
        sleep_until(deadline.min(Instant::now() + Duration::from_secs(6))).await;
        let Ok(check) = session() else { break };
        if check.verify_guest().await.is_ok()
            && let Ok(now) = installed_app(&check).await
            && now.version == release.version
            && now.revision.as_deref() == Some(&release.revision)
            && now.image.is_some()
            && now.image != app.image
            && now.state == app.state
            && (app.state == "stopped"
                || check
                    .cli(&["apps", "stats", SLUG])
                    .await
                    .is_ok_and(|s| s["memory_usage"].as_f64().is_some_and(|n| n > 0.0)))
            && check
                .cli(&["supervisor", "info"])
                .await
                .is_ok_and(|s| s["healthy"] == true)
        {
            let health = if app.state == "stopped" {
                "preserved-stopped"
            } else {
                "passed"
            };
            return Ok(json!({"installed":now.label(),"health":health}));
        }
        if let Some(id) = pid
            && let Ok(check) = session()
            && rejected(&check, id).await.unwrap_or(false)
        {
            return Err("ha_update_rejected".into());
        }
    }
    Err("ha_app_unverified".into())
}
async fn installed_app(session: &Session) -> Result<Installed> {
    installed(session)
        .await?
        .ok_or_else(|| "ha_app_missing".into())
}

/// Local apps need staged files before Supervisor can offer a new version.
pub(super) fn local(addon: &Value) -> bool {
    addon["repository"] == "local"
}
