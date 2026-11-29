"""Restore the Debian Sentinel system bus and verify its routed uplink and NUT monitor."""
import ipaddress
import pwd


SENTINEL_CLIENTS = {
    "NetworkManager.service": "org.freedesktop.NetworkManager",
    "nut-monitor.service": None,
    "polkit.service": "org.freedesktop.PolicyKit1",
    "wpa_supplicant.service": "fi.w1.wpa_supplicant1",
    "nordvpnd.service": None,
    "systemd-timesyncd.service": "org.freedesktop.timesync1",
    "avahi-daemon.service": "org.freedesktop.Avahi",
    "bluetooth.service": "org.bluez",
}
SENTINEL_DEPENDENTS = {
    "NetworkManager.service": {"NetworkManager-wait-online.service"},
    "nordvpnd.service": {"nordvpnd.socket"},
}


def sentinel_clients(rows, strict):
    return profile_clients(rows, SENTINEL_CLIENTS, {"NetworkManager.service", "nut-monitor.service"}, strict)


def sentinel_inhibitors(pids):
    return profile_inhibitors(pids, {
        "NetworkManager.service": ("sleep", "NetworkManager", 0),
        "nut-monitor.service": ("sleep", "upsmon", pwd.getpwnam("nut").pw_uid),
    })


def sentinel_network():
    try:
        route, = json.loads(bus_cmd(["/usr/sbin/ip", "-j", "-4", "route", "show", "default"]))
        device, gateway = route["dev"], str(ipaddress.IPv4Address(route["gateway"]))
        if not re.fullmatch(r"[a-zA-Z0-9_.-]{1,15}", device):
            raise ValueError("Unrecognized uplink")
        state = bus_cmd(["/usr/bin/nmcli", "-g", "GENERAL.STATE", "device", "show", device])
        address, = json.loads(bus_cmd(["/usr/sbin/ip", "-j", "-4", "route", "get", gateway]))
        if not state.startswith("100 ") or address["dev"] != device:
            raise ValueError("Management interface is not connected")
        bus_cmd(["/usr/bin/ping", "-n", "-I", device, "-c1", "-W2", gateway], timeout=4)
        for unit in ("AdGuardHome.service", "keepalived.service", "homelab-mesh-forward.service"):
            if bus_fields(unit, "ActiveState")["ActiveState"] != "active":
                raise ValueError("DNS or network service is down")
        return [device, gateway, str(ipaddress.IPv4Address(address["prefsrc"]))]
    except (KeyError, OSError, ValueError, subprocess.SubprocessError) as error:
        raise BusUnavailable("network") from error


def sentinel_ups():
    try:
        status = set(bus_cmd(["/usr/bin/upsc", "apc@localhost", "ups.status"]).split())
        if "OL" not in status or status & {"OB", "LB", "FSD", "OFF", "ALARM"}:
            raise ValueError("UPS is not safely on mains")
        clients = {ipaddress.ip_address(line) for line in bus_cmd(["/usr/bin/upsc", "-c", "apc@localhost"]).splitlines()}
        if not any(address.is_loopback for address in clients):
            raise ValueError("Local UPS monitor is disconnected")
        return sorted(str(address) for address in clients)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        raise BusUnavailable("ups") from error


def sentinel_baseline(connected, pids):
    check_package_locks()
    for unit in connected:
        check_client_policy(unit, SENTINEL_DEPENDENTS.get(unit, set()))
    auxiliaries = []
    for unit, dependents in SENTINEL_DEPENDENTS.items():
        if unit not in connected:
            continue
        for dependent in dependents:
            check_client_policy(dependent, {unit} if dependent == "nordvpnd.socket" else set())
            if bus_fields(dependent, "ActiveState")["ActiveState"] == "active":
                auxiliaries.append(dependent)
    required_inhibitors = {"NetworkManager.service", "nut-monitor.service"}
    if sentinel_inhibitors(pids) != required_inhibitors:
        raise BusUnavailable("inhibitors")
    return {"clients": sorted(connected), "inhibitors": sorted(required_inhibitors), "auxiliaries": sorted(auxiliaries),
            "uplink": sentinel_network(), "upsClients": sentinel_ups()}


def sentinel_verified(snapshot, rows):
    _, ready, pids = sentinel_clients(rows, False)
    return (set(snapshot["clients"]) <= ready and set(snapshot["inhibitors"]) <= sentinel_inhibitors(pids)
            and all(bus_fields(unit, "ActiveState")["ActiveState"] == "active" for unit in snapshot["auxiliaries"])
            and sentinel_network() == snapshot["uplink"] and set(snapshot["upsClients"]) <= set(sentinel_ups()))
