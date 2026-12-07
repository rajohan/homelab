#!/bin/sh
set -eu
case "${1:-}" in main|pve|sentinel|adguard|pbs|mesh|monitor|db|edge|nas|nextcloud) source_id="$1" ;; *) exit 64 ;; esac
case "$source_id" in nas|nextcloud) config="apps_updates_${source_id}" ;; *) config="updates_core_${source_id}" ;; esac
export DOPPLER_TOKEN="$(cat "/etc/doppler/rajohan-${config}.token")"
export PYTHONDONTWRITEBYTECODE=1
exec /usr/bin/doppler run --project rajohan --config "$config" \
  --config-dir "/run/homelab-updates-${source_id}" \
  --fallback "/var/lib/homelab-updates-${source_id}/doppler.encrypted.json" \
  --no-check-version --no-liveness-ping --attempts 2 --timeout 10s \
  -- /usr/local/libexec/homelab-host publish
