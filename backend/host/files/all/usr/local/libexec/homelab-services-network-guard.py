#!/usr/bin/env python3
"""Check or repair stale Gluetun namespaces; never read secrets or raw logs."""
import argparse
from contextlib import ExitStack, contextmanager
from dataclasses import dataclass
from datetime import datetime
import json
import math
import os
from pathlib import Path
import re
import socket
import subprocess
import tempfile
import time

PROVIDER = "gluetun"
CONSUMERS = ("gost", "flaresolverr", "jackett", "bitmagnet")
STABLE_SECONDS = 30
COOLDOWN_SECONDS = 120
WINDOW_SECONDS = 1800
MAX_ROUNDS = 3
STATE = Path("/var/lib/homelab-services-network-guard/state.json")
LOCK = Path("/run/homelab-services-network-guard/guard.lock")
COMPOSE_LOCK = Path("/run/homelab-services/compose.lock")


class Condition(Exception):
    """A fixed, safe error category, never a subprocess/error payload."""


@dataclass(frozen=True)
class Container:
    ident: str
    pid: int
    running: bool
    healthy: bool
    started: float
    network_mode: str


@dataclass(frozen=True)
class Result:
    ok: bool
    events: tuple
    repaired: tuple = ()


class Docker:
    FORMAT = ('{"id":{{json .Id}},"pid":{{json .State.Pid}},'
              '"running":{{json .State.Running}},"paused":{{json .State.Paused}},'
              '"restarting":{{json .State.Restarting}},"dead":{{json .State.Dead}},'
              '"health":{{if .State.Health}}{{json .State.Health.Status}}{{else}}null{{end}},'
              '"started":{{json .State.StartedAt}},"mode":{{json .HostConfig.NetworkMode}},'
              '"project":{{json (index .Config.Labels "com.docker.compose.project")}},'
              '"service":{{json (index .Config.Labels "com.docker.compose.service")}}}')

    def __init__(self):
        self.deadline = time.monotonic() + 150

    def command(self, args):
        remaining = min(20, self.deadline - time.monotonic())
        if remaining <= 0:
            raise Condition("run_deadline")
        try:
            result = subprocess.run(["/usr/bin/docker", *args], capture_output=True,
                                    text=True, timeout=remaining,
                                    env={"PATH": "/usr/sbin:/usr/bin:/sbin:/bin",
                                         "LC_ALL": "C", "DOCKER_HOST": "unix:///var/run/docker.sock"})
        except (OSError, subprocess.TimeoutExpired):
            raise Condition("docker_unavailable") from None
        if result.returncode or len(result.stdout) > 8192:
            raise Condition("docker_operation_failed")
        return result.stdout

    def inspect(self, service):
        if service not in (PROVIDER, *CONSUMERS):
            raise Condition("invalid_service")
        try:
            row = json.loads(self.command(["inspect", "--format", self.FORMAT,
                                           "homelab-services-" + service + "-1"]))
            if row["project"] != "homelab-services" or row["service"] != service:
                raise ValueError()
            if not re.fullmatch(r"[0-9a-f]{64}", row["id"]):
                raise ValueError()
            if type(row["pid"]) is not int or not 0 <= row["pid"] < 2**31:
                raise ValueError()
            if any(type(row[k]) is not bool for k in ("running", "paused", "restarting", "dead")):
                raise ValueError()
            if row["health"] not in (None, "starting", "healthy", "unhealthy"):
                raise ValueError()
            if not isinstance(row["mode"], str) or len(row["mode"]) > 100:
                raise ValueError()
            running = row["running"] and not any(row[k] for k in ("paused", "restarting", "dead"))
            if row["paused"] or row["restarting"] or row["dead"]:
                raise Condition("container_transitioning")
            started = datetime.fromisoformat(row["started"].replace("Z", "+00:00")).timestamp()
            if running and row["pid"] <= 0:
                raise ValueError()
            return Container(row["id"], row["pid"], running, row["health"] == "healthy",
                             started, row["mode"])
        except (KeyError, ValueError, TypeError, OverflowError):
            raise Condition("invalid_docker_metadata") from None

    def namespace(self, pid):
        try:
            value = os.readlink(f"/proc/{pid}/ns/net")
        except OSError:
            raise Condition("namespace_unavailable") from None
        if not re.fullmatch(r"net:\[[0-9]+\]", value):
            raise Condition("invalid_namespace")
        return value

    def restart(self, ident):
        if not re.fullmatch(r"[0-9a-f]{64}", ident):
            raise Condition("invalid_container_id")
        self.command(["restart", "--time", "10", ident])


class State:
    def __init__(self, path=STATE):
        self.path = path

    def read(self):
        try:
            if self.path.is_symlink():
                raise ValueError()
            if not self.path.exists():
                return []
            if self.path.stat().st_size > 1024:
                raise ValueError()
            data = json.loads(self.path.read_text())
            values = data["attempts"]
            if data.get("version") != 1 or not isinstance(values, list) or len(values) > MAX_ROUNDS:
                raise ValueError()
            if any(type(v) not in (int, float) or not math.isfinite(v) or v < 0 for v in values):
                raise ValueError()
            if values != sorted(values):
                raise ValueError()
            return values
        except (OSError, ValueError, KeyError, TypeError):
            raise Condition("invalid_recovery_state") from None

    def write(self, attempts):
        name = None
        try:
            if self.path.is_symlink() or self.path.parent.is_symlink() or not self.path.parent.is_dir():
                raise ValueError()
            fd, name = tempfile.mkstemp(prefix=".guard-", dir=self.path.parent)
            with os.fdopen(fd, "w") as output:
                os.fchmod(output.fileno(), 0o600)
                json.dump({"version": 1, "attempts": attempts}, output)
                output.flush()
                os.fsync(output.fileno())
            os.replace(name, self.path)
        except (OSError, ValueError):
            raise Condition("recovery_state_write_failed") from None
        finally:
            if name and os.path.exists(name):
                os.unlink(name)


