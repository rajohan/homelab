//! Validation of the database plan and the configuration rendered from it. Nothing here
//! changes the host.
use super::{Checked, Stop};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::net::IpAddr;

const APPS: [&str; 10] = [
    "nextcloud",
    "shlink",
    "aiometadata",
    "aiostreams",
    "bitmagnet",
    "comet",
    "crowdsec",
    "pgadmin_config",
    "homelab_auth",
    "homelab_dashboard",
];
pub(super) const ROOT: &str = "/etc/homelab-database";
pub(super) const SERVICE_USER: &str = "homelab-pgbouncer";
const MAIN_CLIENTS: [&str; 2] = ["10.77.20.2/32", "fde7:3c56:e387:20::2/128"];
const NATIVE_CLIENTS: [&str; 2] = ["10.77.60.2/32", "fde7:3c56:e387:60::2/128"];

pub(super) struct Database {
    pub(super) name: String,
    pub(super) role: String,
    pool_mode: String,
    pub(super) pool_size: i64,
    allowed_clients: Vec<String>,
}
pub(super) struct Plan {
    maintenance: bool,
    postgres_access: bool,
    limit: Option<i64>,
    clients: Vec<String>,
    pub(super) expected_hostname: String,
    listen_addresses: Vec<String>,
    pub(super) tls_dns_name: String,
    pub(super) tls_cert_file: String,
    pub(super) tls_key_file: String,
    pub(super) databases: Vec<Database>,
    resources: [i64; 6],
}

pub(super) fn full(pattern: &str, text: &str) -> bool {
    regex::Regex::new(&format!(r"\A(?:{pattern})\z")).is_ok_and(|r| r.is_match(text))
}
fn field<'a>(value: &'a Value, key: &str) -> Checked<&'a Value> {
    value
        .as_object()
        .ok_or_else(|| Stop::new("TypeError", ""))?
        .get(key)
        .ok_or_else(|| Stop::new("KeyError", key))
}
fn text(value: &Value) -> Checked<&str> {
    value.as_str().ok_or_else(|| Stop::new("TypeError", ""))
}
fn list(value: &Value) -> Checked<&Vec<Value>> {
    value.as_array().ok_or_else(|| Stop::new("TypeError", ""))
}
/// A JSON integer. Booleans and numbers with a fraction or an exponent are not integers.
pub(super) fn integer(value: &Value) -> Option<i64> {
    let number = value.as_number()?;
    if number.is_u64() && !number.is_i64() {
        return Some(i64::MAX);
    }
    number.as_i64()
}
fn flag(plan: &Value, key: &str, detail: &str) -> Checked<bool> {
    match plan.get(key) {
        None => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(Stop::value(detail)),
    }
}

/// An address block whose host bits are all zero, as `(address, prefix length)`.
fn network(text: &str) -> Option<(IpAddr, u8)> {
    let (address, prefix) = match text.split_once('/') {
        Some((address, prefix)) => (address, Some(prefix)),
        None => (text, None),
    };
    let address: IpAddr = address.parse().ok()?;
    let width = if address.is_ipv4() { 32 } else { 128 };
    let prefix = match prefix {
        None => width,
        Some(p) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => {
            p.parse::<u8>().ok().filter(|p| *p <= width)?
        }
        Some(_) => return None,
    };
    let bits = match address {
        IpAddr::V4(a) => u128::from(u32::from(a)) << 96,
        IpAddr::V6(a) => u128::from(a),
    };
    let host = u128::MAX.checked_shr(u32::from(prefix)).unwrap_or(0);
    let host = if address.is_ipv4() {
        host & (u128::from(u32::MAX) << 96)
    } else {
        host
    };
    (bits & host == 0).then_some((address, prefix))
}

