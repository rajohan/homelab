//! A local preference for which pinned aliases to probe. This does not grant
//! access. Keep unapproved new keys from causing repeated failed logins.
use super::{Hosts, LOCAL, local_path};
use crate::installation::data_directory;
use homelab_browser::wire::ssh::ALIASES;
use serde::{Deserialize, Serialize};
use std::{fs::File, io::Read, path::PathBuf};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Checks {
    fingerprint: String,
    aliases: Vec<String>,
}

fn path() -> Result<PathBuf, &'static str> {
    let file = data_directory()?.join("ssh-checks.json");
    local_path(&file, true).map_err(|_| LOCAL)?;
    Ok(file)
}

pub(super) fn save(id: &str, aliases: &[String]) -> Result<(), &'static str> {
    if aliases.len() > ALIASES.len()
        || aliases.iter().enumerate().any(|(index, alias)| {
            !ALIASES.contains(&alias.as_str()) || aliases[..index].contains(alias)
        })
    {
        return Err("Check the selected SSH hosts.");
    }
    let file = path()?;
    let mut stage = tempfile::NamedTempFile::new_in(file.parent().ok_or(LOCAL)?)
        .map_err(|_| LOCAL)?;
    serde_json::to_writer(
        &mut stage,
        &Checks {
            fingerprint: id.to_owned(),
            aliases: aliases.to_owned(),
        },
    )
    .map_err(|_| LOCAL)?;
    stage.persist(file).map_err(|_| LOCAL)?;
    Ok(())
}

pub(super) fn filter(id: &str, hosts: &mut Hosts) -> Result<(), &'static str> {
    let path = path()?;
    // Older PCs can already have direct access managed outside Homelab.
    if !path.try_exists().map_err(|_| LOCAL)? {
        return Ok(());
    }
    let data = File::open(path).map_err(|_| LOCAL)?;
    let checks: Checks = serde_json::from_reader(data.take(1024)).map_err(|_| LOCAL)?;
    if checks.fingerprint == id {
        hosts.0.retain(|name, _| checks.aliases.contains(name));
    }
    Ok(())
}
