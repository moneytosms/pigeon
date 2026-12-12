"""Optional Unix PTY test. Uses only two disposable chat children at a time."""

import fcntl
import json
import math
import os
from pathlib import Path
import re
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time

CSI = re.compile(rb"\x1b\[[0-?]*[ -/]*[@-~]")
ENTER = b"\x1b[?1049h"
LEAVE = b"\x1b[?1049l"


def resize(fd, cols, rows):
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))


def control_terminal():
    fcntl.ioctl(0, termios.TIOCSCTTY, 0)


def pump(peers, timeout):
    ready, _, _ = select.select(list(peers), [], [], max(0, timeout))
    total = 0
    for fd in ready:
        peer = peers[fd]
        chunk = os.read(fd, 65536)
        peer.data = (peer.data + chunk)[-65536:]
        peer.received += len(chunk)
        total += len(chunk)
    return total


def observe(peers, seconds):
    end = time.monotonic() + seconds
    total = 0
    while time.monotonic() < end:
        total += pump(peers, end - time.monotonic())
    return total


class Terminal:
    def __init__(self, binary, role, root, peers):
        self.master, self.slave = os.openpty()
        self.initial = termios.tcgetattr(self.slave)
        resize(self.slave, 80, 24)
        self.data = b""
        self.received = 0
        self.peers = peers
        self.child = subprocess.Popen(
            [binary, role, "--tui"], stdin=self.slave, stdout=self.slave, stderr=self.slave,
            env={"TERM": "xterm-256color", "TMPDIR": root, "LANG": "C.UTF-8"},
            start_new_session=True, preexec_fn=control_terminal,
        )
        peers[self.master] = self

    def send(self, value):
        if os.write(self.master, value) != len(value):
            raise RuntimeError("short PTY write")

    def wait(self, token, *, raw=False):
        # Always drain both PTYs. Never record terminal output, invites or pins.
        end = time.monotonic() + 10
        while True:
            text = self.data if raw else CSI.sub(b"", self.data)
            match = re.search(token, text)
            if match:
                return match
            if time.monotonic() >= end or not pump(self.peers, end - time.monotonic()):
                raise TimeoutError(f"missing terminal state: {token!r}")

    def verify_exit(self):
        self.wait(re.escape(LEAVE), raw=True)
        if b"\x1b[?2004l" not in self.data:
            raise RuntimeError("bracketed paste left active")
        if self.child.wait(timeout=5) != 0:
            raise RuntimeError("unexpected terminal failure")
        if self.initial != termios.tcgetattr(self.slave):
            raise RuntimeError("terminal modes not restored")

    def close(self):
        if self.child.poll() is None:
            self.child.kill()
            self.child.wait()
        os.close(self.master)
        os.close(self.slave)


def pair(binary, root, peers):
    host = Terminal(binary, "host", root, peers)
    path = host.wait(rb"Private invite file: ([^\r\n]+)\r?\n")[1]
    owner = host.wait(rb"Host public pin: ([a-f0-9]{64})")[1]
    guest = Terminal(binary, "join", root, peers)
    pin = guest.wait(rb"Guest public pin: ([a-f0-9]{64})")[1]
    guest.send(path + b"\r" + owner + b"\r")
    host.wait(rb"Guest waiting\.")
    host.send(b"/approve " + pin + b"\r")
    for peer in (host, guest):
        peer.wait(re.escape(ENTER), raw=True)
        peer.wait(b"#general")
    return host, guest


