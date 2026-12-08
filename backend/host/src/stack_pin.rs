mod document;
mod github;
use crate::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::Read,
    path::Path,
    sync::LazyLock,
    time::Duration,
};

const SPOOL: &str = "/var/spool/homelab-stack-pins";
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    repository: String,
    service: String,
    previous: String,
    image: String,
}

impl Receipt {
    fn pin(&self, image: &str) -> Result<String> {
        let registry = match (self.repository.as_str(), self.service.as_str()) {
            ("homelab-services", "aiometadata") => "ghcr.io/cedya77/aiometadata",
            ("homelab-services", "aiostreams") => "ghcr.io/viren070/aiostreams",
            ("homelab-services", "bitmagnet") => "ghcr.io/bitmagnet-io/bitmagnet",
            ("homelab-services", "comet") => "ghcr.io/g0ldyy/comet",
            ("homelab-services", "crosswatch") => "ghcr.io/cenodude/crosswatch",
            ("homelab-services", "flaresolverr") => "ghcr.io/thephaseless/byparr",
            ("homelab-services", "gluetun") => "docker.io/qmcgaw/gluetun",
            ("homelab-services", "gost") => "docker.io/gogost/gost",
            ("homelab-services", "jackett") => "docker.io/linuxserver/jackett",
            ("homelab-services", "mediaflow") => "docker.io/mhdzumair/mediaflow-proxy",
            ("homelab-services", "submaker") => "docker.io/xtremexq/submaker",
            ("homelab-services", "valkey-cache" | "valkey-submaker")
            | ("homelab-tools", "valkey-shlink") => "docker.io/valkey/valkey",
            ("homelab-tools", "it-tools") => "ghcr.io/sharevb/it-tools",
            ("homelab-tools", "openspeedtest") => "docker.io/openspeedtest/latest",
            ("homelab-tools", "shlink") => "docker.io/shlinkio/shlink",
            ("homelab-tools", "shlink-web") => "docker.io/shlinkio/shlink-web-client",
            _ => return Err("unregistered_public_service".into()),
        };
        static PIN: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"\A(?::(?:latest|v?[0-9]+(?:\.[0-9]+){1,3}(?:-(?:ls[0-9]+|alpine[0-9.]*|bookworm|bullseye|trixie|slim))?))?@sha256:[0-9a-f]{64}\z").unwrap()
        });
        if image.len() > 300 {
            return Err("invalid_public_pin".into());
        }
        let canonical =
            if image.starts_with("docker.io/") || image.starts_with("ghcr.io/") {
                image.to_owned()
            } else {
                format!("docker.io/{image}")
            };
        if !canonical
            .strip_prefix(registry)
            .is_some_and(|tail| PIN.is_match(tail))
        {
            return Err("invalid_public_pin".into());
        }
        Ok(canonical)
    }
    fn validated(mut self) -> Result<Self> {
        self.previous = self.pin(&self.previous)?;
        self.image = self.pin(&self.image)?;
        Ok(self)
    }
    fn read(path: &Path) -> Result<Self> {
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let file = options.open(path)?;
        let stat = file.metadata()?;
        if !stat.is_file() || stat.len() > 1024 {
            return Err("invalid_pin_receipt".into());
        }
        let mut body = Vec::new();
        file.take(1025).read_to_end(&mut body)?;
        if body.len() > 1024 {
            return Err("invalid_pin_receipt".into());
        }
        serde_json::from_slice::<Self>(&body)?.validated()
    }
}

fn directory() -> Result<File> {
    let path = Path::new(SPOOL);
    if path.canonicalize()? != path || !fs::symlink_metadata(path)?.is_dir() {
        return Err("invalid_pin_queue".into());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY);
    }
    Ok(options.open(path)?)
}

pub(crate) async fn publish() -> Result<()> {
    let dir = directory()?;
    dir.try_lock()?;
    static RECEIPT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\A[0-9]{20}-[a-f0-9]{16}\.(?:json|prepared)\z").unwrap()
    });
    let mut files = Vec::new();
    for entry in fs::read_dir(SPOOL)? {
        let path = entry?.path();
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| RECEIPT.is_match(n))
        {
            files.push(path);
        }
    }
    files.sort();
    let mut blocked = HashSet::new();
    let mut failure = false;
    let mut identified = false;
    for path in files {
        let receipt = Receipt::read(&path)?;
        let key = (receipt.repository.clone(), receipt.service.clone());
        if path.extension().is_some_and(|s| s == "prepared") {
            // A later verified update cannot skip its unverified predecessor.
            blocked.insert(key);
            if fs::symlink_metadata(&path)?
                .modified()?
                .elapsed()
                .unwrap_or_default()
                > Duration::from_secs(1800)
            {
                tracing::error!(
                    repository = %receipt.repository,
                    service = %receipt.service,
                    "Unverified stack pin requires inspection"
                );
                failure = true;
            }
            continue;
        }
        if blocked.contains(&key) {
            continue;
        }
        if !identified {
            github::require_mira().await?;
            identified = true;
        }
        if let Err(error) = github::publish(&receipt).await {
            tracing::warn!(
                repository = %key.0,
                service = %key.1,
                error = %error,
                "Stack pin retained for retry"
            );
            blocked.insert(key);
            failure = true;
            continue;
        }
        fs::remove_file(&path)?;
        dir.sync_all()?;
        tracing::info!(repository = %key.0, service = %key.1, "Stack pin published");
    }
    if failure {
        return Err("unpublished_stack_pins".into());
    }
    Ok(())
}

/// Installation owns the reservation until it can verify the container and its dependents.
/// A dropped reservation remains visible for recovery if a host disappears mid-install.
pub(crate) struct Reservation {
    file: std::path::PathBuf,
    dir: File,
}
impl Reservation {
    pub fn prepare(
        directory_path: &Path,
        project: &str,
        service: &str,
        image_file: &Path,
        old: &str,
        new: &str,
    ) -> Result<Option<Self>> {
        let repository = directory_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        if directory_path.parent() != Some(Path::new("/srv/workspaces"))
            || !matches!(repository, "homelab-services" | "homelab-tools")
            || !Path::new(SPOOL).try_exists()?
        {
            return Ok(None);
        }
        if project != repository
            || image_file
                != directory_path
                    .join("apps")
                    .join(service)
                    .join("compose.yaml")
        {
            return Err("unregistered_public_source".into());
        }
        let data = Receipt {
            repository: repository.into(),
            service: service.into(),
            previous: old.into(),
            image: new.into(),
        }
        .validated()?;
        let dir = directory()?;
        let mut temp = tempfile::Builder::new()
            .prefix(".staging-")
            .tempfile_in(SPOOL)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            temp.as_file()
                .set_permissions(fs::Permissions::from_mode(0o644))?;
        }
        serde_json::to_writer(&mut temp, &data)?;
        temp.as_file().sync_all()?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).map_err(|_| "pin_nonce_unavailable")?;
        let file = Path::new(SPOOL).join(format!(
            "{stamp:020}-{}.prepared",
            crate::digest::hex(&random)
        ));
        temp.persist_noclobber(&file)?;
        dir.sync_all()?;
        Ok(Some(Self { file, dir }))
    }
    pub fn finish(self, verified: bool) -> Result<()> {
        if verified {
            fs::rename(&self.file, self.file.with_extension("json"))?;
        } else {
            fs::remove_file(&self.file)?;
        }
        self.dir.sync_all()?;
        Ok(())
    }
}
