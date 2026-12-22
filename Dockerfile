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

# A small FFmpeg, built only for what the players need (videos the browser can't play, subtitles, covers):
# about a tenth of the size of a full FFmpeg. x264 (GPL) turns pictures into H.264; FFmpeg is LGPL/GPL. Both are
# separate programs the App runs on its own; their licences and exact source addresses go into the image with them.
FROM --platform=$BUILDPLATFORM debian:bookworm-slim AS media
ARG TARGETARCH
ARG FFMPEG_TAG=n7.1.1
ARG FFMPEG_COMMIT=db69d06eeeab4f46da15030a80d539efb4503ca8
ARG X264_COMMIT=31e19f92f00c7003fa115047ce50978bc98c3a0d
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates git make gcc libc6-dev nasm pkg-config gcc-aarch64-linux-gnu libc6-dev-arm64-cross \
 && rm -rf /var/lib/apt/lists/*
RUN set -eux; \
    git clone --depth 1 --branch "$FFMPEG_TAG" https://github.com/FFmpeg/FFmpeg /src/ffmpeg; \
    test "$(git -C /src/ffmpeg rev-parse HEAD)" = "$FFMPEG_COMMIT"; \
    git clone https://github.com/mirror/x264 /src/x264; git -C /src/x264 checkout -q "$X264_COMMIT"; \
    case "$TARGETARCH" in \
      arm64) XH="--host=aarch64-linux-gnu --cross-prefix=aarch64-linux-gnu-"; \
             FX="--enable-cross-compile --cross-prefix=aarch64-linux-gnu- --arch=aarch64 --target-os=linux"; S=aarch64-linux-gnu-strip ;; \
      *) XH=""; FX=""; S=strip ;; \
    esac; \
    cd /src/x264; ./configure --prefix=/opt/x264 --enable-static --disable-cli --enable-pic --disable-opencl --bit-depth=8 $XH; \
    make -j"$(nproc)"; make install; \
    cd /src/ffmpeg; PKG_CONFIG_PATH=/opt/x264/lib/pkgconfig ./configure $FX \
      --prefix=/opt/ffmpeg --pkg-config=pkg-config --pkg-config-flags=--static --extra-ldflags=-static --extra-cflags=-I/opt/x264/include --extra-ldflags=-L/opt/x264/lib \
      --enable-small --enable-gpl --enable-libx264 --enable-static --disable-shared --disable-autodetect --disable-doc --disable-debug --disable-network \
      --disable-everything --disable-ffplay --enable-ffmpeg --enable-ffprobe --enable-swscale --enable-swresample --enable-avfilter \
      --enable-protocol=file,pipe \
      --enable-demuxer=matroska,mov,avi,asf,mpegps,mpegts,mpegvideo,flv,ogg,h264,hevc,m4v,rm,dv,nut,wav,mp3,aac,flac,srt,ass,webvtt \
      --enable-decoder=h264,hevc,mpeg4,msmpeg4v1,msmpeg4v2,msmpeg4v3,mpeg1video,mpeg2video,mjpeg,png,vp8,vp9,wmv1,wmv2,wmv3,vc1,flv,h263,theora,rv30,rv40,dvvideo \
      --enable-decoder=aac,ac3,eac3,dca,truehd,mp3,mp2,vorbis,opus,flac,alac,wmav1,wmav2,cook,pcm_s16le,pcm_s24le,pcm_s32le,pcm_u8,pcm_f32le,pcm_s16be \
      --enable-decoder=subrip,srt,ass,ssa,webvtt,mov_text,text \
      --enable-encoder=libx264,aac,mjpeg,webvtt \
      --enable-muxer=mp4,webvtt,image2 \
      --enable-parser=h264,hevc,aac,ac3,mpegaudio,mpeg4video,mpegvideo,vp8,vp9,vc1,flac,opus,vorbis,dca,mjpeg \
      --enable-bsf=aac_adtstoasc,h264_mp4toannexb,hevc_mp4toannexb,extract_extradata,vp9_superframe,null \
      --enable-filter=scale,format,aformat,aresample,anull,null,setpts,asetpts,trim,atrim; \
    make -j"$(nproc)"; \
    mkdir -p /out/doc; cp ffmpeg ffprobe /out/; $S /out/ffmpeg /out/ffprobe; \
    cp COPYING.GPLv2 /out/doc/COPYING.GPLv2; cp COPYING.LGPLv2.1 /out/doc/COPYING.LGPLv2.1; cp /src/x264/COPYING /out/doc/COPYING.x264; \
    printf 'FFmpeg %s (commit %s), built small for Roost File Manager\nSource: https://github.com/FFmpeg/FFmpeg/tree/%s\nx264 (commit %s)\nSource: https://github.com/mirror/x264/tree/%s\nLicence: GNU GPL version 2 or later (COPYING.GPLv2)\n' \
      "$FFMPEG_TAG" "$FFMPEG_COMMIT" "$FFMPEG_COMMIT" "$X264_COMMIT" "$X264_COMMIT" > /out/doc/SOURCE; \
    ls -la /out

FROM --platform=$BUILDPLATFORM rust:1-bookworm AS server
ARG TARGETARCH
RUN apt-get update \
 && apt-get install -y --no-install-recommends gcc-aarch64-linux-gnu g++-aarch64-linux-gnu libc6-dev-arm64-cross \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /src/server
COPY server/ ./
COPY smb-helper/ /src/smb-helper/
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
    cp "target/$T/release/roost-file-manager" /roost-file-manager; \
    cd /src/smb-helper; \
    cargo build --release --locked --target "$T"; \
    cp "target/$T/release/rfm-smb" /rfm-smb

FROM debian:bookworm-slim
ARG BUILD_VERSION=dev
ARG BUILD_ARCH=amd64
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates tini \
 && rm -rf /var/lib/apt/lists/*
COPY --from=server /roost-file-manager /usr/local/bin/roost-file-manager
# Windows shares and NAS drives (SMB): a small helper program of its own.
COPY --from=server /rfm-smb /usr/local/bin/rfm-smb
COPY --from=dwg /out/dwg2dxf /usr/local/bin/dwg2dxf
COPY --from=dwg /out/doc/ /usr/share/doc/libredwg/
COPY --from=media /out/ffmpeg /out/ffprobe /usr/local/bin/
COPY --from=media /out/doc/ /usr/share/doc/ffmpeg/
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
