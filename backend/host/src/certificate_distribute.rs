//! Distribute the existing internal wildcard from Traefik; never log key material.
//!
//! Runs on Edge. The certificate and key go to each recipient on the standard input of a
//! fixed SSH command and exist here in memory only.
use crate::{
    Result, command,
    local::{self, Fault},
};
use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const ROOT: &str = "/etc/homelab-certificates";
const STATE: &str = "/var/lib/homelab-certificates";
const METRICS: &str = "/var/lib/node_exporter/textfile_collector/certificates.prom";
const ACME: &str = "/var/lib/homelab-edge/acme.json";
const SSH: &str = "/usr/bin/ssh";

#[derive(Deserialize)]
struct Config {
    targets: Vec<Target>,
}

#[derive(Deserialize)]
struct Target {
    name: String,
    address: String,
    ssh_user: Option<String>,
}

#[derive(Default, Deserialize, Serialize)]
struct State {
    ok: bool,
    last_success: i64,
    #[serde(skip)]
    current: Option<bool>,
}

#[derive(Default, Deserialize, Serialize)]
struct Report {
    last_run: i64,
    source_ok: bool,
    targets: BTreeMap<String, State>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fingerprint: Option<String>,
}

impl Config {
    /// Only the current inventory may contribute to health or receiver counts.
    fn report(&self, mut previous: Report, now: i64) -> Result<Report> {
        let mut report = Report {
            last_run: now,
            ..Report::default()
        };
        for target in &self.targets {
            let name = &target.name;
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                || report.targets.contains_key(name)
            {
                return Err(Fault("Invalid certificate recipient").into());
            }
            let last_success = previous
                .targets
                .remove(name)
                .map_or(0, |state| state.last_success);
            report.targets.insert(
                name.clone(),
                State {
                    last_success,
                    ..State::default()
                },
            );
        }
        Ok(report)
    }
}

/// The wildcard as the JSON document a recipient reads, and its leaf's SHA-256.
fn source() -> std::result::Result<(Vec<u8>, String), Fault> {
    use base64::Engine;
    use sha2::Digest;
    let missing = Fault("KeyError");
    let acme: Value = serde_json::from_slice(&fs::read(ACME)?)?;
    let certificates = acme
        .get("homelab")
        .and_then(|resolver| resolver.get("Certificates"))
        .ok_or(missing)?
        .as_array()
        .ok_or(Fault("TypeError"))?;
    let mut candidates = Vec::new();
    for certificate in certificates {
        let domain = certificate.get("domain").ok_or(missing)?;
        if domain.get("main").ok_or(missing)? == "home.rajohan.no"
            && domain.get("sans") == Some(&json!(["*.home.rajohan.no"]))
        {
            candidates.push(certificate);
        }
    }
    let [candidate] = candidates.as_slice() else {
        return Err(Fault("ValueError"));
    };
    let decoded = |field: &str| {
        let encoded = candidate.get(field).ok_or(missing)?;
        let encoded = encoded.as_str().ok_or(Fault("TypeError"))?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|_| Fault("Error"))?;
        match String::from_utf8(bytes) {
            Ok(text) if text.is_ascii() => Ok(text),
            _ => Err(Fault("UnicodeDecodeError")),
        }
    };
    let (certificate, key) = (decoded("certificate")?, decoded("key")?);
    if local::certificates(certificate.as_bytes()).is_empty() {
        return Err(Fault("AttributeError"));
    }
    let leaf = local::leaf_der(certificate.as_bytes()).ok_or(Fault("ValueError"))?;
    let fingerprint = hex::encode(sha2::Sha256::digest(leaf));
    let payload = serde_json::to_vec(&json!({
        "certificate": certificate,
        "private_key": key,
    }))?;
    Ok((payload, fingerprint))
}

