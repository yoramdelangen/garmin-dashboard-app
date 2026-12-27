#!/usr/bin/env bash
# Dev mode: run the app straight from the source tree (no Docker). Reachable from your phone on the same Wi-Fi.
#   bash scripts/dev.sh            run once
#   bash scripts/dev.sh watch      rebuild + restart when Rust files change (needs: cargo install cargo-watch)
# static/ (CSS, JS) is read from disk on every request, so CSS edits show up on refresh without a rebuild.
# Data lives in ./data/dev/ (separate from the Docker data); delete that folder to start over.
set -eu
cd "$(dirname "$0")/.."
command -v cargo >/dev/null || { echo "Install Rust first: https://rustup.rs"; exit 1; }
export DB_PATH=${DB_PATH:-data/dev/coach.db} SECRETS_DIR=${SECRETS_DIR:-data/dev/secrets} BIND_ADDR=${BIND_ADDR:-0.0.0.0:3000} RUST_LOG=${RUST_LOG:-info}
mkdir -p data/dev
IP=$( (ipconfig getifaddr en0 || hostname -I | awk '{print $1}') 2>/dev/null || true)
echo "Open on this computer: http://localhost:3000"
[ -n "$IP" ] && echo "Open on your phone (same Wi-Fi): http://$IP:3000"
if [ "${1:-}" = watch ]; then
  command -v cargo-watch >/dev/null || { echo "Run: cargo install cargo-watch"; exit 1; }
  exec cargo watch -w src -w migrations -w Cargo.toml -x run
fi
exec cargo run
