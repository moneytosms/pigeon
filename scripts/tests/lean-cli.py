"""Exercise the real owner socket, CLI and keyboard client in a private home."""
import fcntl
import json
import os
from pathlib import Path
import pty
import select
import socket
import stat
import struct
import subprocess
import sys
import tempfile
import termios
import time

exe = Path(sys.argv[1]).absolute()


def invoke(*args, expected=0):
    p = subprocess.run([exe, "--json", *args], env=env, capture_output=True, timeout=15)
    assert p.returncode == expected, (p.returncode, p.stderr)
    message = json.loads(p.stderr if expected else p.stdout)
    assert message["ok"] == (not expected)
    return message.get("data")


def check_subscription():
    """Attach before sending; make sure follow-up frames are live, not snapshots."""
    path = str(Path(env["PIGEON_HOME"]) / "daemon.sock")
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
        sock.settimeout(5)
        sock.connect(path)
        sock.sendall(b'{"op":"subscribe","room":"local"}\n')
        with sock.makefile("rb") as reader:
            def event():
                frame = json.loads(reader.readline(8192))
                assert frame["ok"], frame
                return frame["data"]

            ready = event()
            assert ready["event"] == "status" and ready["state"] == "running"
            assert ready["name"] == "Mira"
            invoke("name", "Jo")
            changed = event()
            assert changed["event"] == "status" and changed["name"] == "Jo"
            sent = invoke("send", "one line\nand another")
            assert event() == {"event": "message", "message": sent}
    invoke("name", "Mira")


def connect_tui():
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 100, 0, 0))
    with subprocess.Popen([exe, "tui"], stdin=slave, stdout=slave, stderr=slave, env=env) as child:
        os.close(slave)

        def wait_for(expected):
            data = b""
            until = time.monotonic() + 10
            while expected not in data:
                assert time.monotonic() < until, ("no terminal update", expected)
                if select.select([master], [], [], 0.2)[0]:
                    data += os.read(master, 8192)

        try:
            wait_for(b"from CLI")
            os.write(master, b"from TUI\r")
            wait_for(b"You: from TUI")
            assert invoke("tail")[-1]["text"] == "from TUI"
            invoke("send", "another writer")
            wait_for(b"You: another writer")
            os.write(master, b"\x03")
            assert child.wait(timeout=5) == 0
        finally:
            os.close(master)
            if child.poll() is None:
                child.terminate()


def check_another_user():
    """On the Ubuntu runner, prove a real second UID cannot use this socket."""
    script = """import errno, os, socket, sys
assert os.geteuid() != int(sys.argv[2]), "tester must be a separate user"
with socket.socket(socket.AF_UNIX) as client:
    client.settimeout(3)
    try:
        client.connect(sys.argv[1])
    except PermissionError as err:
        assert err.errno in (errno.EACCES, errno.EPERM)
    else:
        raise AssertionError("another local user unexpectedly connected")
"""
    path = str(Path(env["PIGEON_HOME"]) / "daemon.sock")
    subprocess.run(["sudo", "-n", "-u", "nobody", "/usr/bin/python3", "-I", "-c",
                    script, path, str(os.geteuid())], check=True, timeout=10)


def check_lock_handoff():
    """Restart while a retiring owner's lock is alive but its socket is gone."""
    state = Path(env["PIGEON_HOME"])
    assert not (state / "daemon.sock").exists()
    with (state / "daemon.lock").open("rb") as held:
        # Shutdown removes the socket before releasing the daemon's lock.
        # Wait for the actual handoff, not just the socket to disappear.
        deadline = time.monotonic() + 8
        while True:
            try:
                fcntl.flock(held, fcntl.LOCK_EX | fcntl.LOCK_NB)
                break
            except BlockingIOError as err:
                if time.monotonic() >= deadline:
                    raise AssertionError("stopped daemon did not release daemon.lock") from err
                time.sleep(0.05)
        # Check that this test lock actually prevents a daemon from binding.
        subprocess.run([exe, "daemon", "run"], env=env, check=True, timeout=3)
        assert not (state / "daemon.sock").exists()
        restart = subprocess.Popen([exe, "--json", "tail"], env=env,
                                   stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        try:
            time.sleep(0.35)
            assert restart.poll() is None
            assert not (state / "daemon.sock").exists()
            fcntl.flock(held, fcntl.LOCK_UN)
            stdout, stderr = restart.communicate(timeout=10)
            assert restart.returncode == 0, stderr
            assert json.loads(stdout)["data"][-1]["text"] == "another writer"
        finally:
            if restart.poll() is None:
                restart.kill()
                restart.communicate()


with tempfile.TemporaryDirectory(dir="/tmp") as temp_home:
    home = str(Path(temp_home).resolve(strict=True))
    env = dict(os.environ, HOME=home, PIGEON_HOME=home + "/state", PIGEON_TEST_PROVIDER="1", TERM="xterm-256color")
    try:
        invoke("send", "--target", "x", "invalid", expected=2)
        assert not Path(env["PIGEON_HOME"]).exists()
        assert invoke("name", "Mira")["name"] == "Mira"
        start = invoke("daemon", "start")
        assert invoke("daemon", "start")["pid"] == start["pid"]
        assert stat.S_IMODE(Path(env["PIGEON_HOME"]).stat().st_mode) == 0o700
        assert stat.S_IMODE((Path(env["PIGEON_HOME"]) / "daemon.sock").stat().st_mode) == 0o600
        if "--cross-user" in sys.argv[2:]:
            check_another_user()
        check_subscription()
        invoke("send", "from CLI")
        assert invoke("tail", "--limit", "1")[0]["text"] == "from CLI"
        assert invoke("ask", "--provider", "fake", "test")["answer"] == "[fake] test"
        assert invoke("sessions", "--provider", "fake")[0]["id"] == "fixture"
        connect_tui()
        invoke("daemon", "stop")
        until = time.monotonic() + 8
        while (Path(env["PIGEON_HOME"]) / "daemon.sock").exists():
            assert time.monotonic() < until
            time.sleep(0.05)
        check_lock_handoff()
        assert invoke("status")["name"] == "Mira"
    finally:
        subprocess.run([exe, "daemon", "stop"], env=env, capture_output=True, timeout=10)
print("CLI + pseudo-terminal + fake provider + persistence passed")