pub(super) fn validate(p: &Value) -> Checked<Plan> {
    if !p.is_object() {
        return Err(Stop::new("AttributeError", ""));
    }
    let maintenance = flag(
        p,
        "pgadmin_maintenance",
        "pgadmin_maintenance must be an explicit boolean",
    )?;
    let limit = p.get("pgadmin_maintenance_connection_limit");
    if let Some(value) = limit
        && (!maintenance || !matches!(integer(value), Some(12 | 32)))
    {
        return Err(Stop::value(
            "Only the explicitly reviewed interactive maintenance limits 12 or 32 are allowed",
        ));
    }
    let limit = limit.and_then(integer);
    let reserved = p.get("pgadmin_maintenance_reserved_connections");
    if limit == Some(32) {
        if reserved.and_then(integer) != Some(18) {
            return Err(Stop::value(
                "The reviewed 32-session maintenance budget requires 18 reserved connections",
            ));
        }
    } else if reserved.is_some() {
        return Err(Stop::value(
            "Reserved maintenance headroom is only configured with the reviewed 32-session budget",
        ));
    }
    let reserved = reserved.and_then(integer);
    let postgres_access = flag(
        p,
        "pgadmin_postgres_access",
        "Maintenance postgres access must be an explicit boolean",
    )?;
    if postgres_access && !maintenance {
        return Err(Stop::value(
            "Maintenance postgres access requires the existing maintenance role",
        ));
    }
    let both = [MAIN_CLIENTS, NATIVE_CLIENTS].concat();
    let clients = match p.get("pgadmin_maintenance_clients") {
        None => MAIN_CLIENTS.to_vec(),
        Some(value) if *value == json!(MAIN_CLIENTS) => MAIN_CLIENTS.to_vec(),
        Some(value) if *value == json!(both) => both,
        Some(_) => {
            return Err(Stop::value(
                "Only the reviewed Main and native DB maintenance clients are allowed",
            ));
        }
    };
    if p.get("pgadmin_maintenance_clients").is_some() && !maintenance {
        return Err(Stop::value(
            "Maintenance clients require enabled maintenance role",
        ));
    }
    let expected_hostname = text(field(p, "expected_hostname")?)?;
    if !full("[a-z][a-z0-9-]{0,62}", expected_hostname) {
        return Err(Stop::value(
            "A confirmed simple expected_hostname is required",
        ));
    }
    let mut listen_addresses = Vec::new();
    for value in list(field(p, "listen_addresses")?)? {
        let address: IpAddr = value
            .as_str()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| Stop::value("Invalid listen address"))?;
        if address.is_unspecified() || address.is_multicast() || address.is_loopback() {
            return Err(Stop::value(
                "Explicit non-loopback service addresses are required",
            ));
        }
        listen_addresses.push(address.to_string());
    }
    if listen_addresses.is_empty() {
        return Err(Stop::value(
            "Explicit non-loopback service addresses are required",
        ));
    }
    let tls_dns_name = text(field(p, "tls_dns_name")?)?;
    if !full("[a-z0-9.-]+", tls_dns_name) {
        return Err(Stop::value("Invalid TLS DNS name"));
    }
    let mut tls = Vec::new();
    for key in ["tls_cert_file", "tls_key_file"] {
        let value = text(field(p, key)?)?;
        if !full("/etc/[A-Za-z0-9_/.-]+", value) || value.split('/').any(|c| c == "..") {
            return Err(Stop::value(
                "TLS files must be explicit safe paths below /etc",
            ));
        }
        tls.push(value.to_owned());
    }
    let entries = list(field(p, "databases")?)?;
    let mut names = Vec::new();
    for entry in entries {
        let name = field(entry, "name")?;
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if entries.is_empty() || names.len() != entries.len() {
        return Err(Stop::value("Unique explicitly selected databases required"));
    }
    let mut databases = Vec::new();
    let mut pool_total = 0;
    for entry in entries {
        let name = field(entry, "name")?.as_str().unwrap_or("");
        let role = if matches!(name, "homelab_auth" | "homelab_dashboard") {
            name.to_owned()
        } else {
            format!("{name}_app")
        };
        if !APPS.contains(&name) || field(entry, "role")?.as_str() != Some(&role) {
            return Err(Stop::value(
                "Only inventoried apps with distinct <app>_app roles allowed",
            ));
        }
        let pool_mode = field(entry, "pool_mode")?.as_str().unwrap_or("");
        if !matches!(pool_mode, "session" | "transaction") {
            return Err(Stop::value("Unsupported pool mode"));
        }
        let pool_size = integer(field(entry, "pool_size")?)
            .filter(|size| (1..=48).contains(size))
            .ok_or_else(|| Stop::value("pool_size out of range"))?;
        let mut allowed_clients = Vec::new();
        let mut narrow = true;
        let mut usable = true;
        for value in list(field(entry, "allowed_clients")?)? {
            let (address, prefix) = value
                .as_str()
                .and_then(network)
                .ok_or_else(|| Stop::value("Invalid client subnet"))?;
            let single = prefix == if address.is_ipv4() { 32 } else { 128 };
            narrow &= prefix >= if address.is_ipv4() { 24 } else { 64 };
            // The whole block is in the class only when its first and last address are.
            usable &= !(address.is_multicast()
                || match address {
                    IpAddr::V4(_) => address.is_loopback(),
                    IpAddr::V6(_) => address.is_loopback() && single,
                }
                || address.is_unspecified() && single);
            allowed_clients.push(format!("{address}/{prefix}"));
        }
        if allowed_clients.is_empty() || !narrow {
            return Err(Stop::value(
                "Explicit narrow client CIDRs required (prefer /32 or /128)",
            ));
        }
        if !usable {
            return Err(Stop::value("Invalid client subnet"));
        }
        pool_total += pool_size;
        databases.push(Database {
            name: name.to_owned(),
            role,
            pool_mode: pool_mode.to_owned(),
            pool_size,
            allowed_clients,
        });
    }
    let budget = field(p, "postgres")?;
    let mut resources = [0; 6];
    for (slot, (name, low, high)) in resources.iter_mut().zip([
        ("memory_mb", 2048, 65536),
        ("shared_buffers_mb", 128, 16384),
        ("effective_cache_size_mb", 512, 65536),
        ("work_mem_mb", 1, 64),
        ("maintenance_work_mem_mb", 64, 1024),
        ("max_connections", 30, 200),
    ]) {
        *slot = integer(field(budget, name)?)
            .filter(|value| (low..=high).contains(value))
            .ok_or_else(|| Stop::value("Invalid resource budget"))?;
    }
    let [memory, shared, cache, .., connections] = resources;
    if shared as f64 > memory as f64 * 0.4 {
        return Err(Stop::value(
            "shared_buffers exceeds conservative 40% budget",
        ));
    }
    if cache > memory {
        return Err(Stop::value("effective_cache_size exceeds VM RAM"));
    }
    if pool_total + 15 > connections {
        return Err(Stop::value(
            "Combined app pools leave insufficient PostgreSQL headroom",
        ));
    }
    if maintenance
        && pool_total + limit.unwrap_or(3) + reserved.unwrap_or(12) > connections
    {
        return Err(Stop::value(
            "Maintenance connections leave insufficient headroom",
        ));
    }
    Ok(Plan {
        maintenance,
        postgres_access,
        limit,
        clients: clients.into_iter().map(str::to_owned).collect(),
        expected_hostname: expected_hostname.to_owned(),
        listen_addresses,
        tls_dns_name: tls_dns_name.to_owned(),
        tls_cert_file: tls.remove(0),
        tls_key_file: tls.remove(0),
        databases,
        resources,
    })
}

