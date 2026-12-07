#!/usr/bin/env python3
"""Provision fresh per-app roles from root-private JSON; optional TLS-gated activation."""
import argparse
import json
from pathlib import Path
import ssl
import sys

from db_common import (ROOT, SERVICE_USER, check_host, postgres_hba, read_private_json,
                       run, scram_verifier, validate_plan, write_owned)


def sql(text, database="postgres", *, capture=False):
    return run(["runuser", "-u", "postgres", "--", "/usr/bin/psql",
                "-X", "-v", "ON_ERROR_STOP=1", "-At", "-d", database],
               input_text=text, capture=capture, secret=True).strip()


def check_tls(p):
    for field in ("tls_cert_file", "tls_key_file"):
        run(["runuser", "-u", SERVICE_USER, "--", "test", "-r", p[field]])
    # Confirms the key matches the certificate without exposing either.
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.load_cert_chain(p["tls_cert_file"], p["tls_key_file"])
    run(["openssl", "x509", "-in", p["tls_cert_file"], "-noout", "-checkhost", p["tls_dns_name"]], secret=True)
    run(["openssl", "x509", "-in", p["tls_cert_file"], "-noout", "-checkend", "86400"], secret=True)
    st = Path(p["tls_key_file"]).stat()
    if st.st_uid != 0 or st.st_mode & 0o027:
        raise RuntimeError("TLS private key must be root-owned and at most 0640")
    # A valid public/privately trusted chain still needs client-side verification after activation.


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--secrets-file", type=Path, help="Root-owned 0600 JSON; never an argv password")
    parser.add_argument("--apply", action="store_true")
    parser.add_argument("--activate", action="store_true", help="Start staged PgBouncer after certificate checks")
    args = parser.parse_args()
    if not args.apply:
        print("No action. --apply plus a private input file is required; secrets were not read.")
        return
    if args.secrets_file is None:
        raise ValueError("A root-private secrets file is required")
    p = validate_plan(json.loads((ROOT / "plan.json").read_text()))
    check_host(p)
    if (ROOT / "phase1-complete").read_text() != "fresh-bootstrap-v1\n":
        raise RuntimeError("Fresh phase 1 marker missing")
    if (ROOT / "phase2-started").exists() or (ROOT / "phase2-complete").exists():
        raise RuntimeError("Prior phase 2 attempt exists: inspect; no automatic retry/rotation")
    # All validation occurs before creating any application role/database.
    private = read_private_json(args.secrets_file)
    if set(private) != {d["role"] for d in p["databases"]}:
        raise ValueError("Secret input must contain exactly the plan's distinct app roles")
    if len(set(private.values())) != len(private):
        raise ValueError("Each app must have a different password")
    verifiers = {role: scram_verifier(password) for role, password in private.items()}
    private.clear()
    for d in p["databases"]:
        # Names were strict allow-listed, so neither identifier nor literal can inject SQL.
        found = sql(f"SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname='{d['role']}') "
                    f"OR EXISTS (SELECT 1 FROM pg_database WHERE datname='{d['name']}');", capture=True)
        if found != "f":
            raise RuntimeError(f"Pre-existing role/database for {d['name']}; no adoption or overwrite")
    if args.activate:
        check_tls(p)
    write_owned(ROOT / "phase2-started", "fresh-provision-v1\n", 0o600)
    for d in p["databases"]:
        role, name = d["role"], d["name"]
        sql(f"CREATE ROLE {role} LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS "
            f"CONNECTION LIMIT {d['pool_size'] + 2} PASSWORD '{verifiers[role]}';\n")
        sql(f"CREATE DATABASE {name} OWNER {role} TEMPLATE template0 ENCODING 'UTF8';\n")
        sql(f"REVOKE ALL ON DATABASE {name} FROM PUBLIC;\n")
        sql("REVOKE CREATE ON SCHEMA public FROM PUBLIC;\n", database=name)
    # Identical SCRAM verifiers support SCRAM backend pass-through without auth_user/superuser.
    users = "".join(f'"{role}" "{verifier}"\n' for role, verifier in verifiers.items())
    write_owned(ROOT / "userlist.txt", users, group=SERVICE_USER)
    verifiers.clear()
    users = ""
    write_owned("/etc/postgresql/19/main/pg_hba.conf", postgres_hba(p, provisioned=True), 0o640, "postgres")
    errors = sql("SELECT count(*) FROM pg_hba_file_rules WHERE error IS NOT NULL;", capture=True)
    if errors != "0":
        raise RuntimeError("Generated PostgreSQL HBA has errors")
    sql("SELECT pg_reload_conf();")
    write_owned(ROOT / "phase2-complete", "fresh-provision-v1\n", 0o600)
    if args.activate:
        run(["systemctl", "enable", "--now", "homelab-pgbouncer.service"])
        run(["systemctl", "is-active", "homelab-pgbouncer.service"])
    print("App databases/roles provisioned. Input file retained privately; no secret values printed.")
    print("Required next: client TLS/SCRAM positive+negative tests, app migrations, PBS and logical-dump jobs.")


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        # Do not display JSON decoder context, SQL/verifiers, or certificate contents.
        print(f"Stopped ({type(error).__name__}): provisioning incomplete; inspect locally. No deletion attempted.", file=sys.stderr)
        sys.exit(1)