def provider(backend, clock):
    row = backend.inspect(PROVIDER)
    if not row.running or not row.healthy:
        raise Condition("provider_not_ready")
    age = clock() - row.started
    if not math.isfinite(age) or age < STABLE_SECONDS:
        raise Condition("provider_unstable")
    return row, backend.namespace(row.pid)


def same_provider(backend, clock, expected):
    current = provider(backend, clock)
    if current != expected:
        raise Condition("provider_changed")
    return current


def valid_reference(row, vpn):
    if row.network_mode != "container:" + vpn.ident:
        raise Condition("provider_reference_mismatch")


def reconcile(backend, state, clock=time.time, repair=False):
    events, repaired = [], []
    unresolved = False
    try:
        baseline = provider(backend, clock)
        vpn, namespace = baseline
        stale = []
        for service in CONSUMERS:
            try:
                row = backend.inspect(service)
                if not row.running:
                    events.append(service + ":stopped_preserved")
                    continue
                valid_reference(row, vpn)
                if backend.namespace(row.pid) != namespace:
                    stale.append((service, row))
            except Condition as error:
                # One crash-looping/missing consumer must not block other repairs.
                unresolved = True
                events.append(service + ":" + str(error))
        same_provider(backend, clock, baseline)
        if not stale:
            return Result(not unresolved, tuple(events + ([] if unresolved else ["namespaces_match"])))
        if not repair:
            return Result(False, tuple(events + [s + ":namespace_mismatch" for s, _ in stale]))
        now = clock()
        attempts = state.read()
        if any(stamp > now for stamp in attempts):
            raise Condition("recovery_clock_moved_backwards")
        attempts = [stamp for stamp in attempts if now - stamp < WINDOW_SECONDS]
        if len(attempts) >= MAX_ROUNDS:
            raise Condition("recovery_rate_limited")
        if attempts and now - attempts[-1] < COOLDOWN_SECONDS:
            raise Condition("recovery_cooldown")
        # Count before mutation so crashes and failed attempts cannot reset the budget.
        state.write([*attempts, now])
        for service, original in stale:
            same_provider(backend, clock, baseline)
            try:
                current = backend.inspect(service)
                if not current.running:
                    events.append(service + ":stopped_preserved")
                    continue
                if current != original:
                    raise Condition("consumer_changed")
                valid_reference(current, vpn)
                if backend.namespace(current.pid) == namespace:
                    continue
            except Condition as error:
                unresolved = True
                events.append(service + ":" + str(error))
                continue
            # Inspect the provider again immediately before the state-changing call.
            same_provider(backend, clock, baseline)
            restarted = False
            try:
                backend.restart(current.ident)
                restarted = True
            except Condition as error:
                unresolved = True
                events.append(service + ":" + str(error))
            # A provider failure remains global even when the consumer call failed.
            same_provider(backend, clock, baseline)
            if not restarted:
                continue
            try:
                after = backend.inspect(service)
                valid_reference(after, vpn)
                if after.ident != current.ident or not after.running or backend.namespace(after.pid) != namespace:
                    raise Condition("repair_not_converged")
            except Condition as error:
                unresolved = True
                events.append(service + ":" + str(error))
                continue
            repaired.append(service)
            events.append(service + ":namespace_rejoined")
        same_provider(backend, clock, baseline)
        return Result(not unresolved, tuple(events + ([] if unresolved else ["namespaces_match"])), tuple(repaired))
    except Condition as error:
        return Result(False, tuple(events + [str(error)]), tuple(repaired))
    except Exception:
        return Result(False, tuple(events + ["guard_failed"]), tuple(repaired))


@contextmanager
def locked(path, create):
    import fcntl
    flags = os.O_CLOEXEC | os.O_NOFOLLOW | (os.O_RDWR | os.O_CREAT if create else os.O_RDONLY)
    try:
        fd = os.open(path, flags, 0o600)
    except OSError:
        raise Condition("guard_lock_unavailable") from None
    try:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            raise Condition("guard_lock_busy") from None
        yield
    finally:
        os.close(fd)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--repair", action="store_true", help="restart stale running consumers")
    modes.add_argument("--check", action="store_true", help="report only (the default)")
    args = parser.parse_args()
    try:
        if os.geteuid() != 0 or socket.gethostname().split(".")[0] != "main":
            raise Condition("approved_main_root_only")
        with ExitStack() as locks:
            locks.enter_context(locked(LOCK, create=True))
            # Existing owner-created Compose lock: never create it as root.
            locks.enter_context(locked(COMPOSE_LOCK, create=False))
            result = reconcile(Docker(), State(), repair=args.repair)
    except Condition as error:
        result = Result(False, (str(error),))
    except Exception:
        result = Result(False, ("guard_failed",))
    print(json.dumps({"ok": result.ok, "mode": "repair" if args.repair else "check",
                      "events": result.events, "repaired": result.repaired}, separators=(",", ":")))
    return 0 if result.ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
