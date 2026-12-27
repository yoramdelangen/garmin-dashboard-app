#!/usr/bin/env bash
# Render-check helper: start the app with sample data and save the main pages as static HTML under data/dump/
# (so they can be screenshotted in a browser). Usage: bash scripts/dump_pages.sh path/to/garmin-coach
set -u
BIN=${1:-target/debug/garmin-coach}; PORT=${PORT:-3190}; OUT=${OUT:-data/dump}
D=$(mktemp -d); rm -rf "$OUT" 2>/dev/null; mkdir -p "$OUT"
DB_PATH=$D/c.db SECRETS_DIR=$D/s BIND_ADDR=127.0.0.1:$PORT "$BIN" >/dev/null 2>&1 & PID=$!
trap 'kill $PID 2>/dev/null' EXIT
for i in $(seq 1 50); do curl -s -o /dev/null localhost:$PORT/healthz && break; sleep 0.2; done
curl -s -o /dev/null -X POST localhost:$PORT/setup/password -d 'password=supersecret1&confirm=supersecret1'
curl -s -o /dev/null -u coach:supersecret1 -X POST localhost:$PORT/setup/demo
A="-u coach:supersecret1"
for p in "" activity plans more sleep goals settings library schedule gear zones running setup events notifications exercises; do
  mkdir -p "$OUT/$p"; curl -s $A "localhost:$PORT/$p" > "$OUT/$p/index.html"
done
mkdir -p "$OUT/coach"; curl -s -L $A "localhost:$PORT/coach" > "$OUT/coach/index.html"
mkdir -p "$OUT/static"; cp -r static/. "$OUT/static/"
echo "saved $(find $OUT -name index.html | wc -l) pages in $OUT"