pub(super) fn postgres_config(p: &Plan) -> String {
    let [_, shared, cache, work, maintenance, connections] = p.resources;
    format!(
        "# Managed by homelab-database phase1; PostgreSQL never listens on LAN.
listen_addresses = '127.0.0.1,::1'
port = 5432
password_encryption = 'scram-sha-256'
max_connections = {connections}
superuser_reserved_connections = 5
shared_buffers = '{shared}MB'
effective_cache_size = '{cache}MB'
work_mem = '{work}MB'
maintenance_work_mem = '{maintenance}MB'
autovacuum_max_workers = 3
autovacuum_work_mem = '128MB'
min_wal_size = '1GB'
max_wal_size = '4GB'
checkpoint_timeout = '10min'
checkpoint_completion_target = 0.9
archive_mode = off
archive_command = ''
fsync = on
full_page_writes = on
synchronous_commit = on
jit = off
timezone = 'Europe/Oslo'
log_statement = 'none'
log_min_duration_statement = -1
log_min_error_statement = 'panic'
log_parameter_max_length = 0
log_parameter_max_length_on_error = 0
log_line_prefix = '%m [%p] %u@%d '
log_lock_waits = on
log_checkpoints = on
"
    )
}

pub(super) fn postgres_hba(p: &Plan, provisioned: bool) -> String {
    let mut lines = vec![
        "# Local administration only; app credentials are SCRAM.".to_owned(),
        "local all postgres peer".to_owned(),
    ];
    if provisioned {
        for d in &p.databases {
            lines.push(format!(
                "host {} {} 127.0.0.1/32 scram-sha-256",
                d.name, d.role
            ));
            if p.maintenance {
                lines.push(format!(
                    "host {} pgadmin_maint 127.0.0.1/32 scram-sha-256",
                    d.name
                ));
            }
        }
        if p.postgres_access {
            lines.push(
                "host postgres pgadmin_maint 127.0.0.1/32 scram-sha-256".to_owned(),
            );
        }
    }
    for line in [
        "local all all reject",
        "host all all 0.0.0.0/0 reject",
        "host all all ::/0 reject",
    ] {
        lines.push(line.to_owned());
    }
    lines.join("\n") + "\n"
}

