"""Read restart requests from Supervisor and bind service restarts to live guest instances."""
import hashlib
import uuid


def _ha_requests(resolution):
    issues, suggestions, checks = (resolution.get(key) for key in ("issues", "suggestions", "checks"))
    for records in (issues, suggestions, checks):
        if not isinstance(records, list) or any(not isinstance(row, dict) for row in records):
            raise ValueError("Incomplete Home Assistant resolution report")
    for row in issues + suggestions:
        if not isinstance(row.get("type"), str) or not isinstance(row.get("context"), str):
            raise ValueError("Invalid Home Assistant resolution entry")
    reboot = any(row["context"] in ("system", "os") and row["type"] == kind
                 for rows, kind in ((issues, "reboot_required"), (suggestions, "execute_reboot"))
                 for row in rows)
    checked = any(row.get("slug") == "reboot_required" and row.get("enabled") is True for row in checks)
    requested = set()
    for row in suggestions:
        if row["type"] != "execute_restart":
            continue
        context, reference = row["context"], row.get("reference")
        if context in ("core", "supervisor") and not reference:
            requested.add("ha:" + context)
        elif context in ("addon", "app") and _ha_slug(reference):
            requested.add("ha:addon:" + reference)
    return True if reboot else (False if checked else None), requested


def _ha_slug(value):
    return isinstance(value, str) and re.fullmatch(r"[a-z0-9][a-z0-9_-]{0,99}", value) is not None


def _ha_os_requirement(driver, deadline, reported):
    # HAOS can stage an OTA slot before the repair registry is refreshed.
    os_info = ha_cli(driver, ["os", "info"], deadline)
    pending = os_info.get("version_pending")
    if isinstance(pending, str) and pending and pending != os_info.get("version"):
        return True
    return reported


def ha_reboot_required(driver, deadline):
    """Read the VM's own reboot check; missing or disabled checks cannot clear a requirement."""
    ha_validate_guest(driver, deadline)
    return _ha_os_requirement(driver, deadline, _ha_requests(ha_cli(driver, ["resolution", "info"], deadline))[0])


def ha_core_ready(driver, deadline):
    """Verify Core is serving its web manifest on its own advertised guest-local port."""
    try:
        info = ha_cli(driver, ["core", "info"], deadline)
        port, ssl = info.get("port"), info.get("ssl")
        if type(port) is not int or not 1 <= port <= 65535 or not isinstance(ssl, bool):
            return False
        endpoint = f"http://127.0.0.1:{port}"
        command = ["/usr/bin/curl", "--disable", "--noproxy", "*", "--silent", "--fail",
                   "--max-time", "4", "--max-filesize", "32768"]
        if ssl:
            hostname = driver.get("tlsServerName", "127.0.0.1")
            if not isinstance(hostname, str) or len(hostname) > 253 or not all(
                re.fullmatch(r"[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?", label)
                for label in hostname.split(".")
            ):
                return False
            # Keep traffic inside the verified guest; SNI and certificate checks use Core's configured name.
            command.extend(["--resolve", f"{hostname}:{port}:127.0.0.1"])
            endpoint = f"https://{hostname}:{port}"
        manifest = json.loads(ha_guest_exec(driver, [*command, endpoint + "/manifest.json"], deadline))
        return isinstance(manifest, dict) and isinstance(manifest.get("start_url"), str) and bool(manifest.get("icons"))
    except (ValueError, KeyError, OSError, RuntimeError, subprocess.SubprocessError):
        return False


def _ha_core_requirement(driver, boot, deadline):
    """Validate a current heartbeat from the Core process that owns the restart latch."""
    try:
        output = ha_guest_exec(driver, [
            "/usr/bin/docker", "exec", "homeassistant", "/bin/cat",
            "/run/homelab-core-restart.json", "/proc/1/stat",
        ], min(deadline, time.monotonic() + 5))
        # Both reads are bound to the same live container. A previous process's file is not evidence.
        if len(output) > 4096:
            return None
        text = output.lstrip()
        sample, end = json.JSONDecoder().raw_decode(text)
        proc = text[end:].strip()
        if not isinstance(sample, dict) or not proc.startswith("1 (") or ")" not in proc:
            return None
        fields = proc.rsplit(")", 1)[1].split()
        if len(fields) < 20 or not fields[19].isdecimal():
            return None
        required, stamp = sample.get("required"), sample.get("observedAt")
        if (not isinstance(required, bool) or type(stamp) not in (float, int)
                or not math.isfinite(stamp) or not 0 <= time.time() - stamp <= 150
                or sample.get("instance") != boot + ":" + fields[19]):
            return None
        return required
    except (ValueError, KeyError, OSError, RuntimeError, OverflowError, RecursionError, subprocess.SubprocessError):
        return None


