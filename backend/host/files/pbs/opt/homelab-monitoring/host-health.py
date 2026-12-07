#!/usr/bin/env python3
"""Read-only host checks, with numeric state/textfiles as the only writes.

No SSH, private configuration reads, task starts, repairs, service restarts,
smart tests or UPS control commands. --stdout does not write any files.
"""
import argparse
import json
import math
import os
from pathlib import Path
import socket
import stat
import subprocess
import tempfile
import time

SUCCESS_ID = "39f53479d3a045ac8e11786248231fbf"
FAILURE_ID = "be02cf6855d2428ba40df7e9d022f03d"
HOST_UNITS = {"pve": ("pve-backup", "pve-host"),
              "sentinel": ("sentinel-backup", "sentinel-host"),
              "pbs": ("pbs-recovery", "pbs-config")}
PBS_BACKUPS = {'pve-backups:vm/100': 'pbs-vm-100', 'pve-backups:vm/101': 'pbs-vm-101', 'pve-backups:ct/102': 'pbs-ct-102', 'pve-backups:vm/103': 'pbs-vm-103', 'pve-backups:vm/104': 'pbs-vm-104', 'pve-backups:vm/105': 'pbs-vm-105', 'pve-backups:host/pve': 'pbs-host-pve', 'pve-backups:host/sentinel': 'pbs-host-sentinel', 'pve-backups:vm/106': 'pbs-vm-106', 'pve-backups:vm/107': 'pbs-vm-107', 'pve-backups:vm/108': 'pbs-vm-108', 'pve-backups:vm/109': 'pbs-vm-109'}
ALLOWED_TASKS = {pair[1] for pair in HOST_UNITS.values()} | set(PBS_BACKUPS.values()) | {
    "pve-guest-job", "pbs-verification"}
STATE_KEYS = {"success", "failure"}


def checked_number(value, maximum=1e15):
    number = float(value)
    if not math.isfinite(number) or number < 0 or number > maximum:
        raise ValueError("invalid numeric result")
    return number


def run(command, deadline, seconds=5):
    remaining = min(seconds, deadline - time.monotonic())
    if remaining <= 0:
        raise TimeoutError("collector deadline")
    process = subprocess.run(command, capture_output=True, text=True,
                             encoding="utf-8", errors="strict", timeout=remaining,
                             env={"PATH": "/usr/sbin:/usr/bin:/sbin:/bin", "LC_ALL": "C"})
    # Outputs are bounded by command selection/limits and never copied into metrics.
    if process.returncode != 0 or len(process.stdout) > 4 * 1024 * 1024:
        raise ValueError("read-only command failed or returned excessive output")
    return process.stdout


def key_values(text, separator="="):
    return {k: v.strip() for line in text.splitlines()
            for k, sep, v in [line.partition(separator)] if sep}


def update_event(state, task, timestamp, success, now):
    if task not in ALLOWED_TASKS:
        raise ValueError("unexpected task label")
    timestamp = checked_number(timestamp, now + 300)
    if timestamp <= 0:
        return
    record = state.setdefault(task, {"success": 0, "failure": 0})
    key = "success" if success else "failure"
    record[key] = max(record[key], timestamp)


def journal_events(text, unit, state, task, now):
    for line in text.splitlines():
        row = json.loads(line)
        # Match service-manager events, not text printed by the backup process.
        if row.get("_PID") != "1" or row.get("UNIT") != unit:
            continue
        event = row.get("MESSAGE_ID")
        if event == SUCCESS_ID and row.get("JOB_RESULT") == "done":
            update_event(state, task, int(row["__REALTIME_TIMESTAMP"]) / 1e6, True, now)
        elif event == FAILURE_ID:
            update_event(state, task, int(row["__REALTIME_TIMESTAMP"]) / 1e6, False, now)


def pbs_events(rows, state, now):
    for row in rows:
        if not row.get("endtime") or not isinstance(row.get("status"), str):
            continue  # A running task is neither success nor failure.
        task = None
        if row.get("worker_type") == "backup":
            task = PBS_BACKUPS.get(row.get("worker_id"))
        elif (row.get("worker_type") == "verificationjob"
              and row.get("worker_id") == "pve-backups:pve-weekly-verify"):
            task = "pbs-verification"
        if task:
            update_event(state, task, row["endtime"], row["status"] == "OK", now)


def pve_events(rows, state, now):
    for row in rows:
        # Empty ID is the scheduled/multi-guest vzdump job. A later single-guest
        # success must not erase failure of the complete scheduled backup job.
        if (row.get("type") == "vzdump" and row.get("id") == ""
                and row.get("node") == "pve" and row.get("endtime")
                and isinstance(row.get("status"), str)):
            update_event(state, "pve-guest-job", row["endtime"], row["status"] == "OK", now)


def sample(name, value, **labels):
    label_text = ",".join(f"{k}={json.dumps(v)}" for k, v in sorted(labels.items()))
    return f"{name}" + ("{" + label_text + "}" if labels else "") + f" {float(value):.6f}"


