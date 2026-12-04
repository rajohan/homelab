use crate::{Result, files};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

pub(super) fn recipe<T: DeserializeOwned>(revision: &str, kind: &str) -> Result<T> {
    if !hex(revision, 64) {
        return Err("unregistered_update_target".into());
    }
    let path = Path::new("/etc/homelab-updates/software-targets.json");
    files::trusted_ancestors(path)?;
    files::private_file(path)?;
    let mut entries: BTreeMap<String, Value> =
        serde_json::from_slice(&files::read(path, 2_000_000)?)?;
    let mut recipe = entries
        .remove(revision)
        .ok_or("unregistered_update_target")?;
    if recipe.as_object_mut().and_then(|r| r.remove("kind")) != Some(kind.into()) {
        return Err("unregistered_update_target".into());
    }
    Ok(serde_json::from_value(recipe)?)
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
