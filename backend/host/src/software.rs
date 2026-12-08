use crate::Result;
use homelab_versions::targets::Target;
use serde::de::DeserializeOwned;

/// The dashboard's update targets as of this release. The worker reads the same file from
/// its image, so both sides know a target by the same hash.
const TARGETS: &str = include_str!("../../../apps/dashboard/config/update-targets.json");

/// The targets of this host: those named after it, and those with another source name
/// that connect to the same address and port.
fn own() -> Result<Vec<Target>> {
    let host = host()?;
    let mut targets: Vec<Target> = serde_json::from_str(TARGETS)?;
    let mut own = targets
        .iter()
        .map(|t| {
            targets
                .iter()
                .any(|named| named.source == host && named.same_endpoint(t))
        })
        .collect::<Vec<_>>()
        .into_iter();
    targets.retain(|_| own.next().unwrap_or(false));
    Ok(targets)
}

fn driver<T: DeserializeOwned>(target: &Target, kind: &str) -> Result<T> {
    let mut recipe = serde_json::to_value(&target.driver)?;
    if recipe.as_object_mut().and_then(|r| r.remove("kind")) != Some(kind.into()) {
        return Err("unregistered_update_target".into());
    }
    Ok(serde_json::from_value(recipe)?)
}

/// The recipe of this host's target with that hash. A target that changed in a later
/// release is unknown here until the host tool is updated to that release.
pub(super) fn recipe<T: DeserializeOwned>(revision: &str, kind: &str) -> Result<T> {
    if !hex(revision, 64) {
        return Err("unregistered_update_target".into());
    }
    let targets = own()?;
    let target = targets
        .iter()
        .find(|t| t.revision() == revision)
        .ok_or("unregistered_update_target")?;
    driver(target, kind)
}

/// The recipe by which this host tool replaces itself, as of the installed release. It
/// stands in when a later release changed that target, which this tool cannot know by
/// its hash, so the host tool can always be brought up to that release.
pub(super) fn own_tool<T: DeserializeOwned>() -> Result<T> {
    let targets = own()?;
    let target = targets
        .iter()
        .find(|t| {
            serde_json::to_value(&t.driver)
                .is_ok_and(|d| d["kind"] == "native" && d["release"] == "homelab-host")
        })
        .ok_or("unregistered_update_target")?;
    driver(target, "native")
}
/// The recipe of the native program `name` on this host: its component when the recipe
/// names one, its release otherwise.
pub(super) fn native_program<T: DeserializeOwned>(name: &str) -> Result<T> {
    let targets = own()?;
    let target = targets
        .iter()
        .find(|t| {
            serde_json::to_value(&t.driver).is_ok_and(|d| {
                let component = &d["recipe"]["component"];
                d["kind"] == "native"
                    && *if component.is_null() {
                        &d["release"]
                    } else {
                        component
                    } == name
            })
        })
        .ok_or("unregistered_update_target")?;
    driver(target, "native")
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
