#!/usr/bin/env python3
"""Offline ACP agent double. Exit nonzero for any unexpected process or protocol input."""
import json
import os
from pathlib import Path
import sys

args = sys.argv[1:]
name = Path(sys.argv[0]).name
home = Path.home()
root = home / "project"
cwd = Path.cwd()
assert cwd != root and cwd.name.startswith("pigeon-ask-")
assert "UNRELATED_SECRET" not in os.environ
if name == "gemini":
    # Off in the test: running it at all is a failure.
    (home / "gemini-ran").write_text("ran")
    sys.exit(3)
assert name == "goose"


def emit(**data):
    print(json.dumps(data), flush=True)


def request(i, method):
    event = json.loads(input())
    assert event["jsonrpc"] == "2.0" and event["id"] == i and event["method"] == method, event
    return event["params"]


def update(sid, **u):
    emit(jsonrpc="2.0", method="session/update", params=dict(sessionId=sid, update=u))


if args == ["--version"]:
    print("goose 1.10.0")
    sys.exit(0)
assert args == ["acp"], args
init = request(1, "initialize")
assert init["clientCapabilities"] == {
    "terminal": False, "fs": {"readTextFile": False, "writeTextFile": False}}
emit(jsonrpc="2.0", id=1, result=dict(protocolVersion=1, agentCapabilities={
    "sessionCapabilities": {"list": {}}}))
action = json.loads(input())
assert action["id"] == 2
if action["method"] == "session/list":
    assert action["params"] == {"cwd": str(root)}
    emit(jsonrpc="2.0", id=2, result=dict(sessions=[
        dict(cwd=str(root), sessionId="old-session", title="NEVER_DISCLOSE",
             updatedAt="2026-11-20T14:30:00Z")]))
    sys.exit(0)
assert action["method"] == "session/new"
assert action["params"] == {"cwd": str(cwd), "mcpServers": []}
sid = "fresh-session"
emit(jsonrpc="2.0", id=2, result=dict(sessionId=sid, modes=dict(
    currentModeId="auto", availableModes=[dict(id="auto"), dict(id="plan")])))
params = request(3, "session/set_mode")
assert params == {"sessionId": sid, "modeId": "plan"}
emit(jsonrpc="2.0", id=3, result={})
update(sid, sessionUpdate="current_mode_update", currentModeId="plan")
params = request(4, "session/prompt")
assert params["sessionId"] == sid
prompt = params["prompt"][0]["text"]
assert "NEVER_DISCLOSE" not in prompt and str(root) not in prompt
assert "old-session" not in prompt
# The rules and context come first; the data is the last line, one JSON value.
data = json.loads(prompt.rsplit("\n", 1)[1])
if "state" in data:
    answer = data["state"]
elif "tool" in data["question"]:
    update(sid, sessionUpdate="tool_call", toolCallId="t1", title="read file", kind="read")
    # Pigeon must stop reading here; if it waits for this, the test times out.
    update(sid, sessionUpdate="agent_message_chunk",
           content=dict(type="text", text="NEVER_DISCLOSE"))
    emit(jsonrpc="2.0", id=4, result=dict(stopReason="end_turn"))
    sys.exit(0)
else:
    assert "kingfisher" in str(data["excerpts"])
    answer = "kingfisher"
update(sid, sessionUpdate="agent_thought_chunk", content=dict(type="text", text="thinking"))
update(sid, sessionUpdate="agent_message_chunk", content=dict(type="text", text=answer))
emit(jsonrpc="2.0", id=4, result=dict(stopReason="end_turn"))
