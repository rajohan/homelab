//! Run APT's own transaction and compare its final plan while it holds the
//! package-manager lock. The command line names the selected package and, when the
//! plan needs them, the packages of its source that have to move with it.
use super::plan::{self, Request};
use crate::{Result, command, files, maintenance::report};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read},
    path::Path,
    time::Duration,
};

const EXECUTABLE: &str = "/usr/local/libexec/homelab-host";
const PREFIX: &str = "homelab-apt-";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Install {
    item: Request,
    automatic: bool,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Archive {
    pub name: String,
    pub old: Option<String>,
    pub arch: String,
    pub new: String,
    pub checksum: String,
}

fn final_plan(input: &str, archives: &[Archive]) -> Result<()> {
    let (config, rows) = input.split_once("\n\n").ok_or("apt_hook_protocol")?;
    if config.lines().next() != Some("VERSION 3") || archives.is_empty() {
        return Err("apt_hook_protocol".into());
    }
    let expected: BTreeMap<_, _> = archives
        .iter()
        .map(|a| ((a.name.as_str(), a.arch.as_str()), a))
        .collect();
    let mut seen = BTreeSet::new();
    for line in rows.lines() {
        let columns: Vec<_> = line.split_ascii_whitespace().collect();
        let [name, old, old_arch, _, "<", new, arch, _, action] = columns.as_slice()
        else {
            return Err("apt_plan_changed".into());
        };
        let key = (*name, *arch);
        let a = expected.get(&key).ok_or("apt_unreviewed_package")?;
        if *new != a.new
            || *old != a.old.as_deref().unwrap_or("-")
            || *old_arch != if a.old.is_some() { *arch } else { "-" }
        {
            return Err("apt_plan_changed".into());
        }
        if *action == "**CONFIGURE**" {
            continue;
        }
        let path = Path::new(action);
        if !path.is_absolute()
            || path.extension().is_none_or(|e| e != "deb")
            || !seen.insert(key)
        {
            return Err("apt_unreviewed_action".into());
        }
        let mut file = fs::File::open(path)?;
        if !file.metadata()?.is_file() {
            return Err("apt_archive_changed".into());
        }
        let mut digest = Sha256::new();
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            digest.update(&buffer[..n]);
        }
        if crate::digest::hex(&digest.finalize()) != a.checksum {
            return Err("apt_archive_changed".into());
        }
    }
    if seen.len() != expected.len() || seen.len() != archives.len() {
        return Err("apt_plan_changed".into());
    }
    Ok(())
}

/// APT supplies protocol v3 on standard input with one row for each unpack or configure.
pub fn preinstall(token: &str) -> Result<()> {
    if token.len() != 20 || !token.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("apt_hook_identity".into());
    }
    let dir = Path::new("/run").join(format!("{PREFIX}{token}"));
    files::directory(&dir, true)?;
    let expected: Vec<Archive> =
        serde_json::from_slice(&files::read(&dir.join("archives.json"), 1_000_000)?)?;
    let mut input = String::new();
    const LIMIT: u64 = 4 * 1024 * 1024;
    io::stdin().take(LIMIT + 1).read_to_string(&mut input)?;
    if input.len() as u64 > LIMIT {
        return Err("apt_hook_protocol".into());
    }
    final_plan(&input, &expected)?;
    fs::write(dir.join("checked"), b"")?;
    Ok(())
}

pub async fn apply(req: Install) -> Result<Value> {
    let item = req.item;
    let (_, arch) = plan::package_id(&item.name)?;
    if !plan::version(&item.installed) || !plan::version(&item.available) {
        return Err("invalid_version".into());
    }
    let (current, installed_arch, _) = plan::installed(&item.name)
        .await?
        .ok_or("apt_candidate_changed")?;
    if installed_arch != arch && installed_arch != "all" {
        return Err("apt_candidate_changed".into());
    }
    let reboot = || Path::new("/var/run/reboot-required").try_exists();
    if current == item.available {
        return Ok(json!({"installed":current,"rebootRequired":reboot()?}));
    }
    if current != item.installed {
        return Err("apt_candidate_changed".into());
    }
    let plan = plan::resolve(&item, req.automatic).await?;
    if let Some(reason) = plan.reason {
        return Ok(json!({"refused": reason}));
    }
    let mut builder = tempfile::Builder::new();
    builder.prefix(PREFIX).rand_bytes(20);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let guard = builder.tempdir_in("/run")?;
    files::directory(guard.path(), true)?;
    let token = guard
        .path()
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix(PREFIX))
        .ok_or("apt_hook_identity")?;
    fs::write(
        guard.path().join("archives.json"),
        serde_json::to_vec(&plan.archives)?,
    )?;
    let hook = format!("DPkg::Pre-Install-Pkgs::={EXECUTABLE} apt-preinstall {token}");
    let version = format!("DPkg::Tools::Options::{EXECUTABLE}::Version=3");
    // Naming a package marks it as manually installed, so keep each one's mark.
    let mut auto = Vec::new();
    for named in &plan.named {
        let Some((id, _)) = named.split_once('=') else {
            continue;
        };
        let (base, arch) = id.split_once(':').unwrap_or((id, ""));
        // Ask for one architecture at a time: a bare name in the full list only
        // speaks for the native package. An architecture-independent package has
        // no qualified name of its own.
        let query = if arch == "all" { base } else { id };
        let listed = command::run("/usr/bin/apt-mark", ["showauto", query]).await?;
        if listed.lines().any(|s| s == query || s == base) {
            auto.push(query);
        }
    }
    let mut args = vec![
        "--assume-yes",
        "--no-remove",
        "--no-install-recommends",
        "-o",
        "Dpkg::Options::=--force-confold",
        "-o",
        "APT::Get::AllowUnauthenticated=false",
        "-o",
        "DPkg::Lock::Timeout=30",
        "-o",
        &hook,
        "-o",
        &version,
    ];
    if auto.len() == plan.named.len() {
        args.push("--mark-auto");
    }
    args.push("install");
    args.extend(plan.named.iter().map(String::as_str));
    let before = report::service_snapshot().await;
    let outcome = command::capture_with_timeout(
        "/usr/bin/apt-get",
        args,
        false,
        Duration::from_secs(1200),
    )
    .await;
    // APT records the manual marks even when dpkg fails afterwards, so put the
    // automatic ones back before any error returns.
    let marked = if !auto.is_empty() && auto.len() != plan.named.len() {
        let mut args = vec!["auto"];
        args.extend(&auto);
        command::run("/usr/bin/apt-mark", args).await.map(drop)
    } else {
        Ok(())
    };
    let (result, _) = outcome?;
    if !result.success() {
        return Err("apt_install_failed".into());
    }
    if !guard.path().join("checked").try_exists()? {
        return Err("apt_transaction_unconfirmed".into());
    }
    marked?;
    for a in plan.archives {
        let full = format!("{}:{}", a.name, a.arch);
        if plan::installed(&full)
            .await?
            .is_none_or(|(v, arch, _)| v != a.new || arch != a.arch)
        {
            return Err("apt_installed_version_mismatch".into());
        }
    }
    let changes = report::service_changes(before, report::service_snapshot().await);
    Ok(
        json!({"installed":item.available,"rebootRequired":reboot()?,"restartChanges":changes}),
    )
}
