use crate::Result;
use homelab_versions::targets::{Driver, Recipe, Target, parse_registry};
use serde::de::DeserializeOwned;

/// The dashboard's update targets as of this release. The worker reads the same file from
/// its image, so both sides know a target by the same hash.
const TARGETS: &str = include_str!("../../../apps/dashboard/config/update-targets.json");

pub(crate) fn registered() -> Result<Vec<Target>> {
    Ok(parse_registry(TARGETS)?)
}

/// Match the host and aliases that share an endpoint. A guest has its own address.
pub(crate) fn belongs_to(host: &str, target: &Target, all: &[Target]) -> bool {
    all.iter()
        .any(|named| named.source == host && named.same_endpoint(target))
}

fn own() -> Result<Vec<Target>> {
    let host = crate::short_hostname()?;
    let targets = registered()?;
    Ok(targets
        .iter()
        .filter(|t| belongs_to(&host, t, &targets))
        .cloned()
        .collect())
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

/// The recipe of the native program `name` on this host: its component when the recipe
/// names one, its release otherwise.
pub(super) fn native_program<T: DeserializeOwned>(name: &str) -> Result<T> {
    let targets = own()?;
    let target = targets
        .iter()
        .find(|t| match &t.driver {
            Driver::Native {
                recipe: Some(Recipe::Component { component, .. }),
                ..
            } => component == name,
            Driver::Native { release, .. } => release == name,
            _ => false,
        })
        .ok_or("unregistered_update_target")?;
    driver(target, "native")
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
