//! One independent check cycle on Sentinel.
//!
//! The normal mode may send a Pushover notification and a Healthchecks heartbeat.
//! `--dry-run` performs only the local HTTPS checks, without reading the configuration,
//! writing state or contacting an external service. `--self-test` is completely offline.
//! Response bodies, keys and the heartbeat address are never logged: every failure is
//! reported as one of the fixed codes in this file.

use crate::monitoring::{self, Output};
use homelab_versions::notifications::Policy as Delivery;
use reqwest_mcp::{
    Client, Method,
    header::{ACCEPT, CONNECTION, CONTENT_TYPE},
    redirect::Policy,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    error::Error,
    fmt,
    fs::{self, OpenOptions},
    io::Read,
    net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs},
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    path::Path,
    time::{Duration, Instant},
};

const CONFIG: &str = "/run/homelab-secrets/sentinel-watch.json";
const STATE_DIR: &str = "/var/lib/sentinel-watch";
const TEXTFILE: &str = "/var/lib/node_exporter/textfile_collector/sentinel-watch.prom";
/// Host name with its IPv4 and IPv6 address.
type Host = (&'static str, &'static str, &'static str);
const PVE: Host = (
    "pve.home.rajohan.no",
    "10.77.10.10",
    "fde7:3c56:e387:10::10",
);
const MONITOR: Host = (
    "monitor.home.rajohan.no",
    "10.77.20.3",
    "fde7:3c56:e387:20::3",
);
/// Check name, host and path.
const TARGETS: [(&str, Host, &str); 6] = [
    ("pve", PVE, "/"),
    ("grafana", MONITOR, "/api/health"),
    ("victoriametrics", MONITOR, "/health/victoriametrics"),
    ("vmalert", MONITOR, "/health/vmalert"),
    ("alertmanager", MONITOR, "/health/alertmanager"),
    ("loki", MONITOR, "/health/loki"),
];
const GRACE: f64 = 180.0;
const FAILURES: u64 = 3;
const REPEAT: f64 = 4.0 * 3600.0;
const RETRY: f64 = 60.0;
const MAX_BODY: usize = 8192;

/// Only fixed codes without secrets are reported.
type Watch<T> = std::result::Result<T, &'static str>;

/// A number that keeps the whole or fractional form it was stored in, so that the state
/// and metric files stay as the earlier collector wrote them.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(untagged)]
enum Num {
    Int(u64),
    Float(f64),
}
impl Num {
    fn get(self) -> f64 {
        match self {
            Num::Int(value) => value as f64,
            Num::Float(value) => value,
        }
    }
    fn increment(&mut self) {
        *self = match *self {
            Num::Int(value) => Num::Int(value + 1),
            Num::Float(value) => Num::Float(value + 1.0),
        };
    }
}
impl Default for Num {
    fn default() -> Self {
        Num::Int(0)
    }
}
impl fmt::Display for Num {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Num::Int(value) => write!(out, "{value}"),
            Num::Float(value) => write!(out, "{value:?}"),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Check {
    #[serde(default)]
    ok: bool,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    status: u16,
    #[serde(default)]
    checked_at: Num,
    failures: u64,
}

#[derive(Serialize, Deserialize)]
struct Incident {
    #[serde(default)]
    started_at: Num,
    affected: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct State {
    version: Num,
    boot_id: String,
    grace_until: Num,
    checks: BTreeMap<String, Check>,
    #[serde(default)]
    incident: Option<Incident>,
    delivered_incident: bool,
    last_notice_at: Num,
    notice_retry_at: Num,
    notify_failures: Num,
    heartbeat_failures: Num,
    last_heartbeat: Num,
    last_loop: Num,
    #[serde(default)]
    warnings: Vec<String>,
}

#[derive(Clone, Copy)]
struct Probe {
    ok: bool,
    reason: &'static str,
    status: u16,
}
impl Probe {
    fn failed(reason: &'static str, status: u16) -> Self {
        Probe {
            ok: false,
            reason,
            status,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Incident,
    Recovery,
    Reminder,
}

struct Config {
    pushover_user: String,
    pushover_token: String,
    heartbeat_path: String,
    silent_test: bool,
    repeat_reminders: bool,
}

fn remaining(deadline: Instant) -> Watch<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
        .ok_or("timeout")
}

fn client(pins: &[(&str, IpAddr)]) -> Watch<Client> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let mut builder = Client::builder()
        .no_proxy()
        .https_only(true)
        .redirect(Policy::none())
        .pool_max_idle_per_host(0)
        .user_agent("homelab-sentinel-watch/1");
    // The name stays in the Host header, the SNI and the certificate check, while the
    // connection goes to the given address of one IP family.
    for (host, address) in pins {
        builder = builder.resolve(host, SocketAddr::new(*address, 443));
    }
    builder.build().map_err(|_| "transport")
}

fn address(text: &str) -> Watch<IpAddr> {
    text.parse().map_err(|_| "transport")
}

/// The reason of a failed request: `tls`, `timeout` or `transport`.
fn reason(error: &reqwest_mcp::Error) -> &'static str {
    if error.is_timeout() {
        return "timeout";
    }
    let mut source = error.source();
    while let Some(inner) = source {
        if inner.is::<rustls::Error>() {
            return "tls";
        }
        if let Some(io) = inner.downcast_ref::<std::io::Error>() {
            if io
                .get_ref()
                .is_some_and(|cause| cause.is::<rustls::Error>())
            {
                return "tls";
            }
            if io.kind() == std::io::ErrorKind::TimedOut {
                return "timeout";
            }
        }
        source = inner.source();
    }
    "transport"
}

struct Request<'a> {
    host: &'a str,
    path: &'a str,
    payload: Option<Vec<u8>>,
    limit: Duration,
    read_body: bool,
}

async fn https(client: &Client, request: Request<'_>) -> Watch<(u16, Vec<u8>)> {
    let method = if request.payload.is_some() {
        Method::POST
    } else {
        Method::GET
    };
    let mut builder = client
        .request(method, format!("https://{}{}", request.host, request.path))
        .timeout(request.limit)
        .header(CONNECTION, "close");
    if let Some(body) = request.payload {
        builder = builder.header(CONTENT_TYPE, "application/json").body(body);
    }
    if request.host == "cloudflare-dns.com" {
        builder = builder.header(ACCEPT, "application/dns-json");
    }
    let mut response = builder.send().await.map_err(|e| reason(&e))?;
    let status = response.status().as_u16();
    let mut body = Vec::new();
    while request.read_body
        && let Some(chunk) = response.chunk().await.map_err(|e| reason(&e))?
    {
        if chunk.len() > MAX_BODY - body.len() {
            return Err("content");
        }
        body.extend_from_slice(&chunk);
    }
    Ok((status, body))
}

async fn probe(clients: &[Client; 2], index: usize) -> Probe {
    let (name, (host, _, _), path) = TARGETS[index];
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut last = 0;
    for client in clients {
        let limit = match remaining(deadline) {
            Ok(left) => left.min(Duration::from_secs(4)),
            Err(code) => return Probe::failed(code, 0),
        };
        let request = Request {
            host,
            path,
            payload: None,
            limit,
            read_body: name == "grafana",
        };
        let (status, body) = match https(client, request).await {
            Ok(reply) => reply,
            Err(code) => return Probe::failed(code, 0),
        };
        if status != 200 {
            return Probe::failed("http", status);
        }
        if name == "grafana" {
            match serde_json::from_slice::<Value>(&body) {
                Ok(Value::Object(health)) => {
                    if health.get("database").and_then(Value::as_str) != Some("ok") {
                        return Probe::failed("content", status);
                    }
                }
                Ok(_) => return Probe::failed("transport", 0),
                Err(_) => return Probe::failed("content", 0),
            }
        }
        last = status;
    }
    Probe {
        ok: true,
        reason: "ok",
        status: last,
    }
}

/// Every check runs against IPv4 and then IPv6, all six at the same time.
async fn check_batch() -> [Probe; 6] {
    let pinned = |v6: bool| {
        let pins = [PVE, MONITOR]
            .iter()
            .map(|host| Ok((host.0, address(if v6 { host.2 } else { host.1 })?)))
            .collect::<Watch<Vec<_>>>()?;
        client(&pins)
    };
    let (Ok(v4), Ok(v6)) = (pinned(false), pinned(true)) else {
        return [Probe::failed("transport", 0); 6];
    };
    let clients = [v4, v6];
    let bounded = |index: usize| {
        let clients = &clients;
        async move {
            tokio::time::timeout(Duration::from_secs(8), probe(clients, index))
                .await
                .unwrap_or(Probe::failed("timeout", 0))
        }
    };
    let (a, b, c, d, e, f) = tokio::join!(
        bounded(0),
        bounded(1),
        bounded(2),
        bounded(3),
        bounded(4),
        bounded(5)
    );
    [a, b, c, d, e, f]
}

fn public_ipv4(values: impl IntoIterator<Item = Ipv4Addr>) -> Vec<Ipv4Addr> {
    let mut result = Vec::new();
    for value in values {
        if crate::local::public_ipv4(value) && !result.contains(&value) {
            result.push(value);
            if result.len() == 2 {
                break;
            }
        }
    }
    result
}

/// The system resolver, bounded by a thread that never keeps the process alive.
fn resolve(hostname: &'static str, limit: Duration) -> Vec<Ipv4Addr> {
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let found = (hostname, 443).to_socket_addrs().map(|addresses| {
            addresses
                .filter_map(|address| match address.ip() {
                    IpAddr::V4(ip) => Some(ip),
                    IpAddr::V6(_) => None,
                })
                .collect::<Vec<_>>()
        });
        let _ = sender.send(found.unwrap_or_default());
    });
    public_ipv4(receiver.recv_timeout(limit).unwrap_or_default())
}

