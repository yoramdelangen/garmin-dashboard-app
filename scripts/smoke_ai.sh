#!/usr/bin/env bash
# AI paths against a fake Anthropic API: key test + model list, chat sessions, tool use (recommend only), summaries, hidden background session.
set -u
BIN=${1:-target/debug/garmin-coach}
DIR=$(mktemp -d); PORT=${PORT:-3112}; B=http://127.0.0.1:$PORT
python3 "$(dirname "$0")/fake_ai.py" 3999 "$DIR/ai.log" & FAKE=$!
ANTHROPIC_BASE_URL=http://127.0.0.1:3999 DB_PATH=$DIR/coach.db SECRETS_DIR=$DIR/secrets BIND_ADDR=127.0.0.1:$PORT "$BIN" > "$DIR/server.log" 2>&1 & PID=$!
trap 'kill $PID $FAKE 2>/dev/null; rm -rf "$DIR"' EXIT
for i in $(seq 1 50); do curl -s -o /dev/null $B/healthz && break; sleep 0.2; done
fail=0; A="-u coach:supersecret1"
check() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1 (wanted $2, got $3)"; fail=1; fi; }
has() { if grep -q "$2" "$DIR/out.html"; then echo "ok   $1"; else echo "FAIL $1"; fail=1; fi; }
code() { curl -s -o "$DIR/out.html" -w "%{http_code}" "$@"; }
code -X POST $B/setup/password -d 'password=supersecret1&confirm=supersecret1' >/dev/null
check "AI key accepted and tested" 200 "$(code $A -X POST $B/setup/ai -d 'provider=anthropic&key=sk-ant-fake-key-123456789')"
has "connected message" "AI coach connected"
check "demo data" 200 "$(code $A -X POST $B/setup/demo)"
# Today: night summary written by the model
curl -s $A $B/sleep > "$DIR/out.html"; has "sleep summary comes from the model" "Short note written by the model"
# a schedule so there is something to change
code $A -L -d 'name=Intervals&kind=running&minutes=55&details=' $B/library/new >/dev/null
code $A -L -d 'name=Running&kind=running' $B/schedule/new >/dev/null
code $A -L -d "schedule_id=1&workout_id=1&weekday=$(date +%u)" $B/schedule/slot >/dev/null
# chat in a session; model uses the recommend tool
code $A -X POST $B/session/new >/dev/null
code $A -L -d 'q=Please+change+today+to+an+easy+run' $B/session/1/ask >/dev/null
has "assistant reply shown in the session" "waits for your approval"
curl -s $A $B/ | grep -q "Swap today for an easy run" && echo "ok   recommendation waits on Today" || { echo "FAIL no recommendation"; fail=1; }
curl -s $A $B/schedule | grep -q "Intervals" && echo "ok   schedule not changed by the model" || { echo "FAIL schedule changed"; fail=1; }
# live chat: send returns at once, the answer is written in the background and streamed over SSE
code $A -X POST $B/session/new >/dev/null
check "live send returns immediately" 200 "$(code $A -H 'Datastar-Request: true' -X POST $B/session/2/send -d 'q=How+did+I+sleep')"
ok=0; for i in $(seq 1 40); do curl -s $A $B/session/2 | grep -q 'class="bubble assistant md"' && { ok=1; break; }; sleep 0.2; done
[ $ok = 1 ] && echo "ok   live answer is saved by the background task" || { echo "FAIL live answer never arrived"; fail=1; }
curl -s $A $B/session/2 | grep -q 'class="bubble user"' && echo "ok   your message is kept" || { echo "FAIL user message missing"; fail=1; }
curl -s -N --max-time 2 $A -H 'Datastar-Request: true' $B/session/2/events | grep -q "event: datastar-patch-elements" && echo "ok   event stream sends the chat" || { echo "FAIL event stream"; fail=1; }
curl -s $A $B/session/2 | grep -q 'data-init="@get(' && echo "ok   page subscribes to the stream" || { echo "FAIL no subscription"; fail=1; }
curl -s $A $B/session/2 | grep -q '<textarea class="chatinput"' && echo "ok   message box is a textarea" || { echo "FAIL textarea"; fail=1; }
# sessions: the automatic summaries session is stored but hidden
curl -s $A $B/sessions > "$DIR/out.html"; grep -q "Summaries" "$DIR/out.html" && { echo "FAIL background session listed"; fail=1; } || echo "ok   background session hidden"
curl -s $A "$B/sessions?bg=1" > "$DIR/out.html"; has "background session shown on request" "Summaries"
# prompts reach the model with tools
grep -q '"tools": [1-9]' "$DIR/ai.log" && echo "ok   coach calls carried tools" || { echo "FAIL no tools sent"; fail=1; }
# separate summary model
check "summary model saved" 303 "$(code $A -X POST $B/settings -d 'notify_morning=1&summary_model=claude-small-fake')"
check "summary model rejects unknown" 303 "$(code $A -X POST $B/settings -d 'notify_morning=1&summary_model=nope')"
curl -s $A $B/settings | grep -q 'value="claude-small-fake" selected' && echo "ok   summary model persisted" || { echo "FAIL summary model"; fail=1; }
echo; [ $fail = 0 ] && echo "ALL OK" || echo "SOME FAILED"; exit $fail
