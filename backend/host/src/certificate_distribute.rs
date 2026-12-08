//! Distribute the existing internal wildcard from Traefik; never log key material.
//!
//! Runs on Edge. The certificate and key go to each recipient on the standard input of a
//! fixed SSH command and exist here in memory only.
use crate::{
    Result, command,
    local::{self, Fault},
    python_json::{self, Node, quoted},
};
use serde::Deserialize;
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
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

struct State {
    name: String,
    ok: bool,
    last_success: i64,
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
            && domain.get("sans") == Some(&serde_json::json!(["*.home.rajohan.no"]))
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
    let payload = serde_json::to_vec(&serde_json::json!({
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

fn line(target: &str, ok: bool) {
    println!("{{\"target\": {}, \"ok\": {ok}}}", quoted(target));
}

/// `homelab-host certificates-distribute`. False when the source or a recipient failed.
pub(crate) async fn run() -> Result<bool> {
    if !local::root() || local::host()? != "edge" {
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
    let mut states = Vec::new();
    if previous_path.exists() {
        let previous: Node =
            serde_json::from_slice(&fs::read(&previous_path)?).map_err(Fault::from)?;
        let recorded = previous.get("targets").and_then(Node::entries);
        for (name, status) in recorded.unwrap_or_default() {
            states.push(State {
                name: name.clone(),
                ok: status.get("ok") == Some(&Node::Bool(true)),
                last_success: status
                    .get("last_success")
                    .and_then(Node::integer)
                    .unwrap_or(0),
            });
        }
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
    let mut record =
        |name: &str, ok: bool| match states.iter_mut().find(|state| state.name == name) {
            Some(state) => {
                state.ok = ok;
                if ok {
                    state.last_success = now;
                }
            }
            None => states.push(State {
                name: name.to_owned(),
                ok,
                last_success: if ok { now } else { 0 },
            }),
        };
    let mut fingerprint = None;
    // The recipients that answered, and whether their receiver is of this release.
    let mut receivers = Vec::new();
    match source() {
        Ok((payload, leaf)) => {
            // Two workers: unrelated failures do not prevent the remaining recipients.
            let next = Cell::new(0);
            let results = RefCell::new(vec![None; config.targets.len()]);
            let reported = Cell::new(0);
            let worker = || async {
                while let Some(target) = config.targets.get(next.get()) {
                    let index = next.replace(next.get() + 1);
                    let sent = send(target, &payload, &leaf).await;
                    results.borrow_mut()[index] = Some(sent);
                    // Report in the configured order, as soon as that order allows.
                    while let Some(Some((ok, _))) = results.borrow().get(reported.get()) {
                        line(&config.targets[reported.get()].name, *ok);
                        reported.set(reported.get() + 1);
                    }
                }
            };
            tokio::join!(worker(), worker());
            for (target, sent) in config.targets.iter().zip(results.into_inner()) {
                let (ok, current) = sent.unwrap_or_default();
                record(&target.name, ok);
                if ok {
                    receivers.push((target.name.clone(), current));
                }
            }
            fingerprint = Some(leaf);
        }
        Err(fault) => {
            println!("{{\"source_ok\": false, \"error\": {}}}", quoted(fault.0));
            for target in &config.targets {
                record(&target.name, false);
            }
        }
    }
    let number = |value: i64| Node::Number(value.into());
    let mut outcome = vec![
        ("last_run".to_owned(), number(now)),
        ("source_ok".to_owned(), Node::Bool(fingerprint.is_some())),
        (
            "targets".to_owned(),
            Node::Map(
                states
                    .iter()
                    .map(|state| {
                        let status = vec![
                            ("ok".to_owned(), Node::Bool(state.ok)),
                            ("last_success".to_owned(), number(state.last_success)),
                        ];
                        (state.name.clone(), Node::Map(status))
                    })
                    .collect(),
            ),
        ),
    ];
    let source_ok = fingerprint.is_some();
    if let Some(fingerprint) = fingerprint {
        outcome.push(("fingerprint".to_owned(), Node::Text(fingerprint)));
    }
    let mut lines = vec![
        format!("homelab_certificate_distributor_last_run_seconds {now}"),
        format!("homelab_certificate_source_ok {}", u8::from(source_ok)),
    ];
    states.sort_by(|a, b| a.name.cmp(&b.name));
    for state in &states {
        let name = &state.name;
        lines.push(format!(
            "homelab_certificate_distribution_ok{{target=\"{name}\"}} {}",
            u8::from(state.ok)
        ));
        lines.push(format!(
            "homelab_certificate_distribution_last_success_seconds{{target=\"{name}\"}} {}",
            state.last_success
        ));
    }
    receivers.sort();
    for (name, current) in &receivers {
        lines.push(format!(
            "homelab_certificate_receiver_current{{target=\"{name}\"}} {}",
            u8::from(*current)
        ));
    }
    let status = python_json::indented(&Node::Map(outcome)).ok_or(Fault("ValueError"))?;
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
    Ok(source_ok && states.iter().all(|state| state.ok))
}
