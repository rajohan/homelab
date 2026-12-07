#!/usr/bin/env python3
"""Pure render/validation helpers; importing this module never changes a host."""
import base64
import hashlib
import hmac
import ipaddress
import json
import os
from pathlib import Path, PurePosixPath
import re
import secrets
import socket
import stat
import subprocess

APPS = ("nextcloud", "shlink", "aiometadata", "aiostreams", "bitmagnet", "comet", "crowdsec", "pgadmin_config", "homelab_auth", "homelab_dashboard")
ROOT = Path("/etc/homelab-database")
SERVICE_USER = "homelab-pgbouncer"
PGDG_FINGERPRINT = "B97B0AFCAA1A47F044F244A07FCC7D46ACCC4CF8"


def validate_plan(raw):
    p = json.loads(json.dumps(raw))
    if type(p.get("pgadmin_maintenance", False)) is not bool:
        raise ValueError("pgadmin_maintenance must be an explicit boolean")
    if "pgadmin_maintenance_connection_limit" in p and (not p.get("pgadmin_maintenance")
            or type(p["pgadmin_maintenance_connection_limit"]) is not int
            or p["pgadmin_maintenance_connection_limit"] not in (12, 32)):
        raise ValueError("Only the explicitly reviewed interactive maintenance limits 12 or 32 are allowed")
    if p.get("pgadmin_maintenance_connection_limit") == 32:
        if type(p.get("pgadmin_maintenance_reserved_connections")) is not int or p["pgadmin_maintenance_reserved_connections"] != 18:
            raise ValueError("The reviewed 32-session maintenance budget requires 18 reserved connections")
    elif "pgadmin_maintenance_reserved_connections" in p:
        raise ValueError("Reserved maintenance headroom is only configured with the reviewed 32-session budget")
    if type(p.get("pgadmin_postgres_access", False)) is not bool:
        raise ValueError("Maintenance postgres access must be an explicit boolean")
    if p.get("pgadmin_postgres_access") and not p.get("pgadmin_maintenance"):
        raise ValueError("Maintenance postgres access requires the existing maintenance role")
    maintenance_clients = p.get("pgadmin_maintenance_clients", ["10.77.20.2/32", "fde7:3c56:e387:20::2/128"])
    if maintenance_clients not in (["10.77.20.2/32", "fde7:3c56:e387:20::2/128"], ["10.77.20.2/32", "fde7:3c56:e387:20::2/128", "10.77.60.2/32", "fde7:3c56:e387:60::2/128"]):
        raise ValueError("Only the reviewed Main and native DB maintenance clients are allowed")
    if "pgadmin_maintenance_clients" in p and not p.get("pgadmin_maintenance"):
        raise ValueError("Maintenance clients require enabled maintenance role")
    if not re.fullmatch(r"[a-z][a-z0-9-]{0,62}", p["expected_hostname"]):
        raise ValueError("A confirmed simple expected_hostname is required")
    addresses = [ipaddress.ip_address(x) for x in p["listen_addresses"]]
    if not addresses or any(x.is_unspecified or x.is_multicast or x.is_loopback for x in addresses):
        raise ValueError("Explicit non-loopback service addresses are required")
    p["listen_addresses"] = [str(x) for x in addresses]
    if not re.fullmatch(r"[a-z0-9.-]+", p["tls_dns_name"]):
        raise ValueError("Invalid TLS DNS name")
    for key in ("tls_cert_file", "tls_key_file"):
        value = p[key]
        if not re.fullmatch(r"/etc/[A-Za-z0-9_/.-]+", value) or ".." in PurePosixPath(value).parts:
            raise ValueError("TLS files must be explicit safe paths below /etc")
    dbs = p["databases"]
    if not dbs or len({d["name"] for d in dbs}) != len(dbs):
        raise ValueError("Unique explicitly selected databases required")
    pool_total = 0
    for d in dbs:
        if d["name"] not in APPS or d["role"] != (d["name"] if d["name"] in ("homelab_auth", "homelab_dashboard") else d["name"] + "_app"):
            raise ValueError("Only inventoried apps with distinct <app>_app roles allowed")
        if d["pool_mode"] not in ("session", "transaction"):
            raise ValueError("Unsupported pool mode")
        if type(d["pool_size"]) is not int or not 1 <= d["pool_size"] <= 48:
            raise ValueError("pool_size out of range")
        networks = [ipaddress.ip_network(x, strict=True) for x in d["allowed_clients"]]
        if not networks or any(n.prefixlen < (24 if n.version == 4 else 64) for n in networks):
            raise ValueError("Explicit narrow client CIDRs required (prefer /32 or /128)")
        if any(n.is_multicast or n.is_loopback or n.is_unspecified for n in networks):
            raise ValueError("Invalid client subnet")
        d["allowed_clients"] = [str(n) for n in networks]
        pool_total += d["pool_size"]
    m = p["postgres"]
    bounds = {"memory_mb": (2048, 65536), "shared_buffers_mb": (128, 16384),
              "effective_cache_size_mb": (512, 65536), "work_mem_mb": (1, 64),
              "maintenance_work_mem_mb": (64, 1024), "max_connections": (30, 200)}
    for name, (low, high) in bounds.items():
        if type(m[name]) is not int or not low <= m[name] <= high:
            raise ValueError(f"Invalid resource budget: {name}")
    if m["shared_buffers_mb"] > m["memory_mb"] * 0.4:
        raise ValueError("shared_buffers exceeds conservative 40% budget")
    if m["effective_cache_size_mb"] > m["memory_mb"]:
        raise ValueError("effective_cache_size exceeds VM RAM")
    if pool_total + 15 > m["max_connections"]:
        raise ValueError("Combined app pools leave insufficient PostgreSQL headroom")
    if p.get("pgadmin_maintenance") and pool_total + p.get("pgadmin_maintenance_connection_limit", 3) + p.get("pgadmin_maintenance_reserved_connections", 12) > m["max_connections"]:
        raise ValueError("Maintenance connections leave insufficient headroom")
    return p


