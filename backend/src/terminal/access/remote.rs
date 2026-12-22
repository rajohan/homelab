//! Terminal-host side. Use the preconfigured operator identity and require both
//! reviewed host lists to agree. No browser value becomes a command or path.
use super::{Entry, Key, Report, Request, Status, Task};
use crate::terminal::config::{Config, Target};
use futures_util::future::join_all;
use homelab_browser::wire::ssh::{Host, fingerprint};
use std::{collections::BTreeMap, io, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    time::timeout,
};
use uuid::Uuid;

const HEADER: &str = "# Homelab Windows SSH access v1\n";
const MAX_KEYS: usize = 32;
type Keys = BTreeMap<String, Uuid>;

fn render(keys: &Keys) -> String {
    let mut text = HEADER.to_owned();
    for (key, computer) in keys {
        text.push_str(&format!("ssh-ed25519 {key} homelab-pc-{computer}\n"));
    }
    text
}

// Even a single option, comment or unrecognized line makes this a foreign file.
fn parse(text: &str) -> Option<Keys> {
    let mut keys = Keys::new();
    if text.is_empty() {
        return Some(keys);
    }
    for row in text.strip_prefix(HEADER)?.lines() {
        let (key, raw) = row
            .strip_prefix("ssh-ed25519 ")?
            .split_once(" homelab-pc-")?;
        let computer = Uuid::parse_str(raw).ok()?;
        fingerprint(key)?;
        if computer.is_nil()
            || keys.len() >= MAX_KEYS
            || keys.insert(key.to_owned(), computer).is_some()
        {
            return None;
        }
    }
    (render(&keys) == text).then_some(keys)
}

fn revise(keys: &mut Keys, task: &Task) -> Result<(), Status> {
    match &task.request {
        Request::Inspect {} => (),
        Request::Grant { computer, .. } => {
            let key = task.public_key.as_ref().ok_or(Status::Conflict)?;
            if let Some(old) = keys.get(key) {
                if old != computer {
                    return Err(Status::Conflict);
                }
            } else {
                if keys.len() >= MAX_KEYS {
                    return Err(Status::Conflict);
                }
                keys.insert(key.clone(), *computer);
            }
        }
        Request::Revoke {
            computer,
            fingerprint: expected,
            ..
        } => {
            // The same key may have moved to a new pairing since the review.
            // Never acknowledge removal while it still grants access.
            if let Some((key, owner)) = keys
                .iter()
                .find(|(k, _)| fingerprint(k).as_ref() == Some(expected))
            {
                if owner != computer {
                    return Err(Status::Conflict);
                }
                let key = key.clone();
                keys.remove(&key);
            }
        }
    }
    Ok(())
}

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

async fn line(reader: &mut (impl AsyncBufRead + Unpin)) -> io::Result<String> {
    let mut text = String::new();
    reader.take(32).read_line(&mut text).await?;
    if text.pop() != Some('\n') {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(text)
}

async fn exchange(target: &Target, task: &Task) -> io::Result<Result<Vec<Key>, Status>> {
    let mut child = crate::ssh::client(
        &target.host,
        target.port,
        &target.user,
        &target.identity_file,
        &target.known_hosts_file,
    )
    .arg(include_str!("keys.sh"))
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()?;
    let mut input = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let mut output =
        BufReader::new(child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?);
    let public = task.public_key.as_deref().unwrap_or_default();
    input
        .write_all(format!("{}\n{public}\n", target.user).as_bytes())
        .await?;
    let size = match line(&mut output).await?.trim() {
        "external" => return Ok(Err(Status::External)),
        "conflict" => return Ok(Err(Status::Conflict)),
        s => match s.parse::<usize>() {
            Ok(n) if n <= 8192 => n,
            _ => return Ok(Err(Status::Conflict)),
        },
    };
    let mut bytes = vec![0; size];
    output.read_exact(&mut bytes).await?;
    let Some(mut keys) = std::str::from_utf8(&bytes).ok().and_then(parse) else {
        return Ok(Err(Status::Conflict));
    };
    if let Err(status) = revise(&mut keys, task) {
        return Ok(Err(status));
    }
    let next = render(&keys);
    if next.as_bytes() == bytes || (bytes.is_empty() && keys.is_empty()) {
        input.write_all(b"done\n").await?;
    } else {
        let digest = crate::ops::sha256(next.as_bytes());
        input
            .write_all(format!("{digest}\n{next}commit\n").as_bytes())
            .await?;
    }
    drop(input);
    let answer = line(&mut output).await?;
    if answer != "ok" || !child.wait().await?.success() {
        return Ok(Err(Status::Conflict));
    }
    Ok(Ok(keys
        .into_iter()
        .map(|(key, computer)| Key {
            computer,
            fingerprint: fingerprint(&key).expect("validated key"),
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
