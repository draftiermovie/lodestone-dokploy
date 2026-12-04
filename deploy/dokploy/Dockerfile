# syntax=docker/dockerfile:1.7
#
# Lodestone Panel: API (Rust) + web app (Next.js) in one image, for Dokploy.
# Build from the repository root:
#   docker build -f deploy/dokploy/Dockerfile -t lodestone:latest .
#
# The panel starts game/database servers as sibling containers, so the host's
# Docker socket must be mounted at /var/run/docker.sock (see compose.yaml).

ARG RUST_VERSION=1.97
ARG NODE_VERSION=22

# ---------------------------------------------------------------- API build
FROM rust:${RUST_VERSION}-bookworm AS api
# The Rust code is a Cargo workspace at the repository root: the API in
# backend/ and the shared crates in crates/.
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY backend/Cargo.toml backend/
COPY crates/lodestone-runtime/Cargo.toml crates/lodestone-runtime/
COPY crates/lodestone-protocol/Cargo.toml crates/lodestone-protocol/
# Cache dependencies separately from the application source: build once with
# stub sources, then drop everything built from the workspace's own crates so
# the real sources are always compiled.
RUN mkdir -p backend/src crates/lodestone-runtime/src crates/lodestone-protocol/src \
 && echo 'fn main() {}' > backend/src/main.rs \
 && touch crates/lodestone-runtime/src/lib.rs crates/lodestone-protocol/src/lib.rs \
 && cargo build --release --locked -p lodestone-backend \
 && rm -rf backend/src crates/lodestone-runtime/src crates/lodestone-protocol/src \
      target/release/deps/lodestone_* target/release/deps/liblodestone_* \
      target/release/.fingerprint/lodestone-* target/release/lodestone-backend*
COPY backend/ backend/
COPY crates/ crates/
RUN cargo build --release --locked -p lodestone-backend \
 && cp target/release/lodestone-backend /lodestone-api

# ---------------------------------------------------------------- web build
FROM node:${NODE_VERSION}-bookworm-slim AS web
ENV PNPM_HOME=/pnpm PATH=/pnpm:$PATH NEXT_TELEMETRY_DISABLED=1
RUN corepack enable
WORKDIR /src
COPY packages/ packages/
COPY frontend/ frontend/
WORKDIR /src/frontend
# The /v0 rewrite target is baked into the build; the API runs in the same
# container on 127.0.0.1:3001.
ENV API_URL=http://127.0.0.1:3001
RUN pnpm install --frozen-lockfile && pnpm build && pnpm prune --prod

# ---------------------------------------------------------------- runtime
FROM node:${NODE_VERSION}-bookworm-slim
# System CA roots for the API's outgoing HTTPS (plugin registries, JAR API).
COPY --from=api /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
# Only the Docker CLI is needed; it talks to the host's daemon via the socket.
COPY --from=docker:29-cli /usr/local/bin/docker /usr/local/bin/docker

WORKDIR /app
COPY --from=api /lodestone-api /app/lodestone-api
COPY --from=api /src/backend/services /app/services-default
COPY --from=web /src/packages /app/packages
COPY --from=web /src/frontend /app/frontend
COPY deploy/dokploy/docker-entrypoint.sh /app/docker-entrypoint.sh
RUN chmod +x /app/docker-entrypoint.sh /app/lodestone-api && mkdir -p /data

ENV NODE_ENV=production \
    SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt \
    NEXT_TELEMETRY_DISABLED=1 \
    HOSTNAME=0.0.0.0 \
    PORT=3000 \
    API_PORT=3001 \
    API_URL=http://127.0.0.1:3001 \
    CONTAINER_RUNTIME=docker \
    DATABASE_URL=sqlite:///data/lodestone.db?mode=rwc \
    LODESTONE_SERVICES_DIR=/data/services

VOLUME ["/data"]
EXPOSE 3000
HEALTHCHECK --interval=30s --timeout=5s --start-period=30s --retries=3 \
  CMD ["node", "-e", "fetch('http://127.0.0.1:3001/v0/health').then(r => process.exit(r.ok ? 0 : 1), () => process.exit(1))"]

# Run with an init process (compose: `init: true`) so signals and zombie
# processes are handled; the entrypoint also forwards SIGTERM itself.
ENTRYPOINT ["/app/docker-entrypoint.sh"]