def postgres_config(p):
    m = p["postgres"]
    return f"""# Managed by homelab-database phase1; PostgreSQL never listens on LAN.
listen_addresses = '127.0.0.1,::1'
port = 5432
password_encryption = 'scram-sha-256'
max_connections = {m['max_connections']}
superuser_reserved_connections = 5
shared_buffers = '{m['shared_buffers_mb']}MB'
effective_cache_size = '{m['effective_cache_size_mb']}MB'
work_mem = '{m['work_mem_mb']}MB'
maintenance_work_mem = '{m['maintenance_work_mem_mb']}MB'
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
"""


def postgres_hba(p, provisioned=False):
    lines = ["# Local administration only; app credentials are SCRAM.", "local all postgres peer"]
    if provisioned:
        for d in p["databases"]:
            lines.append(f"host {d['name']} {d['role']} 127.0.0.1/32 scram-sha-256")
            if p.get("pgadmin_maintenance"):
                lines.append(f"host {d['name']} pgadmin_maint 127.0.0.1/32 scram-sha-256")
    if provisioned and p.get("pgadmin_postgres_access"):
        lines.append("host postgres pgadmin_maint 127.0.0.1/32 scram-sha-256")
    lines += ["local all all reject", "host all all 0.0.0.0/0 reject", "host all all ::/0 reject"]
    return "\n".join(lines) + "\n"


def pgbouncer_hba(p):
    lines = ["# Only listed app/role/source combinations; TLS required by PgBouncer."]
    for d in p["databases"]:
        for cidr in d["allowed_clients"]:
            lines.append(f"hostssl {d['name']} {d['role']} {cidr} scram-sha-256")
        if p.get("pgadmin_maintenance"):
            for cidr in (["10.77.60.2/32", "fde7:3c56:e387:60::2/128"] if d["name"] in ("homelab_auth", "homelab_dashboard") else p.get("pgadmin_maintenance_clients", ["10.77.20.2/32", "fde7:3c56:e387:20::2/128"])):
                lines.append(f"hostssl {d['name']} pgadmin_maint {cidr} scram-sha-256")
    if p.get("pgadmin_postgres_access"):
        for cidr in ["10.77.60.2/32", "fde7:3c56:e387:60::2/128"]:
            lines.append(f"hostssl postgres pgadmin_maint {cidr} scram-sha-256")
    lines += ["host all all 0.0.0.0/0 reject", "host all all ::/0 reject"]
    return "\n".join(lines) + "\n"


