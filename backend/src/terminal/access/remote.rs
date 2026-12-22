//! Terminal-host side. Use the preconfigured operator identity and require both
//! reviewed host lists to agree. No browser value becomes a command or path.
use super::{Entry, Key, Report, Request, Status, Task};
use crate::terminal::config::{Config, Target};
use futures_util::future::join_all;
use homelab_browser::wire::ssh::{
    Host,
    access::{COMMAND, MAX_KEYS, Operation, Outcome},
    fingerprint, valid_fingerprint,
};
use std::{io, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::timeout,
};

async fn pinned(target: &Target, trusted: &Host) -> bool {
    if target.port != 22 || target.host != trusted.address.to_string() {
        return false;
    }
    let Ok(file) = tokio::fs::File::open(&target.known_hosts_file).await else {
        return false;
    };
    let mut pins = String::new();
    if file.take(65537).read_to_string(&mut pins).await.is_err() || pins.len() > 65536 {
        return false;
    }
    let mut matched = false;
    for line in pins
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let mut parts = line.split_ascii_whitespace();
        let Some(address) = parts.next() else {
            return false;
        };
        if address.parse::<std::net::Ipv4Addr>().is_err() {
            return false;
        }
        if address == target.host {
            if matched
                || parts.next() != Some("ssh-ed25519")
                || parts.next() != Some(&trusted.key)
            {
                return false;
            }
            matched = true;
        }
    }
    matched
}

async fn exchange(target: &Target, task: &Task) -> io::Result<Result<Vec<Key>, Status>> {
    let operation = match &task.request {
        Request::Inspect {} => Operation::Inspect {},
        Request::Grant { computer, .. } => Operation::Grant {
            computer: *computer,
            key: task.public_key.clone().ok_or(io::ErrorKind::InvalidInput)?,
        },
        Request::Revoke {
            computer,
            fingerprint,
            ..
        } => Operation::Revoke {
            computer: *computer,
            fingerprint: fingerprint.clone(),
        },
    };
    let mut child = crate::ssh::client(
        &target.host,
        target.port,
        &target.user,
        &target.identity_file,
        &target.known_hosts_file,
    )
    .arg(COMMAND)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()?;
    let mut input = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let mut output = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
    // Only speak to a matching receiver. Never fall back to an interactive shell.
    let mut greeting = [0; COMMAND.len()];
    output.read_exact(&mut greeting).await?;
    if greeting != COMMAND.as_bytes() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    input.write_all(&serde_json::to_vec(&operation)?).await?;
    drop(input);
    let mut reply = Vec::new();
    output.take(8193).read_to_end(&mut reply).await?;
    if reply.len() > 8192 || !child.wait().await?.success() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let fingerprints = match serde_json::from_slice(&reply)? {
        Outcome::External => return Ok(Err(Status::External)),
        Outcome::Conflict => return Ok(Err(Status::Conflict)),
        Outcome::Ready { fingerprints } => fingerprints,
    };
    if fingerprints.len() > MAX_KEYS
        || fingerprints
            .iter()
            .any(|(fp, pc)| pc.is_nil() || !valid_fingerprint(fp))
        || match &task.request {
            Request::Inspect {} => false,
            Request::Grant {
                computer,
                fingerprint,
                ..
            } => fingerprints.get(fingerprint) != Some(computer),
            Request::Revoke { fingerprint, .. } => fingerprints.contains_key(fingerprint),
        }
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Ok(fingerprints
        .into_iter()
        .map(|(fingerprint, computer)| Key {
            computer,
            fingerprint,
        })
        .collect()))
}

async fn visit(config: &Config, task: &Task, alias: &str) -> Result<Vec<Key>, Status> {
    let (id, user) = if alias == "ha" {
        ("homeassistant", "root")
    } else {
        (alias, "rajohan")
    };
    let target = config
        .targets
        .iter()
        .find(|target| target.id == id && target.user == user)
        .ok_or(Status::Conflict)?;
    if !pinned(target, &task.trusted.0[alias]).await {
        return Err(Status::Conflict);
    }
    exchange(target, task)
        .await
        .map_err(|_| Status::Unavailable)?
}

pub(in crate::terminal) async fn apply(config: &Config, task: Task) -> Option<Report> {
    if !task.trusted.valid() || !task.request.valid() {
        return None;
    }
    match (&task.request, &task.public_key) {
        (
            Request::Grant {
                fingerprint: expected,
                ..
            },
            Some(key),
        ) if fingerprint(key).as_ref() == Some(expected)
            && task.trusted.0.values().all(|h| h.key != *key) => {}
        (Request::Revoke { .. } | Request::Inspect {}, None) => (),
        _ => return None,
    }
    let task = &task;
    let hosts = join_all(task.request.targets().into_iter().map(|alias| async move {
        let result = timeout(Duration::from_secs(14), visit(config, task, alias))
            .await
            .unwrap_or(Err(Status::Unavailable));
        let (status, keys) = match result {
            Ok(keys) => (Status::Ready, keys),
            Err(status) => (status, Vec::new()),
        };
        Entry {
            alias: alias.to_owned(),
            status,
            keys,
        }
    }))
    .await;
    Some(Report { hosts })
}