async fn external_addresses(
    hostname: &'static str,
    deadline: Instant,
) -> Watch<Vec<Ipv4Addr>> {
    let found = resolve(
        hostname,
        remaining(deadline)?.min(Duration::from_millis(700)),
    );
    if !found.is_empty() {
        return Ok(found);
    }
    // Only the public notification and heartbeat names are disclosed to this fallback.
    // The bootstrap addresses are numeric, and both the DoH and the destination TLS
    // connection verify their host names.
    let path = format!("/dns-query?name={hostname}&type=A");
    for bootstrap in ["1.1.1.1", "1.0.0.1"] {
        let limit = remaining(deadline)?.min(Duration::from_millis(1400));
        let Ok(resolver) = client(&[("cloudflare-dns.com", address(bootstrap)?)]) else {
            continue;
        };
        let request = Request {
            host: "cloudflare-dns.com",
            path: &path,
            payload: None,
            limit,
            read_body: true,
        };
        let Ok((200, body)) = https(&resolver, request).await else {
            continue;
        };
        let Ok(Value::Object(answer)) = serde_json::from_slice::<Value>(&body) else {
            continue;
        };
        if answer.get("Status").and_then(Value::as_f64) != Some(0.0) {
            continue;
        }
        let records = answer.get("Answer").and_then(Value::as_array);
        let found = public_ipv4(
            records
                .into_iter()
                .flatten()
                .filter(|record| record["type"].as_f64() == Some(1.0))
                .filter_map(|record| record["data"].as_str()?.parse().ok()),
        );
        if !found.is_empty() {
            return Ok(found);
        }
    }
    Err("external-dns-unavailable")
}

