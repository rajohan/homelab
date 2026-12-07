//! Owned apex and media A records, plus AAAA once approved, at Cloudflare.
//! Read-only by default and never deletes a record. Errors are fixed
//! categories: no API response or credential reaches the output.
use crate::command;
use reqwest_mcp::{Client, Method, redirect::Policy};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::Write,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    time::Duration,
};

/// Each name with its Cloudflare proxy mode.
const NAMES: [(&str, bool); 2] = [("rajohan.no", true), ("proxy.rajohan.no", false)];
const ZONE: &str = "rajohan.no";
const CONFIG: &str = "/etc/homelab-edge-ddns.json";
const STATE: &str = "/var/lib/homelab-edge-ddns/owned-records.json";
const API: &str = "https://api.cloudflare.com/client/v4/";
const LIMIT: usize = 2_000_000;

type Checked<T> = std::result::Result<T, &'static str>;

struct Config {
    owner: String,
    publish_approved: bool,
    wan_ipv6_approved: bool,
}

fn networks<const N: usize>(values: [&str; N]) -> [(u128, u32); N] {
    values.map(|value| {
        let (address, prefix) = value.split_once('/').unwrap_or((value, "128"));
        let bits = match address.parse() {
            Ok(IpAddr::V4(ip)) => u128::from(u32::from(ip)) << 96,
            Ok(IpAddr::V6(ip)) => u128::from(ip),
            Err(_) => unreachable!("fixed network list"),
        };
        (bits, prefix.parse().unwrap_or(128))
    })
}

fn within(bits: u128, nets: &[(u128, u32)]) -> bool {
    nets.iter()
        .any(|(net, prefix)| *prefix == 0 || (bits ^ net) >> (128 - prefix) == 0)
}

/// Globally reachable unicast, following the IANA special-purpose registries.
fn global_v4(ip: Ipv4Addr) -> bool {
    let bits = u128::from(u32::from(ip)) << 96;
    let special = networks([
        "0.0.0.0/8",
        "10.0.0.0/8",
        "100.64.0.0/10",
        "127.0.0.0/8",
        "169.254.0.0/16",
        "172.16.0.0/12",
        "192.0.0.0/24",
        "192.0.2.0/24",
        "192.168.0.0/16",
        "198.18.0.0/15",
        "198.51.100.0/24",
        "203.0.113.0/24",
        "240.0.0.0/4",
    ]);
    let exceptions = networks(["192.0.0.9/32", "192.0.0.10/32"]);
    !within(bits, &special) || within(bits, &exceptions)
}

fn global_v6(ip: Ipv6Addr) -> bool {
    let bits = u128::from(ip);
    let special = networks([
        "::/127",
        "::ffff:0:0/96",
        "64:ff9b:1::/48",
        "100::/64",
        "2001::/23",
        "2001:db8::/32",
        "2002::/16",
        "3fff::/20",
        "5f00::/16",
        "fc00::/7",
        "fe80::/10",
    ]);
    let exceptions = networks([
        "2001:1::1/128",
        "2001:1::2/128",
        "2001:3::/32",
        "2001:4:112::/48",
        "2001:20::/28",
        "2001:30::/28",
    ]);
    !within(bits, &special) || within(bits, &exceptions)
}

fn public_ip(value: &str, version: u8) -> Checked<String> {
    const INVALID: &str = "public_address_required";
    match (value.parse().map_err(|_| INVALID)?, version) {
        (IpAddr::V4(ip), 4) if global_v4(ip) && !ip.is_multicast() => Ok(ip.to_string()),
        (IpAddr::V6(ip), 6) if global_v6(ip) && !ip.is_multicast() => Ok(ip.to_string()),
        _ => Err(INVALID),
    }
}

async fn interface_addresses() -> Checked<Vec<Value>> {
    const INVALID: &str = "interface_inventory";
    let (status, out) = command::capture_with_timeout(
        "/usr/sbin/ip",
        ["-j", "address", "show", "dev", "ens19"],
        false,
        Duration::from_secs(5),
    )
    .await
    .map_err(|_| INVALID)?;
    if !status.success() {
        return Err(INVALID);
    }
    let data: Value = serde_json::from_str(&out).map_err(|_| INVALID)?;
    let values = match data.as_array().map(Vec::as_slice) {
        Some([interface]) => interface
            .get("addr_info")
            .and_then(Value::as_array)
            .ok_or(INVALID)?,
        _ => return Err(INVALID),
    };
    if !values.iter().all(Value::is_object) {
        return Err(INVALID);
    }
    // The exact Edge IPv4 address is required independently of IPv6.
    if !values.iter().any(|a| {
        a.get("family") == Some(&json!("inet"))
            && a.get("local") == Some(&json!("10.77.50.2"))
    }) {
        return Err("edge_address_missing");
    }
    Ok(values.clone())
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_f64() != Some(0.0),
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Array(value)) => !value.is_empty(),
        Some(Value::Object(value)) => !value.is_empty(),
    }
}

