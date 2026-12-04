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
    let tasks = Location::Local
        .run(
            &[
                "/usr/bin/pvesh",
                "get",
                &format!("/nodes/{n}/tasks"),
                "--source",
                "active",
                "--output-format",
                "json",
            ],
            15,
        )
        .await?;
    if !serde_json::from_str::<Vec<Value>>(&tasks)?.is_empty() {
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