/// Exactly one attempt per cycle: a request whose answer was lost is never repeated
/// against another address, because it could have been delivered.
async fn external_request(
    hostname: &'static str,
    path: &str,
    payload: Option<Vec<u8>>,
) -> Watch<(u16, Vec<u8>)> {
    let deadline = Instant::now() + Duration::from_secs(6);
    let operation = async {
        let found = external_addresses(hostname, deadline).await?;
        let target = client(&[(hostname, IpAddr::V4(found[0]))])?;
        let request = Request {
            host: hostname,
            path,
            payload,
            limit: remaining(deadline)?,
            read_body: true,
        };
        https(&target, request).await
    };
    tokio::time::timeout(Duration::from_secs(6), operation)
        .await
        .map_err(|_| "timeout")?
}

fn initial_state(now: f64, boot_id: &str) -> State {
    State {
        version: Num::Int(1),
        boot_id: boot_id.to_owned(),
        grace_until: Num::Float(now + GRACE),
        checks: BTreeMap::new(),
        incident: None,
        delivered_incident: false,
        last_notice_at: Num::Int(0),
        notice_retry_at: Num::Int(0),
        notify_failures: Num::Int(0),
        heartbeat_failures: Num::Int(0),
        last_heartbeat: Num::Int(0),
        last_loop: Num::Int(0),
        warnings: Vec::new(),
    }
}