pub(super) fn pgbouncer_hba(p: &Plan) -> String {
    let mut lines = vec![
        "# Only listed app/role/source combinations; TLS required by PgBouncer."
            .to_owned(),
    ];
    for d in &p.databases {
        for cidr in &d.allowed_clients {
            lines.push(format!(
                "hostssl {} {} {cidr} scram-sha-256",
                d.name, d.role
            ));
        }
        if p.maintenance {
            let native = matches!(d.name.as_str(), "homelab_auth" | "homelab_dashboard");
            let clients: Vec<&str> = if native {
                NATIVE_CLIENTS.to_vec()
            } else {
                p.clients.iter().map(String::as_str).collect()
            };
            for cidr in clients {
                lines.push(format!(
                    "hostssl {} pgadmin_maint {cidr} scram-sha-256",
                    d.name
                ));
            }
        }
    }
    if p.postgres_access {
        for cidr in NATIVE_CLIENTS {
            lines.push(format!(
                "hostssl postgres pgadmin_maint {cidr} scram-sha-256"
            ));
        }
    }
    lines.push("host all all 0.0.0.0/0 reject".to_owned());
    lines.push("host all all ::/0 reject".to_owned());
    lines.join("\n") + "\n"
}

pub(super) fn pgbouncer_config(p: &Plan) -> String {
    let mut lines = vec!["[databases]".to_owned()];
    for d in &p.databases {
        let extra = if p.maintenance {
            p.limit.unwrap_or(1)
        } else {
            0
        };
        lines.push(format!(
            "{name} = host=127.0.0.1 port=5432 dbname={name} pool_mode={} pool_size={size} \
             min_pool_size=0 reserve_pool_size=0 max_db_connections={}",
            d.pool_mode,
            d.pool_size + extra,
            name = d.name,
            size = d.pool_size,
        ));
    }
    if p.postgres_access {
        lines.push(
            "postgres = host=127.0.0.1 port=5432 dbname=postgres pool_mode=session \
             pool_size=32 min_pool_size=0 reserve_pool_size=0 max_db_connections=32"
                .to_owned(),
        );
    }
    if p.maintenance {
        lines.push(String::new());
        lines.push("[users]".to_owned());
        lines.push(format!(
            "pgadmin_maint = pool_size={} max_user_connections={} \
             max_user_client_connections={}",
            p.limit.unwrap_or(1),
            p.limit.unwrap_or(3),
            p.limit.unwrap_or(3).max(12)
        ));
    }
    lines.push(String::new());
    lines.push("[pgbouncer]".to_owned());
    lines.push(format!("listen_addr = {}", p.listen_addresses.join(",")));
    lines.push("listen_port = 6432".to_owned());
    lines.push("unix_socket_dir =".to_owned());
    lines.push("auth_type = hba".to_owned());
    lines.push(format!("auth_hba_file = {ROOT}/pgbouncer_hba.conf"));
    lines.push(format!("auth_file = {ROOT}/userlist.txt"));
    lines.push("client_tls_sslmode = require".to_owned());
    lines.push("client_tls_protocols = secure".to_owned());
    lines.push(format!("client_tls_cert_file = {}", p.tls_cert_file));
    lines.push(format!("client_tls_key_file = {}", p.tls_key_file));
    for line in [
        "server_tls_sslmode = disable",
        "pool_mode = session",
        "default_pool_size = 2",
        "reserve_pool_size = 0",
        "max_client_conn = 200",
        "query_wait_timeout = 30",
        "server_idle_timeout = 60",
        "server_lifetime = 3600",
        "max_prepared_statements = 200",
        "tcp_keepalive = 1",
        "tcp_keepidle = 60",
        "tcp_keepintvl = 10",
        "tcp_keepcnt = 3",
        "ignore_startup_parameters = extra_float_digits,search_path",
        "log_connections = 0",
        "log_disconnections = 0",
        "log_pooler_errors = 1",
        "stats_period = 60",
    ] {
        lines.push(line.to_owned());
    }
    lines.join("\n") + "\n"
}