def exercise(binary, exits, count, metrics):
    with tempfile.TemporaryDirectory(prefix="pigeon-pty-") as root:
        peers = {}
        samples = []
        try:
            host, guest = pair(binary, root, peers)
            if count:
                observe(peers, 0.25)  # finish initial frames
                metrics["idle_bytes"] = observe(peers, 1.2)
                if metrics["idle_bytes"]:
                    raise RuntimeError("unsolicited output during idle period")
            host.send(b"hellx\x7fo\r")
            guest.wait(rb"Host: hello")
            host.wait(b"Delivered")
            observe(peers, 0.1)
            for peer in (host, guest):
                resize(peer.slave, 45, 12)
            redrawn = observe(peers, 0.4)
            if not 0 < redrawn < 16384:
                raise RuntimeError("resize did not settle within byte budget")
            host.send(b"preserved")
            host.wait(b"> preserved")
            resize(host.slave, 15, 4)
            host.wait(rb"Resize \| Esc")
            host.data = b""
            host.send(b"hidden\x1b[200~hidden\x1b[201~\r")
            observe(peers, 0.15)
            resize(host.slave, 45, 12)
            host.wait(b"#general")
            observe(peers, 0.1)
            if b"hidden" in host.data + guest.data or b"> preserved" not in host.data:
                raise RuntimeError("hidden edit submitted or draft changed while too narrow")
            host.send(b"\x15")  # Ctrl-U, clear restored draft
            if count:
                metrics["resize_bytes"] = redrawn
            guest.data = b""
            guest.send(b"/help\r")
            guest.wait(b"/retry")
            guest.wait(b"/quit")
            guest.data = b""
            guest.send(b"/pending\r")
            guest.wait(b"Pending: 0")
            guest.data = b""
            guest.send(b"/retry\r")
            guest.wait(b"Confirmed: 0")
            if count:
                # A bracketed multiline draft, an explicit Shift+Enter event
                # and raw Ctrl+J must not dispatch embedded slash commands.
                host.data = guest.data = b""
                host.send(b"\x1b[200~/revoke\r\n/leave\x1b[201~")
                host.wait(rb"> /revoke \| /leave")
                host.send(b"\x1b[13;2uafter\nlast")
                host.wait(rb"> /revoke \| /leave \| after \| last")
                if b"Host: /revoke" in guest.data:
                    raise RuntimeError("draft sent before Enter")
                host.send(b"\r")
                for line in [b"Host: /revoke", b"Host | /leave", b"Host | after", b"Host | last"]:
                    guest.wait(re.escape(line))
                host.wait(b"Delivered")
                observe(peers, 0.1)
                start_bytes = sum(peer.received for peer in peers.values())
            for i in range(count):
                sender, receiver, label = ((guest, host, b"Guest: ") if i % 2 == 0
                                           else (host, guest, b"Host: "))
                body = f"note{i:02}".encode()
                sender.data = b""
                start = time.monotonic()
                sender.send(b"\x1b[200~" + body + b"\x1b[201~\r")
                receiver.wait(label + body)
                samples.append(1000 * (time.monotonic() - start))
                sender.wait(rb"(?s)Sending.*Delivered")
            if count:
                observe(peers, 0.3)
                metrics["send_bytes"] = sum(peer.received for peer in peers.values()) - start_bytes
                if not 0 < metrics["send_bytes"] < 262144:
                    raise RuntimeError("paste output exceeded byte budget")
                guest.send(b"\x1b[5~")
                guest.wait(rb"History \| End")
                guest.data = b""
                guest.send(b"\x1b[F")
                guest.wait(b"Enter send")
            for peer, command in zip((host, guest), exits):
                if command is None:
                    peer.child.send_signal(signal.SIGINT)
                else:
                    peer.send(command)
            for peer in (host, guest):
                peer.verify_exit()
            if any(Path(root).iterdir()):
                raise RuntimeError("temporary state survived normal exit")
        finally:
            for peer in peers.values():
                peer.close()
        return samples


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: python3 scripts/check-terminal.py /path/to/chat")
    binary = Path(sys.argv[1]).resolve(strict=True)
    refusal = subprocess.run([binary, "host", "--tui"], input=b"", capture_output=True, timeout=5)
    if not refusal.returncode or b"Omit --tui" not in refusal.stderr or ENTER in refusal.stdout:
        raise RuntimeError("interactive mode must refuse piped input")
    metrics = {}
    measured = sorted(exercise(binary, (b"/quit\r", b"/leave\r"), 20, metrics))
    exercise(binary, (b"\x1b", b"\x03"), 0, metrics)
    exercise(binary, (None, b"\x04"), 0, metrics)
    print(json.dumps({
        **metrics, "rooms": 3, "terminal_restores": 6, "samples": len(measured),
        "peer_output_ms": {f"p{n}": round(measured[math.ceil(n * len(measured) / 100) - 1], 3)
                           for n in (50, 95, 100)},
    }))
