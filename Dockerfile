
# syntax=docker/dockerfile:1.7

# ── Frontend dependencies ──────────────────────────────
FROM oven/bun:1.4.5-alpine AS frontend-deps

WORKDIR /app

COPY package.json bun.lock ./
COPY frontend/package.json ./frontend/package.json

RUN bun install --frozen-lockfile


# ── Frontend build ────────────────────────────────────
FROM frontend-deps AS frontend-build

WORKDIR /app

COPY frontend/ ./frontend/

WORKDIR /app/frontend

RUN bun run build


# ── Rust backend build ─────────────────────────────────
FROM rust:1.100.1-alpine3.25 AS backend-build

RUN apk add --no-cache musl-dev

WORKDIR /app

COPY Cargo.toml Cargo.lock build.rs ./
COPY src/ ./src/

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked \
    && install -D target/release/hackatime-heatmap /out/hackatime-heatmap


# ── Runtime ───────────────────────────────────────────
FROM alpine:3.25.1 AS runtime

RUN apk add --no-cache ca-certificates font-dejavu \
    && addgroup -S -g 10001 app \
    && adduser -S -D -H -u 10001 -G app app

WORKDIR /app

COPY --from=backend-build --chown=10001:10001 \
    /out/hackatime-heatmap /usr/local/bin/hackatime-heatmap

COPY --from=frontend-build --chown=10001:10001 \
    /app/frontend/build ./static

ENV STATIC_DIR=/app/static \
    PORT=8282

USER 10001:10001

EXPOSE 8282

ENTRYPOINT ["/usr/local/bin/hackatime-heatmap"]
