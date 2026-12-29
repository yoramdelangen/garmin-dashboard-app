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
curl -s $A $B/training | grep -q "Intervals" && echo "ok   schedule not changed by the model" || { echo "FAIL schedule changed"; fail=1; }
# the coach can add a goal and schedule workouts when asked (write tools are only for the app's own coach)
code $A -L -d 'q=Please+add+a+goal+for+a+10k' $B/session/1/ask >/dev/null
curl -s $A $B/goals | grep -q "10 km in 45:00" && echo "ok   coach added a goal" || { echo "FAIL coach add_goal"; fail=1; }
curl -s $A $B/goals | grep -q "days left" && echo "ok   goal has its deadline" || { echo "FAIL goal deadline"; fail=1; }
code $A -L -d 'q=Please+add+a+goal+for+a+10k+again' $B/session/1/ask >/dev/null
[ "$(curl -s $A $B/goals | grep -o '10 km in 45:00' | wc -l | tr -d ' ')" = 1 ] && echo "ok   the same goal is not added twice" || { echo "FAIL duplicate goal"; fail=1; }
code $A -L -d 'q=Please+schedule+my+week' $B/session/1/ask >/dev/null
for w in "Spring tempo 8 km" "Spring strength A" "Spring long run" "Spring block"; do
  curl -s $A $B/training | grep -q "$w" && echo "ok   scheduled: $w" || { echo "FAIL schedule missing: $w"; fail=1; }
