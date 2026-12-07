use crate::Result;
use homelab_versions::targets::Target;
use serde::de::DeserializeOwned;

/// The dashboard's update targets as of this release. The worker reads the same file from
/// its image, so both sides know a target by the same hash.
const TARGETS: &str = include_str!("../../../apps/dashboard/config/update-targets.json");

/// The recipe of this host's target with that hash. A target that changed in a later
/// release is unknown here until the host tool is updated to that release.
pub(super) fn recipe<T: DeserializeOwned>(revision: &str, kind: &str) -> Result<T> {
    if !hex(revision, 64) {
        return Err("unregistered_update_target".into());
    }
    let host = host()?;
    let targets: Vec<Target> = serde_json::from_str(TARGETS)?;
    let target = targets
        .iter()
        .find(|t| t.source == host && t.revision() == revision)
        .ok_or("unregistered_update_target")?;
    let mut recipe = serde_json::to_value(&target.driver)?;
    if recipe.as_object_mut().and_then(|r| r.remove("kind")) != Some(kind.into()) {
        return Err("unregistered_update_target".into());
    }
    Ok(serde_json::from_value(recipe)?)
}
/// The host name up to its first dot: the key of this host in the repository's host data.
pub(crate) fn host() -> Result<String> {
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname")?;
    Ok(name.trim().split('.').next().unwrap_or_default().to_owned())
}
pub(super) fn hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

pub(crate) async fn run(program: &str, args: &[&str], timeout: u64) -> Result<String> {
    let (status, out) = crate::command::capture_with_timeout(
        program,
        args,
        false,
        std::time::Duration::from_secs(timeout),
    )
    .await?;
    if !status.success() {
        return Err("software_update_command_failed".into());
    }
    Ok(out.trim_end().into())
}