def task_metrics(state, expected):
    lines = []
    for task in expected:
        record = state.get(task, {"success": 0, "failure": 0})
        successful, failed = record["success"], record["failure"]
        lines += [sample("homelab_backup_last_success_timestamp_seconds", successful, task=task),
                  sample("homelab_backup_last_failure_timestamp_seconds", failed, task=task),
                  sample("homelab_backup_history_known", max(successful, failed) > 0, task=task),
                  sample("homelab_backup_last_completed_success", successful > 0 and successful >= failed, task=task),
                  sample("homelab_backup_max_age_seconds", 9 * 86400 if task == "pbs-verification" else 32 * 3600, task=task)]
    return lines


def ups_metrics(text):
    values = key_values(text, ":")
    tokens = set(values.get("ups.status", "").split())
    if not tokens or not tokens.intersection({"OL", "OB"}):
        raise ValueError("UPS line state is absent")
    lines = [sample("homelab_ups_online", "OL" in tokens),
             sample("homelab_ups_on_battery", "OB" in tokens),
             sample("homelab_ups_low_battery", "LB" in tokens),
             sample("homelab_ups_forced_shutdown", "FSD" in tokens)]
    for field, metric, maximum in [
        ("battery.charge", "homelab_ups_battery_charge_percent", 100),
        ("battery.runtime", "homelab_ups_battery_runtime_seconds", 10 * 86400),
    ]:
        if field in values:
            lines.append(sample(metric, checked_number(values[field], maximum)))
    return lines


def zfs_metrics(text):
    rows = [line.split() for line in text.splitlines() if line.strip()]
    if any(len(row) != 2 for row in rows):
        raise ValueError("unexpected zpool health format")
    found = {row[0]: row[1] for row in rows}
    # Fixed expected pools: an absent pool must not silently disappear from UI.
    return [line for pool in ("rpool", "vault") for line in (
        sample("homelab_zfs_pool_present", pool in found, pool=pool),
        sample("homelab_zfs_pool_healthy", found.get(pool) == "ONLINE", pool=pool))]


def load_state(path, now):
    if not path.exists():
        return {}
    info = path.lstat()
    if path.is_symlink() or not stat.S_ISREG(info.st_mode) or info.st_size > 16384:
        raise ValueError("invalid state file")
    if info.st_uid != 0 or stat.S_IMODE(info.st_mode) != 0o600:
        raise ValueError("state must be root-owned mode0600")
    data = json.loads(path.read_text(encoding="ascii"))
    if data.get("version") != 1 or not isinstance(data.get("tasks"), dict):
        raise ValueError("unexpected state schema")
    result = {}
    for task, record in data["tasks"].items():
        if task not in ALLOWED_TASKS or not isinstance(record, dict) or set(record) != STATE_KEYS:
            raise ValueError("unexpected state fields")
        result[task] = {k: checked_number(v, now + 300) for k, v in record.items()}
    return result


def atomic_write(path, text, mode):
    directory = path.parent
    info = directory.stat()
    if (not path.is_absolute() or directory.resolve(strict=True) != directory
            or path.is_symlink() or not stat.S_ISDIR(info.st_mode) or info.st_uid != 0
            or stat.S_IMODE(info.st_mode) & 0o022):
        raise ValueError("output requires an existing root-owned non-writable directory without symlinks")
    if path.exists() and not stat.S_ISREG(path.lstat().st_mode):
        raise ValueError("output is not a regular file")
    temp = None
    try:
        descriptor, temp = tempfile.mkstemp(prefix=".host-health.", dir=directory)
        with os.fdopen(descriptor, "w", encoding="ascii", newline="\n") as output:
            os.fchmod(output.fileno(), mode)
            output.write(text)
            output.flush()
            os.fsync(output.fileno())
        os.replace(temp, path)
        temp = None
        descriptor = os.open(directory, os.O_RDONLY | os.O_DIRECTORY)
        try:
            os.fsync(descriptor)
        finally:
            os.close(descriptor)
    finally:
        if temp is not None:
            os.unlink(temp)


def proxmox_auth_metrics(host, deadline):
    """Probe OIDC discovery from the actual client host over both IP families.

    No credentials, cookies, source-address binding or TLS bypass are used. This
    observes the same default IPv6 source selection used by Proxmox login.
    """
    samples = []
    for family, flag in (("ipv4", "-4"), ("ipv6", "-6")):
        ready = False
        try:
            discovery = json.loads(run([
                "curl", flag, "--fail", "--silent", "--show-error",
                "--connect-timeout", "2", "--max-time", "4", "--proto", "=https",
                "https://auth.rajohan.no/.well-known/openid-configuration"
            ], deadline, seconds=5))
            ready = all(discovery.get(key) == value for key, value in {
                "issuer": "https://auth.rajohan.no",
                "authorization_endpoint": "https://auth.rajohan.no/authorize",
                "token_endpoint": "https://auth.rajohan.no/token",
                "jwks_uri": "https://auth.rajohan.no/jwks",
            }.items())
            if family == "ipv6":
                routes = json.loads(run(["ip", "-j", "-6", "route", "get",
                                         "fde7:3c56:e387:50::2"], deadline))
                expected = {"pve": "fde7:3c56:e387:10::10", "pbs": "fde7:3c56:e387:10::11"}[host]
                ready = ready and len(routes) == 1 and routes[0].get("prefsrc") == expected
        except Exception:
            ready = False
        samples.append(sample("homelab_proxmox_auth_ready", ready,
                              family=family, service="proxmox-auth"))
    return samples


