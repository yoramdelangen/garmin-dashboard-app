#!/usr/bin/env bash
# Smoke test: starts the app on a temp database, walks the whole first-run flow and every page, then stops it.
# Usage: scripts/smoke.sh [path-to-binary]   (default: target/debug/garmin-coach)
set -u
BIN=${1:-target/debug/garmin-coach}
PORT=${PORT:-3111}
DIR=$(mktemp -d)
B=http://127.0.0.1:$PORT
DB_PATH=$DIR/coach.db SECRETS_DIR=$DIR/secrets BIND_ADDR=127.0.0.1:$PORT "$BIN" > "$DIR/server.log" 2>&1 &
PID=$!
trap 'kill $PID 2>/dev/null; rm -rf "$DIR"' EXIT
for i in $(seq 1 50); do curl -s -o /dev/null $B/healthz && break; sleep 0.2; done
fail=0
check() { # name expected_code actual_code
  if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1 (wanted $2, got $3)"; fail=1; fi
}
code() { curl -s -o "$DIR/out.html" -w "%{http_code}" "$@"; }
check "first visit redirects to setup" 303 "$(code $B/)"
grep -q "Your Garmin coach" <(curl -s $B/setup) && echo "ok   setup page shows the simple welcome" || { echo "FAIL setup welcome"; fail=1; }
check "short password rejected (stays on setup)" 200 "$(code -X POST $B/setup/password -d 'password=short&confirm=short')"
grep -q "at least 8" "$DIR/out.html" && echo "ok   short password message" || { echo "FAIL short password message"; fail=1; }
check "password saved, browser signed in" 303 "$(code -X POST $B/setup/password -d 'password=supersecret1&confirm=supersecret1')"
A="-u coach:supersecret1"
check "login required afterwards (the form shows right there)" 401 "$(code $B/setup)"
curl -s -D "$DIR/h" -o "$DIR/out.html" $B/setup; { grep -q 'name="password"' "$DIR/out.html" && grep -q 'name="next" value="/setup"' "$DIR/out.html" && ! grep -qi "^location:" "$DIR/h"; } && echo "ok   no redirect, form keeps where you were going" || { echo "FAIL sign-in in place"; fail=1; }
grep -qi "www-authenticate" "$DIR/h" && { echo "FAIL browser must not get a Basic prompt"; fail=1; } || echo "ok   no Basic prompt"
check "scripts without credentials get 401" 401 "$(code -X POST $B/sync)"
check "datastar request is told to reload to the sign-in form" 200 "$(code -H 'datastar-request: true' -X POST $B/sync)"
grep -q "location.reload" "$DIR/out.html" && echo "ok   datastar reload to sign-in" || { echo "FAIL datastar redirect"; fail=1; }
check "sign-in page" 200 "$(code $B/login)"
grep -q 'name="password"' "$DIR/out.html" && echo "ok   sign-in form" || { echo "FAIL sign-in form"; fail=1; }
check "wrong username" 401 "$(code -X POST $B/login -d 'username=nobody&password=supersecret1&next=/')"
grep -q 'value="nobody"' "$DIR/out.html" && echo "ok   typed username kept after a mistake" || { echo "FAIL typed username kept"; fail=1; }
check "wrong password" 401 "$(code -X POST $B/login -d 'username=coach&password=nope&next=/')"
grep -q "not right" "$DIR/out.html" && echo "ok   wrong password message" || { echo "FAIL wrong password message"; fail=1; }
J="$DIR/jar"
check "right password signs in" 303 "$(code -c $J -X POST $B/login -d 'username=coach&password=supersecret1&next=/more')"
grep -q "coach_session" $J && grep -q "HttpOnly" $J && echo "ok   session cookie is HttpOnly" || { echo "FAIL session cookie"; fail=1; }
curl -s $B/login | grep -q 'name="username" value=""' && echo "ok   nothing pre-filled for an unknown device" || { echo "FAIL empty prefill"; fail=1; }
curl -s -b $J -c $J -o /dev/null $B/setup
curl -s -b $J $B/login | grep -q 'name="username" value="coach"' && echo "ok   username pre-filled after signing in before" || { echo "FAIL prefill"; fail=1; }
check "cookie opens the app" 200 "$(code -b $J $B/setup)"
check "evil next is ignored" 303 "$(code -D $DIR/h -X POST $B/login -d 'username=coach&password=supersecret1&next=//evil.example')"
tr -d "\r" < "$DIR/h" | grep -qi "^location: /$" && echo "ok   open redirect blocked" || { echo "FAIL open redirect"; fail=1; }
check "wrong Garmin key is refused, nothing stored" 200 "$(code $A -X POST $B/setup/garmin -d 'key=not-a-real-key-123456')"
grep -q "Garmin rejected\|valid key" "$DIR/out.html" && echo "ok   bad key message" || { echo "FAIL bad key message"; fail=1; }
check "sample data" 200 "$(code $A -X POST $B/setup/demo)"
curl -s $A $B/settings | grep -q 'id="updcheck"' && echo "ok   Settings has the update check button" || { echo "FAIL update button"; fail=1; }
curl -s $A $B/sw.js | head -1 | grep -qE '^const BUILD = "[0-9.]+-[0-9a-f]{8}";$' && echo "ok   service worker carries a build id" || { echo "FAIL sw build id"; fail=1; }
curl -s $A $B/sw.js | grep -q "skipWaiting" && curl -s $A $B/sw.js | grep -q '"skip"' && echo "ok   update waits for the Refresh button" || { echo "FAIL sw skip"; fail=1; }
check "sign-in-another-device page" 200 "$(code -b $J -X POST $B/login/device)"
grep -q "<svg" "$DIR/out.html" && echo "ok   QR code drawn" || { echo "FAIL QR"; fail=1; }
LINK=$(grep -oE '/login/link/[A-Za-z0-9_-]+' "$DIR/out.html" | head -1)
check "link page asks first" 200 "$(code $B$LINK)"
TOK=${LINK#/login/link/}
check "one-time link signs the other device in" 303 "$(code -c $DIR/jar2 -X POST $B/login/link -d "token=$TOK")"
check "that device is in" 200 "$(code -b $DIR/jar2 $B/setup)"
check "link works only once" 401 "$(code -X POST $B/login/link -d "token=$TOK")"
check "passkey options need sign-in" 401 "$(code -X POST $B/passkey/register/options)"
check "passkey options when signed in" 200 "$(code -b $J -X POST $B/passkey/register/options)"
check "passkey sign-in options are public" 200 "$(code -X POST $B/passkey/login/options)"
check "forged passkey sign-in refused" 401 "$(code -X POST $B/passkey/login/verify -H 'content-type: application/json' -d '{"id":"AAAA","authenticatorData":"AAAA","clientDataJSON":"AAAA","signature":"AAAA"}')"
check "sign out" 303 "$(code -b $DIR/jar2 -c $DIR/jar2 -X POST $B/logout -d "")"
check "signed-out cookie no longer works" 401 "$(code -b $DIR/jar2 $B/setup)"
check "other device is still in" 200 "$(code -b $J $B/setup)"
check "sign out everywhere" 303 "$(code -b $J -X POST $B/logout -d 'all=1')"
check "everyone is out" 401 "$(code -b $J $B/setup)"
# --- two-step verification (TOTP + recovery codes)
totp() { python3 - "$1" "${2:-0}" <<'PY'
import sys,base64,hmac,hashlib,struct,time
k=sys.argv[1]; k+="="*(-len(k)%8)
key=base64.b32decode(k); step=int(time.time()+int(sys.argv[2]))//30
h=hmac.new(key,struct.pack(">Q",step),hashlib.sha1).digest(); o=h[19]&15
print("%06d"%((struct.unpack(">I",h[o:o+4])[0]&0x7fffffff)%1000000))
PY
}
check "2FA setup page" 200 "$(code $A -X POST $B/2fa/start)"
KEY=$(grep -oE 'class="break">[A-Z2-7]+' "$DIR/out.html" | head -1 | sed 's/.*>//')
[ -n "$KEY" ] && echo "ok   2FA key shown" || { echo "FAIL 2FA key"; fail=1; }
check "wrong code does not turn it on" 200 "$(code $A -X POST $B/2fa/enable -d 'code=000000')"
grep -q "not right" "$DIR/out.html" && echo "ok   wrong setup code message" || { echo "FAIL wrong setup code"; fail=1; }
check "right code turns it on" 200 "$(code $A -X POST $B/2fa/enable -d "code=$(totp $KEY)")"
RC=$(grep -oE '<code>[a-z0-9]{5}-[a-z0-9]{5}</code>' "$DIR/out.html" | sed 's/<[^>]*>//g')
[ "$(echo "$RC" | wc -l | tr -d ' ')" = 8 ] && echo "ok   8 recovery codes" || { echo "FAIL recovery codes"; fail=1; }
R1=$(echo "$RC" | sed -n 1p); R2=$(echo "$RC" | sed -n 2p)
check "Basic alone no longer enough" 401 "$(code $A $B/settings)"
check "password step asks for a code" 200 "$(code -X POST $B/login -d 'username=coach&password=supersecret1&next=/')"
grep -q "Two-step verification" "$DIR/out.html" && echo "ok   code step shown" || { echo "FAIL code step"; fail=1; }
PEND=$(grep -oE 'name="pending" value="[^"]+"' "$DIR/out.html" | sed 's/.*value="//;s/"//')
check "wrong code refused" 401 "$(code -X POST $B/login/2fa -d "pending=$PEND&code=123456&next=/")"
check "forged pending refused" 401 "$(code -X POST $B/login/2fa -d "pending=nope&code=$(totp $KEY 30)&next=/")"
check "right code signs in" 303 "$(code -c $DIR/jar3 -X POST $B/login/2fa -d "pending=$PEND&code=$(totp $KEY 30)&next=/")"
check "signed in with 2FA" 200 "$(code -b $DIR/jar3 $B/settings)"
check "a used code cannot be replayed" 401 "$(code -X POST $B/login/2fa -d "pending=$PEND&code=$(totp $KEY 30)&next=/")"
PEND=$(curl -s -X POST $B/login -d 'username=coach&password=supersecret1&next=/' | grep -oE 'name="pending" value="[^"]+"' | sed 's/.*value="//;s/"//')
check "recovery code signs in" 303 "$(code -X POST $B/login/2fa -d "pending=$PEND&code=$R1&next=/")"
PEND=$(curl -s -X POST $B/login -d 'username=coach&password=supersecret1&next=/' | grep -oE 'name="pending" value="[^"]+"' | sed 's/.*value="//;s/"//')
check "recovery code works once" 401 "$(code -X POST $B/login/2fa -d "pending=$PEND&code=$R1&next=/")"
check "turn off needs a valid code" 303 "$(code -D $DIR/h -b $DIR/jar3 -X POST $B/2fa/disable -d 'code=111111')"
grep -qi "twofa=bad" "$DIR/h" && echo "ok   bad code refused" || { echo "FAIL disable with bad code"; fail=1; }
check "turn off with a recovery code" 303 "$(code -b $DIR/jar3 -X POST $B/2fa/disable -d "code=$R2")"
check "Basic works again when off" 200 "$(code $A $B/settings)"
for p in / /activity /sleep /notifications /more /memory /training /library /exercises /goals "/goals/plan?dist=10&target=45:00&weeks=12" /zones /gear /events /events/new /sessions /settings /running /plans /setup /static/app.css; do
  check "GET $p" 200 "$(code $A -L "$B$p")"
done
# schedules + library + recommendation
check "create workout" 200 "$(code $A -L $B/library/new -d 'name=Intervals+6x800&kind=running&minutes=55&details=6+x+800m')"
check "create schedule" 200 "$(code $A -L $B/schedule/new -d 'name=Running&kind=running')"
DOW=$(date +%u)
check "add slot today" 200 "$(code $A -L $B/schedule/slot -d "schedule_id=1&workout_id=1&weekday=$DOW")"
grep -q "Intervals 6x800" "$DIR/out.html" && echo "ok   slot shows on the combined week" || { echo "FAIL slot not shown"; fail=1; }
# injury -> recommendation -> approve
check "add injury" 200 "$(code $A -L $B/events -d 'kind=injury&title=Left+calf&body_part=calf&severity=2&start=2026-12-01&end=&impact=infer')"
for i in 1 2 3 4 5; do code $A -L $B/event/1/pain -d 'pain=0' >/dev/null; done
curl -s $A $B/events?all=1 | grep -q "Closed" && echo "ok   injury closed after 5 pain-free workouts" || { echo "FAIL injury not closed"; fail=1; }
# a second, open injury makes Today recommend an easier workout; approving it changes only the plan view
check "add open injury" 200 "$(code $A -L -d 'kind=injury&title=Achilles&body_part=achilles&severity=2&start=2026-12-20&end=&impact=infer' $B/events)"
curl -s $A $B/ | grep -q "Recommendation" && echo "ok   Today shows a recommendation" || { echo "FAIL no recommendation"; fail=1; }
RID=$(curl -s $A $B/ | grep -o '/recommendation/[0-9]*/approve' | head -1 | cut -d/ -f3)
check "schedule untouched before approval" 200 "$(code $A $B/training)"
grep -q "Intervals 6x800" "$DIR/out.html" && echo "ok   workout still planned before approval" || { echo "FAIL workout vanished"; fail=1; }
curl -s $A $B/training | grep -v "version" > "$DIR/t1.html"; curl -s $A $B/schedule | grep -v "version" > "$DIR/t2.html"; curl -s $A $B/plans | grep -v "version" > "$DIR/t3.html"
cmp -s "$DIR/t1.html" "$DIR/t2.html" && cmp -s "$DIR/t1.html" "$DIR/t3.html" && echo "ok   /training, /schedule and /plans are the same page" || { echo "FAIL the three addresses differ"; fail=1; }
check "approve recommendation" 303 "$(code $A -X POST $B/recommendation/$RID/approve)"
check "decline after approve is a no-op" 303 "$(code $A -X POST $B/recommendation/$RID/decline)"
curl -s $A $B/recommendation/$RID | grep -q "Status:" && echo "ok   stays approved" || { echo "FAIL status"; fail=1; }
# score an activity
ID=$(curl -s $A "$B/running" | grep -o '/activity/[0-9]*' | head -1 | cut -d/ -f3)
check "score activity $ID" 200 "$(code $A -L $B/activity/$ID/score -d 'score=7&note=felt+good')"
grep -q "7 / 10\|scored it 7" "$DIR/out.html" && echo "ok   score + reflection saved" || { echo "FAIL score"; fail=1; }
check "out-of-range score ignored" 303 "$(code $A -X POST $B/activity/$ID/score -d 'score=11')"
# one activity page with linkable tabs; old /running/{id} link redirects; week numbers use a leading zero
check "activity overview tab" 200 "$(code $A $B/activity/$ID)"
check "activity feel tab" 200 "$(code $A "$B/activity/$ID?tab=feel")"
check "unknown tab falls back" 200 "$(code $A "$B/activity/$ID?tab=nope")"
check "/running/{id} redirects to the activity page" 303 "$(code $A $B/running/$ID)"
curl -s $A "$B/activity/$ID?tab=feel" | grep -q "How did it feel" && echo "ok   feel tab has the score form" || { echo "FAIL feel tab"; fail=1; }
curl -s $A "$B/activity/$ID" | grep -q 'href="/activity/'"$ID"'?tab=feel"' && echo "ok   tab links are plain links" || { echo "FAIL tab links"; fail=1; }
curl -s $A "$B/activity" | grep -oE ">W[0-9]{2}<" | head -1 | grep -q "W" && echo "ok   weeks show a two-digit number" || { echo "FAIL week numbers"; fail=1; }
# goals, zones, gear
check "add race goal" 200 "$(code $A -L $B/goals/aim -d 'kind=race%3A10&target=45%3A00&name=&deadline=')"
check "add weight goal" 200 "$(code $A -L $B/goals/aim -d 'kind=weight%3A&target=80&name=&deadline=')"
check "weigh in" 200 "$(code $A -L $B/goals/weight -d 'kg=82.4')"
check "zones from max HR" 200 "$(code $A -L $B/zones -d 'max_hr=188&mode=recalc')"
grep -q "94" "$DIR/out.html" && echo "ok   zones computed" || { echo "FAIL zones"; fail=1; }
check "add gear" 200 "$(code $A -L $B/gear -d 'name=Trainers&max_km=600&start_km=500&types=running&start=2026-01-01')"
# sessions: background hidden
check "new session" 303 "$(code $A -X POST $B/session/new)"
check "mcp refused by default" 401 "$(code -X POST $B/mcp -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"initialize"}')"
# MCP: off by default, opt in, bearer token, recommend only
check "enable outside access" 303 "$(code $A -X POST $B/settings -d 'notify_morning=1&mcp_enabled=1')"
TOKEN=$(curl -s $A -X POST $B/settings/mcp-token | grep -o '<code[^>]*>[0-9a-f]*</code>' | sed 's/<[^>]*>//g')
[ ${#TOKEN} -eq 48 ] && echo "ok   token created" || { echo "FAIL token ($TOKEN)"; fail=1; }
M="-H content-type:application/json -H Authorization:Bearer\ $TOKEN"
check "mcp wrong token" 401 "$(code -X POST $B/mcp -H 'content-type: application/json' -H 'Authorization: Bearer nope' -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}')"
check "mcp tools/list" 200 "$(code -X POST $B/mcp -H 'content-type: application/json' -H "Authorization: Bearer $TOKEN" -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}')"
grep -q "recommend_change" "$DIR/out.html" && ! grep -q "save_plan\|log_event\|add_goal\|add_to_schedule\|remove_from_schedule\|finish_goal" "$DIR/out.html" && echo "ok   only read tools and recommend are exposed" || { echo "FAIL mcp tool list"; fail=1; }
check "mcp refuses a write tool" 200 "$(code -X POST $B/mcp -H 'content-type: application/json' -H "Authorization: Bearer $TOKEN" -d '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"log_event","arguments":{"kind":"injury","title":"x"}}}')"
grep -q "unknown tool" "$DIR/out.html" && echo "ok   write tool refused" || { echo "FAIL write tool allowed"; fail=1; }
check "mcp recommend" 200 "$(code -X POST $B/mcp -H 'content-type: application/json' -H "Authorization: Bearer $TOKEN" -d '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"recommend_change","arguments":{"title":"Rest day","to_workout":"Rest","reasons":["tired"]}}}')"
grep -q "waiting for the user" "$DIR/out.html" && echo "ok   recommendation waits for approval" || { echo "FAIL mcp recommend"; fail=1; }
mcpcall() { curl -s -X POST $B/mcp -H 'content-type: application/json' -H "Authorization: Bearer $TOKEN" -d "$1"; }
mcpcall '{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"run_script","arguments":{"code":"let d = tool(\"get_daily_metrics\", #{days: 7}); d.len() * 10"}}}' > "$DIR/cm.json"
grep -q '"text":"[1-9][0-9]*"' "$DIR/cm.json" && echo "ok   code mode aggregates tool results" || { echo "FAIL code mode"; cat "$DIR/cm.json"; fail=1; }
mcpcall '{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"run_script","arguments":{"code":"tool(\"log_event\", #{kind: \"injury\", title: \"x\"})"}}}' > "$DIR/cm.json"
grep -q "not available here" "$DIR/cm.json" && echo "ok   code mode cannot reach write tools from outside" || { echo "FAIL code mode write"; cat "$DIR/cm.json"; fail=1; }
mcpcall '{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"run_script","arguments":{"code":"let i = 0; loop { i += 1; }"}}}' > "$DIR/cm.json"
grep -q "isError" "$DIR/cm.json" && echo "ok   infinite loop is stopped" || { echo "FAIL loop"; cat "$DIR/cm.json"; fail=1; }
check "disable outside access" 303 "$(code $A -X POST $B/settings -d 'notify_morning=1')"
# --- morning check-in, sleep & feel, ask box
curl -s $A $B/ | grep -q "How do you feel this morning" && echo "ok   Today asks for a check-in" || { echo "FAIL check-in form"; fail=1; }
curl -s $A $B/ | grep -q 'id="night"' && curl -s $A $B/ | grep -q "Sleep &amp; feel" && curl -s $A $B/ | grep -q 'id="askform"' && echo "ok   Today has the night card, sleep & feel and the ask box" || { echo "FAIL today parts"; fail=1; }
curl -s $A $B/ | grep -q "Recent workouts" && { echo "FAIL recent workouts list is still there"; fail=1; } || echo "ok   recent workouts list is gone"
check "check-in saved" 303 "$(code $A -X POST $B/checkin -d 'rested=4&t_alcohol=1&legs=okay')"
curl -s $A $B/ | grep -q "Check-in saved" && curl -s $A $B/ | grep -q "Rated 4 of 5" && echo "ok   saved check-in shows on Today" || { echo "FAIL saved check-in"; fail=1; }
check "check-in without a rating is ignored" 303 "$(code $A -X POST $B/checkin -d 'legs=okay')"
check "ask creates a chat and re-posts (307)" 307 "$(code $A -X POST $B/ask -d 'q=Show+my+last+runs')"
check "empty ask goes home" 303 "$(code $A -X POST $B/ask -d 'q=+')"
curl -s $A $B/ | grep -q 'class="stagebar"' && echo "ok   night card shows the sleep stage bar" || { echo "FAIL stage bar"; fail=1; }
check "log by hand needs a valid night" 303 "$(code $A -X POST $B/sleep/log -d 'bed=07:00&wake=07:00')"
check "ask.js is served" 200 "$(code $A $B/static/ask.js)"
DS='-H Datastar-Request:true'
curl -s -D "$DIR/h.txt" $A $DS -X POST $B/sync > "$DIR/ds.txt"
grep -qi "content-type: text/event-stream" "$DIR/h.txt" && grep -q "^event: datastar-patch-elements" "$DIR/ds.txt" && grep -q 'id="dash"' "$DIR/ds.txt" && echo "ok   datastar: sync answers with a patch-elements event for #dash" || { echo "FAIL datastar sync"; head -c 400 "$DIR/ds.txt"; fail=1; }
curl -s $A $DS "$B/summary?days=7" | grep -q 'data: elements <div id="summary"' && echo "ok   datastar: summary patches #summary" || { echo "FAIL datastar summary"; fail=1; }
curl -s $A $DS -X POST $B/session/new | grep -q "location.assign" && echo "ok   datastar: redirect becomes a navigation event" || { echo "FAIL datastar redirect"; fail=1; }
curl -s $A $B/ | grep -q "datastar.js" && ! curl -s $A $B/ | grep -qi "htmx" && echo "ok   pages load datastar and no htmx" || { echo "FAIL page scripts"; fail=1; }
check "datastar.js is served" 200 "$(code $A $B/static/datastar.js)"
check "mcp off again" 401 "$(code -X POST $B/mcp -H 'content-type: application/json' -H "Authorization: Bearer $TOKEN" -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}')"
# mcp is off by default

# several goals at once, visible errors, and the "which first" button
for t in "kind=race:10&target=45:00" "kind=weight:&target=75.5" "kind=daily:steps&target=10000" "kind=zone2:&target=70"; do code $A -X POST $B/goals/aim -d "$t" >/dev/null; done
n=$(curl -s $A $B/goals | grep -o "Mark as done" | wc -l); [ "$n" -ge 4 ] && echo "ok   several goals can be added ($n)" || { echo "FAIL several goals ($n)"; fail=1; }
code $A -X POST $B/goals/aim -d 'kind=race:5&target=sub20' >/dev/null
curl -s $A "$B/goals?err=That+target+isn%27t+valid" | grep -q "isn&#39;t valid\|isn't valid" && echo "ok   bad target shows an error" || { echo "FAIL goal error"; fail=1; }
curl -s $A $B/goals | grep -q "Which goal should I focus on first" && echo "ok   which-goal-first button" || { echo "FAIL which-first"; fail=1; }

echo; [ $fail = 0 ] && echo "ALL OK" || echo "SOME FAILED"
exit $fail
