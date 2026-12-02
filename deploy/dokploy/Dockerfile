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
WORKDIR /src/backend
COPY backend/Cargo.toml backend/Cargo.lock ./
# Cache dependencies separately from the application source.
RUN mkdir src && echo 'fn main() {}' > src/main.rs \
 && cargo build --release --locked \
 && rm -rf src target/release/deps/lodestone_backend* target/release/lodestone-backend*
COPY backend/ ./
RUN cargo build --release --locked \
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