def collect(host, state, now):
    deadline = time.monotonic() + 25
    lines = []
    unit_name, task = HOST_UNITS[host]
    expected = [task]

    def section(name, action):
        try:
            lines.extend(action())
            lines.append(sample("homelab_host_health_collector_success", 1, collector=name))
        except Exception:
            lines.append(sample("homelab_host_health_collector_success", 0, collector=name))

    def unit_checks():
        unit = unit_name + ".service"
        journal = run(["journalctl", "-u", unit, "--since", "2 days ago", "-n", "800",
                       "-o", "json", "--output-fields=__REALTIME_TIMESTAMP,_PID,MESSAGE_ID,UNIT,JOB_RESULT",
                       "--no-pager"], deadline)
        journal_events(journal, unit, state, task, now)
        result = key_values(run(["systemctl", "show", unit, "-p", "LoadState", "-p", "Result",
                                 "-p", "ActiveState"], deadline))
        timer = key_values(run(["systemctl", "show", unit_name + ".timer", "-p", "LoadState",
                                "-p", "UnitFileState", "-p", "ActiveState"], deadline))
        if result.get("LoadState") != "loaded" or timer.get("LoadState") != "loaded":
            raise ValueError("required backup service/timer is missing")
        return [sample("homelab_backup_current_failed", result.get("Result") != "success", task=task),
                sample("homelab_backup_current_running", result.get("ActiveState") in {"active", "activating"}, task=task),
                sample("homelab_backup_timer_enabled", timer.get("UnitFileState") == "enabled", task=task),
                sample("homelab_backup_timer_active", timer.get("ActiveState") == "active", task=task)]

    section("backup-unit", unit_checks)
    if host == "pve":
        expected.append("pve-guest-job")

        def pve_tasks():
            rows = json.loads(run(["pvesh", "get", "/nodes/pve/tasks", "--source", "all",
                                   "--typefilter", "vzdump", "--limit", "100",
                                   "--output-format", "json"], deadline))
            pve_events(rows, state, now)
            return []
        section("pve-tasks", pve_tasks)
        section("zfs", lambda: zfs_metrics(run(["zpool", "list", "-H", "-o", "name,health"], deadline)))
    elif host == "pbs":
        expected += list(PBS_BACKUPS.values()) + ["pbs-verification"]

        def pbs_tasks():
            rows = json.loads(run(["proxmox-backup-manager", "task", "list", "--all", "true",
                                   "--limit", "1000", "--output-format", "json"], deadline))
            pbs_events(rows, state, now)
            return []
        section("pbs-tasks", pbs_tasks)
    else:
        section("ups", lambda: ups_metrics(run(["upsc", "apc@127.0.0.1"], deadline)))
    if host in {"pve", "pbs"}:
        lines.extend(proxmox_auth_metrics(host, deadline))
    lines += task_metrics(state, expected)
    lines.append(sample("homelab_host_health_last_run_timestamp_seconds", now))
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stdout", action="store_true", help="read-only inspection: no writes")
    args = parser.parse_args()
    host = socket.gethostname().split(".")[0]
    if host not in HOST_UNITS or os.geteuid() != 0:
        parser.error("run as root on pve, pbs or sentinel only")
    now = time.time()
    state_path = Path("/var/lib/homelab-monitoring/host-health-state.json")
    try:
        state = load_state(state_path, now)
        cache_valid = 1
    except Exception:
        state, cache_valid = {}, 0
    previous = json.dumps(state, sort_keys=True)
    output = collect(host, state, now)
    output += sample("homelab_host_health_collector_success", cache_valid, collector="state-cache") + "\n"
    if args.stdout:
        print(output, end="")
        return
    # Avoid rewriting the persistent cache each minute when no task completed;
    # particularly useful on Sentinel's SD card. The live .prom file is current.
    if cache_valid and (not state_path.exists() or json.dumps(state, sort_keys=True) != previous):
        atomic_write(state_path, json.dumps({"version": 1, "tasks": state}, sort_keys=True) + "\n", 0o600)
    # Do not overwrite a corrupt/untrusted state file. Publish explicit failure
    # instead, while keeping independently gathered current metrics available.
    atomic_write(Path("/var/lib/node_exporter/textfile_collector/host-health.prom"), output, 0o644)


if __name__ == "__main__":
    main()