/// The single preferred, non-temporary global IPv6 address.
fn local_ipv6(info: &[Value]) -> Checked<String> {
    const INVALID: &str = "ipv6_address_required";
    const TRANSIENT: [&str; 4] = ["temporary", "deprecated", "tentative", "dadfailed"];
    let zero = |value: Option<&Value>| value.and_then(Value::as_f64) == Some(0.0);
    let mut values = BTreeSet::new();
    for a in info {
        if a.get("family") != Some(&json!("inet6"))
            || a.get("scope") != Some(&json!("global"))
        {
            continue;
        }
        let flags = match a.get("flags") {
            None => &[][..],
            Some(Value::Array(flags)) => flags.as_slice(),
            Some(_) => return Err(INVALID),
        };
        if TRANSIENT.iter().any(|key| truthy(a.get(*key)))
            || flags
                .iter()
                .any(|flag| flag.as_str().is_some_and(|f| TRANSIENT.contains(&f)))
        {
            continue;
        }
        if zero(a.get("preferred_life_time")) || zero(a.get("valid_life_time")) {
            continue;
        }
        let local = a.get("local").and_then(Value::as_str).ok_or(INVALID)?;
        match local.parse::<IpAddr>().map_err(|_| INVALID)? {
            IpAddr::V6(ip) if !global_v6(ip) => continue,
            IpAddr::V4(ip) if !global_v4(ip) => continue,
            _ => {}
        }
        values.insert(public_ip(local, 6)?);
    }
    match values.len() {
        1 => values.pop_first().ok_or(INVALID),
        _ => Err(INVALID),
    }
}

