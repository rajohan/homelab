ARG BUN_VERSION=latest
ARG RUST_IMAGE=rust:bookworm
FROM oven/bun:${BUN_VERSION} AS bun-build
WORKDIR /source
COPY .bun-version .bun-revision ./
RUN set -eu; version="$(cat .bun-version)"; \
    if [ "$(bun --version)" != "$version" ]; then \
        package="@oven/bun-linux-$(bun --no-env-file -p 'process.arch')"; \
        stage="$(mktemp -d)"; \
        (cd "$stage" && bun add --ignore-scripts --no-cache --registry https://registry.npmjs.org "$package@$version"); \
        install -m 0755 "$stage/node_modules/$package/bin/bun" /usr/local/bin/bun; \
        rm -rf "$stage"; \
    fi; \
    test "$(bun --version)" = "$version"; \
    test "$(bun --no-env-file -p 'Bun.revision')" = "$(cat .bun-revision)"
COPY package.json bun.lock bunfig.toml ./
RUN bun install --frozen-lockfile --ignore-scripts
COPY . .

# Rust can publish a toolchain before Docker publishes its versioned image.
# Use the same Bookworm bootstrap for Linux releases and offline code checks.
FROM ${RUST_IMAGE} AS rust-toolchain
WORKDIR /opt/homelab
COPY rust-toolchain.toml ./
RUN rustup toolchain install --no-self-update && \
    rustup default "$(rustup show active-toolchain | cut -d ' ' -f 1)"

FROM rust-toolchain AS rust-build
WORKDIR /source
COPY Cargo.toml Cargo.lock rust-toolchain.toml package.json .bun-version .bun-revision ./
COPY packages/contracts/src/*.json packages/contracts/src/
COPY packages/contracts/src/browser/ packages/contracts/src/browser/
COPY apps/mira/src/server/skills/packages.json apps/mira/src/server/skills/
COPY apps/dashboard/config/host-inventory.json apps/dashboard/config/maintenance-targets.homelab.json apps/dashboard/config/update-targets.json apps/dashboard/config/
COPY deploy/home-assistant/alloy-app/ deploy/home-assistant/alloy-app/
COPY backend/ backend/
COPY docs/*.md docs/
COPY xtask/ xtask/
COPY deploy/monitoring/pve-exporter/requirements.txt deploy/monitoring/pve-exporter/

FROM rust-build AS native-build
RUN cargo run --release --locked -p homelab-xtask --no-default-features -- linux /output

# The release workflow supplies the same files from its single cached Linux build.
FROM scratch AS release-binaries
COPY --from=native-build /output/ /

# Core runs in its own Linux distribution. The observer needs only the kernel and /run.
FROM rust-build AS ha-observer-build
RUN rustc --edition 2024 -C opt-level=s -C strip=symbols -C target-feature=+crt-static \
    backend/host/src/bin/homelab-core-restart.rs -o /homelab-core-restart

FROM scratch AS native-ha-observer
COPY --from=ha-observer-build /homelab-core-restart /homelab-core-restart

FROM bun-build AS ui-builder
COPY --from=release-binaries /homelab-xtask /usr/local/bin/homelab-xtask

FROM ui-builder AS codex-runtime
RUN homelab-xtask skills runtime /output

FROM ui-builder AS identity-ui
RUN homelab-xtask web auth /output

# Code jobs execute approved repository checks in a separate disposable container.
FROM rust-toolchain AS native-code-check
RUN if getent passwd 1000 >/dev/null; then usermod --shell /bin/bash "$(id -nu 1000)"; \
    else useradd --uid 1000 --no-create-home --home-dir /tmp --shell /bin/bash homelab; fi && \
    test -x /bin/bash && test "$(getent passwd 1000 | cut -d: -f7)" = /bin/bash
COPY --from=codex-runtime /output/rg /usr/local/bin/rg
COPY --from=release-binaries /homelab-workspace /opt/homelab/workspace
COPY --from=bun-build /usr/local/bin/bun /usr/local/bin/bun
COPY --from=release-binaries /homelab-check /opt/homelab/check
COPY backend/workspace/src/engine/docker-default-seccomp.LICENSE /usr/share/licenses/moby-profiles/LICENSE
ENV HOMELAB_MIRA_SANDBOX_PROFILE=homelab-check-v3
WORKDIR /tmp
USER 65534:65534
ENTRYPOINT ["/opt/homelab/check"]
CMD ["--stdio"]

FROM rust-build AS maintenance-build
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/source/target,sharing=locked \
    cargo clean --release -p homelab-mcp-client -p homelab-browser -p homelab-versions -p homelab-logging -p homelab-host && \
    cargo build --release --locked --package homelab-host --bin homelab-host --bin mira-browser && \
    cargo rustc --release --locked --package homelab-host --bin homelab-certificate-receive -- -C target-feature=+crt-static && \
    cargo rustc --release --locked --package homelab-host --bin homelab-ssh-access -- -C target-feature=+crt-static && \
    install -Dt /output target/release/homelab-host target/release/mira-browser target/release/homelab-certificate-receive target/release/homelab-ssh-access

FROM scratch AS native-host
COPY --from=maintenance-build /output/homelab-host /usr/local/libexec/homelab-host
COPY --from=ha-observer-build /homelab-core-restart /usr/local/libexec/homelab-core-restart
COPY --from=maintenance-build /output/homelab-certificate-receive /usr/local/libexec/homelab-certificate-receive
COPY --from=maintenance-build /output/homelab-ssh-access /usr/local/libexec/homelab-ssh-access

FROM debian:bookworm-slim AS native-auth
ARG PACKAGES_WEEK
RUN echo "$PACKAGES_WEEK" >/dev/null && apt-get update && apt-get install -y --no-install-recommends ca-certificates curl libssl3 && rm -rf /var/lib/apt/lists/*
COPY --from=release-binaries /homelab-auth /homelab-db /usr/local/bin/
COPY --from=identity-ui /output/ /app/web/
ENV NODE_ENV=production HOMELAB_SIGNIN_WEB_DIST=/app/web
WORKDIR /app
USER 1000:1000
ENTRYPOINT ["homelab-auth"]
CMD ["serve"]

FROM ui-builder AS dashboard-ui
RUN homelab-xtask web dashboard

# The browser worker starts the Chromium of the Debian 13 runtime.
FROM debian:trixie-slim AS native-backend
ARG PACKAGES_WEEK
RUN echo "$PACKAGES_WEEK" >/dev/null && apt-get update && apt-get install -y --no-install-recommends ca-certificates curl git openssh-client libssl3t64 \
    chromium fonts-noto-color-emoji && rm -rf /var/lib/apt/lists/*
COPY --from=release-binaries /homelab-backend /homelab-db /usr/local/bin/
COPY --from=release-binaries /mira-browser /usr/local/bin/mira-browser
COPY deploy/browser/proxy-policy.json /opt/mira-browser/
COPY --from=release-binaries /homelab-check /opt/homelab/check
COPY --from=release-binaries /homelab-workspace /opt/homelab/workspace
COPY backend/workspace/src/engine/docker-default-seccomp.LICENSE /usr/share/licenses/moby-profiles/LICENSE
COPY --from=dashboard-ui /source/apps/dashboard/dist/web/ /app/web/
COPY apps/dashboard/config/update-targets.json /app/config/update-targets.json
# A deployment reads these to keep the environment names of the host's Compose file current.
COPY deploy/compose*.yaml /app/deploy/
# A deployment whose recipe names a site lays that site's Compose file out.
COPY deploy/sites/ /app/deploy/sites/
COPY --from=codex-runtime /output/ /app/mira/runtime/
RUN groupadd --gid 1000 homelab && useradd --uid 1000 --gid homelab --home-dir /var/lib/mira --no-create-home --shell /usr/sbin/nologin homelab && \
    install -d -o homelab -g homelab -m 0700 /var/lib/mira/codex /var/lib/mira/files /var/lib/mira/workspaces /var/lib/mira-browser-profile /run/mira-workspace /run/homelab-terminal /run/homelab-requests /var/empty/mira /tmp/homelab-mira
ENV HOME=/var/lib/mira NODE_ENV=production HOMELAB_DASHBOARD_WEB_DIST=/app/web HOMELAB_MIRA_FILES_DIR=/var/lib/mira/files
WORKDIR /app
USER 1000:1000
ENTRYPOINT ["homelab-backend"]
CMD ["web"]
