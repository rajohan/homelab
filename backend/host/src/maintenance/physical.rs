use super::*;
use std::collections::BTreeSet;

async fn node() -> Result<String> {
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname")?;
    let node = name.trim().split('.').next().unwrap_or("");
    if node.is_empty()
        || node.len() > 63
        || !node.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        return Err("invalid_node".into());
    }
    Ok(node.to_owned())
}
#[derive(Deserialize)]
struct Resource {
    node: String,
    vmid: u32,
    #[serde(rename = "type")]
    kind: String,
    status: String,
}
async fn guests(node: &str) -> Result<BTreeMap<u32, Resource>> {
    let result = Location::Local
        .run(
            &[
                "/usr/bin/pvesh",
                "get",
                "/cluster/resources",
                "--type",
                "vm",
                "--output-format",
                "json",
            ],
            15,
        )
        .await?;
    let resources: Vec<Resource> = serde_json::from_str(&result)?;
    let mut map = BTreeMap::new();
    for r in resources.into_iter().filter(|r| r.node == node) {
        if !matches!(r.kind.as_str(), "qemu" | "lxc")
            || !matches!(r.status.as_str(), "running" | "stopped")
            || r.vmid < 100
            || map.insert(r.vmid, r).is_some()
        {
            return Err("unexpected_guest_state".into());
        }
    }
    Ok(map)
}
async fn services() -> Result<()> {
    for u in ["pve-guests.service", "pve-cluster.service"] {
        Location::Local
            .run(&[SYSTEMCTL, "is-active", u], 10)
            .await?;
    }
    Ok(())
}
async fn has_active_tasks(node: &str, kind: Option<&str>) -> Result<bool> {
    let path = format!("/nodes/{node}/tasks");
    let mut args = vec![
        "/usr/bin/pvesh",
        "get",
        &path,
        "--source",
        "active",
        "--limit",
        "1",
        "--output-format",
        "json",
    ];
    if let Some(kind) = kind {
        args.extend(["--typefilter", kind]);
    }
    let data = Location::Local.run(&args, 8).await?;
    Ok(!serde_json::from_str::<Vec<Value>>(&data)?.is_empty())
}
pub(super) const SCHEDULER: &str = "pvescheduler.service";
pub(super) async fn backup_active() -> Result<bool> {
    has_active_tasks(&node().await?, Some("vzdump")).await
}

/// vzdump holds this flock for its entire backup. Keep it across the service restart
/// so a backup cannot start between the active-task check and systemctl.
pub(super) async fn backup_guard() -> Result<Option<std::fs::File>> {
    let path = Path::new("/run/vzdump.lock");
    files::trusted_ancestors(path)?;
    let mut options = std::fs::OpenOptions::new();
    options.read(true).append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options
            .mode(0o644)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err("invalid_vzdump_lock".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.uid() != 0 || meta.nlink() != 1 || meta.mode() & 0o022 != 0 {
            return Err("untrusted_vzdump_lock".into());
        }
    }
    match file.try_lock_shared() {
        Ok(()) if !backup_active().await? => Ok(Some(file)),
        Ok(()) | Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub(super) async fn prepare() -> Result<BTreeSet<u32>> {
    let n = node().await?;
    if Location::Local
        .run(&[SYSTEMCTL, "is-enabled", "pve-guests.service"], 8)
        .await?
        != "enabled"
    {
        return Err("guest_startup_disabled".into());
    }
    services().await?;
    if has_active_tasks(&n, None).await? {
        return Err("node_tasks_active".into());
    }
    let mut running = BTreeSet::new();
    for (id, guest) in guests(&n).await? {
        let tool = if guest.kind == "qemu" {
            QM
        } else {
            "/usr/sbin/pct"
        };
        let conf = Location::Local
            .run(&[tool, "config", &id.to_string()], 15)
            .await?;
        let onboot = conf.lines().any(|s| s == "onboot: 1");
        if conf.lines().any(|s| s.starts_with("lock:"))
            || onboot != (guest.status == "running")
        {
            return Err("guest_startup_changed".into());
        }
        if onboot {
            running.insert(id);
        }
    }
    Ok(running)
}
pub(super) async fn recover(expected: &Value) -> Result<()> {
    services().await?;
    let running: BTreeSet<_> = guests(&node().await?)
        .await?
        .into_iter()
        .filter(|(_, r)| r.status == "running")
        .map(|(id, _)| id)
        .collect();
    if serde_json::from_value::<BTreeSet<u32>>(expected.clone())? != running {
        return Err("guests_not_recovered".into());
    }
    Ok(())
}
