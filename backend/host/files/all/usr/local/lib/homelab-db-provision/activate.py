#!/usr/bin/env python3
"""TLS-gated activation of a completely provisioned, staged PgBouncer service."""
import argparse
import json
import sys

from db_common import ROOT, check_host, run, validate_plan
from phase2 import check_tls


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--apply", action="store_true")
    args = parser.parse_args()
    if not args.apply:
        print("No action. --apply required after both provisioning phases and TLS installation.")
        return
    p = validate_plan(json.loads((ROOT / "plan.json").read_text()))
    check_host(p)
    if (ROOT / "phase2-complete").read_text() != "fresh-provision-v1\n":
        raise RuntimeError("Completed phase 2 required")
    check_tls(p)
    run(["systemctl", "enable", "--now", "homelab-pgbouncer.service"])
    run(["systemctl", "is-active", "homelab-pgbouncer.service"])
    print("PgBouncer active. Client certificate-validation and positive/negative authentication tests remain required.")


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print(f"Activation stopped ({type(error).__name__}); no secret details printed.", file=sys.stderr)
        sys.exit(1)