/// The state transition alone. Whether a notification was delivered is recorded later.
fn evaluate(
    state: &mut State,
    results: &[Probe; 6],
    now: f64,
    boot_id: &str,
    uptime: f64,
) {
    if state.boot_id != boot_id {
        state.boot_id = boot_id.to_owned();
        state.grace_until = Num::Float(now + (GRACE - uptime).max(0.0));
        state.checks.clear();
    }
    // Clamp both after a large backward correction of the wall clock.
    if state.grace_until.get() > now + GRACE {
        state.grace_until = Num::Float(now + GRACE);
    }
    if state.notice_retry_at.get() > now + RETRY {
        state.notice_retry_at = Num::Float(now + RETRY);
    }
    for (target, result) in TARGETS.iter().zip(results) {
        let previous = state.checks.get(target.0).map_or(0, |check| check.failures);
        let check = Check {
            ok: result.ok,
            reason: result.reason.to_owned(),
            status: result.status,
            checked_at: Num::Float(now),
            failures: if result.ok {
                0
            } else {
                (previous + 1).min(1_000_000)
            },
        };
        state.checks.insert(target.0.to_owned(), check);
    }
    let mut confirmed = TARGETS
        .iter()
        .filter(|target| state.checks[target.0].failures >= FAILURES)
        .map(|target| target.0.to_owned())
        .collect::<Vec<_>>();
    if confirmed.iter().any(|name| name == "pve") {
        // The monitor checks fail with PVE, so they are grouped into its incident.
        confirmed = vec!["pve".to_owned()];
    }
    if state.incident.is_some() && results.iter().all(|result| result.ok) {
        state.incident = None;
    } else if !confirmed.is_empty() && now >= state.grace_until.get() {
        match &mut state.incident {
            Some(incident) => incident.affected = confirmed,
            None => {
                state.incident = Some(Incident {
                    started_at: Num::Float(now),
                    affected: confirmed,
                });
            }
        }
    }
    state.last_loop = Num::Float(now);
    state.warnings = TARGETS
        .iter()
        .zip(results)
        .filter(|(_, result)| !result.ok)
        .map(|(target, _)| format!("check-{}", target.0))
        .collect();
    if now < state.grace_until.get() {
        state.warnings.push("boot-grace".to_owned());
    }
}

fn notification_due(state: &State, now: f64, repeat_reminders: bool) -> Option<Kind> {
    if now < state.grace_until.get() || now < state.notice_retry_at.get() {
        return None;
    }
    match (&state.incident, state.delivered_incident) {
        (Some(_), false) => Some(Kind::Incident),
        (None, true) => Some(Kind::Recovery),
        (Some(_), true)
            if repeat_reminders && now - state.last_notice_at.get() >= REPEAT =>
        {
            Some(Kind::Reminder)
        }
        _ => None,
    }
}

