"""Additional checks for the Homelab Ubuntu Main profile, composed with system_bus.py."""
import ipaddress


# Recover only previously connected clients of these installed units. Order matters:
# network and name resolution precede their consumers, PolicyKit precedes ModemManager.
MAIN_BUS_UNITS = {
    "systemd-networkd.service": "org.freedesktop.network1",
    "systemd-resolved.service": "org.freedesktop.resolve1",
    "polkit.service": "org.freedesktop.PolicyKit1",
    "ModemManager.service": "org.freedesktop.ModemManager1",
    "udisks2.service": "org.freedesktop.UDisks2",
    "upower.service": "org.freedesktop.UPower",
    "networkd-dispatcher.service": None,
    "snapd.service": None,
    "unattended-upgrades.service": None,
}
MAIN_DELAYS = {
    "ModemManager.service": ("sleep", "ModemManager", 0),
    "upower.service": ("sleep", "UPower", 0),
    "unattended-upgrades.service": ("shutdown", "Unattended Upgrades Shutdown", 0),
}
MAIN_NETWORK = {"systemd-networkd.service", "systemd-resolved.service"}


def main_network():
    """Verify the same routed uplink and a DNS response from the upstream resolver."""
    try:
        routes = json.loads(bus_cmd(["/usr/sbin/ip", "-j", "-4", "route", "show", "default"]))
        if len(routes) != 1 or not re.fullmatch(r"[a-zA-Z0-9_.-]{1,15}", routes[0]["dev"]):
            raise ValueError("Ambiguous uplink")
        device, gateway = routes[0]["dev"], str(ipaddress.IPv4Address(routes[0]["gateway"]))
        link = json.loads(bus_cmd(["/usr/bin/networkctl", "status", "--json=short", "--", device]))
        if link.get("Name") != device or link.get("OperationalState") != "routable":
            raise ValueError("Uplink is not routable")
        bus_cmd(["/usr/bin/ping", "-n", "-I", device, "-c1", "-W2", gateway], timeout=4)
        answer = bus_cmd(["/usr/bin/resolvectl", "query", "--cache=no", "--synthesize=no", "--zone=no",
                          "--search=no", "--protocol=dns", "--type=A", "--legend=no", "dashboard.home.rajohan.no."], timeout=5)
        if not any(re.match(r"^dashboard\.home\.rajohan\.no\.?\s+IN\s+A\s+", line) for line in answer.splitlines()):
            raise ValueError("No address answer")
        return [device, gateway]
    except (IndexError, KeyError, ValueError, OSError, subprocess.SubprocessError) as error:
        raise BusUnavailable("network") from error


def main_docker():
    # Docker must stay up with its workloads throughout recovery. This profile has
    # no firewalld (or Swarm) requiring Docker's anonymous bus event subscription.
    try:
        daemon = bus_fields("docker.service", "ActiveState", "InvocationID")
        if daemon["ActiveState"] != "active" or not re.fullmatch(r"[0-9a-f]{32}", daemon["InvocationID"]):
            raise ValueError("Docker unavailable")
        if bus_fields("firewalld.service", "LoadState")["LoadState"] != "not-found":
            raise ValueError("Firewall integration present")
        if bus_cmd(["/usr/bin/docker", "info", "--format", "{{.LiveRestoreEnabled}} {{.Swarm.LocalNodeState}}"]) != "true inactive":
            raise ValueError("Unsupported Docker profile")
        return daemon["InvocationID"]
    except (KeyError, ValueError, OSError, subprocess.SubprocessError) as error:
        raise BusUnavailable("workloads") from error


def main_inhibitors(pids):
    return profile_inhibitors(pids, MAIN_DELAYS)


def main_clients(rows, strict):
    return profile_clients(rows, {**MAIN_BUS_UNITS, "docker.service": None}, MAIN_NETWORK, strict)


def main_baseline(connected, pids):
    check_package_locks()
    for unit in connected - {"docker.service"}:
        allowed = ({"ModemManager.service"} if unit == "polkit.service" else
                   {"systemd-networkd-wait-online.service", "systemd-networkd-persistent-storage.service"} if unit == "systemd-networkd.service" else set())
        check_client_policy(unit, allowed)
    return {"clients": sorted(connected - {"docker.service"}), "inhibitors": sorted(main_inhibitors(pids)),
            "docker": main_docker(), "uplink": main_network()}


def main_verified(snapshot, rows):
    _, ready, pids = main_clients(rows, False)
    return (set(snapshot["clients"]) <= ready and set(snapshot["inhibitors"]) <= main_inhibitors(pids)
            and main_network() == snapshot["uplink"] and main_docker() == snapshot["docker"])