pub(super) fn service_unit() -> String {
    format!(
        "[Unit]
Description=Homelab application PostgreSQL connection pool
After=network-online.target postgresql@19-main.service
Wants=network-online.target
Requires=postgresql@19-main.service

[Service]
Type=simple
User={SERVICE_USER}
Group={SERVICE_USER}
ExecStart=/usr/sbin/pgbouncer {ROOT}/pgbouncer.ini
ExecReload=/bin/kill -HUP $MAINPID
Restart=on-failure
RestartSec=5
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ProtectHome=true
ProtectKernelTunables=true
ProtectKernelModules=true
ProtectControlGroups=true
RestrictSUIDSGID=true
CapabilityBoundingSet=
AmbientCapabilities=
UMask=0077
LimitNOFILE=4096

[Install]
WantedBy=multi-user.target
"
    )
}

fn hmac(key: &[u8], message: &[u8]) -> [u8; 32] {
    // RFC 2104 with SHA-256, whose block is 64 bytes.
    let mut block = [0u8; 64];
    if key.len() > 64 {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let inner = Sha256::new()
        .chain_update(block.map(|b| b ^ 0x36))
        .chain_update(message)
        .finalize();
    Sha256::new()
        .chain_update(block.map(|b| b ^ 0x5c))
        .chain_update(inner)
        .finalize()
        .into()
}

/// The verifier PostgreSQL stores for a SCRAM-SHA-256 password (RFC 5803 layout).
pub(super) fn scram_verifier(password: &Value, salt: &[u8]) -> Checked<String> {
    let password = password
        .as_str()
        .filter(|p| {
            (24..=256).contains(&p.len()) && p.bytes().all(|b| (33..=126).contains(&b))
        })
        .ok_or_else(|| {
            Stop::value("Use 24-256 printable non-space ASCII password characters")
        })?;
    // PBKDF2 with one output block: the salt is followed by the block number 1.
    let mut round = hmac(password.as_bytes(), &[salt, &[0, 0, 0, 1]].concat());
    let mut salted = round;
    for _ in 1..4096 {
        round = hmac(password.as_bytes(), &round);
        for (total, byte) in salted.iter_mut().zip(round) {
            *total ^= byte;
        }
    }
    let client = hmac(&salted, b"Client Key");
    let server = hmac(&salted, b"Server Key");
    Ok(format!(
        "SCRAM-SHA-256$4096:{}${}:{}",
        STANDARD.encode(salt),
        STANDARD.encode(Sha256::digest(client)),
        STANDARD.encode(server)
    ))
}
