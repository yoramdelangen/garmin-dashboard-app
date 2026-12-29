# Multi-stage build. Locally / on the Pi: `docker compose up -d --build` (first build takes a while; later ones are cached).
# Releases are built by .github/workflows/docker.yml and published to ghcr.io (linux/amd64 + linux/arm64).

# ---- 1) compile the app -------------------------------------------------------------------------------------------
FROM rust:1-bookworm AS build
WORKDIR /app
# Dependencies first (cached until Cargo.toml / Cargo.lock change)
COPY Cargo.toml Cargo.lock* ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && cargo build --release --locked && rm -rf src
COPY build.rs ./build.rs
COPY src ./src
COPY migrations ./migrations
# CHANGELOG.md is embedded at compile time (include_str!) for the What's new page
COPY CHANGELOG.md ./CHANGELOG.md
# static/sw.js is embedded at compile time (include_str!), so the build stage needs it too
COPY static ./static
# make sure cargo sees the real sources as newer than the dummy build
RUN touch src/main.rs && cargo build --release --locked

# ---- 2) runtime ---------------------------------------------------------------------------------------------------
FROM debian:bookworm-slim
# curl/tar: fetch the AI command-line tools below and run the health check. `script` (bsdutils, already in the base
# image) gives those tools a terminal during the in-app sign-in.
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl tar && rm -rf /var/lib/apt/lists/*

# Latest Codex and Claude Code command-line tools, downloaded at build time (arm64 on the Pi, amd64 elsewhere).
# Docker caches this layer: CI passes a new CLI_REFRESH on every release; locally use
#   docker compose build --build-arg CLI_REFRESH=$(date +%s)
ARG CLI_REFRESH=0
RUN set -eux; echo "cli refresh: $CLI_REFRESH"; \
    case "$(uname -m)" in aarch64|arm64) CX=aarch64 ;; x86_64) CX=x86_64 ;; *) echo "unsupported arch" >&2; exit 1 ;; esac; \
    curl -fsSL "https://github.com/openai/codex/releases/latest/download/codex-${CX}-unknown-linux-musl.tar.gz" | tar xz -C /tmp; \
    install -m 0755 "/tmp/codex-${CX}-unknown-linux-musl" /usr/local/bin/codex; rm -f "/tmp/codex-${CX}-unknown-linux-musl"; \
    curl -fsSL https://claude.ai/install.sh | bash; \
    install -m 0755 "$(readlink -f /root/.local/bin/claude)" /usr/local/bin/claude; \
    rm -rf /root/.local /root/.claude /root/.claude.json; \
    codex --version; claude --version

WORKDIR /app
COPY --from=build /app/target/release/garmin-coach /app/garmin-coach
COPY static ./static

ARG VERSION=dev
ARG REVISION=unknown
LABEL org.opencontainers.image.title="Garmin Coach" \
      org.opencontainers.image.description="Personal Garmin-based coach and trainer (Rust, SQLite)" \
      org.opencontainers.image.version="$VERSION" \
      org.opencontainers.image.revision="$REVISION"

# Sign-ins of the AI tools live in the data volume (see docker-compose.yml), never in the image.
ENV HOME=/data/app/home DISABLE_AUTOUPDATER=1
EXPOSE 3000
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 CMD curl -fsS http://127.0.0.1:3000/healthz || exit 1
CMD ["/app/garmin-coach"]