done
curl -s $A $B/library | grep -q "Spring strength A" && echo "ok   new workouts are in the library" || { echo "FAIL library"; fail=1; }
# live chat: send returns at once, the answer is written in the background and streamed over SSE
code $A -X POST $B/session/new >/dev/null
check "live send returns immediately" 200 "$(code $A -H 'Datastar-Request: true' -X POST $B/session/2/send -d 'q=How+did+I+sleep')"
ok=0; for i in $(seq 1 40); do curl -s $A $B/session/2 | grep -q 'class="bubble assistant md"' && { ok=1; break; }; sleep 0.2; done
[ $ok = 1 ] && echo "ok   live answer is saved by the background task" || { echo "FAIL live answer never arrived"; fail=1; }
curl -s $A $B/session/2 | grep -q 'class="bubble user"' && echo "ok   your message is kept" || { echo "FAIL user message missing"; fail=1; }
curl -s -N --max-time 2 $A -H 'Datastar-Request: true' $B/session/2/events | grep -q "event: datastar-patch-elements" && echo "ok   event stream sends the chat" || { echo "FAIL event stream"; fail=1; }
curl -s $A $B/session/2 | grep -q 'data-init="@get(' && echo "ok   page subscribes to the stream" || { echo "FAIL no subscription"; fail=1; }
curl -s $A $B/session/2 | grep -q '<textarea class="chatinput"' && echo "ok   message box is a textarea" || { echo "FAIL textarea"; fail=1; }
# photos in the chat: stored, shown, sent to the model as image blocks, fake images refused, deleted with the chat
PH="data:image/jpeg;base64,$(printf '\xff\xd8\xff\xe0smoketest' | base64 | tr -d '\n')"
FAKE_IMG="data:image/jpeg;base64,$(printf '<script>alert(1)</script>' | base64 | tr -d '\n')"
check "photo send returns immediately" 200 "$(code $A -H 'Datastar-Request: true' -X POST $B/session/2/send --data-urlencode 'q=What+is+in+this+photo' --data-urlencode "imgs=$PH|$FAKE_IMG")"
ok=0; for i in $(seq 1 40); do grep -q '"type": "image"' "$DIR/ai.log" && { ok=1; break; }; sleep 0.2; done
[ $ok = 1 ] && echo "ok   the photo reached the model as an image block" || { echo "FAIL no image block sent"; fail=1; }
sleep 1
curl -s $A $B/session/2 > "$DIR/out.html"
IID=$(grep -oE '/chat/image/[0-9]+' "$DIR/out.html" | head -1 | grep -oE '[0-9]+')
[ -n "$IID" ] && echo "ok   the photo shows in the chat" || { echo "FAIL photo not shown"; fail=1; }
[ "$(grep -oE '/chat/image/[0-9]+' "$DIR/out.html" | sort -u | wc -l)" = "1" ] && echo "ok   the fake image was refused" || { echo "FAIL fake image kept"; fail=1; }
curl -s -D "$DIR/h.txt" -o /dev/null $A $B/chat/image/$IID; grep -qi "content-type: image/jpeg" "$DIR/h.txt" && grep -qi "nosniff" "$DIR/h.txt" && echo "ok   photo served as image, nosniff" || { echo "FAIL photo headers"; fail=1; }
check "unknown photo is 404" 404 "$(code $A $B/chat/image/99999)"
check "photo needs sign-in" 401 "$(code $B/chat/image/$IID)"
# names, pins and tags (several per chat) with context for the coach
code $A -X POST $B/session/start -d 'title=Marathon+plan' >/dev/null
curl -s $A $B/sessions | grep -q "Marathon plan" && echo "ok   a new chat can be named" || { echo "FAIL named chat"; fail=1; }
check "tag with context created" 303 "$(code $A -X POST $B/tags -d 'name=Marathon&color=blue&context=Goal+sub+3%3A30')"
check "second tag created" 303 "$(code $A -X POST $B/tags -d 'name=Left+calf&color=orange&context=Strained+on+12+Dec')"
check "duplicate tag name refused (flash)" 303 "$(code $A -X POST $B/tags -d 'name=marathon&color=blue&context=')"
curl -s $A $B/tags | grep -q "Goal: sub 3:30" && echo "ok   tag context is stored" || { echo "FAIL tag context"; fail=1; }
CH=$(curl -s $A $B/sessions | grep -oE '/session/[0-9]+' | head -1 | cut -d/ -f3)
code $A -X POST $B/session/$CH/tag -d 'tag_id=1' >/dev/null; code $A -X POST $B/session/$CH/tag -d 'tag_id=2' >/dev/null
curl -s $A $B/session/$CH | grep -o 'tagp c-[a-z]*' | sort -u | wc -l | grep -q 2 && echo "ok   a chat can carry two tags" || { echo "FAIL two tags"; fail=1; }
check "pin" 303 "$(code $A -X POST $B/session/$CH/pin -d 'next=/sessions')"
curl -s $A $B/sessions | grep -o 'aria-pressed="true"' | head -1 | grep -q true && echo "ok   chat is pinned" || { echo "FAIL pin"; fail=1; }
check "pin ignores unsafe redirect" 303 "$(code $A -X POST $B/session/$CH/pin -d 'next=//evil.example')"
curl -s -D - -o /dev/null $A -X POST $B/session/$CH/pin -d 'next=//evil.example' | grep -qi "location: /sessions" && echo "ok   unsafe next replaced" || { echo "FAIL open redirect"; fail=1; }
check "rename" 303 "$(code $A -X POST $B/session/$CH/rename -d 'title=Spring+marathon')"
curl -s $A $B/session/$CH | grep -q 'class="titleform"' && echo "ok   title has an inline rename form" || { echo "FAIL inline rename form"; fail=1; }
curl -s $A "$B/sessions?tag=1" | grep -q "Spring marathon" && echo "ok   tag filter finds the chat" || { echo "FAIL tag filter"; fail=1; }
DEL=$(curl -s -D - -o /dev/null $A -X POST $B/session/start -d 'title=Throwaway' | grep -i '^location' | grep -oE '[0-9]+' | head -1)
code $A -H 'Datastar-Request: true' -X POST $B/session/$DEL/send --data-urlencode 'q=x' --data-urlencode "imgs=$PH" >/dev/null; sleep 0.5
PIMG=$(curl -s $A $B/session/$DEL | grep -oE '/chat/image/[0-9]+' | head -1 | grep -oE '[0-9]+')
check "delete a chat" 303 "$(code $A -X POST $B/session/$DEL/delete -d "next=/session/$DEL")"
curl -s $A $B/session/$DEL > "$DIR/out.html"; has "deleted chat is gone" "Not found"
[ -n "$PIMG" ] && check "its photo is gone too" 404 "$(code $A $B/chat/image/$PIMG)"
curl -s $A $B/sessions | grep -q "Throwaway" && { echo "FAIL deleted chat still listed"; fail=1; } || echo "ok   deleted chat not listed"
# sessions: the automatic summaries session is stored but hidden
curl -s $A $B/sessions > "$DIR/out.html"; grep -q "Summaries" "$DIR/out.html" && { echo "FAIL background session listed"; fail=1; } || echo "ok   background session hidden"
curl -s $A "$B/sessions?bg=1" > "$DIR/out.html"; has "background session shown on request" "Summaries"
# dated training plan: draft -> activate -> Today -> suggestion -> proposal -> approval
code $A -L -d 'q=Please+build+a+bad+plan' $B/session/1/ask >/dev/null
curl -s $A $B/training | grep -q "Spring 10k build" && { echo "FAIL a plan with a +60% week was saved"; fail=1; } || echo "ok   plan that breaks the ramp rule is rejected"
check "save training days" 303 "$(code $A -X POST $B/plans/days -d "$(for d in $(printf '%s\n' 2 4 6 $(date +%u) | sort -u); do printf 'd%s=1&' $d; done)")"
code $A -L -d 'q=Please+build+a+dated+plan+start+today' $B/session/1/ask >/dev/null
curl -s $A $B/training > "$DIR/out.html"; has "draft plan shown, changes nothing yet" "Draft · nothing changes until you activate"
curl -s $A $B/ > "$DIR/out.html"; grep -q "Plan session today" "$DIR/out.html" && { echo "FAIL draft changed Today"; fail=1; } || echo "ok   draft does not touch Today"
check "activate plan" 303 "$(code $A -X POST $B/plans/1/activate -d '')"
curl -s $A $B/training > "$DIR/out.html"; has "calendar with week numbers" 'class="wk"'
has "plan is a table with day names" 'class="caltab"'
has "training days shown" "Training days"
grep -q "cd now" "$DIR/out.html" && { echo "FAIL old date cells"; fail=1; } || echo "ok   no date cells in the plan table"
has "plan is active" "replaces your weekly schedule"
has "calendar sessions are links" 'href="/training/session/'
has "calendar shows the zone" 'class="zt"'
has "ask-about-plan button" "Ask the coach"
curl -s $A $B/training/session/1 > "$DIR/out.html"; has "session page shows zone and bpm" "Zone"
has "session page lists zones" "Your heart-rate zones"
curl -s $A $B/sessions > "$DIR/out.html"; has "chat list has a ... menu" 'class="rowmenu"'
has "delete is behind a confirm" 'data-confirm='
check "ask about the plan opens the chat" 303 "$(code $A -X POST $B/plans/ask -d 'q=Why+these+zones%3F')"
curl -s $A $B/training > "$DIR/out.html"; has "ask box on the plan" 'class="askbox"'
check "open plan chat" 303 "$(code $A -X POST $B/plans/chat -d '')"
check "open session chat" 303 "$(code $A -X POST $B/training/session/1/chat -d '')"
check "plan chat reused" 303 "$(code $A -X POST $B/plans/chat -d '')"
curl -s $A $B/ > "$DIR/out.html"; has "Today shows the planned session" "Plan session today"
code $A -L -d 'q=Please+suggest+a+replan' $B/session/1/ask >/dev/null
curl -s $A $B/training > "$DIR/out.html"; has "suggestion waits for the athlete" "Suggestion · nothing changes until you approve"
check "accept suggestion" 200 "$(code $A -L -d '' $B/plans/nudge/1/accept)"
curl -s $A $B/training > "$DIR/out.html"; has "coach proposal shown as before/after" "Proposed change · your plan stays as it is until you approve"
has "proposal has the new sessions" "Recovery jog"
check "approve change" 303 "$(code $A -X POST $B/plans/2/activate -d '')"
curl -s $A $B/training > "$DIR/out.html"; grep -q "Proposed change" "$DIR/out.html" && { echo "FAIL proposal still pending"; fail=1; } || echo "ok   approved proposal merged into the plan"
has "plan now holds the adjustment" "Recovery jog"
# prompts reach the model with tools
grep -q '"tools": [1-9]' "$DIR/ai.log" && echo "ok   coach calls carried tools" || { echo "FAIL no tools sent"; fail=1; }
# separate summary model
check "summary model saved" 303 "$(code $A -X POST $B/settings -d 'notify_morning=1&summary_model=claude-small-fake')"
check "summary model rejects unknown" 303 "$(code $A -X POST $B/settings -d 'notify_morning=1&summary_model=nope')"
curl -s $A $B/settings | grep -q 'value="claude-small-fake" selected' && echo "ok   summary model persisted" || { echo "FAIL summary model"; fail=1; }
echo; [ $fail = 0 ] && echo "ALL OK" || echo "SOME FAILED"; exit $fail