fn read_config() -> Checked<Config> {
    const INVALID: &str = "invalid_config";
    let meta = fs::symlink_metadata(CONFIG).map_err(|_| INVALID)?;
    if !meta.is_file() || meta.uid() != 0 || meta.mode() & 0o022 != 0 {
        return Err("unsafe_config");
    }
    let data: Value = serde_json::from_slice(&fs::read(CONFIG).map_err(|_| INVALID)?)
        .map_err(|_| INVALID)?;
    let data = data.as_object().ok_or(INVALID)?;
    let keys = [
        "names",
        "zone",
        "owner",
        "publish_approved",
        "wan_ipv6_approved",
    ];
    if data.len() != keys.len() || !keys.iter().all(|key| data.contains_key(*key)) {
        return Err(INVALID);
    }
    if data["names"] != json!(NAMES.map(|(name, _)| name)) || data["zone"] != ZONE {
        return Err("config_scope");
    }
    let owner = data["owner"]
        .as_str()
        .filter(|owner| {
            owner.strip_prefix("homelab-edge-").is_some_and(|id| {
                id.len() == 32
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
        })
        .ok_or("config_scope")?;
    Ok(Config {
        owner: owner.to_owned(),
        publish_approved: data["publish_approved"].as_bool().ok_or(INVALID)?,
        wan_ipv6_approved: data["wan_ipv6_approved"].as_bool().ok_or(INVALID)?,
    })
}

/// Python's default JSON text: sorted keys, `, ` and `: ` separators.
fn sorted_json(value: &Value, out: &mut String) {
    match value {
        Value::Array(values) => {
            out.push('[');
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                sorted_json(value, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut entries = map.iter().collect::<Vec<_>>();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            out.push('{');
            for (index, (key, value)) in entries.into_iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                out.push_str(&Value::from(key.as_str()).to_string());
                out.push_str(": ");
                sorted_json(value, out);
            }
            out.push('}');
        }
        scalar => out.push_str(&scalar.to_string()),
    }
}

fn save_state(state: &Value) -> Checked<()> {
    const FAILURE: &str = "state_write_failed";
    let path = Path::new(STATE);
    let parent = path.parent().ok_or(FAILURE)?;
    let mut body = String::new();
    sorted_json(state, &mut body);
    body.push('\n');
    // The temporary file is removed again if any step fails.
    let mut temp = tempfile::Builder::new()
        .prefix(".ddns-")
        .tempfile_in(parent)
        .map_err(|_| FAILURE)?;
    temp.write_all(body.as_bytes()).map_err(|_| FAILURE)?;
    temp.as_file().sync_all().map_err(|_| FAILURE)?;
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|_| FAILURE)?;
    temp.persist(path).map_err(|_| FAILURE)?;
    File::open(parent)
        .and_then(|dir| dir.sync_all())
        .map_err(|_| FAILURE)
}

fn load_state(owner: &str) -> Checked<Value> {
    const INVALID: &str = "invalid_state";
    let path = Path::new(STATE);
    if !path.exists() {
        return Ok(json!({"owner": owner, "records": {}}));
    }
    let meta = fs::symlink_metadata(path).map_err(|_| INVALID)?;
    if !meta.is_file() || meta.mode() & 0o077 != 0 {
        return Err("unsafe_state");
    }
    let state: Value = serde_json::from_slice(&fs::read(path).map_err(|_| INVALID)?)
        .map_err(|_| INVALID)?;
    if state.get("owner").and_then(Value::as_str) != Some(owner) {
        return Err("state_owner");
    }
    if !state.get("records").is_some_and(Value::is_object) {
        return Err(INVALID);
    }
    Ok(state)
}

fn check_record(
    record: &Value,
    (name, proxied): (&str, bool),
    kind: &str,
    owner: &str,
    saved: Option<&Value>,
) -> Checked<()> {
    let field = |key: &str| record.get(key).ok_or("invalid_record");
    if field("name")? != name
        || field("type")? != kind
        || record.get("comment").and_then(Value::as_str) != Some(owner)
    {
        return Err("record_not_owned");
    }
    if record.get("proxied") != Some(&Value::Bool(proxied)) {
        return Err("record_proxy_changed");
    }
    if let Some(saved) = saved.filter(|saved| truthy(Some(saved)))
        && field("id")? != saved.get("id").ok_or("invalid_state")?
    {
        return Err("record_id_changed");
    }
    Ok(())
}

/// Identifiers become a URL path segment, so only plain ones are accepted.
fn identifier(record: &Value) -> Checked<&str> {
    record
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| {
            !id.is_empty()
                && id.len() <= 64
                && id.bytes().all(|b| b.is_ascii_alphanumeric())
        })
        .ok_or("invalid_record")
}

fn kind_of(record: &Value) -> Option<&str> {
    record.get("type").and_then(Value::as_str)
}

struct Cloudflare {
    client: Client,
    token: String,
}

