# Roost File Manager image, for Home Assistant (as an App) and for plain Docker.
# Built on the build machine for every target (no slow emulation).

FROM --platform=$BUILDPLATFORM node:22-bookworm-slim AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY web/ ./
COPY server/Cargo.toml /src/server/Cargo.toml
RUN node build.mjs

# GNU LibreDWG's dwg2dxf, so DWG drawings open in full. It is a separate GPL-3.0 program that the App
# runs on its own (see README › Licence); its licence and source address go into the image with it.
FROM --platform=$BUILDPLATFORM debian:bookworm-slim AS dwg
ARG TARGETARCH
ARG LIBREDWG_TAG=0.13.4
ARG LIBREDWG_COMMIT=e3774bd4020fcfebb68150361db74b8b34d170fe
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates git cmake make gcc libc6-dev gcc-aarch64-linux-gnu libc6-dev-arm64-cross \
 && rm -rf /var/lib/apt/lists/*
RUN set -eux; \
    git clone --depth 1 --branch "$LIBREDWG_TAG" https://github.com/LibreDWG/libredwg /src/libredwg; \
    test "$(git -C /src/libredwg rev-parse HEAD)" = "$LIBREDWG_COMMIT"; \
    case "$TARGETARCH" in \
      arm64) X="-DCMAKE_SYSTEM_NAME=Linux -DCMAKE_SYSTEM_PROCESSOR=aarch64 -DCMAKE_C_COMPILER=aarch64-linux-gnu-gcc"; S=aarch64-linux-gnu-strip ;; \
      *) X=""; S=strip ;; \
    esac; \
    cmake -S /src/libredwg -B /build -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DLIBREDWG_DISABLE_JSON=ON \
          -DDISABLE_WERROR=ON -DENABLE_LTO=OFF $X; \
    make -C /build -j"$(nproc)" dwg2dxf; \
    $S /build/dwg2dxf; \
    mkdir -p /out/doc; cp /build/dwg2dxf /out/dwg2dxf; cp /src/libredwg/COPYING /out/doc/COPYING; \
    printf 'GNU LibreDWG %s (commit %s)\nSource: https://github.com/LibreDWG/libredwg/tree/%s\nLicence: GNU GPL version 3 or later (COPYING)\n' \
      "$LIBREDWG_TAG" "$LIBREDWG_COMMIT" "$LIBREDWG_COMMIT" > /out/doc/SOURCE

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

# FFmpeg (a separate program) plays videos the browser can't: MKV, AVI, WMV, HEVC and older codecs.
FROM debian:bookworm-slim
ARG BUILD_VERSION=dev
ARG BUILD_ARCH=amd64
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates tini ffmpeg \
 && rm -rf /var/lib/apt/lists/*
COPY --from=server /roost-file-manager /usr/local/bin/roost-file-manager
COPY --from=dwg /out/dwg2dxf /usr/local/bin/dwg2dxf
COPY --from=dwg /out/doc/ /usr/share/doc/libredwg/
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
  org.opencontainers.image.licenses="MIT AND GPL-3.0-or-later"