/// Keep actual checks and incident metrics intact. Decide which failing
/// probes can be announced before the PVE grouping hides the other names.
fn reportable(state: &State, policy: &Delivery, now: f64) -> Vec<String> {
    let at = chrono::DateTime::from_timestamp_millis((now * 1000.) as i64);
    let mut probes = TARGETS
        .iter()
        .filter(|(name, _, _)| {
            state.checks[*name].failures >= FAILURES
                && !at.is_some_and(|t| policy.quiet_probe(t, name))
        })
        .map(|(name, _, _)| name.to_string())
        .collect::<Vec<_>>();
    if probes.first().is_some_and(|v| v == "pve") {
        probes.truncate(1);
    }
    probes
}

fn message_for(affected: &[String], kind: Kind) -> (&'static str, String) {
    let title = match kind {
        Kind::Recovery => {
            return (
                "Homelab recovered",
                "Sentinel confirms PVE and all monitor health checks are healthy again."
                    .to_owned(),
            );
        }
        Kind::Incident => "Homelab incident",
        Kind::Reminder => "Homelab still unhealthy",
    };
    let detail = if affected == ["pve"] {
        "PVE HTTPS is unhealthy from Sentinel. Dependent monitor failures are grouped into this incident.".to_owned()
    } else {
        format!(
            "Sentinel confirms unhealthy monitor checks: {}.",
            affected.join(", ")
        )
    };
    (
        title,
        detail
            + " This is a service/TLS/reachability check, not proof of a power failure.",
    )
}

async fn send_notification(config: &Config, affected: &[String], kind: Kind) -> bool {
    let (title, message) = message_for(affected, kind);
    let prefix = if config.silent_test { "TEST: " } else { "" };
    let payload = serde_json::json!({
        "token": config.pushover_token,
        "user": config.pushover_user,
        "priority": if config.silent_test { -1 } else { 0 },
        "title": format!("{prefix}{title}"),
        "message": message,
    });
    let Ok(body) = serde_json::to_vec(&payload) else {
        return false;
    };
    match external_request("api.pushover.net", "/1/messages.json", Some(body)).await {
        Ok((200, data)) => serde_json::from_slice::<Value>(&data).is_ok_and(|answer| {
            answer.is_object() && answer["status"].as_f64() == Some(1.0)
        }),
        _ => false,
    }
}

fn record_notification(state: &mut State, kind: Kind, succeeded: bool, now: f64) {
    state.notice_retry_at = Num::Float(now + RETRY);
    if succeeded {
        state.delivered_incident = kind != Kind::Recovery;
        state.last_notice_at = Num::Float(now);
    } else {
        state.notify_failures.increment();
        state.warnings.push("notification-failed".to_owned());
    }
}

async fn send_heartbeat(config: &Config) -> bool {
    // Healthchecks can answer 200 for an unknown or rate limited check.
    match external_request("hc-ping.com", &config.heartbeat_path, None).await {
        Ok((200, data)) => data.trim_ascii() == b"OK",
        _ => false,
    }
}

fn read_root_file(path: &Path, secret: bool, limit: u64) -> Watch<Vec<u8>> {
    let unsafe_file = "unsafe-file-permissions-or-size";
    let source = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .map_err(|_| "unreadable-file")?;
    let info = source.metadata().map_err(|_| unsafe_file)?;
    let forbidden = if secret { 0o077 } else { 0o022 };
    if !info.is_file()
        || info.uid() != 0
        || info.mode() & forbidden != 0
        || info.len() > limit
    {
        return Err(unsafe_file);
    }
    let mut data = Vec::new();
    source
        .take(limit + 1)
        .read_to_end(&mut data)
        .map_err(|_| "unreadable-file")?;
    Ok(data)
}

fn text<'a>(config: &'a serde_json::Map<String, Value>, key: &str) -> Watch<&'a str> {
    let value = config.get(key).ok_or("invalid-config-fields")?;
    Ok(value.as_str().unwrap_or(""))
}

