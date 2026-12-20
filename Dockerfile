FROM oven/bun:1.4.5-alpine AS frontend-deps
WORKDIR /temp/dev
COPY frontend/package.json frontend/bun.lock ./
RUN bun install --frozen-lockfile

FROM oven/bun:1.4.5-alpine AS frontend-build
WORKDIR /app/frontend
COPY --from=frontend-deps /temp/dev/node_modules ./node_modules
COPY frontend/ ./
ENV NODE_ENV=production
RUN bun run build

FROM rust:1.100.1-alpine3.25 AS backend-build
RUN apk add --no-cache musl-dev
WORKDIR /app
COPY Cargo.toml Cargo.lock build.rs ./
COPY src/ src/
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked \
    && cp target/release/hackatime-heatmap /usr/local/bin/hackatime-heatmap

FROM alpine:3.25.1 AS runtime
RUN apk add --no-cache ca-certificates font-dejavu \
    && addgroup -S -g 10001 app \
    && adduser -S -u 10001 -G app -H -s /sbin/nologin app

COPY --from=backend-build /usr/local/bin/hackatime-heatmap /usr/local/bin/hackatime-heatmap
COPY --from=frontend-build /app/frontend/build /app/static

ENV STATIC_DIR=/app/static
USER app
EXPOSE 8282

HEALTHCHECK --interval=30s --timeout=5s --start-period=5s --retries=3 \
    CMD wget -q --spider http://127.0.0.1:8282/health || exit 1

ENTRYPOINT ["/usr/local/bin/hackatime-heatmap"]