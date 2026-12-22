//! Main's private computer listener and its peer filter must be installed together.
use super::{accepted, rooted};
use crate::{
    Result, command,
    host_files::{
        needs::{COMPUTER_CERT, COMPUTER_LINK},
        table::{COMPUTER_PEERS, COMPUTER_SITE, FILES},
    },
};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, symlink},
    path::Path,
};

pub(super) enum Site {
    Enabled,
    Missing,
    Waiting,
}

/// Never replace an operator's file or redirect a different site's link.
pub(super) fn inspect(apply: bool, waiting: &mut Vec<Value>) -> Result<Site> {
    let link = Path::new(COMPUTER_LINK);
    if apply {
        for path in [COMPUTER_LINK, COMPUTER_PEERS, COMPUTER_SITE] {
            rooted(Path::new(path))?;
        }
    }
    let site = match fs::read_link(link) {
        Ok(target) if target == Path::new(COMPUTER_SITE) => Site::Enabled,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Site::Missing,
        _ if !apply => Site::Missing,
        _ => return Err("computer_proxy_link_conflict".into()),
    };
    if apply {
        for input in ["/usr/sbin/nginx", COMPUTER_CERT[0], COMPUTER_CERT[1]] {
            if !Path::new(input).try_exists()? {
                waiting.push(json!({"path":COMPUTER_SITE,"needs":input}));
                return Ok(Site::Waiting);
            }
        }
        for path in [COMPUTER_LINK, COMPUTER_PEERS, COMPUTER_SITE] {
            let parent = Path::new(path).parent().ok_or("host_file_path")?;
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o755)
                .create(parent)?;
        }
    }
    Ok(site)
}

/// Check the release pair even if neither fragment has been installed yet.
pub(super) async fn validate(check: &[&str]) -> Result<()> {
    // nginx -t may create or chown its scratch directories. A standalone
    // check must never change the live worker's PID, logs or spill files.
    let temp = tempfile::tempdir_in("/etc/nginx")?;
    let mut config = tempfile::NamedTempFile::new_in(temp.path())?;
    let dir = temp.path().display();
    writeln!(
        config,
        "pid {dir}/nginx.pid; error_log stderr; events {{}} http {{ access_log off;"
    )?;
    for pool in ["client_body", "proxy", "fastcgi", "uwsgi", "scgi"] {
        writeln!(config, "{pool}_temp_path {dir}/{pool};")?;
    }
    for path in [COMPUTER_PEERS, COMPUTER_SITE] {
        let entry = FILES
            .iter()
            .find(|f| f.path == path)
            .ok_or("computer_proxy_missing")?;
        config.write_all(entry.body)?;
    }
    config.write_all(b"}\n")?;
    if !accepted(check, config.path()).await? {
        return Err("computer_proxy_rejected".into());
    }
    Ok(())
}

/// A valid standalone site is insufficient if nginx does not actually include it.
/// Never return or log the expanded configuration.
pub(super) async fn verify(site: Site) -> Result<()> {
    if matches!(site, Site::Enabled) {
        return included().await;
    }
    let parent = Path::new(COMPUTER_LINK).parent().ok_or("host_file_path")?;
    let directory = fs::File::open(parent)?;
    symlink(COMPUTER_SITE, COMPUTER_LINK)?;
    directory.sync_all()?;
    let result = included().await;
    if result.is_err() && fs::read_link(COMPUTER_LINK)? == Path::new(COMPUTER_SITE) {
        fs::remove_file(COMPUTER_LINK)?;
        directory.sync_all()?;
    }
    result
}

async fn included() -> Result<()> {
    let (status, config) =
        command::capture("/usr/sbin/nginx", ["-q", "-T"], true).await?;
    if !status.success()
        || config.contains("conflicting server name \"computer.home.rajohan.no\"")
        || ![COMPUTER_PEERS, COMPUTER_LINK].iter().all(|path| {
            let marker = format!("# configuration file {path}:");
            config.lines().any(|line| line == marker)
        })
    {
        return Err("computer_proxy_inactive".into());
    }
    Ok(())
}
