#!/usr/bin/env python3
"""A tiny fake Anthropic API for testing the AI paths without a key or network. Records every request to a log file."""
import json, re, sys, datetime
from http.server import BaseHTTPRequestHandler, HTTPServer

LOG = sys.argv[2] if len(sys.argv) > 2 else "/tmp/fake_ai.log"


def plan_sessions(bump=False, today_start=False):
    """8 full weeks from next Monday: Tue easy, Thu hard, Sat easy. bump=True makes week 2 a +40% jump."""
    today = datetime.date.today()
    mon = today - datetime.timedelta(days=today.weekday()) if today_start else today + datetime.timedelta(days=(7 - today.weekday()) % 7 or 7)
    weeks = [100, 108, 116, 90, 105, 112, 118, 80]
    if bump: weeks[1] = 160
    out = []
    for i, w in enumerate(weeks):
        for off, name, inten, share in ((1, "Easy run", "easy", .3), (3, "Tempo intervals", "hard", .35), (5, "Long easy run", "easy", .35)):
            d = mon + datetime.timedelta(days=7 * i + off)
            out.append({"date": d.isoformat(), "name": name, "kind": "running", "intensity": inten, "minutes": round(w * share), "zone": 4 if inten == "hard" else 2, "pace": "5:10-5:25/km" if inten == "hard" else "", "structure": "10 min Z1, 4x4 min Z4 with 3 min Z1, 10 min Z1" if inten == "hard" else ""})
    if today_start:
        out = [x for x in out if x["date"] >= today.isoformat()]
        out.append({"date": today.isoformat(), "name": "Plan session today", "kind": "running", "intensity": "easy", "minutes": 30, "zone": 2})
        return out, today, mon + datetime.timedelta(days=55)
    return out, mon, mon + datetime.timedelta(days=55)

class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def _send(self, obj, code=200):
        b = json.dumps(obj).encode()
        self.send_response(code); self.send_header("content-type", "application/json"); self.send_header("content-length", str(len(b))); self.end_headers(); self.wfile.write(b)
    def do_GET(self):
        if self.path.startswith("/v1/models"):
            return self._send({"data": [{"id": "claude-sonnet-fake"}, {"id": "claude-small-fake"}]})
        self._send({}, 404)
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        with open(LOG, "a") as f: f.write(json.dumps({"model": body.get("model"), "tools": len(body.get("tools", [])), "last": body["messages"][-1]}) + "\n")
        tools = {t["name"] for t in body.get("tools", [])}
        last = body["messages"][-1]
        is_result = isinstance(last["content"], list) and last["content"] and last["content"][0].get("type") == "tool_result"
        text_in = last["content"] if isinstance(last["content"], str) else ""
        if is_result:
            res = last["content"][0].get("content", "")
            res = res if isinstance(res, str) else json.dumps(res)
            r2 = res.replace(" ", "")
            if '"plan_id"' in r2:
                return self._send({"content": [{"type": "text", "text": "I saved a draft plan. Review it on the Plan page and activate it."}]})
            if '"proposal_id"' in r2:
                return self._send({"content": [{"type": "text", "text": "I proposed an easier week. It waits for your approval."}]})
            if '"recommended":true' in r2:
                return self._send({"content": [{"type": "text", "text": "I suggested adjusting the plan. Nothing changes until you agree."}]})
            if '"problems"' in r2:
                return self._send({"content": [{"type": "text", "text": "The plan broke the rules and was not saved."}]})
            if '"added":true' in r2:
                return self._send({"content": [{"type": "text", "text": "Added it. You can edit it on the Goals and Plan pages."}]})
            return self._send({"content": [{"type": "text", "text": "I proposed that change. It waits for your approval."}]})
        if "create_training_plan" in tools and ("build a dated" in text_in.lower() or "bad plan" in text_in.lower()):
            ss, a, b = plan_sessions(bump="bad plan" in text_in.lower(), today_start="start today" in text_in.lower())
            return self._send({"content": [{"type": "tool_use", "id": "tp1", "name": "create_training_plan", "input": {"title": "Spring 10k build", "start_date": a.isoformat(), "end_date": b.isoformat(), "summary": "Eight steady weeks.", "sessions": ss}}]})
        if "recommend_replan" in tools and "suggest a replan" in text_in.lower():
            return self._send({"content": [{"type": "tool_use", "id": "tp3", "name": "recommend_replan", "input": {"reason": "Three short nights in a row (5 h 10, 5 h 40, 5 h 30)."}}]})
        m = re.search(r"plan_id (\d+)\).*? from (\d{4}-\d\d-\d\d)", text_in)
        if "adjust_training_plan" in tools and m:
            d = datetime.date.fromisoformat(m.group(2))
            ds = [d + datetime.timedelta(days=i) for i in range(10)]
            ds = [x for x in ds if x.weekday() in (1, 3, 5)][:2]  # Tue, Thu, Sat: the days the smoke test prefers
            ss = [{"date": x.isoformat(), "name": "Recovery jog", "kind": "running", "intensity": "easy", "minutes": 25, "zone": 1} for x in ds]
            return self._send({"content": [{"type": "tool_use", "id": "tp2", "name": "adjust_training_plan", "input": {"plan_id": int(m.group(1)), "from_date": m.group(2), "reason": "Easier days after short nights", "sessions": ss}}]})
        if "add_goal" in tools and "add a goal" in text_in.lower():
            return self._send({"content": [{"type": "tool_use", "id": "tu2", "name": "add_goal", "input": {"kind": "race", "distance_km": 10, "target": "sub 45", "deadline": "2027-04-18"}}]})
        if "add_to_schedule" in tools and "schedule my week" in text_in.lower():
            return self._send({"content": [{"type": "tool_use", "id": "tu3", "name": "add_to_schedule", "input": {"schedule_name": "Spring block", "slots": [{"weekday": "Tuesday", "workout_name": "Spring tempo 8 km", "kind": "running", "minutes": 50}, {"weekday": 4, "workout_name": "Spring strength A", "kind": "strength", "minutes": 40, "details": "Squats 3x8\nCalf raises 3x12"}, {"weekday": "sat", "workout_name": "Spring long run", "kind": "running", "minutes": 90}]}}]})
        if "recommend_change" in tools and "easy run" in text_in.lower():
            return self._send({"content": [{"type": "tool_use", "id": "tu1", "name": "recommend_change", "input": {"title": "Swap today for an easy run", "from_workout": "Intervals", "to_workout": "Easy run, 40 min, zone 2", "reasons": ["You asked for it", "HRV is low"]}}]})
        if tools:
            return self._send({"content": [{"type": "text", "text": "Hello from the fake coach."}]})
        return self._send({"content": [{"type": "text", "text": "Short note written by the model."}]})

HTTPServer(("127.0.0.1", int(sys.argv[1])), H).serve_forever()