def pgbouncer_config(p):
    lines = ["[databases]"]
    for d in p["databases"]:
        lines.append(f"{d['name']} = host=127.0.0.1 port=5432 dbname={d['name']} "
                     f"pool_mode={d['pool_mode']} pool_size={d['pool_size']} "
                     f"min_pool_size=0 reserve_pool_size=0 max_db_connections={d['pool_size'] + (p.get('pgadmin_maintenance_connection_limit', 1) if p.get('pgadmin_maintenance') else 0)}")
    if p.get("pgadmin_postgres_access"):
        lines.append("postgres = host=127.0.0.1 port=5432 dbname=postgres pool_mode=session "
                     "pool_size=32 min_pool_size=0 reserve_pool_size=0 max_db_connections=32")
    if p.get("pgadmin_maintenance"):
        lines += ["", "[users]", f"pgadmin_maint = pool_size={p.get('pgadmin_maintenance_connection_limit', 1)} "
                  f"max_user_connections={p.get('pgadmin_maintenance_connection_limit', 3)} max_user_client_connections={max(12, p.get('pgadmin_maintenance_connection_limit', 3))}"]
    lines += ["", "[pgbouncer]", "listen_addr = " + ",".join(p["listen_addresses"]),
              "listen_port = 6432", "unix_socket_dir =", "auth_type = hba",
              f"auth_hba_file = {ROOT}/pgbouncer_hba.conf", f"auth_file = {ROOT}/userlist.txt",
              "client_tls_sslmode = require", "client_tls_protocols = secure",
              f"client_tls_cert_file = {p['tls_cert_file']}", f"client_tls_key_file = {p['tls_key_file']}",
              "server_tls_sslmode = disable", "pool_mode = session", "default_pool_size = 2",
              "reserve_pool_size = 0", "max_client_conn = 200", "query_wait_timeout = 30",
              "server_idle_timeout = 60", "server_lifetime = 3600", "max_prepared_statements = 200",
              "tcp_keepalive = 1", "tcp_keepidle = 60", "tcp_keepintvl = 10", "tcp_keepcnt = 3",
              "ignore_startup_parameters = extra_float_digits,search_path", "log_connections = 0",
              "log_disconnections = 0", "log_pooler_errors = 1", "stats_period = 60"]
    return "\n".join(lines) + "\n"


def service_unit():
    return f"""[Unit]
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
"""


def scram_verifier(password, salt=None):
    if not isinstance(password, str) or not 24 <= len(password) <= 256 or not all(33 <= ord(c) <= 126 for c in password):
        raise ValueError("Use 24-256 printable non-space ASCII password characters")
    salt = salt or secrets.token_bytes(16)
    salted = hashlib.pbkdf2_hmac("sha256", password.encode("ascii"), salt, 4096)
    client = hmac.new(salted, b"Client Key", hashlib.sha256).digest()
    server = hmac.new(salted, b"Server Key", hashlib.sha256).digest()
    b64 = lambda b: base64.b64encode(b).decode("ascii")
    return f"SCRAM-SHA-256$4096:{b64(salt)}${b64(hashlib.sha256(client).digest())}:{b64(server)}"


def check_host(p):
    if os.name != "posix" or os.geteuid() != 0:
        raise RuntimeError("Apply requires Linux root")
    if socket.gethostname().split(".")[0] != p["expected_hostname"]:
        raise RuntimeError("Unexpected hostname")
    release = dict(line.split("=", 1) for line in Path("/etc/os-release").read_text().splitlines() if "=" in line)
    if release.get("ID", "").strip('"') != "debian" or release.get("VERSION_ID", "").strip('"') != "13":
        raise RuntimeError("Only Debian 13 is supported")
    if run(["dpkg", "--print-architecture"], capture=True).strip() != "amd64":
        raise RuntimeError("Only amd64 is supported")


def run(args, *, input_text=None, capture=False, secret=False):
    result = subprocess.run(args, input=input_text, text=True,
                            stdout=subprocess.PIPE if capture or secret else None,
                            stderr=subprocess.PIPE if secret else None, check=False)
    if result.returncode:
        # Never propagate SQL/password/verifier input or stderr containing it.
        raise RuntimeError(f"Command failed: {Path(args[0]).name} (exit {result.returncode})")
    return result.stdout or ""


def write_owned(path, content, mode=0o640, group=None):
    import grp
    path = Path(path)
    if path.is_symlink():
        raise RuntimeError(f"Refusing symlink: {path}")
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC | os.O_NOFOLLOW, mode)
    try:
        os.fchmod(fd, mode)
        os.fchown(fd, 0, grp.getgrnam(group).gr_gid if group else 0)
        with os.fdopen(fd, "w", encoding="utf-8") as stream:
            fd = -1
            stream.write(content)
            stream.flush()
            os.fsync(stream.fileno())
    finally:
        if fd >= 0:
            os.close(fd)


def read_private_json(path):
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW)
    with os.fdopen(fd, "r", encoding="utf-8") as stream:
        st = os.fstat(stream.fileno())
        if not stat.S_ISREG(st.st_mode) or st.st_uid != 0 or stat.S_IMODE(st.st_mode) & 0o077:
            raise RuntimeError("Secret input must be a regular root-owned 0600/0400 file")
        return json.load(stream)