fn load_config() -> Watch<Config> {
    let data = read_root_file(Path::new(CONFIG), true, 16384)?;
    let Ok(Value::Object(config)) = serde_json::from_slice::<Value>(&data) else {
        return Err("invalid-config-fields");
    };
    let allowed = [
        "pushover_user",
        "pushover_token",
        "heartbeat_url",
        "silent_test",
        "repeat_reminders",
    ];
    if config.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err("invalid-config-fields");
    }
    let key = |name: &str| -> Watch<String> {
        let value = text(&config, name)?;
        if value.len() != 30 || !value.bytes().all(|c| c.is_ascii_alphanumeric()) {
            return Err("invalid-notification-key-format");
        }
        Ok(value.to_owned())
    };
    let (pushover_user, pushover_token) = (key("pushover_user")?, key("pushover_token")?);
    let invalid = "invalid-heartbeat-url";
    let heartbeat =
        url::Url::parse(text(&config, "heartbeat_url")?).map_err(|_| invalid)?;
    let path = heartbeat.path();
    let uuid = path.len() == 37
        && path.bytes().enumerate().all(|(index, c)| match index {
            0 => c == b'/',
            9 | 14 | 19 | 24 => c == b'-',
            _ => c.is_ascii_hexdigit(),
        });
    if heartbeat.scheme() != "https"
        || heartbeat.host_str() != Some("hc-ping.com")
        || heartbeat.port().is_some()
        || !heartbeat.username().is_empty()
        || heartbeat.password().is_some()
        || heartbeat.query().is_some()
        || heartbeat.fragment().is_some()
        || !uuid
    {
        return Err(invalid);
    }
    let flag = |name: &str, default: bool| match config.get(name) {
        None => Ok(default),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err("invalid-config-boolean"),
    };
    Ok(Config {
        pushover_user,
        pushover_token,
        heartbeat_path: path.to_owned(),
        silent_test: flag("silent_test", false)?,
        repeat_reminders: flag("repeat_reminders", true)?,
    })
}

fn known(name: &String) -> bool {
    TARGETS.iter().any(|target| target.0 == name)
}

fn load_state(now: f64, boot_id: &str) -> Watch<State> {
    let path = Path::new(STATE_DIR).join("state.json");
    if fs::symlink_metadata(&path).is_err() {
        return Ok(initial_state(now, boot_id));
    }
    let data = read_root_file(&path, true, 65536)?;
    let state: State = serde_json::from_slice(&data).map_err(|_| "invalid-state")?;
    if state.version.get() != 1.0 {
        return Err("invalid-state");
    }
    let counters = [
        state.grace_until,
        state.last_notice_at,
        state.notice_retry_at,
        state.notify_failures,
        state.heartbeat_failures,
        state.last_heartbeat,
        state.last_loop,
    ];
    if counters
        .iter()
        .any(|value| !(0.0..1e12).contains(&value.get()))
    {
        return Err("invalid-state-counter");
    }
    if state
        .checks
        .iter()
        .any(|(name, check)| !known(name) || check.failures > 1_000_000)
    {
        return Err("invalid-state-check");
    }
    if state.incident.as_ref().is_some_and(|incident| {
        incident.affected.is_empty() || !incident.affected.iter().all(known)
    }) {
        return Err("invalid-state-incident");
    }
    Ok(state)
}

fn metrics_text(state: &State) -> String {
    let mut lines = vec![
        format!(
            "sentinel_watch_last_loop_timestamp_seconds {}",
            state.last_loop
        ),
        format!(
            "sentinel_watch_last_heartbeat_timestamp_seconds {}",
            state.last_heartbeat
        ),
        format!(
            "sentinel_watch_notification_failures_total {}",
            state.notify_failures
        ),
        format!(
            "sentinel_watch_heartbeat_failures_total {}",
            state.heartbeat_failures
        ),
        format!(
            "sentinel_watch_incident_active {}",
            u8::from(state.incident.is_some())
        ),
        format!("sentinel_watch_warning_count {}", state.warnings.len()),
    ];
    for (name, ..) in TARGETS {
        let check = &state.checks[name];
        lines.push(format!(
            "sentinel_watch_check_success{{check=\"{name}\"}} {}",
            u8::from(check.ok)
        ));
        lines.push(format!(
            "sentinel_watch_check_consecutive_failures{{check=\"{name}\"}} {}",
            check.failures
        ));
    }
    lines.join("\n") + "\n"
}

