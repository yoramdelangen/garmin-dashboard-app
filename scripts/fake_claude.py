#!/usr/bin/env python3
"""A fake `claude` CLI for tests: reads --mcp-config, calls the app's MCP server like the real CLI would, prints the JSON result."""
import json, sys, urllib.request
a = sys.argv[1:]
if a[:1] == ["--version"]:
    print("2.0.0 (fake)"); sys.exit(0)
prompt = a[a.index("-p") + 1]
cfg = json.loads(a[a.index("--mcp-config") + 1])["mcpServers"]["coach"]
assert "--strict-mcp-config" in a and a[a.index("--tools") + 1] == "", "built-in tools must be off"
def rpc(method, params=None, i=1):
    req = urllib.request.Request(cfg["url"], json.dumps({"jsonrpc": "2.0", "id": i, "method": method, "params": params or {}}).encode(),
        {"content-type": "application/json", **cfg["headers"]})
    return json.load(urllib.request.urlopen(req))
tools = [t["name"] for t in rpc("tools/list")["result"]["tools"]]
out = "tools: " + ",".join(sorted(tools))
if "easy run" in prompt.lower():
    r = rpc("tools/call", {"name": "recommend_change", "arguments": {"title": "Swap for an easy run (via CLI)", "to_workout": "Easy run 40 min", "reasons": ["fake cli"]}}, 2)
    out += " | " + r["result"]["content"][0]["text"]
print(json.dumps({"type": "result", "is_error": False, "result": out}))
