#!/usr/bin/env python3
"""Read fixed-message canaries from local Loki; publish only numeric metrics.

Eight fixed, independent queries, each bounded to one line and thirty minutes.
No authentication, remote endpoint, arbitrary query, redirect, or proxy support.
The raw Loki payload and exceptions are never printed or persisted.
"""
import argparse
import concurrent.futures
import json
import math
import os
from pathlib import Path
import re
import stat
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request

HOSTS = ('pve', 'sentinel', 'main', 'adguard', 'pbs', 'mesh', 'monitor', 'homeassistant', 'db', 'edge', 'nas', 'nextcloud')
MESSAGE = "homelab log delivery canary v1"
LOOKBACK_SECONDS = 1800
MAX_RESPONSE_BYTES = 65536
DEFAULT_OUTPUT = Path("/var/lib/node_exporter/textfile_collector/log-delivery.prom")


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def query_url(host, now):
    if host not in HOSTS or not math.isfinite(now) or now < LOOKBACK_SECONDS:
        raise ValueError("invalid fixed canary query inputs")
    query = f'{{host="{host}",service="log-canary"}} |= "{MESSAGE}"'
    parameters = {"query": query, "start": str(int((now - LOOKBACK_SECONDS) * 1e9)),
                  "end": str(int(now * 1e9)), "direction": "backward", "limit": "1"}
    return "http://127.0.0.1:3100/loki/api/v1/query_range?" + urllib.parse.urlencode(parameters)


def parse_latest(payload, host, now):
    """Return the timestamp or zero for a valid empty response. Fail closed."""
    if host not in HOSTS or not isinstance(payload, dict) or payload.get("status") != "success":
        raise ValueError("invalid canary response status")
    data = payload.get("data")
    if not isinstance(data, dict) or data.get("resultType") != "streams":
        raise ValueError("invalid canary response type")
    results = data.get("result")
    if not isinstance(results, list) or len(results) > 1:
        raise ValueError("invalid canary result count")
    if not results:
        return 0.0
    result = results[0]
    if not isinstance(result, dict):
        raise ValueError("invalid canary stream")
    labels, values = result.get("stream"), result.get("values")
    if (not isinstance(labels, dict) or labels.get("host") != host or
            labels.get("service") != "log-canary" or
            not isinstance(values, list) or len(values) != 1):
        raise ValueError("invalid canary labels or values")
    value = values[0]
    if (not isinstance(value, list) or len(value) != 2 or
            not isinstance(value[0], str) or not re.fullmatch(r"[0-9]{1,20}", value[0]) or
            value[1] != MESSAGE):
        raise ValueError("invalid canary entry")
    timestamp = int(value[0]) / 1e9
    if not now - LOOKBACK_SECONDS <= timestamp <= now + 1:
        raise ValueError("canary timestamp outside the query interval")
    return timestamp


def collect_host(host, now):
    try:
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())
        request = urllib.request.Request(query_url(host, now), headers={"Accept": "application/json"})
        with opener.open(request, timeout=8) as response:
            if response.status != 200:
                raise ValueError("canary query failed")
            raw = response.read(MAX_RESPONSE_BYTES + 1)
        if len(raw) > MAX_RESPONSE_BYTES:
            raise ValueError("canary response too large")
        payload = json.loads(raw)
        return host, 1, parse_latest(payload, host, now)
    except (ValueError, TypeError, RecursionError, OSError, urllib.error.URLError):
        # A failed query must never become a fresh delivery result. No raw
        # response or exception text escapes into metrics, logs, or stdout.
        return host, 0, 0.0


def render_metrics(results, completed):
    by_host = {host: (success, latest) for host, success, latest in results}
    if set(by_host) != set(HOSTS) or len(results) != len(HOSTS):
        raise ValueError("collector must include all expected hosts exactly once")
    lines = []
    families = (
        ("query_success", "The bounded local Loki query returned a valid response.", lambda s, t: s),
        ("canary_present", "A fixed canary is indexed within the last thirty minutes.", lambda s, t: int(s and t > 0)),
        ("last_seen_timestamp_seconds", "Timestamp of newest indexed canary; zero when absent or query failed.", lambda s, t: t),
        ("age_seconds", "Indexed canary age; thirty-minute lower bound when absent or query failed.",
         lambda s, t: max(0, completed - t) if t > 0 else LOOKBACK_SECONDS),
    )
    for suffix, help_text, value in families:
        name = "homelab_log_delivery_" + suffix
        lines.extend([f"# HELP {name} {help_text}", f"# TYPE {name} gauge"])
        for host in HOSTS:
            # source_host does not collide with node_exporter's scrape host=monitor.
            lines.append(f'{name}{{source_host="{host}"}} {value(*by_host[host]):.6f}')
    lines += [
        "# HELP homelab_log_delivery_collector_success All expected Loki queries completed successfully.",
        "# TYPE homelab_log_delivery_collector_success gauge",
        f"homelab_log_delivery_collector_success {int(all(s for s, _t in by_host.values()))}",
        "# HELP homelab_log_delivery_last_run_timestamp_seconds Last completed collector batch, Unix time.",
        "# TYPE homelab_log_delivery_last_run_timestamp_seconds gauge",
        f"homelab_log_delivery_last_run_timestamp_seconds {completed:.6f}",
    ]
    return "\n".join(lines) + "\n"


def publish(path, text):
    if path.name != DEFAULT_OUTPUT.name or path.is_symlink():
        raise ValueError("output must be the owned log-delivery.prom path")
    directory = path.parent
    if directory.is_symlink() or directory.resolve(strict=True) != directory:
        raise ValueError("output directory must be absolute and contain no symlinks")
    if stat.S_IMODE(directory.stat().st_mode) & 0o002:
        raise ValueError("output directory must not be world-writable")
    candidate = None
    try:
        descriptor, candidate = tempfile.mkstemp(prefix=".log-delivery-", dir=directory)
        with os.fdopen(descriptor, "w", encoding="ascii", newline="\n") as output:
            output.write(text)
            output.flush()
            os.fsync(output.fileno())
        os.chmod(candidate, 0o644)
        os.replace(candidate, path)
        candidate = None
    finally:
        if candidate is not None:
            os.unlink(candidate)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    args = parser.parse_args()
    now = time.time()
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as executor:
        results = list(executor.map(lambda host: collect_host(host, now), HOSTS))
    publish(args.output, render_metrics(results, time.time()))


if __name__ == "__main__":
    main()
