"""Query the designated Home Assistant OS virtual machine through the Proxmox guest agent."""
import json
import math
import re
import subprocess
import time


def _ha_pve(arguments, deadline):
    remaining = deadline - time.monotonic()
    if remaining <= 0:
        raise TimeoutError("Home Assistant operation timed out")
    result = subprocess.run(
        ["/usr/sbin/qm", *arguments], stdin=subprocess.DEVNULL,
        capture_output=True, timeout=remaining, check=False,
    )
    if result.returncode or len(result.stdout) > 2_000_000:
        raise RuntimeError("Home Assistant guest operation unavailable")
    return result.stdout.decode("utf-8", errors="strict")


def ha_validate_guest(driver, deadline):
    """Require the configured VM identifier to still belong to the expected guest."""
    vmid, name = driver["vmid"], driver["guest"]
    if type(vmid) is not int or not (100 <= vmid <= 999_999_999) or not isinstance(name, str) or not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9.-]{0,62}", name):
        raise ValueError("Invalid Home Assistant guest configuration")
    config = _ha_pve(["config", str(vmid), "--current"], deadline)
    if re.findall(r"^name: ([^\r\n]+)$", config, re.MULTILINE) != [name]:
        raise RuntimeError("Home Assistant guest identity changed")


def ha_guest_exec(driver, argv, deadline):
    """Run fixed caller-owned arguments through the validated guest and return complete stdout."""
    seconds = max(1, math.ceil(deadline - time.monotonic()))
    output = _ha_pve(["guest", "exec", str(driver["vmid"]), "--timeout", str(seconds),
                      "--", *argv], deadline)
    guest = json.loads(output)
    if not guest.get("exited") or guest.get("exitcode") != 0 or guest.get("out-truncated"):
        raise RuntimeError("Home Assistant command did not complete successfully")
    return guest.get("out-data", "")


def ha_cli(driver, arguments, deadline):
    """Accept a complete Supervisor success response from the Home Assistant CLI."""
    response = json.loads(ha_guest_exec(driver, ["/usr/bin/ha", *arguments, "--raw-json"], deadline))
    if response.get("result") != "ok" or not isinstance(response.get("data"), dict):
        raise RuntimeError("Home Assistant Supervisor did not confirm the request")
    return response["data"]


def _ha_item(item_id, name, kind, data):
    installed = data.get("version")
    if not isinstance(installed, str) or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9.+_~-]{0,99}", installed):
        raise ValueError("Missing installed Home Assistant version")
    available, update = data.get("version_latest"), data.get("update_available")
    known = (isinstance(available, str) and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9.+_~-]{0,99}", available)
             and isinstance(update, bool) and update == (installed != available))
    held = bool(data.get("detached") or data.get("available") is False or data.get("version_pending"))
    return {"id": item_id, "name": name, "kind": kind, "installed": installed,
            "available": available if known else None,
            "status": ("available" if update else "current") if known else "unknown",
            "held": held, "candidateVerified": bool(known)}


def ha_inventory(driver, deadline):
    """Observe installed software and the candidates reported by this Supervisor, on its selected channel."""
    ha_validate_guest(driver, deadline)
    core = ha_cli(driver, ["core", "info"], deadline)
    os_info = ha_cli(driver, ["os", "info"], deadline)
    supervisor = ha_cli(driver, ["supervisor", "info"], deadline)
    addons = ha_cli(driver, ["apps", "list"], deadline)["addons"]
    if not isinstance(addons, list) or len(addons) > 512:
        raise ValueError("Invalid Home Assistant add-on inventory")
    items = [
        _ha_item("ha:core", "Home Assistant Core", "application", core),
        _ha_item("ha:os", "Home Assistant OS", "os", os_info),
        _ha_item("ha:supervisor", "Home Assistant Supervisor", "application", supervisor),
    ]
    observed = set()
    for addon in addons:
        slug, name = addon["slug"], addon["name"]
        if not isinstance(slug, str) or not re.fullmatch(r"[a-z0-9][a-z0-9_-]{0,99}", slug) or slug in observed:
            raise ValueError("Invalid Home Assistant add-on identity")
        if not isinstance(name, str) or not name.strip() or not name.isprintable() or len(name) > 160:
            raise ValueError("Invalid Home Assistant add-on name")
        observed.add(slug)
        items.append(_ha_item("ha:addon:" + slug, name, "application", addon))
    return {"items": items, "complete": supervisor.get("healthy") is True and
            all(item["status"] != "unknown" for item in items)}