fn persist(state: &State) -> Watch<()> {
    let mut text = String::new();
    crate::python_json::sorted_json(
        &serde_json::to_value(state).map_err(|_| "invalid-state")?,
        &mut text,
    );
    text.push('\n');
    let write = |path: &Path, data: &str, mode: u32| {
        let output = Output {
            prefix: ".sentinel-watch-",
            mode,
            root_directory: false,
            forbidden: 0,
        };
        monitoring::publish(path, data.as_bytes(), &output)
            .map_err(|_| "unsafe-output-target")
    };
    write(&Path::new(STATE_DIR).join("state.json"), &text, 0o600)?;
    write(Path::new(TEXTFILE), &metrics_text(state), 0o644)
}

/// What a cycle does outside its own state: the real services, or a record for the
/// offline self-test.
enum Effects<'a> {
    Live(&'a Config),
    Offline(&'a mut Vec<Kind>),
}
impl Effects<'_> {
    fn repeat_reminders(&self) -> bool {
        match self {
            Effects::Live(config) => config.repeat_reminders,
            Effects::Offline(_) => true,
        }
    }
    fn save(&self, state: &State) -> Watch<()> {
        match self {
            Effects::Live(_) => persist(state),
            Effects::Offline(_) => Ok(()),
        }
    }
    async fn notify(&mut self, affected: &[String], kind: Kind) -> bool {
        match self {
            Effects::Live(config) => send_notification(config, affected, kind).await,
            Effects::Offline(notices) => {
                notices.push(kind);
                true
            }
        }
    }
    async fn heartbeat(&self) -> bool {
        match self {
            Effects::Live(config) => send_heartbeat(config).await,
            Effects::Offline(_) => true,
        }
    }
}

async fn run_cycle(
    effects: &mut Effects<'_>,
    state: &mut State,
    results: &[Probe; 6],
    now: f64,
    boot: (&str, f64),
    policy: &Delivery,
) -> Watch<()> {
    evaluate(state, results, now, boot.0, boot.1);
    let affected = reportable(state, policy, now);
    if policy.phone_off && state.incident.is_none() {
        state.delivered_incident = false;
    }
    let kind = notification_due(state, now, effects.repeat_reminders()).filter(|_| {
        !policy.phone_off && (state.incident.is_none() || !affected.is_empty())
    });
    if kind.is_some() {
        state.notice_retry_at = Num::Float(now + RETRY);
    }
    // The complete check batch and the intent to retry must be durable first.
    effects.save(state)?;
    if let Some(kind) = kind {
        let notified = effects.notify(&affected, kind).await;
        record_notification(state, kind, notified, now);
        effects.save(state)?;
    }
    // A PVE outage or a failed push is not a broken watcher loop. The dead man heartbeat
    // is sent only after the actual batch and the persisted state.
    if effects.heartbeat().await {
        state.last_heartbeat = Num::Float(now);
    } else {
        state.heartbeat_failures.increment();
        state.warnings.push("heartbeat-failed".to_owned());
    }
    effects.save(state)
}

async fn self_test() -> Watch<()> {
    let mut state = initial_state(1000.0, "offline-boot");
    state.grace_until = Num::Float(1000.0);
    let healthy = [Probe {
        ok: true,
        reason: "ok",
        status: 200,
    }; 6];
    let failed = [Probe::failed("timeout", 0); 6];
    let mut notices = Vec::new();
    for (now, results) in [
        (1000.0, failed),
        (1060.0, failed),
        (1120.0, failed),
        (1180.0, failed),
        (1240.0, healthy),
        (1300.0, healthy),
    ] {
        let mut effects = Effects::Offline(&mut notices);
        let boot = ("offline-boot", 1000.0);
        run_cycle(
            &mut effects,
            &mut state,
            &results,
            now,
            boot,
            &Delivery::default(),
        )
        .await?;
    }
    if notices != [Kind::Incident, Kind::Recovery] {
        return Err("offline-self-test-failed");
    }
    println!(
        "Offline self-test passed: one grouped incident, deduplication, one recovery; no network or files changed."
    );
    Ok(())
}

