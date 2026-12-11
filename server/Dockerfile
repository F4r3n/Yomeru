# syntax=docker/dockerfile:1.7
#
# Multi-stage build for the yomeru-server binary. The downloaded dict
# bins live on a separate named volume populated by the `yomeru-dicts`
# builder service (see xtask/Dockerfile + docker-compose.yml) so
# refreshing them doesn't require rebuilding this image. grammar.bin and
# the kanji overlays come from this repo, so they ship in the image and
# always match the binary.
#
# Build context: the workspace root (this file lives in `server/`).
#   podman build -f server/Dockerfile -t yomeru-server .

# ---------- Build stage ----------
FROM rust:1-slim-trixie AS builder

RUN apt-get update \
 && apt-get install -y --no-install-recommends pkg-config build-essential \
 && rm -rf /var/lib/apt/lists/*

WORKDIR /build

# Copy the full workspace. The workspace Cargo.toml lists every member,
# so every member manifest must be present even though `cargo build -p
# server` only compiles `server` and its transitive deps. `.dockerignore`
# keeps the context small.
COPY Cargo.toml Cargo.lock ./
COPY server ./server
COPY crates ./crates
COPY xtask ./xtask
COPY app ./app
# grammar-core generates its PointId enum from the grammar dictionary.
COPY data/grammar.toml ./data/grammar.toml
# yomeru-core embeds the kanji coverage groups.
COPY data/kanji-groups.tsv ./data/kanji-groups.tsv
COPY data/kanji-mnemonics.tsv data/part-names.tsv ./data/

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/build/target \
    cargo build --profile server -p server --bin yomeru-server \
 && cargo build --release -p xtask \
 && cp /build/target/server/yomeru-server /usr/local/bin/yomeru-server \
 && mkdir -p /bundled \
 && /build/target/release/xtask build-grammar --output /bundled/grammar.bin \
 && cp data/kanji-mnemonics.tsv data/part-names.tsv /bundled/

# ---------- Runtime stage ----------
FROM debian:trixie-slim AS runtime

RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates sqlite3 \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --create-home --uid 10001 yomeru \
 && mkdir -p /data /usr/share/yomeru-server/dicts \
 && chown yomeru:yomeru /data /usr/share/yomeru-server/dicts

COPY --from=builder /usr/local/bin/yomeru-server /usr/local/bin/yomeru-server
COPY --from=builder /bundled /usr/share/yomeru-server/bundled

USER yomeru
WORKDIR /home/yomeru

# Defaults; override via env file or `-e`. /usr/share/yomeru-server/dicts
# is the mount point for the `yomeru-dicts` volume populated by the
# builder service.
ENV YOMERU_PORT=8080 \
    YOMERU_DB_PATH=/data/yomeru.db \
    YOMERU_DATA_DIR=/usr/share/yomeru-server/dicts \
    YOMERU_BUNDLED_DIR=/usr/share/yomeru-server/bundled

EXPOSE 8080
VOLUME ["/data"]

ENTRYPOINT ["/usr/local/bin/yomeru-server"]
