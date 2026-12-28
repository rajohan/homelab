ARG RUST_IMAGE=rust:bookworm
FROM ${RUST_IMAGE} AS build
WORKDIR /source
COPY rust-toolchain.toml ./
RUN rustup toolchain install --no-self-update
COPY Cargo.toml Cargo.lock ./
COPY backend/ backend/
COPY xtask/ xtask/
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/source/target,sharing=locked \
    cargo clean --release -p homelab-logging -p mira-egress && cargo build --release --locked -p mira-egress && install -m 0755 target/release/mira-egress /mira-egress

FROM scratch AS release-binaries
COPY --from=build /mira-egress /mira-egress

FROM debian:trixie-slim
ARG PACKAGES_WEEK
RUN echo "$PACKAGES_WEEK" >/dev/null && apt-get update && apt-get install -y --no-install-recommends squid ca-certificates nftables util-linux && rm -rf /var/lib/apt/lists/*
COPY deploy/browser-proxy/squid.conf /etc/squid/squid.conf
COPY deploy/browser-proxy/egress.nft /etc/mira-egress.nft
COPY deploy/browser-proxy/common.conf deploy/browser-proxy/restricted.conf deploy/browser-proxy/restricted-v4.nft deploy/browser-proxy/*.in /etc/mira-net/
COPY --from=release-binaries /mira-egress /usr/local/bin/mira-egress
RUN ln -s mira-egress /usr/local/bin/mira-egress-health && squid -k parse -f /etc/squid/squid.conf
HEALTHCHECK --interval=2s --timeout=2s --start-period=10s --retries=3 CMD ["/usr/local/bin/mira-egress-health"]
USER 0:0
ENTRYPOINT ["/usr/local/bin/mira-egress"]
