"""Shared checks for reviewed system-bus client recovery profiles."""
import fcntl


def profile_inhibitors(pids, expected):
    result = bus_cmd(["/usr/bin/busctl", "--system", "--timeout=3", "--json=short", "--auto-start=no", "call",
                      "org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "ListInhibitors"])
    rows, = json.loads(result)["data"]
    held = set()
    for what, who, _, mode, uid, pid in rows:
        unit = pids.get(pid)
        if mode != "delay" or expected.get(unit) != (what, who, uid):
            raise BusUnavailable("inhibitors")
        held.add(unit)
    return held


def profile_clients(rows, names, required, strict):
    """Bind each reviewed unit's anonymous/owned names to its actual MainPID."""
    units = {r.get("unit") for r in rows} & names.keys()
    pids = {int(bus_fields(unit, "MainPID")["MainPID"]): unit for unit in units}
    remaining, connected, owners = [], set(), set()
    for row in rows:
        unit, name = row.get("unit"), row["name"]
        if unit not in units:
            remaining.append(row)
            continue
        if pids.get(row["pid"]) != unit or not (name.startswith(":") or name == names.get(unit)):
            if strict:
                raise BusUnavailable("clients")
            continue
        if name.startswith(":"):
            connected.add(unit)
        else:
            owners.add(unit)
    ready = {unit for unit in connected if not names.get(unit) or unit in owners}
    if strict and (ready != units or not required <= ready):
        raise BusUnavailable("clients")
    return remaining, ready, pids


def check_package_locks():
    # Do not interrupt an unrelated installer or a client with unaudited stop dependencies.
    for path in ["/var/lib/dpkg/lock-frontend", "/var/lib/dpkg/lock"]:
        try:
            with open(path, "r+") as lock:
                fcntl.lockf(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError as error:
            raise BusUnavailable("workloads") from error


def check_client_policy(unit, allowed):
    flags = bus_fields(unit, "RefuseManualStart", "RefuseManualStop", "RequiredBy", "BoundBy", "ConsistsOf", "PropagatesStopTo")
    affected = set(" ".join(flags[k] for k in ("RequiredBy", "BoundBy", "ConsistsOf", "PropagatesStopTo")).split())
    if affected - allowed or flags["RefuseManualStop"] != "no" or flags["RefuseManualStart"] != "no":
        raise BusUnavailable("unit-policy")


def restore_profile_clients(snapshot, ordered_units, clients, inhibitors):
    """Recover a disconnected service at most once, even across verification retries."""
    deadline = time.monotonic() + 65
    attempted = set()
    time.sleep(3)
    while time.monotonic() < deadline:
        try:
            _, ready, pids = clients(bus_connections(), False)
            missing = set(snapshot["clients"]) - ready
            if not missing:
                missing = set(snapshot["inhibitors"]) - inhibitors(pids)
        except (KeyError, OSError, ValueError, subprocess.SubprocessError, BusUnavailable):
            time.sleep(1)
            continue
        if not missing:
            return
        for unit in ordered_units:
            if unit in missing and unit not in attempted:
                if bus_fields(unit, "ActiveState").get("ActiveState") in {"activating", "deactivating", "reloading"}:
                    continue
                attempted.add(unit)
                # The service may have exited on bus disconnect. Restart also starts
                # it in that case, and is restricted to this preflight's active set.
                bus_cmd(["/usr/bin/systemctl", "--no-block", "restart", "--", unit])
                break
        time.sleep(1)
    raise RuntimeError("Expected system bus clients or inhibitors did not return")
