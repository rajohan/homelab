//! Brings a rebuilt host from "operating system plus host tool" to the state the files
//! of the release expect: accounts, directories and diversions first, then the files.
//! Nothing that exists is changed; what differs or is still missing is reported.
use super::{Entry, Rollout, needs, table, write};
use crate::{Result, command, software};
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
};

struct Passwd {
    name: String,
    uid: u32,
    gid: u32,
    home: String,
    shell: String,
}

fn accounts() -> Result<Vec<Passwd>> {
    Ok(fs::read_to_string("/etc/passwd")?
        .lines()
        .filter_map(|line| {
            let fields = line.split(':').collect::<Vec<_>>();
            Some(Passwd {
                name: (*fields.first()?).to_owned(),
                uid: fields.get(2)?.parse().ok()?,
                gid: fields.get(3)?.parse().ok()?,
                home: (*fields.get(5)?).to_owned(),
                shell: (*fields.get(6)?).to_owned(),
            })
        })
        .collect())
}

/// Each group with its id and the accounts it lists as members.
fn groups() -> Result<Vec<(String, u32, Vec<String>)>> {
    Ok(fs::read_to_string("/etc/group")?
        .lines()
        .filter_map(|line| {
            let fields = line.split(':').collect::<Vec<_>>();
            let members = fields.get(3)?.split(',').map(str::to_owned).collect();
            Some((
                (*fields.first()?).to_owned(),
                fields.get(2)?.parse().ok()?,
                members,
            ))
        })
        .collect())
}

fn uid(name: &str) -> Result<Option<u32>> {
    Ok(accounts()?.iter().find(|a| a.name == name).map(|a| a.uid))
}

fn gid(name: &str) -> Result<Option<u32>> {
    Ok(groups()?.iter().find(|g| g.0 == name).map(|g| g.1))
}

/// Why `--apply` could not write this file yet on a host that is still being built.
pub(super) fn deferred(entry: &Entry) -> Result<Option<(&'static str, &'static str)>> {
    if gid(entry.group)?.is_none() {
        return Ok(Some(("group", entry.group)));
    }
    // A guarded file is not written here, so its validator can wait.
    if let Rollout::Checked { check, .. } = entry.rollout
        && let Some(program) = check.first()
        && !Path::new(program).try_exists()?
    {
        return Ok(Some(("program", program)));
    }
    Ok(None)
}

async fn create_accounts(
    host: &str,
    done: &mut Vec<String>,
    differs: &mut Vec<String>,
) -> Result<()> {
    for (name, hosts) in needs::GROUPS {
        if hosts.contains(&host) && gid(name)?.is_none() {
            software::run("/usr/sbin/groupadd", &["--system", name], 60).await?;
            done.push(format!("group {name}"));
        }
    }
    for account in needs::ACCOUNTS.iter().filter(|a| a.hosts.contains(&host)) {
        let found = accounts()?.into_iter().find(|a| a.name == account.name);
        let Some(found) = found else {
            let supplementary = account.groups.join(",");
            let mut args = vec![
                "--system",
                "--no-create-home",
                "--home-dir",
                account.home,
                "--shell",
                account.shell,
            ];
            // A group of that name may be left from an earlier account.
            if gid(account.name)?.is_some() {
                args.extend(["--gid", account.name]);
            } else {
                args.push("--user-group");
            }
            if !supplementary.is_empty() {
                args.extend(["--groups", &supplementary]);
            }
            args.push(account.name);
            software::run("/usr/sbin/useradd", &args, 60).await?;
            done.push(format!("account {}", account.name));
            continue;
        };
        // An account that exists is the operator's to change.
        let listed = groups()?;
        let own = listed
            .iter()
            .find(|g| g.1 == found.gid)
            .map(|g| g.0.as_str());
        if own != Some(account.name) {
            differs.push(format!("account {}: primary group", account.name));
        }
        if found.home != account.home {
            differs.push(format!("account {}: home {}", account.name, found.home));
        }
        if found.shell != account.shell {
            differs.push(format!("account {}: shell {}", account.name, found.shell));
        }
        for group in account.groups {
            if !listed
                .iter()
                .any(|g| g.0 == *group && g.2.iter().any(|m| m == account.name))
            {
                differs.push(format!("account {}: not in group {group}", account.name));
            }
        }
    }
    Ok(())
}

