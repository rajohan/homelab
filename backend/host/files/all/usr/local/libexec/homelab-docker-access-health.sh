#!/bin/sh
# Public certificate metadata and service state only; no client key is needed.
set -eu
output=/var/lib/node_exporter/textfile_collector/homelab-docker-access.prom
temporary=$(mktemp /var/lib/node_exporter/textfile_collector/.docker-access.XXXXXX)
trap 'rm -f -- "$temporary"' EXIT HUP INT TERM
{
    printf '# HELP homelab_docker_access_up Local authenticated Docker proxy service state.\n'
    printf '# TYPE homelab_docker_access_up gauge\n'
    if systemctl is-active --quiet homelab-docker-access.service; then
        printf 'homelab_docker_access_up 1\n'
    else
        printf 'homelab_docker_access_up 0\n'
    fi
    printf '# HELP homelab_docker_access_certificate_expires_timestamp_seconds Private integration certificate expiry.\n'
    printf '# TYPE homelab_docker_access_certificate_expires_timestamp_seconds gauge\n'
    for role in server client; do
        expiry=$(openssl x509 -in "/run/homelab-secrets/docker-main-${role}-cert" -noout -enddate)
        epoch=$(date -d "${expiry#notAfter=}" +%s)
        printf 'homelab_docker_access_certificate_expires_timestamp_seconds{certificate="%s"} %s\n' "$role" "$epoch"
    done
} > "$temporary"
chmod 644 "$temporary"
mv -f -- "$temporary" "$output"
