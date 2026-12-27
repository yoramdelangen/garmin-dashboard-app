#!/usr/bin/env python3
"""Stand-in for the `codex` command-line tool (used by scripts/smoke_cli.sh)."""
import json, os, sys
a = sys.argv[1:]
if a[:1] == ["--version"]:
    print("codex-cli 0.0.0-fake")
elif a[:2] == ["login", "status"]:
    print("Logged in using ChatGPT")
elif a[:2] == ["debug", "models"]:
    print(json.dumps({"models": [{"slug": "fake-model-1", "visibility": "list"}, {"slug": "hidden", "visibility": "hide"}]}))
elif a[:1] == ["exec"]:
    prompt = sys.stdin.read()
    assert "--sandbox" in a and "read-only" in a, "must run read-only"
    assert os.environ.get("COACH_MCP_TOKEN"), "token must come from the environment"
    assert not any(os.environ["COACH_MCP_TOKEN"] in x for x in a), "token must not be an argument"
    print("Fake Codex says: " + prompt.strip().splitlines()[-1][:40])
else:
    sys.exit(2)
