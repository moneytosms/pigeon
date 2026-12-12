"""Exercise the real owner socket, CLI and keyboard client in a private home."""
import fcntl
import json
import os
from pathlib import Path
import pty
import select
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
        assert invoke("tail")[-1]["text"] == "another writer"
        assert invoke("status")["name"] == "Mira"
    finally:
        subprocess.run([exe, "daemon", "stop"], env=env, capture_output=True, timeout=10)
print("CLI + pseudo-terminal + fake provider + persistence passed")
