#!/usr/bin/env python3
"""Publish bounded, certificate-verified DoH answer tests for node_exporter.

Imports the existing homelab DNS-wire parser, never copies/weakens it. No API
credentials, DNS bootstrap, proxies or privileged network capabilities are used.
"""

import argparse
import concurrent.futures
import importlib.util
import ipaddress
import os
from pathlib import Path
import stat
import tempfile
import time


def load_checker(path):
    spec = importlib.util.spec_from_file_location("homelab_adguard_doh", path)
    if spec is None or spec.loader is None:
        raise ValueError("cannot load the maintained DoH checker")
    checker = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(checker)
    return checker


def run_case(checker, endpoint, address, test):
    domain, expected = {
        "internal": ("pve.home.rajohan.no", "10.77.10.10"),
        "public": ("example.com", None),
        "blocking": ("doubleclick.net", "0.0.0.0"),
    }[test]
    start = time.monotonic()
    success = 0
    try:
        labels, query = checker.make_query(domain, 1)
        packet = checker.fetch_doh(address, 443, "dns.home.rajohan.no", query)
        answers = checker.parse_dns(packet, labels, 1)
        if expected is not None:
            success = int(expected in answers)
        else:
            success = int(bool(answers) and all(ipaddress.ip_address(a).is_global for a in answers))
    except Exception:
        # The metric records failure. Do not put DNS messages or unbounded
        # exception strings in labels/logs; the maintained checker aids diagnosis.
        success = 0
    return endpoint, test, success, time.monotonic() - start


def render_metrics(results, completed):
    lines = [
        "# HELP homelab_doh_success Certificate-verified DoH returned the required answer.",
        "# TYPE homelab_doh_success gauge",
    ]
    for endpoint, test, success, _duration in sorted(results):
        lines.append(f'homelab_doh_success{{endpoint="{endpoint}",test="{test}"}} {success}')
    lines += [
        "# HELP homelab_doh_duration_seconds Duration of one complete DoH answer check.",
        "# TYPE homelab_doh_duration_seconds gauge",
    ]
    for endpoint, test, _success, duration in sorted(results):
        lines.append(f'homelab_doh_duration_seconds{{endpoint="{endpoint}",test="{test}"}} {duration:.6f}')
    lines += [
        "# HELP homelab_doh_last_run_timestamp_seconds Last completed full check batch, Unix time.",
        "# TYPE homelab_doh_last_run_timestamp_seconds gauge",
        f"homelab_doh_last_run_timestamp_seconds {completed:.6f}",
    ]
    return "\n".join(lines) + "\n"


def publish(path, text):
    if path.name != "adguard-doh.prom" or path.is_symlink():
        raise ValueError("output must be the regular owned adguard-doh.prom path")
    directory = path.parent
    if directory.is_symlink() or directory.resolve(strict=True) != directory:
        raise ValueError("output directory must be absolute and contain no symlinks")
    if stat.S_IMODE(directory.stat().st_mode) & 0o002:
        raise ValueError("output directory must not be world-writable")
    temporary = None
    try:
        descriptor, temporary = tempfile.mkstemp(prefix=".adguard-doh.", dir=directory)
        with os.fdopen(descriptor, "w", encoding="ascii", newline="\n") as output:
            output.write(text)
            output.flush()
            os.fsync(output.fileno())
            os.fchmod(output.fileno(), 0o644)
        os.replace(temporary, path)
        temporary = None
    finally:
        if temporary is not None:
            os.unlink(temporary)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--library", type=Path,
                        default=Path("/usr/local/lib/homelab-monitoring/check-adguard-doh.py"))
    parser.add_argument("--output", type=Path,
                        default=Path("/var/lib/node_exporter/textfile_collector/adguard-doh.prom"))
    args = parser.parse_args()
    checker = load_checker(args.library)
    endpoints = {
        "vip4": "10.77.10.14",
        "vip6": "fde7:3c56:e387:10::14",
        "primary": "10.77.10.13",
        "primary6": "fde7:3c56:e387:10::13",
        "reserve": "10.77.10.12",
        "reserve6": "fde7:3c56:e387:10::12",
    }
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as executor:
        futures = [executor.submit(run_case, checker, endpoint, address, test)
                   for endpoint, address in endpoints.items()
                   for test in ("internal", "public", "blocking")]
        results = [future.result() for future in futures]
    publish(args.output, render_metrics(results, time.time()))
    # Failed probes are valid completed batches; alert on metrics, not restart
    # loops. Script/config/publication failures still exit nonzero and go stale.


if __name__ == "__main__":
    main()
