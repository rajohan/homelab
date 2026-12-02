"""Install and verify one observed Supervisor component through the existing Proxmox guest agent."""

import json
import re
import subprocess
import time


def _ha_start_once(driver, arguments, deadline):
    """Dispatch once. A lost reply is ambiguous and must only lead to status reads."""
    ha_validate_guest(driver, deadline)
    try:
        result = json.loads(_ha_pve(
            ["guest", "exec", str(driver["vmid"]), "--synchronous", "0", "--",
             "/usr/bin/ha", *arguments, "--raw-json", "--no-progress"], deadline,
        ))
        return result.get("pid") if type(result.get("pid")) is int else None
    except (RuntimeError, subprocess.TimeoutExpired, ValueError):
        return None


def _ha_guest_rejected(driver, pid, deadline):
    """Only an explicit final CLI failure is conclusive across a Supervisor/OS restart."""
    if pid is None:
        return False
    status = json.loads(_ha_pve(
        ["guest", "exec-status", str(driver["vmid"]), str(pid)], deadline,
    ))
    if not status.get("exited") or status.get("exitcode") in (0, None) or status.get("out-truncated"):
        return False
    # A nonzero CLI exit can also mean the HTTP reply was lost during restart.
    try:
        response = json.loads(status.get("out-data", ""))
    except (ValueError, TypeError):
        return False
    return isinstance(response, dict) and response.get("result") == "error"


def _ha_runtime_healthy(driver, section, slug, deadline):
    stats = ha_cli(driver, [section, "stats", *slug], deadline)
    return isinstance(stats.get("memory_usage"), (float, int)) and stats["memory_usage"] > 0


def ha_install_update(driver, item, automatic, install_latest=False):
    """Recheck the approved candidate and verify the result, including activation of an OS slot."""
    deadline = time.monotonic() + 23 * 60
    component, wanted = item["id"], item["available"]
    if (driver.get("vmid") != 105 or driver.get("guest") != "homeassistant"
            or not isinstance(wanted, str) or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9.+_~-]{0,99}", wanted)):
        raise UpdateRefusal("ha_candidate_changed")
    if component.startswith("ha:card:"):
        if (driver.get("item") != component or install_latest or type(automatic) is not bool
                or not re.fullmatch(r"[0-9a-f]{64}", item.get("availableChecksum", ""))):
            raise UpdateRefusal("ha_candidate_changed")
        ha_validate_guest(driver, deadline)
        progress("installing")
        try:
            verified = ha_cards(driver, [component[8:], item["installed"], wanted, item["availableChecksum"],
                                         "automatic" if automatic else "manual"], time.monotonic() + 45)
        except (RuntimeError, OSError, ValueError, subprocess.TimeoutExpired) as exc:
            raise UpdateRefusal("ha_card_unverified") from exc
        if verified != wanted:
            raise UpdateRefusal("ha_card_unverified")
        return verified, {"health": "passed"}
    addon = re.fullmatch(r"ha:addon:([a-z0-9][a-z0-9_-]{0,99})", component)
    if addon:
        section, slug = "apps", [addon[1]]
        owner = "ha:addon:*"
    elif component in ("ha:core", "ha:supervisor", "ha:os"):
        section, slug, owner = component[3:], [], component
    else:
        raise UpdateRefusal("ha_candidate_changed")
    latest_only = section in ("apps", "supervisor")
    if (owner != driver.get("item") or install_latest is not latest_only
            or (automatic and (latest_only or section == "os"))):
        raise UpdateRefusal("ha_candidate_changed")

    def step_deadline():
        return min(deadline, time.monotonic() + 35)

    def restart_report():
        try:
            return ha_restart_report(driver, step_deadline())
        except (RuntimeError, OSError, ValueError, KeyError, subprocess.TimeoutExpired):
            return None

    before = restart_report()
    # Inventory includes only installed apps. Store info by itself also accepts uninstalled slugs.
    inventory = ha_inventory(driver, step_deadline())
    observed = next((entry for entry in inventory["items"] if entry["id"] == component), None)
    if (not inventory["complete"] or not observed or not observed["candidateVerified"] or observed["held"]
            or observed["status"] != "available" or observed["installed"] != item["installed"]
            or observed["available"] != wanted):
        raise UpdateRefusal("ha_candidate_changed")
    info_args = [section, "info", *slug]
    initial = ha_cli(driver, info_args, step_deadline())
    state = initial.get("state")
    if (initial.get("version") != item["installed"] or initial.get("version_latest") != wanted
            or initial.get("update_available") is not True or initial.get("version_pending")
            or initial.get("detached") or initial.get("available") is False
            or (addon and (initial.get("slug") != slug[0] or state not in ("started", "stopped")))):
        raise UpdateRefusal("ha_candidate_changed")

    progress("installing")
    arguments = [section, "update", *slug] if latest_only else [section, "update", "--version", wanted]
    pid = _ha_start_once(driver, arguments, step_deadline())
    progress("verifying")
    reboot_sent = False
    while time.monotonic() < deadline:
        try:
            ha_validate_guest(driver, step_deadline())
            info = ha_cli(driver, info_args, step_deadline())
            installed = info.get("version")
            verified_version = installed == wanted
            if latest_only and not verified_version:
                verified_version = (isinstance(installed, str) and
                                    bool(re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9.+_~-]{0,99}", installed)) and
                                    installed != item["installed"] and installed == info.get("version_latest") and
                                    info.get("update_available") is False)
            if section == "os" and info.get("version_pending") == wanted and not reboot_sent:
                progress("restarting")
                reboot_sent = True
                pid = _ha_start_once(driver, ["host", "reboot"], step_deadline())
            elif verified_version and not info.get("version_pending"):
                healthy = ha_cli(driver, ["supervisor", "info"], step_deadline()).get("healthy") is True
                if section == "os":
                    booted = info.get("boot_slots", {}).get(info.get("boot"), {})
                    healthy = healthy and (booted.get("version"), booted.get("state"), booted.get("status")) == (wanted, "booted", "good")
                if addon:
                    healthy = healthy and info.get("slug") == slug[0] and info.get("state") == state
                if healthy and ha_core_ready(driver, step_deadline()) and (not addon or state == "stopped" or _ha_runtime_healthy(driver, "apps", slug, step_deadline())):
                    after = restart_report()
                    changes = ha_restart_changes(before, after) if before and after else None
                    return installed, {
                        "health": "preserved-stopped" if addon and state == "stopped" else "passed",
                        "rebootRequired": after.get("rebootRequired") if after else None,
                        **({"restartChanges": changes} if section != "os" else {}),
                    }
            elif _ha_guest_rejected(driver, pid, step_deadline()):
                raise UpdateRefusal("ha_update_rejected")
        except UpdateRefusal:
            raise
        except (RuntimeError, OSError, ValueError, KeyError, subprocess.TimeoutExpired):
            # Guest-agent, Supervisor and Core can all disconnect during activation.
            pass
        time.sleep(min(6, max(0, deadline - time.monotonic())))
    raise UpdateRefusal("ha_update_unverified")