def _ha_components(supervisor):
    apps = supervisor.get("addons")
    if not isinstance(apps, list) or len(apps) > 512:
        raise ValueError("Invalid Home Assistant component report")
    components = {
        "ha:core": ("Home Assistant Core", ["homeassistant"], None),
        "ha:supervisor": ("Home Assistant Supervisor", ["hassio_supervisor"], None),
    }
    for app in apps:
        slug, name, state = app["slug"], app["name"], app["state"]
        if (not _ha_slug(slug) or "ha:addon:" + slug in components or not isinstance(name, str)
                or not name.strip() or not name.isprintable() or len(name) > 160 or not isinstance(state, str)):
            raise ValueError("Invalid Home Assistant app identity")
        components["ha:addon:" + slug] = (name, ["app_" + slug, "addon_" + slug], state)
    return components


def _ha_instances(driver, components, deadline):
    names = set(ha_guest_exec(driver, ["/usr/bin/docker", "ps", "--all", "--format", "{{.Names}}"], deadline).splitlines())
    selected = [name for _, candidates, _ in components.values() for name in candidates if name in names]
    if not selected:
        return {}
    template = "{{.Name}}|{{.ID}}|{{.State.Running}}|{{.State.StartedAt}}|{{if .State.Health}}{{.State.Health.Status}}{{end}}"
    data = ha_guest_exec(driver, ["/usr/bin/docker", "inspect", "--format", template, *selected], deadline)
    instances = {}
    for row in data.splitlines():
        name, identity, running, started, health = row.split("|")
        name = name.removeprefix("/")
        if (name not in selected or name in instances or not re.fullmatch("[a-f0-9]{64}", identity)
                or running not in ("true", "false") or not started):
            raise ValueError("Invalid Home Assistant container identity")
        invocation = hashlib.sha256((identity + "|" + started).encode()).hexdigest()[:32] if running == "true" else None
        instances[name] = (invocation, health in ("", "healthy"))
    if set(instances) != set(selected):
        raise ValueError("Incomplete Home Assistant container report")
    return instances


def ha_restart_report(driver, deadline):
    """Observe the HA guest boot, Supervisor repair requests, and the exact running service instances."""
    ha_validate_guest(driver, deadline)
    boot_command = ["/bin/cat", "/proc/sys/kernel/random/boot_id"]
    boot = str(uuid.UUID(ha_guest_exec(driver, boot_command, deadline).strip()))
    supervisor = ha_cli(driver, ["supervisor", "info"], deadline)
    reboot, requested = _ha_requests(ha_cli(driver, ["resolution", "info"], deadline))
    reboot = _ha_os_requirement(driver, deadline, reboot)
    components = _ha_components(supervisor)
    instances = _ha_instances(driver, components, deadline)
    services = []
    for unit, (label, candidates, state) in components.items():
        matches = [instances[name] for name in candidates if name in instances]
        invocation, healthy = matches[0] if len(matches) == 1 else (None, False)
        active = "active" if invocation else ("inactive" if state == "stopped" or len(matches) == 1 else None)
        ready = bool(invocation and healthy and (state == "started" if state is not None else True))
        required = unit in requested
        if not required and unit == "ha:core":
            required = _ha_core_requirement(driver, boot, deadline) if invocation else None
        services.append({"unit": unit, "label": label, "invocationId": invocation, "active": active,
                         "restartable": active == "active", "required": required, "healthy": ready})
    if ha_guest_exec(driver, boot_command, deadline).strip() != boot:
        raise RuntimeError("Home Assistant restarted during status collection")
    return {"bootId": boot, "active": None, "invocationId": None, "rebootRequired": reboot,
            "serviceRestartRequired": None, "health": supervisor.get("healthy") is True,
            "fleet": {"evidence": "measured", "services": services}}


def ha_restart_changes(before, after):
    """Only new, explicitly requested service restarts on the same measured guest boot can follow an update."""
    if (not before or not after or before["bootId"] != after["bootId"]
            or any(report["fleet"]["evidence"] != "measured" for report in (before, after))):
        return None
    prior = {row["unit"]: row for row in before["fleet"]["services"]}
    return {"bootId": after["bootId"], "services": [
        {"unit": row["unit"], "invocationId": row["invocationId"]}
        for row in after["fleet"]["services"] if row["required"] and row["unit"] in prior
        and prior[row["unit"]]["required"] is False
    ]}
