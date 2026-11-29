"""Execute one dashboard-owned Home Assistant observation, confirmed restart or health check."""
import sys


def ha_refuse(reason):
    print(json.dumps({"restart": "not-started", "reason": reason}))
    sys.exit(3)


def ha_maintenance(request):
    driver, target, mode = request["driver"], request["target"], request["mode"]
    deadline = time.monotonic() + (85 if mode == "restart" else 33)
    if target.get("homeAssistant") is not True or driver.get("kind") != "home-assistant":
        ha_refuse("authority")
    report = ha_restart_report(driver, deadline)
    unit = target.get("service")
    if target["kind"] == "service":
        service = next((row for row in report["fleet"]["services"] if row["unit"] == unit), None)
        if not service:
            ha_refuse("identity")
        report.update(active=service["active"], invocationId=service["invocationId"], canonicalUnit=unit,
                      serviceEvidence="measured", serviceRestartRequired=service["required"],
                      health=service["healthy"] and (unit != "ha:supervisor" or report["health"]))
        if unit in ("ha:core", "ha:supervisor"):
            arguments = [unit[3:], "restart"]
        elif unit.startswith("ha:addon:") and _ha_slug(unit[9:]):
            arguments = ["apps", "restart", unit[9:]]
        else:
            ha_refuse("authority")
    elif target["kind"] == "host" and not unit:
        arguments = ["host", "reboot"]
    else:
        ha_refuse("authority")
    if mode == "restart":
        expected = request["expected"]
        if (any(report[key] != expected[key] for key in ("bootId", "active", "invocationId"))
                or (unit and not report["invocationId"])):
            ha_refuse("identity")
        if request.get("requiredOnly") and (not unit or not report["serviceRestartRequired"]):
            ha_refuse("requirement")
        ha_cli(driver, arguments, deadline)
        # A request may complete after the CLI disconnects. The worker verifies over a new connection.
        report["health"] = False
    elif mode == "verify":
        if not unit or unit == "ha:core":
            report["health"] = report["health"] and ha_core_ready(driver, deadline)
    elif mode not in ("inspect", "state", "preflight"):
        ha_refuse("authority")
    return report


print(json.dumps(ha_maintenance(json.load(sys.stdin))))
