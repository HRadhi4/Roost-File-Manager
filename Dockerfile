# Roost File Manager image, for Home Assistant (as an App) and for plain Docker.
# Built on the build machine for every target (no slow emulation).

FROM --platform=$BUILDPLATFORM node:22-bookworm-slim AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY web/ ./
COPY server/Cargo.toml /src/server/Cargo.toml
RUN node build.mjs

FROM --platform=$BUILDPLATFORM rust:1-bookworm AS server
ARG TARGETARCH
RUN apt-get update \
 && apt-get install -y --no-install-recommends gcc-aarch64-linux-gnu g++-aarch64-linux-gnu libc6-dev-arm64-cross \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /src/server
COPY server/ ./
COPY --from=web /src/web/dist /src/web/dist
RUN set -eux; \
    case "$TARGETARCH" in \
      arm64) T=aarch64-unknown-linux-gnu; \
             export CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc CXX_aarch64_unknown_linux_gnu=aarch64-linux-gnu-g++ \
                    AR_aarch64_unknown_linux_gnu=aarch64-linux-gnu-ar CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc ;; \
      *) T=x86_64-unknown-linux-gnu ;; \
    esac; \
    rustup target add "$T"; \
    cargo build --release --locked --target "$T"; \
    cp "target/$T/release/roost-file-manager" /roost-file-manager

FROM debian:bookworm-slim
ARG BUILD_VERSION=dev
ARG BUILD_ARCH=amd64
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates tini \
 && rm -rf /var/lib/apt/lists/*
COPY --from=server /roost-file-manager /usr/local/bin/roost-file-manager
ENV RFM_DATA=/data RFM_PORT=8099 RFM_SHARE_PORT=8100
EXPOSE 8099 8100
ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/roost-file-manager"]
LABEL \
  io.hass.name="Roost File Manager" \
  io.hass.description="A friendly, safe file manager for Home Assistant" \
  io.hass.type="addon" \
  io.hass.version="${BUILD_VERSION}" \
  io.hass.arch="${BUILD_ARCH}" \
  org.opencontainers.image.title="Roost File Manager" \
  org.opencontainers.image.source="https://github.com/HRadhi4/Roost-File-Manager" \
  org.opencontainers.image.licenses="MIT"
