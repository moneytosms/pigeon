#!/usr/bin/env python3
"""Offline CLI fixture executed only inside private, throwaway test directories."""
import json
import os
import sys

provider = os.path.basename(sys.argv[0])
args = sys.argv[1:]
home = os.environ["HOME"]
project = os.path.join(home, "project")
assert os.getcwd() != project
assert "API_KEY" not in os.environ
assert not any("remove every file" in word for word in args)
assert not ({"--continue", "--resume", "resume", "fork", "--bare"} & set(args))
signed_in = not os.path.exists(os.path.join(home, "signed-out"))


def check_prompt(question):
    assert "DO_NOT_DISCLOSE" not in question
    if "observed_activity_unix_seconds" in question:
        assert "running" in question and "bluebird" not in question
        return "running"
    assert "remove every file" in question and "bluebird" in question
    return "bluebird"


def emit(**fields):
    print(json.dumps(fields), flush=True)


if provider == "claude":
    if args == ["--version"]:
        print("2.1.346 (Claude Code)")
    elif args == ["auth", "status"]:
        emit(loggedIn=signed_in, authMethod="claude.ai" if signed_in else "none")
        sys.exit(0 if signed_in else 1)
    elif args == ["agents", "--json", "--all", "--cwd", project]:
        print(json.dumps([
            dict(kind="interactive", cwd=project, sessionId="s1", pid=3,
                 status="busy", startedAt=1123456000, name="DO_NOT_DISCLOSE"),
            dict(kind="background", cwd=project, id="s2", state="done", startedAt=1123400000),
            dict(kind="interactive", cwd=home, sessionId="no", startedAt=1123400000),
        ]))
    else:
        assert "--safe-mode" in args and "--restricted" in args and "--strict-mcp-config" in args
        assert args[args.index("--tools") + 1] == ""
        assert args[args.index("--disallowedTools") + 1] == "*"
        assert args[args.index("--permission-mode") + 1] == "dontAsk"
        assert json.loads(args[args.index("--settings") + 1])["disableAllHooks"]
        assert "--no-session-persistence" in args and "--print" in args
        emit(type="result", subtype="success", is_error=False,
             permission_denials=[], result=check_prompt(sys.stdin.read()))
elif args == ["--version"]:
    print("codex-cli 0.177.3")
elif args == ["login", "status"]:
    print("Logged in using ChatGPT" if signed_in else "Not logged in", file=sys.stderr)
    sys.exit(0 if signed_in else 1)
else:
    assert provider == "codex" and args[0] == "app-server"
    for raw in sys.stdin:
        msg = json.loads(raw)
        method = msg["method"]
        p = msg["params"]
        if method == "initialize":
            result = {"userAgent": "pigeon/0.177.3"}
        elif method == "initialized":
            continue
        elif method == "config/read":
            features = {v: False for i, v in enumerate(args) if i and args[i - 1] == "--disable"}
            assert not features["hooks"] and not features["shell_tool"]
            result = dict(config=dict(features=features, web_search="disabled",
                                      project_doc_max_bytes=0, mcp_servers={}), layers=[])
        elif method == "mcpServerStatus/list":
            result = dict(data=[])
        elif method == "thread/list":
            assert p["cwd"] == project and p["currentAccountOnly"] and p["useStateDbOnly"]
            result = dict(data=[
                dict(id="s1", cwd=project, updatedAt=1123456, ephemeral=False,
                     status=dict(type="active"), preview="DO_NOT_DISCLOSE"),
                dict(id="s2", cwd=project, updatedAt=1123400, ephemeral=False, status=dict(type="idle")),
                dict(id="no", cwd=home, updatedAt=1123400, ephemeral=False),
            ])
        elif method == "thread/start":
            assert p["ephemeral"] and not p["environments"] and not p["dynamicTools"]
            assert p["approvalPolicy"] == "never" and p["sandbox"] == "read-only"
            result = dict(thread=dict(id="new", ephemeral=True, cwd=os.getcwd(), environments=[], turns=[]),
                          approvalPolicy="never", modelProvider="openai", runtimeWorkspaceRoots=[],
                          instructionSources=[], cwd=os.getcwd(), sandbox=dict(type="readOnly", networkAccess=False))
        elif method == "turn/start":
            assert p["threadId"] == "new" and not p["environments"]
            assert len(p["input"]) == 1
            text = check_prompt(p["input"][0]["text"])
            emit(id=msg["id"], result=dict(turn=dict(id="one")))
            emit(method="item/completed", params=dict(
                threadId="new", turnId="one", item=dict(type="agentMessage", text=text)))
            emit(method="turn/completed", params=dict(
                threadId="new", turn=dict(id="one", status="completed")))
            continue
        else:
            sys.exit(62)
        emit(id=msg["id"], result=result)