/// Whether everything that exists above `path` is a real directory. A link there would
/// lead what is created below it to another place.
fn grounded(path: &Path) -> Result<bool> {
    for above in path.ancestors().skip(1) {
        match fs::symlink_metadata(above) {
            Ok(found) if !found.is_dir() => return Ok(false),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(true)
}

fn create_directories(
    host: &str,
    done: &mut Vec<String>,
    differs: &mut Vec<String>,
    waiting: &mut Vec<Value>,
) -> Result<()> {
    for wanted in needs::DIRECTORIES
        .iter()
        .filter(|d| d.hosts.contains(&host))
    {
        let (Some(owner), Some(group)) = (uid(wanted.owner)?, gid(wanted.group)?) else {
            let needs = match uid(wanted.owner)? {
                None => format!("account {}", wanted.owner),
                Some(_) => format!("group {}", wanted.group),
            };
            waiting.push(json!({"path":wanted.path,"needs":needs}));
            continue;
        };
        let path = Path::new(wanted.path);
        match fs::symlink_metadata(path) {
            Ok(found) => {
                if !found.is_dir()
                    || found.uid() != owner
                    || found.gid() != group
                    || found.permissions().mode() & 0o7777 != wanted.mode
                {
                    differs.push(format!("directory {}", wanted.path));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if !grounded(path)? {
                    differs.push(format!("directory {}", wanted.path));
                    continue;
                }
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::create_dir(path)?;
                std::os::unix::fs::chown(path, Some(owner), Some(group))?;
                fs::set_permissions(path, fs::Permissions::from_mode(wanted.mode))?;
                done.push(format!("directory {}", wanted.path));
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

async fn divert(
    host: &str,
    done: &mut Vec<String>,
    differs: &mut Vec<String>,
) -> Result<()> {
    for wanted in needs::DIVERSIONS.iter().filter(|d| d.hosts.contains(&host)) {
        // Prints where the package's file is kept: the path itself when nothing diverts it.
        let (_, kept) =
            command::capture("/usr/bin/dpkg-divert", ["--truename", wanted.path], false)
                .await?;
        let kept = kept.trim();
        if kept == wanted.path
            && fs::symlink_metadata(wanted.path).is_ok_and(|f| f.is_symlink())
        {
            // A link without its diversion would be moved aside as if it were the
            // package's file, and the local script would then call itself.
            differs.push(format!("diversion {}", wanted.path));
            continue;
        }
        if kept == wanted.path {
            // With `--rename`, a file the package already installed moves aside now;
            // one it installs later goes there directly.
            software::run(
                "/usr/bin/dpkg-divert",
                &[
                    "--local",
                    "--rename",
                    "--divert",
                    wanted.aside,
                    "--add",
                    wanted.path,
                ],
                60,
            )
            .await?;
            done.push(format!("diversion {}", wanted.path));
        } else if kept != wanted.aside {
            differs.push(format!("diversion {}", wanted.path));
            continue;
        }
        link(wanted.path, wanted.link, done, differs)?;
    }
    Ok(())
}

/// Creates a link that is missing. One that leads elsewhere is left and reported.
fn link(
    path: &str,
    target: &str,
    done: &mut Vec<String>,
    differs: &mut Vec<String>,
) -> Result<()> {
    let at = Path::new(path);
    match fs::read_link(at) {
        Ok(found) if found == Path::new(target) => {}
        Ok(_) => differs.push(format!("link {path}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if !grounded(at)? {
                differs.push(format!("link {path}"));
                return Ok(());
            }
            if let Some(parent) = at.parent() {
                fs::create_dir_all(parent)?;
            }
            std::os::unix::fs::symlink(target, at)?;
            done.push(format!("link {path}"));
        }
        // Something that is not a link is in the way.
        Err(_) => differs.push(format!("link {path}")),
    }
    Ok(())
}

/// The programs this host's units and validators start that are not installed.
fn programs(host: &str) -> Result<Vec<String>> {
    let mut missing = Vec::new();
    let mut note = |program: &str| -> Result<()> {
        if program.starts_with('/')
            && !Path::new(program).try_exists()?
            && !missing.iter().any(|known| known == program)
        {
            missing.push(program.to_owned());
        }
        Ok(())
    };
    for (program, hosts) in needs::PROGRAMS {
        if hosts.contains(&host) {
            note(program)?;
        }
    }
    for entry in table::FILES.iter().filter(|e| e.hosts.contains(&host)) {
        if let Rollout::Checked { check, .. } | Rollout::Guarded { check } = entry.rollout
            && let Some(program) = check.first()
        {
            note(program)?;
        }
        if !entry.path.starts_with("/etc/systemd/system/") {
            continue;
        }
        for line in String::from_utf8_lossy(entry.body).lines() {
            let Some(command) = line
                .strip_prefix("ExecStart=")
                .or_else(|| line.strip_prefix("ExecStartPre="))
            else {
                continue;
            };
            let program = command
                .trim_start_matches(['-', '@', '+', '!', ':'])
                .split_whitespace()
                .next()
                .unwrap_or_default();
            note(program)?;
        }
    }
    missing.sort();
    Ok(missing)
}

pub(super) async fn run() -> Result<Value> {
    let host = write::host()?;
    let host = host.as_str();
    if !table::FILES.iter().any(|e| e.hosts.contains(&host)) {
        return Err("host_files_unknown_host".into());
    }
    let mut done = Vec::new();
    let mut differs = Vec::new();
    let mut waiting = Vec::new();
    create_accounts(host, &mut done, &mut differs).await?;
    create_directories(host, &mut done, &mut differs, &mut waiting)?;
    let files = write::sync(true, true).await?;
    // After the files: the links point at scripts that are host files.
    divert(host, &mut done, &mut differs).await?;
    for (path, target, hosts) in needs::LINKS {
        if hosts.contains(&host) {
            link(path, target, &mut done, &mut differs)?;
        }
    }
    let mut secrets = Vec::new();
    for (path, hosts) in needs::SECRETS {
        if hosts.contains(&host) && !Path::new(path).try_exists()? {
            secrets.push((*path).to_owned());
        }
    }
    // The host's update inventory is published with a token named after the host.
    let publisher = crate::publish::token(host);
    if !Path::new(&publisher).try_exists()? {
        secrets.push(publisher);
    }
    Ok(json!({
        "host": host,
        "created": done,
        "differs": differs,
        "waiting": waiting,
        "files": files,
        "missingPrograms": programs(host)?,
        "missingSecrets": secrets,
    }))
}
