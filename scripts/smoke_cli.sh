#!/usr/bin/env bash
# Claude Code CLI provider against a fake `claude` that talks to the app's MCP server with the internal token.
set -u
BIN=${1:-target/debug/garmin-coach}; HERE=$(cd "$(dirname "$0")" && pwd)
DIR=$(mktemp -d); PORT=${PORT:-3115}; B=http://127.0.0.1:$PORT
DB_PATH=$DIR/coach.db SECRETS_DIR=$DIR/secrets BIND_ADDR=127.0.0.1:$PORT "$BIN" > "$DIR/server.log" 2>&1 & PID=$!
trap 'kill $PID 2>/dev/null; rm -rf "$DIR"' EXIT
for i in $(seq 1 50); do curl -s -o /dev/null $B/healthz && break; sleep 0.2; done
fail=0; A="-u coach:supersecret1"; chmod +x "$HERE/fake_claude.py"
check() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1 (wanted $2, got $3)"; fail=1; fi; }
code() { curl -s -o "$DIR/out.html" -w "%{http_code}" "$@"; }
code -X POST $B/setup/password -d 'password=supersecret1&confirm=supersecret1' >/dev/null
code $A -X POST $B/setup/ai/cli -d 'path=/nonexistent/claude' >/dev/null
grep -q "didn't work\|cannot run" "$DIR/out.html" && echo "ok   missing binary is refused" || { echo "FAIL missing binary"; fail=1; }
code $A -X POST $B/setup/ai/cli --data-urlencode "path=$HERE/fake_claude.py" >/dev/null
grep -q "Claude Code connected" "$DIR/out.html" && echo "ok   CLI connected" || { echo "FAIL connect"; cat "$DIR/out.html" | head -c 600; fail=1; }
code $A -X POST $B/setup/demo >/dev/null
code $A -X POST $B/session/new >/dev/null
code $A -L -d 'q=Please+swap+today+for+an+easy+run' $B/session/1/ask >/dev/null
grep -q "get_daily_metrics" "$DIR/out.html" && grep -q "recommend_change" "$DIR/out.html" && echo "ok   CLI saw the coach tools over MCP" || { echo "FAIL tools"; fail=1; }
curl -s $A $B/ | grep -q "Swap for an easy run (via CLI)" && echo "ok   CLI made a pending recommendation" || { echo "FAIL recommendation"; fail=1; }
check "internal token is not accepted from outside" 401 "$(code -X POST $B/mcp -H 'content-type: application/json' -H 'Authorization: Bearer guess' -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}')"
# Codex provider (fake `codex`): connects, lists models, answers, and the sign-in endpoints exist
chmod +x "$HERE/fake_codex.py"
code $A -X POST $B/setup/ai/cli --data-urlencode "kind=codex_cli" --data-urlencode "path=$HERE/fake_codex.py" >/dev/null
grep -q "Codex connected" "$DIR/out.html" && echo "ok   Codex connected" || { echo "FAIL codex connect"; head -c 600 "$DIR/out.html"; fail=1; }
grep -q "fake-model-1" "$DIR/out.html" && ! grep -q 'value="hidden"' "$DIR/out.html" && echo "ok   Codex model list (visible models only)" || { echo "FAIL codex models"; fail=1; }
code $A -X POST $B/session/new >/dev/null
code $A -L -d 'q=hello+codex' $B/session/2/ask >/dev/null
grep -q "Fake Codex says" "$DIR/out.html" && echo "ok   Codex answers in the coach chat" || { echo "FAIL codex chat"; fail=1; }
check "sign-in status endpoint rejects unknown tool" 200 "$(code $A "$B/setup/cli/status?kind=bogus")"
grep -q "Unknown tool" "$DIR/out.html" && echo "ok   unknown tool refused" || { echo "FAIL unknown tool"; fail=1; }
check "sign-in endpoints need the password" 401 "$(code -X POST $B/setup/cli/login -d 'kind=codex_cli')"
code $A -X POST $B/setup/cli/code -d 'kind=claude_cli&code=abc' >/dev/null
grep -q "no sign-in in progress" "$DIR/out.html" && echo "ok   code without a sign-in is refused" || { echo "FAIL code refusal"; fail=1; }
# Auto-detect: a fresh app with `claude` on PATH offers it in setup and uses it without any key
kill $PID 2>/dev/null; D2=$(mktemp -d); mkdir -p "$D2/bin"; cp "$HERE/fake_claude.py" "$D2/bin/claude"; chmod +x "$D2/bin/claude"
PATH="$D2/bin:$PATH" DB_PATH=$D2/c.db SECRETS_DIR=$D2/s BIND_ADDR=127.0.0.1:$((PORT+1)) "$BIN" > "$D2/log" 2>&1 & PID=$!
for i in $(seq 1 50); do curl -s -o /dev/null http://127.0.0.1:$((PORT+1))/healthz && break; sleep 0.2; done
B2=http://127.0.0.1:$((PORT+1))
curl -s -o /dev/null -X POST $B2/setup/password -d 'password=supersecret1&confirm=supersecret1'
curl -s -u coach:supersecret1 $B2/setup | grep -q "Connected: Claude Code on this computer" && echo "ok   claude on PATH is used automatically" || { echo "FAIL autodetect"; fail=1; }
curl -s -u coach:supersecret1 $B2/setup | grep -q 'name="key"[^>]*' && ! curl -s -u coach:supersecret1 $B2/setup | grep -q 'type="password" name="key"' && echo "ok   key fields are not password inputs (no browser autofill)" || { echo "FAIL key field"; fail=1; }
kill $PID 2>/dev/null
echo; [ $fail = 0 ] && echo "ALL OK" || echo "SOME FAILED"; exit $fail
