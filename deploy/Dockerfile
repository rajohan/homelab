FROM oven/bun:1.4.5 AS bun-build
WORKDIR /source
COPY .bun-version .bun-revision ./
COPY scripts/installBun.ts ./scripts/installBun.ts
RUN bun --no-env-file scripts/installBun.ts /opt/bun
ENV PATH=/opt/bun/bin:$PATH
COPY package.json bun.lock bunfig.toml ./
RUN bun install --frozen-lockfile --ignore-scripts
COPY . .

FROM bun-build AS identity-ui
RUN bun --no-env-file apps/auth/buildFrontend.ts /output

FROM rust:1.100.1-bookworm AS rust-build
WORKDIR /source
COPY Cargo.toml Cargo.lock rust-toolchain.toml package.json bun.lock ./
COPY packages/contracts/src/*.json packages/contracts/src/
COPY packages/contracts/src/browser/ packages/contracts/src/browser/
COPY apps/mira/src/server/skills/packages.json apps/mira/src/server/skills/
COPY apps/dashboard/config/maintenance-targets.homelab.json apps/dashboard/config/
COPY .bun-version .bun-revision ./
COPY backend/ backend/

FROM rust-build AS host-build
# Archives can normalize mtimes. Rebuild workspace packages on a changed layer while keeping third-party crates cached.
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/source/target,sharing=locked \
    cargo clean --release -p homelab-mcp-client -p homelab-browser -p homelab-versions -p homelab-workspace && \
    cargo build --locked --release --package homelab-workspace && \
    install -Dt /output target/release/homelab-workspace target/release/homelab-check

# Core runs in its own Linux distribution. The observer needs only the kernel and /run.
FROM rust-build AS ha-observer-build
RUN rustc --edition 2024 -C opt-level=s -C strip=symbols -C target-feature=+crt-static \
    backend/host/src/bin/homelab-core-restart.rs -o /homelab-core-restart

FROM scratch AS native-ha-observer
COPY --from=ha-observer-build /homelab-core-restart /homelab-core-restart

FROM bun-build AS codex-runtime
RUN bun --no-env-file scripts/buildMiraRuntime.ts /output

# Code jobs execute approved repository checks in a separate disposable container.
FROM rust:1.100.1-bookworm AS native-code-check
RUN rustup component add rustfmt clippy && \
    if ! getent passwd 1000 >/dev/null; then useradd --uid 1000 --no-create-home --home-dir /tmp homelab; fi
COPY --from=codex-runtime /output/codex /output/codex-code-mode-host /app/mira/runtime/
COPY --from=host-build /output/homelab-workspace /opt/homelab/workspace
COPY --from=bun-build /opt/bun/bin/bun /usr/local/bin/bun
COPY --from=host-build /output/homelab-check /opt/homelab/check
ENV HOMELAB_MIRA_SANDBOX_PROFILE=homelab-check-v3
WORKDIR /tmp
USER 65534:65534
ENTRYPOINT ["/opt/homelab/check"]
CMD ["--stdio"]

FROM rust-build AS maintenance-build
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/source/target,sharing=locked \
    cargo clean --release -p homelab-mcp-client -p homelab-browser -p homelab-versions -p homelab-host && \
    cargo build --release --locked --package homelab-host --bin homelab-host --bin mira-browser && \
    install -Dt /output target/release/homelab-host target/release/mira-browser

FROM scratch AS native-host
COPY --from=maintenance-build /output/homelab-host /usr/local/libexec/homelab-host
COPY --from=ha-observer-build /homelab-core-restart /usr/local/libexec/homelab-core-restart

FROM rust-build AS identity-build
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/source/target,sharing=locked \
    cargo clean --release -p homelab-auth -p homelab-db && \
    cargo build --locked --release --package homelab-auth --package homelab-db && \
    install -Dt /output target/release/homelab-auth target/release/homelab-db

FROM debian:bookworm-slim AS native-auth
ARG PACKAGES_WEEK
RUN echo "$PACKAGES_WEEK" >/dev/null && apt-get update && apt-get install -y --no-install-recommends ca-certificates curl libssl3 && rm -rf /var/lib/apt/lists/*
COPY --from=identity-build /output/ /usr/local/bin/
COPY --from=identity-ui /output/ /app/web/
ENV NODE_ENV=production HOMELAB_AUTH_UI_DIR=/app/web
WORKDIR /app
USER 1000:1000
ENTRYPOINT ["homelab-auth"]
CMD ["serve"]

FROM bun-build AS dashboard-ui
RUN bun --no-env-file scripts/buildWeb.ts

FROM rust-build AS backend-build
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/source/target,sharing=locked \
    cargo clean --release -p homelab-mcp-client -p homelab-backend -p homelab-browser -p homelab-versions -p homelab-workspace -p homelab-db && \
    cargo build --locked --release --package homelab-backend --package homelab-db && \
    install -Dt /output target/release/homelab-backend target/release/homelab-db

# Browser capture requires the Chromium/X11 tools from the Debian 13 runtime.
FROM debian:trixie-slim AS native-backend
ARG PACKAGES_WEEK
RUN echo "$PACKAGES_WEEK" >/dev/null && apt-get update && apt-get install -y --no-install-recommends ca-certificates curl git openssh-client libssl3t64 \
    chromium fonts-noto-color-emoji x11vnc xvfb openbox xauth x11-utils x11-xserver-utils xdotool scrot xclip && rm -rf /var/lib/apt/lists/*
COPY --from=backend-build /output/ /usr/local/bin/
COPY --from=maintenance-build /output/mira-browser /usr/local/bin/mira-browser
COPY deploy/browser/proxy-policy.json /opt/mira-browser/
COPY --from=host-build /output/homelab-check /opt/homelab/check
COPY --from=host-build /output/homelab-workspace /opt/homelab/workspace
COPY --from=dashboard-ui /source/apps/dashboard/dist/web/ /app/web/
COPY apps/dashboard/config/update-targets.json /app/config/update-targets.json
COPY --from=codex-runtime /output/ /app/mira/runtime/
RUN groupadd --gid 1000 homelab && useradd --uid 1000 --gid homelab --home-dir /var/lib/mira --no-create-home --shell /usr/sbin/nologin homelab && \
    install -d -o homelab -g homelab -m 0700 /var/lib/mira/codex /var/lib/mira/files /var/lib/mira/workspaces /var/lib/mira-browser-profile /run/mira-workspace /var/empty/mira /tmp/homelab-mira
ENV HOME=/var/lib/mira NODE_ENV=production HOMELAB_DASHBOARD_WEB_DIST=/app/web HOMELAB_MIRA_FILES_DIR=/var/lib/mira/files
WORKDIR /app
USER 1000:1000
ENTRYPOINT ["homelab-backend"]
CMD ["web"]