impl Cloudflare {
    /// Reads at most `limit` bytes. A longer body fails unless `truncate` is set.
    async fn body(
        response: reqwest_mcp::Response,
        limit: usize,
        truncate: bool,
    ) -> Checked<Vec<u8>> {
        const FAILURE: &str = "request_failed";
        let mut response = response;
        if !response.status().is_success() {
            return Err(FAILURE);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| FAILURE)? {
            let room = limit - bytes.len();
            if chunk.len() > room {
                if !truncate {
                    return Err(FAILURE);
                }
                bytes.extend_from_slice(&chunk[..room]);
                break;
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }

    async fn api(
        &self,
        method: Method,
        path: &str,
        payload: Option<&Value>,
    ) -> Checked<Value> {
        const FAILURE: &str = "cloudflare_api_failed";
        let mut request = self
            .client
            .request(method, format!("{API}{path}"))
            .timeout(Duration::from_secs(15))
            .bearer_auth(&self.token)
            .header("Content-Type", "application/json");
        if let Some(payload) = payload {
            request = request.body(payload.to_string());
        }
        let response = request.send().await.map_err(|_| FAILURE)?;
        let bytes = Self::body(response, LIMIT, false)
            .await
            .map_err(|_| FAILURE)?;
        let mut value: Value = serde_json::from_slice(&bytes).map_err(|_| FAILURE)?;
        if value.get("success") != Some(&Value::Bool(true)) {
            return Err(FAILURE);
        }
        value.get_mut("result").map(Value::take).ok_or(FAILURE)
    }

    /// A numeric IPv4 destination prevents publishing the outbound IPv6 address
    /// or a resolver address. This request carries no API credentials.
    async fn public_ipv4(&self) -> Checked<String> {
        const FAILURE: &str = "public_address_lookup_failed";
        let response = self
            .client
            .get("https://1.1.1.1/cdn-cgi/trace")
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .map_err(|_| FAILURE)?;
        let bytes = Self::body(response, 4096, true)
            .await
            .map_err(|_| FAILURE)?;
        let trace = str::from_utf8(&bytes)
            .ok()
            .filter(|trace| trace.is_ascii())
            .ok_or(FAILURE)?;
        let ip = trace
            .lines()
            .filter_map(|line| line.split_once('='))
            .rfind(|(key, _)| *key == "ip")
            .ok_or(FAILURE)?
            .1;
        public_ip(ip, 4)
    }
}

fn token() -> Checked<String> {
    const INVALID: &str = "invalid_credential";
    let path =
        match std::env::var_os("CREDENTIALS_DIRECTORY").filter(|dir| !dir.is_empty()) {
            Some(dir) => PathBuf::from(dir).join("cloudflare-dns-token"),
            None => PathBuf::from("/etc/homelab-edge/secrets/cloudflare-dns-token"),
        };
    let token = fs::read(&path)
        .ok()
        .and_then(|raw| String::from_utf8(raw).ok())
        .ok_or(INVALID)?;
    let token = token.trim();
    if token.is_empty() || token.contains('\n') {
        return Err(INVALID);
    }
    Ok(token.to_owned())
}

struct Change {
    key: String,
    current: Option<String>,
    name: (&'static str, bool),
    kind: &'static str,
    payload: Value,
}

async fn update(apply: bool) -> Checked<String> {
    let host =
        fs::read_to_string("/proc/sys/kernel/hostname").map_err(|_| "expected_edge")?;
    if host.trim_end_matches('\n').split('.').next() != Some("edge") {
        return Err("expected_edge");
    }
    let conf = read_config()?;
    if apply && !conf.publish_approved {
        return Err("publish_not_approved");
    }
    // AAAA is published only after the matching WAN rule has been verified.
    let kinds: &[&'static str] = if conf.wan_ipv6_approved {
        &["A", "AAAA"]
    } else {
        &["A"]
    };
    // An A-only updater must keep working during IPv6 prefix rotation or
    // temporary loss. This does not disable or delete any IPv6 configuration.
    let ipv6 = match local_ipv6(&interface_addresses().await?) {
        Ok(ipv6) => Some(ipv6),
        Err(_) if !conf.wan_ipv6_approved => None,
        Err(error) => return Err(error),
    };
    let token = token()?;
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let cloudflare = Cloudflare {
        client: Client::builder()
            .redirect(Policy::none())
            .user_agent("homelab-edge-ddns")
            .build()
            .map_err(|_| "request_failed")?,
        token,
    };
    let ipv4 = cloudflare.public_ipv4().await?;
    let address = |kind: &str| {
        if kind == "A" {
            Some(&ipv4)
        } else {
            ipv6.as_ref()
        }
    };
    let zones = cloudflare
        .api(Method::GET, &format!("zones?name={ZONE}"), None)
        .await?;
    let zone = match zones.as_array().map(Vec::as_slice) {
        Some([zone]) if zone.get("name") == Some(&json!(ZONE)) => identifier(zone)?,
        _ => return Err("zone_not_exact"),
    };
    let base = format!("zones/{zone}/dns_records");
    let mut state = load_state(&conf.owner)?;
    let saved = |state: &Value, key: &str| state["records"].get(key).cloned();
    let mut changes = Vec::new();
    for (name, proxied) in NAMES {
        let records = cloudflare
            .api(
                Method::GET,
                &format!("{base}?name={name}&per_page=100"),
                None,
            )
            .await?;
        let records = records.as_array().ok_or("invalid_record")?;
        // Apex mail, SPF and validation records are only observed, never altered.
        let allowed: &[&str] = if name == ZONE {
            &["A", "AAAA", "MX", "TXT", "CAA"]
        } else {
            &["A", "AAAA"]
        };
        if records.len() >= 100
            || records.iter().any(|record| {
                record.get("name") != Some(&json!(name))
                    || !kind_of(record).is_some_and(|kind| allowed.contains(&kind))
            })
        {
            return Err("record_needs_review");
        }
        // An existing AAAA is never silently removed or taken over.
        if !conf.wan_ipv6_approved && records.iter().any(|r| kind_of(r) == Some("AAAA")) {
            return Err("ipv6_record_not_approved");
        }
        for &kind in kinds {
            let key = format!("{name}/{kind}");
            let mut matching = records.iter().filter(|r| kind_of(r) == Some(kind));
            let current = matching.next();
            if matching.next().is_some() {
                return Err("multiple_address_records");
            }
            if let Some(current) = current {
                check_record(
                    current,
                    (name, proxied),
                    kind,
                    &conf.owner,
                    saved(&state, &key).as_ref(),
                )?;
                state["records"][&key] =
                    json!({"id": current.get("id").ok_or("invalid_record")?});
            } else if state["records"].get(&key).is_some() {
                // Do not silently recreate a record that was owned before.
                return Err("owned_record_disappeared");
            }
            let content = address(kind).ok_or("ipv6_address_required")?;
            if current
                .is_none_or(|current| current.get("content") != Some(&json!(content)))
            {
                changes.push(Change {
                    key,
                    current: current.map(identifier).transpose()?.map(str::to_owned),
                    name: (name, proxied),
                    kind,
                    payload: json!({
                        "name": name,
                        "type": kind,
                        "content": content,
                        "proxied": proxied,
                        "ttl": if proxied { 1 } else { 120 },
                        "comment": conf.owner,
                    }),
                });
            }
        }
    }
    let expected = NAMES
        .iter()
        .flat_map(|(name, _)| kinds.iter().map(move |kind| format!("{name}/{kind}")))
        .collect::<BTreeSet<_>>();
    if state["records"]
        .as_object()
        .is_none_or(|records| records.keys().any(|key| !expected.contains(key)))
    {
        // Old state must be migrated explicitly.
        return Err("state_needs_migration");
    }
    // Every selected record is read and ownership-checked before the first write.
    if apply {
        for change in &changes {
            let value = match &change.current {
                Some(id) => {
                    cloudflare
                        .api(
                            Method::PATCH,
                            &format!("{base}/{id}"),
                            Some(&change.payload),
                        )
                        .await?
                }
                None => {
                    cloudflare
                        .api(Method::POST, &base, Some(&change.payload))
                        .await?
                }
            };
            check_record(
                &value,
                change.name,
                change.kind,
                &conf.owner,
                saved(&state, &change.key).as_ref(),
            )?;
            state["records"][&change.key] =
                json!({"id": value.get("id").ok_or("invalid_record")?});
            save_state(&state)?;
        }
        save_state(&state)?;
    }
    let text = |value: &str| Value::from(value).to_string();
    let list =
        |values: &mut dyn Iterator<Item = String>| values.collect::<Vec<_>>().join(", ");
    Ok(format!(
        concat!(
            r#"{{"mode": {}, "names": [{}], "ipv4": {}, "ipv6": {}, "#,
            r#""changed_or_planned_records": {}, "public_dns_writes": {}, "#,
            r#""proxy_by_name": {{{}}}, "published_types": [{}], "#,
            r#""ipv6_configuration_changed": false, "#,
            r#""public_ipv6_pending_wan_verification": {}}}"#
        ),
        text(if apply { "applied" } else { "read-only-plan" }),
        list(&mut NAMES.iter().map(|(name, _)| text(name))),
        text(&ipv4),
        ipv6.as_deref().map_or("null".into(), text),
        changes.len(),
        if apply { changes.len() } else { 0 },
        list(
            &mut NAMES
                .iter()
                .map(|(name, proxied)| format!("{}: {proxied}", text(name)))
        ),
        list(&mut kinds.iter().map(|kind| text(kind))),
        !conf.wan_ipv6_approved,
    ))
}

async fn locked_update(apply: bool) -> Checked<String> {
    if !apply {
        // A read-only plan never creates local state.
        return update(false).await;
    }
    // systemd already serializes the unit. The lock also protects operator runs.
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(Path::new(STATE).with_file_name(".lock"))
        .map_err(|_| "lock_unavailable")?;
    lock.try_lock().map_err(|_| "lock_busy")?;
    update(true).await
}

/// Prints the plan or the result as one JSON line. Exits with status 1 on any failure.
pub async fn run(flags: &[String]) -> crate::Result<()> {
    let apply = match flags {
        [] => false,
        [flag] if flag == "--apply" => true,
        _ => return Err("invalid_edge_ddns_arguments".into()),
    };
    match locked_update(apply).await {
        Ok(report) => println!("{report}"),
        Err(code) => {
            eprintln!("DDNS stopped: {code}; private API details suppressed");
            std::process::exit(1);
        }
    }
    Ok(())
}
