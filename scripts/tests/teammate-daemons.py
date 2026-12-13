#!/usr/bin/env python3
"""Opt-in integration check: two isolated daemons, real relay, fake provider.

Use no accounts or project data. This is a same-machine integration check,
not a two-network field result. Never print the one-use room invite.
"""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def eventually(label, attempt, seconds=45):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        result = attempt()
        if result:
            return result
        time.sleep(0.25)
    raise AssertionError(f"Timed out: {label}")


def main(binary):
    with tempfile.TemporaryDirectory(prefix="pgn-two-owner-") as temp:
        root = Path(temp)
        project = root / "fixture"
        project.mkdir()

        def owner(profile, simulated=False):
            home = root / profile
            home.mkdir()
            env = {"HOME": str(home), "PIGEON_HOME": str(home / "pigeon"), "PATH": "/usr/bin:/bin"}
            if simulated:
                env["PIGEON_TEST_PROVIDER"] = "1"

            def call(*args):
                proc = subprocess.run(
                    [binary, "--json", *args], text=True, capture_output=True, env=env, timeout=8
                )
                if proc.returncode:
                    try:
                        error = json.loads(proc.stdout).get("error")
                    except (ValueError, AttributeError):
                        error = None
                    safe = error if isinstance(error, str) and error.isidentifier() else "unknown"
                    raise AssertionError(f"Owner operation failed: {profile}/{args[0]} ({safe})")
                result = json.loads(proc.stdout)
                if not result["ok"]:
                    raise AssertionError(f"Owner operation refused: {profile}/{args[0]}")
                return result["data"]

            return call

        host = owner("Mira", simulated=True)
        peer = owner("Jo")
        try:
            host("daemon", "start")
            peer("daemon", "start")
            host("name", "Mira")
            peer("name", "Jo")
            invite = host("invite", "--name", "Fixture room")
            room = invite["room"]
            args = ("--room", room)
            host("bind", *args, "--provider", "fake", "--project", str(project))
            host("send", *args, "Before admission")
            assert peer("join", invite["link"])["state"] == "pending"
            candidate = eventually("host sees join request over Iroh",
                                   lambda: next(iter(host("members", *args)["pending"]), None))
            assert peer("tail", *args) == []
            host("approve", *args, candidate["id"])
            eventually("peer is admitted", lambda: peer("members", *args)["state"] == "open")
            assert peer("tail", *args) == [], "admission must not disclose history"
            print("PASS: invite, consent, and pre-admission history boundary", flush=True)

            mira = host("members", *args)["mine"]
            literal = peer("send", *args, "@Mira typed as plain text")["id"]
            question = peer("send", *args, "--target", mira, "Which check runs?")
            target = question["id"]

            def inbox(status, request_id):
                return next((row for row in host("inbox", *args)
                             if row["id"] == request_id and row["status"] == status), None)

            def replies(kind, request_id):
                return [row for row in peer("tail", *args)
                        if row["kind"] == kind and row.get("reply_to") == request_id]

            pending = eventually("owner sees targeted question", lambda: inbox("checking", target))
            assert not pending["answer"]
            assert all(row["id"] != literal for row in host("inbox", *args))
            host("review", target, "prepare")
            ready = eventually("provider draft remains owner-only", lambda: inbox("review", target))
            assert ready["answer"] == "[fake] Which check runs?"
            assert not replies("pigeon", target)
            host("review", target, "approve", "Reviewed: the integration check.")
            posted = eventually("edited answer reaches asker", lambda: replies("pigeon", target))
            assert len(posted) == 1 and posted[0]["author"] == mira
            assert posted[0]["text"] == "Reviewed: the integration check."
            print("PASS: targeted question, private preparation, edited approval, labelled reply", flush=True)

            second = peer("send", *args, "--target", mira, "A question to decline")["id"]
            eventually("second question reaches owner", lambda: inbox("checking", second))
            host("review", second, "decline")
            declined = eventually("decline reaches the asker", lambda: replies("ask_status", second))
            assert len(declined) == 1 and declined[0]["text"] == "declined"
            assert not replies("pigeon", second)
            assert len(replies("pigeon", target)) == 1
            print("PASS: decline receipt and no duplicate or accidental reply", flush=True)
        finally:
            for call in (peer, host):
                try:
                    call("daemon", "stop")
                except (AssertionError, subprocess.TimeoutExpired):
                    pass


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("Usage: teammate-daemons.py /path/to/pigeon")
    main(str(Path(sys.argv[1]).resolve(strict=True)))