/// A recipient accepted the pair when its receiver reports the same leaf. The second
/// answer is whether that receiver is of this release.
async fn send(target: &Target, payload: &[u8], fingerprint: &str) -> (bool, bool) {
    let destination = format!(
        "{}@{}",
        target.ssh_user.as_deref().unwrap_or("rajohan"),
        target.address
    );
    let identity = format!("{ROOT}/id_ed25519");
    let known = format!("UserKnownHostsFile={ROOT}/known_hosts");
    let args = [
        "-T",
        "-i",
        &identity,
        "-o",
        "IdentitiesOnly=yes",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=yes",
        "-o",
        "ForwardAgent=no",
        "-o",
        "ConnectTimeout=8",
        "-o",
        "ServerAliveInterval=10",
        "-o",
        "ServerAliveCountMax=2",
        "-o",
        &known,
        &destination,
    ];
    let Ok(ssh) = command::prepared(SSH, args, false, None) else {
        return (false, false);
    };
    let sent = command::capture_command(ssh, Some(payload), Duration::from_secs(110));
    match sent.await {
        Ok((status, output, _)) => {
            let result = serde_json::from_str::<Value>(&output).unwrap_or_default();
            let text = |field: &str| result.get(field).and_then(Value::as_str);
            let accepted = status.success()
                && result.get("ok") == Some(&Value::Bool(true))
                && text("fingerprint") == Some(fingerprint);
            (accepted, text("version") == Some(env!("CARGO_PKG_VERSION")))
        }
        Err(_) => (false, false),
    }
}

/// `homelab-host certificates-distribute`. False when the source or a recipient failed.
pub(crate) async fn run() -> Result<bool> {
    if !local::root() || crate::short_hostname()? != "edge" {
        return Err(Fault("Expected root on Edge").into());
    }
    local::private_umask();
    let state = Path::new(STATE);
    let lock = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(state.join("distribute.lock"))?;
    lock.try_lock().map_err(|_| Fault("BlockingIOError"))?;
    let config: Config =
        serde_json::from_slice(&fs::read(Path::new(ROOT).join("targets.json"))?)
            .map_err(Fault::from)?;
    let previous_path = state.join("status.json");
    let previous = match fs::read(&previous_path) {
        Ok(data) => serde_json::from_slice(&data).map_err(Fault::from)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Report::default(),
        Err(e) => return Err(e.into()),
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
    let mut report = config.report(previous, now)?;
    match source() {
        Ok((payload, leaf)) => {
            // Keep both workers busy even when an earlier recipient is slow.
            let requests = config.targets.iter().enumerate().map(|(index, target)| {
                let result = send(target, &payload, &leaf);
                async move { (index, target, result.await) }
            });
            let mut replies = stream::iter(requests).buffer_unordered(2);
            let mut results = vec![None; config.targets.len()];
            let mut next = 0;
            while let Some((index, target, (ok, current))) = replies.next().await {
                if ok {
                    let state = report
                        .targets
                        .get_mut(&target.name)
                        .expect("configured recipient");
                    state.ok = true;
                    state.last_success = now;
                    state.current = Some(current);
                }
                // Report in configuration order as soon as each prefix is complete.
                results[index] = Some(ok);
                while let Some(Some(ok)) = results.get(next) {
                    println!("{}", json!({"target":config.targets[next].name, "ok":ok}));
                    next += 1;
                }
            }
            drop(replies);
            report.fingerprint = Some(leaf);
            report.source_ok = true;
        }
        Err(fault) => {
            println!("{}", json!({"source_ok":false, "error":fault.0}));
        }
    }
    let mut lines = vec![
        format!("homelab_certificate_distributor_last_run_seconds {now}"),
        format!(
            "homelab_certificate_source_ok {}",
            u8::from(report.source_ok)
        ),
    ];
    for (name, state) in &report.targets {
        lines.push(format!(
            "homelab_certificate_distribution_ok{{target=\"{name}\"}} {}",
            u8::from(state.ok)
        ));
        lines.push(format!(
            "homelab_certificate_distribution_last_success_seconds{{target=\"{name}\"}} {}",
            state.last_success
        ));
    }
    for (name, state) in &report.targets {
        let Some(current) = state.current else {
            continue;
        };
        lines.push(format!(
            "homelab_certificate_receiver_current{{target=\"{name}\"}} {}",
            u8::from(current)
        ));
    }
    let status = serde_json::to_string_pretty(&report).map_err(Fault::from)?;
    local::write(
        &previous_path,
        ".certificates-",
        format!("{status}\n").as_bytes(),
        0o600,
        None,
    )?;
    local::write(
        Path::new(METRICS),
        ".certificates-",
        format!("{}\n", lines.join("\n")).as_bytes(),
        0o644,
        None,
    )?;
    Ok(report.source_ok
        && !report.targets.is_empty()
        && report.targets.values().all(|state| state.ok))
}
