#!/usr/bin/env python3
"""Opt-in selected logical dumps. No action unless --run; no remote access."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import socket
import stat
import subprocess
import sys

BASE = Path("/var/lib/homelab-pg-dumps")
CONFIG = Path("/etc/homelab-database/backup.json")
OWNER_MARKER = "homelab-selected-pg-dumps-v1"
VALUABLE = {"homelab_dashboard", "homelab_auth", "nextcloud", "shlink", "aiometadata", "aiostreams", "crowdsec", "pgadmin_config"}
RETIRED_DATABASES = frozenset({"aiomanager", "authelia", "prowlarr", "prowlarr_log"})
PG_BIN = Path("/usr/bin")
SET_NAME = re.compile(r"selected-\d{8}T\d{6}Z-[0-9a-f]{16}")
SAFE_ENV = {"PATH": "/usr/sbin:/usr/bin:/sbin:/bin", "LANG": "C.UTF-8", "PGCONNECT_TIMEOUT": "10"}


def validate_config(raw):
    c = json.loads(json.dumps(raw))
    if not re.fullmatch(r"[a-z][a-z0-9-]{0,62}", c["expected_hostname"]):
        raise ValueError("Invalid expected hostname")
    if not c["databases"] or len(set(c["databases"])) != len(c["databases"]) or not set(c["databases"]) <= VALUABLE:
        raise ValueError("Select distinct classified small/valuable databases only")
    for key, limits in {"keep_successful_sets": (1, 14), "minimum_free_mb": (4096, 32768),
                        "max_dump_mb": (16, 2048), "max_set_mb": (32, 8192)}.items():
        if type(c[key]) is not int or not limits[0] <= c[key] <= limits[1]:
            raise ValueError("Invalid bounded retention/size setting")
    if c["max_dump_mb"] > c["max_set_mb"] or c["max_set_mb"] >= c["minimum_free_mb"]:
        raise ValueError("Dump/set limits must leave filesystem headroom")
    if not re.fullmatch(r"(?:[01][0-9]|2[0-3]):[0-5][0-9]", c["daily_time"]):
        raise ValueError("Invalid daily local time")
    return c


def private_metadata(path, directory=False):
    st = path.lstat()
    kind_ok = stat.S_ISDIR(st.st_mode) if directory else stat.S_ISREG(st.st_mode)
    if not kind_ok or st.st_uid != 0 or stat.S_IMODE(st.st_mode) & 0o077:
        raise RuntimeError("Backup path is not a private root-owned regular object")
    return st


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def sync_directory(path):
    fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def write_new(path, data):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    with os.fdopen(fd, "wb") as stream:
        stream.write(data)
        stream.flush()
        os.fsync(stream.fileno())


def pg_args(binary, extra):
    return [(PG_BIN / binary).as_posix(),
            "--host=/var/run/postgresql", "--port=5432", "--username=postgres", "--no-password", *extra]


def record_private_error(data):
    target = BASE / "last-error.txt"
    if target.exists():
        private_metadata(target)
    temporary = BASE / (".last-error-" + secrets.token_hex(8))
    write_new(temporary, data[:1048576])
    temporary.replace(target)
    sync_directory(BASE)


def produce(path, command, max_bytes):
    # A child-only file-size limit prevents one unexpectedly large dump filling PG's disk.
    import resource
    import pwd
    postgres = pwd.getpwnam("postgres")
    def limits():
        resource.setrlimit(resource.RLIMIT_FSIZE, (max_bytes, max_bytes))
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    with os.fdopen(fd, "wb") as stream:
        result = subprocess.run(command, stdout=stream, stderr=subprocess.PIPE, env=SAFE_ENV,
                                user=postgres.pw_uid, group=postgres.pw_gid, extra_groups=[],
                                preexec_fn=limits, check=False)
        stream.flush()
        os.fsync(stream.fileno())
    # Keep messages private: server errors can contain SQL and data. Any warning also fails
    # this strict baseline; inspect privately and adjust deliberately instead of ignoring it.
    if result.returncode or result.stderr or path.stat().st_size == 0:
        record_private_error(result.stderr or b"Dump failed/empty; inspect exit status and size limit privately.\n")
        raise RuntimeError("Dump failed or emitted a warning; prior successful sets are retained")


def check_archive(path):
    # No --dbname: this only reads/decompresses the full archive, never executes its SQL.
    result = subprocess.run([str(PG_BIN / "pg_restore"), "--exit-on-error", "--file=/dev/null", str(path)],
                            stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, env=SAFE_ENV, check=False)
    if result.returncode or result.stderr:
        record_private_error(result.stderr or b"pg_restore archive-read verification failed.\n")
        raise RuntimeError("Full archive read/decompression failed")


def owned_set_files(path):
    """Validate the entire flat set before allowing any retention deletion."""
    if path.parent != BASE or not SET_NAME.fullmatch(path.name) or path.resolve() != path:
        raise RuntimeError("Unexpected retention target")
    private_metadata(path, directory=True)
    manifest_path = path / "manifest.json"
    private_metadata(manifest_path)
    manifest = json.loads(manifest_path.read_text())
    if manifest.get("owner") != OWNER_MARKER or manifest.get("set") != path.name:
        raise RuntimeError("Unknown backup-set ownership marker")
    names = manifest.get("files", {})
    allowed = {"globals.sql", *(name + ".dump" for name in VALUABLE | RETIRED_DATABASES)}
    if not names or not set(names) <= allowed or "globals.sql" not in names:
        raise RuntimeError("Unexpected contents in retention set")
    entries = list(path.iterdir())
    if {p.name for p in entries} != {*names, "manifest.json"}:
        raise RuntimeError("Unknown extra file: retention refused")
    for item in entries:
        private_metadata(item)
    return entries


def prune(keep):
    candidates = sorted([p for p in BASE.iterdir() if SET_NAME.fullmatch(p.name)], key=lambda p: p.name)
    # Validate every candidate before deleting anything; no recursive delete or glob unlink.
    validated = [(p, owned_set_files(p)) for p in candidates]
    removed = 0
    for path, files in validated[:-keep]:
        for item in files:
            item.unlink()
        path.rmdir()
        removed += 1
    sync_directory(BASE)
    return removed


def run_backup(c):
    import fcntl
    if os.name != "posix" or os.geteuid() != 0 or socket.gethostname().split(".")[0] != c["expected_hostname"]:
        raise RuntimeError("Run only as root on the configured database VM")
    private_metadata(BASE, directory=True)
    private_metadata(BASE / ".owner")
    if (BASE / ".owner").read_text().strip() != OWNER_MARKER:
        raise RuntimeError("Backup directory ownership marker missing")
    lock_fd = os.open(BASE / ".backup.lock", os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW, 0o600)
    with os.fdopen(lock_fd, "w") as lock:
        private_metadata(BASE / ".backup.lock")
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if any(p.name.startswith(".partial-selected-") for p in BASE.iterdir()):
            raise RuntimeError("Interrupted partial set exists; inspect exact files before another attempt")
        clusters = subprocess.run(["/usr/bin/pg_lsclusters", "--no-header"], check=True,
                                  capture_output=True, text=True, env=SAFE_ENV).stdout.splitlines()
        majors = [int(fields[0]) for fields in map(str.split, clusters) if len(fields) >= 4
                  and fields[1:3] == ["main", "5432"] and fields[3].startswith("online")]
        if len(majors) != 1:
            raise RuntimeError("Cannot identify the active backup cluster")
        for binary in ("pg_dump", "pg_dumpall", "pg_restore"):
            result = subprocess.run([str(PG_BIN / binary), "--version"], capture_output=True, text=True, env=SAFE_ENV)
            major = re.search(r"\(PostgreSQL\) (\d+)\.", result.stdout)
            if result.returncode or not major or int(major[1]) < majors[0]:
                raise RuntimeError("PostgreSQL backup tools must support the active cluster major")
        stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
        name = f"selected-{stamp}-{secrets.token_hex(8)}"
        staging = BASE / (".partial-" + name)
        staging.mkdir(mode=0o700)
        created = []
        published = False
        try:
            metadata = {}
            work = [("globals.sql", pg_args("pg_dumpall", ["--globals-only"]))]
            work += [(d + ".dump", pg_args("pg_dump", ["--format=custom", "--compress=zstd:3",
                                                       "--lock-wait-timeout=60000", "--dbname=" + d])) for d in c["databases"]]
            for filename, command in work:
                if shutil.disk_usage(BASE).free < c["minimum_free_mb"] * 1024**2:
                    raise RuntimeError("Free-space reserve reached; no successful set was pruned")
                item = staging / filename
                created.append(item)
                used = sum(v["bytes"] for v in metadata.values())
                limit = min(c["max_dump_mb"] * 1024**2, c["max_set_mb"] * 1024**2 - used)
                if limit <= 0:
                    raise RuntimeError("Set size limit exceeded")
                produce(item, command, limit)
                if filename.endswith(".dump"):
                    check_archive(item)
                metadata[filename] = {"bytes": item.stat().st_size, "sha256": digest(item)}
            manifest = {"owner": OWNER_MARKER, "set": name, "created_utc": stamp,
                        "databases": c["databases"], "files": metadata,
                        "verification": "pg_restore full read; not a database restore test"}
            created.append(staging / "manifest.json")
            write_new(created[-1], (json.dumps(manifest, indent=2) + "\n").encode())
            # Read files again after creation and compare to the recorded hashes before publish.
            for filename, info in metadata.items():
                if digest(staging / filename) != info["sha256"]:
                    raise RuntimeError("Checksum mismatch before publication")
            sync_directory(staging)
            final = BASE / name
            if final.exists():
                raise RuntimeError("Unique final set already exists")
            staging.rename(final)
            published = True
            sync_directory(BASE)
            removed = prune(c["keep_successful_sets"])
            print(f"Selected logical backup verified: {len(c['databases'])} databases; {removed} old owned sets pruned.")
        finally:
            if not published:
                # Clean only files this process attempted to create, in its private unique dir.
                for item in created:
                    if item.exists():
                        private_metadata(item)
                        item.unlink()
                staging.rmdir()  # Refuses unknown/nonempty directories; never recursive.


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--run", action="store_true")
    args = parser.parse_args()
    if not args.run:
        print("No action. Install and review the selected-backup configuration before --run.")
        return
    private_metadata(CONFIG)
    run_backup(validate_config(json.loads(CONFIG.read_text())))


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        detail = str(error) if isinstance(error, RuntimeError) else type(error).__name__
        print(f"Selected backup failed: {detail}. Inspect privately; subprocess details, if any, are in the root-only last-error.txt. Previous successful sets retained unless retention had already begun.", file=sys.stderr)
        sys.exit(1)
