#!/bin/bash
set -euo pipefail
umask 077
chmod 0700 /data
chmod 0600 /data/options.json
# The deployment creates exactly 64 URL-safe characters. No evaluated options,
# command arguments, tracing, or output ever contain this private credential.
password=$(sed -n 's/^[[:space:]]*.*"ingest_password"[[:space:]]*:[[:space:]]*"\([A-Za-z0-9_-]*\)".*/\1/p' /data/options.json)
if [[ ${#password} != 64 || ! "$password" =~ ^[A-Za-z0-9_-]+$ ]]; then
    printf '%s\n' 'Invalid private ingestion credential; value suppressed' >&2
    exit 1
fi
printf '%s' "$password" > /data/ingest-password
unset password
mkdir -p /data/state
chmod 0700 /data/state
export JOURNAL_PATH=/var/log/journal
if ! compgen -G '/var/log/journal/*/*.journal' >/dev/null; then
    export JOURNAL_PATH=/run/log/journal
fi
/bin/alloy validate /opt/homelab/config.alloy
/bin/alloy run --storage.path=/data/state --server.http.listen-addr=0.0.0.0:12345 \
    --disable-reporting /opt/homelab/config.alloy &
alloy_pid=$!
# stdout enters HAOS journald through Docker's journald driver. The same reader,
# filters, TLS credentials and Loki endpoint must all work for this to arrive.
(
    sleep 15
    while true; do
        printf '%s\n' 'homelab log delivery canary v1'
        sleep 300
    done
) &
canary_pid=$!
cleanup() {
    kill -TERM "$canary_pid" "$alloy_pid" 2>/dev/null || true
    wait "$canary_pid" "$alloy_pid" 2>/dev/null || true
}
trap cleanup EXIT
trap 'exit 0' TERM
trap 'exit 130' INT
wait "$alloy_pid"
