#!/bin/sh
# Build once on the release distribution and share these binaries across images.
set -eu
out=${1:?output directory required}
mkdir -p "$out"
case "${2:-all}" in
    all)
        cargo build --release --locked -p homelab-workspace -p homelab-backend -p homelab-db -p homelab-auth -p homelab-host -p homelab-release -p mira-egress
        install -m 0755 target/release/homelab-check target/release/homelab-workspace target/release/homelab-backend target/release/homelab-db target/release/homelab-auth target/release/mira-browser target/release/mira-egress target/release/homelab-release "$out/"
        ;;
    host)
        cargo build --release --locked -p homelab-host --bin homelab-host
        ;;
    *) echo 'Expected all or host.' >&2; exit 1 ;;
esac
install -m 0755 target/release/homelab-host "$out/"
rustc --edition 2024 -C opt-level=s -C strip=symbols -C target-feature=+crt-static \
    backend/host/src/bin/homelab-core-restart.rs -o "$out/homelab-core-restart"
