#!/usr/bin/env python3
"""A tiny fake Anthropic API for testing the AI paths without a key or network. Records every request to a log file."""
import json, sys
from http.server import BaseHTTPRequestHandler, HTTPServer

LOG = sys.argv[2] if len(sys.argv) > 2 else "/tmp/fake_ai.log"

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
            if '"added":true' in res.replace(" ", ""):
                return self._send({"content": [{"type": "text", "text": "Added it. You can edit it on the Goals and Plan pages."}]})
            return self._send({"content": [{"type": "text", "text": "I proposed that change. It waits for your approval."}]})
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