fn trusted(path: Option<&Path>, directory: bool, forbidden: u32) -> bool {
    path.and_then(|path| fs::symlink_metadata(path).ok())
        .is_some_and(|info| {
            (if directory {
                info.is_dir()
            } else {
                info.is_file()
            }) && info.uid() == 0
                && info.mode() & forbidden == 0
        })
}

async fn live() -> Watch<()> {
    if unsafe { libc::geteuid() } != 0 {
        return Err("normal-mode-requires-linux-root");
    }
    // The program that reads the notification keys must be writable by root alone.
    let program = std::env::current_exe().map_err(|_| "unsafe-source-directory")?;
    if !trusted(Some(&program), false, 0o022) || !trusted(program.parent(), true, 0o022) {
        return Err("unsafe-source-directory");
    }
    if !trusted(Some(Path::new(STATE_DIR)), true, 0o077) {
        return Err("unsafe-state-directory");
    }
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(Path::new(STATE_DIR).join(".lock"))
        .map_err(|_| "unsafe-state-directory")?;
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err("cycle-already-running");
    }
    let config = load_config()?;
    let clock = || monitoring::unix_time().map_err(|_| "clock-unavailable");
    let now = clock()?;
    let system =
        |path: &str| fs::read_to_string(path).map_err(|_| "boot-state-unavailable");
    let boot_id = system("/proc/sys/kernel/random/boot_id")?.trim().to_owned();
    let uptime = system("/proc/uptime")?
        .split_whitespace()
        .next()
        .and_then(|seconds| seconds.parse::<f64>().ok())
        .ok_or("boot-state-unavailable")?;
    let mut state = load_state(now, &boot_id)?;
    let results = check_batch().await;
    let mut effects = Effects::Live(&config);
    let boot = (boot_id.as_str(), uptime);
    let path = Path::new(crate::notification_policy::FILE);
    let policy = if path.try_exists().unwrap_or(true) {
        read_root_file(path, true, 262_144)
            .ok()
            .and_then(|b| serde_json::from_slice::<Delivery>(&b).ok())
            .filter(Delivery::valid)
            .unwrap_or_else(|| {
                tracing::warn!("Invalid phone policy, using normal alert delivery");
                Delivery::default()
            })
    } else {
        Delivery::default()
    };
    run_cycle(&mut effects, &mut state, &results, clock()?, boot, &policy).await?;
    println!(
        "Sentinel watcher cycle completed; incident={}; warnings={}",
        u8::from(state.incident.is_some()),
        state.warnings.len()
    );
    Ok(())
}

pub(super) async fn run_verb(options: &[String]) -> crate::Result<()> {
    let outcome = match options {
        [] => tokio::time::timeout(Duration::from_secs(27), live())
            .await
            .unwrap_or(Err("cycle-deadline")),
        [option] if option == "--self-test" => self_test().await,
        [option] if option == "--dry-run" => {
            let results = check_batch().await;
            let batch = TARGETS
                .iter()
                .zip(results)
                .map(|(target, result)| {
                    let probe = serde_json::json!({
                        "ok": result.ok,
                        "reason": result.reason,
                        "status": result.status,
                    });
                    (target.0.to_owned(), probe)
                })
                .collect::<serde_json::Map<_, _>>();
            let mut text = String::new();
            crate::python_json::sorted_json(&Value::Object(batch), &mut text);
            println!("{text}");
            Ok(())
        }
        _ => Err("invalid-option"),
    };
    outcome.map_err(|code| {
        // The code is one of the fixed texts of this file, never an error of a library:
        // those can contain addresses, response content, credentials or TLS peer data.
        println!("Sentinel watcher failed safely ({code}); no secret details logged.");
        code.into()
    })
}
