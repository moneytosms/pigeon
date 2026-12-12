"""Two real chat subprocesses, disposable loopback-only room, no live contacts."""

import asyncio
from collections import Counter
import json
import math
import os
from pathlib import Path
import sys
import tempfile
from time import monotonic

COUNT = 60


async def measure(binary, root):
    # Never print private paths, pins, messages or command output.
    children, samples, sent, seen = [], [], [], []
    counts = Counter()

    async def start(role):
        child = await asyncio.create_subprocess_exec(
            binary, role, env={"TMPDIR": root}, stdin=asyncio.subprocess.PIPE,
            stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.PIPE,
        )
        children.append(child)
        return child

    def send(child, text):
        child.stdin.write(text + b"\n")

    async def expect(child, prefix):
        while line := await child.stdout.readline():
            line = line.rstrip(b"\n")
            if line.startswith((b"Host: ", b"Guest: ")):
                seen.append(line)
            if line == b"Delivered.":
                counts["receipts"] += 1
            if line.startswith(b"No receipt yet."):
                counts["queued"] += 1
                raise ValueError
            if prefix is not None and line.startswith(prefix):
                return line[len(prefix):]
        if prefix is not None:
            raise EOFError

    async def receipt(child, begin):
        await expect(child, b"Delivered.")
        samples.append((monotonic() - begin) * 1000)

    async def exercise():
        host = await start("host")
        invite = await expect(host, b"Private invite file: ")
        host_pin = await expect(host, b"Host public pin: ")
        guest = await start("join")
        guest_pin = await expect(guest, b"Guest public pin: ")
        send(guest, invite)
        send(guest, host_pin)
        await expect(host, b"Guest waiting.")
        send(host, b"/approve " + guest_pin)
        for child in children:
            await expect(child, b"Room open")
        for i in range(COUNT):
            sender, receiver, label = ((host, guest, b"Host: ") if i % 2 == 0
                                       else (guest, host, b"Guest: "))
            body = f"synthetic ping {i:03}".encode()
            sent.append(label + body)
            begin = monotonic()
            send(sender, body)
            _, received = await asyncio.gather(
                receipt(sender, begin), expect(receiver, label),
            )
            if received != body:
                raise ValueError
        for child in children:
            send(child, b"/pending")
            if await expect(child, b"Awaiting receipt: ") != b"0":
                raise ValueError
        for child in children:
            send(child, b"/leave")
        for child in children:
            await expect(child, None)  # drain through EOF, counting late output
            if await child.wait() or await child.stderr.read():
                raise ValueError
        if any(Path(root).iterdir()):
            raise ValueError

    try:
        await asyncio.wait_for(exercise(), timeout=110)
    except asyncio.TimeoutError:
        counts["timeouts"] += 1
    except (ValueError, EOFError, OSError):
        counts["failed"] += 1
    finally:
        for child in children:
            if child.returncode is None:
                child.kill()
                await child.wait()

    report = {k: counts[k] for k in ("timeouts", "failed", "receipts", "queued")}
    report.update(planned=COUNT, sent=len(sent), displayed=len(seen),
                  duplicates=len(seen) - len(set(seen)),
                  missing=sum((Counter(sent) - Counter(seen)).values()),
                  unexpected=sum((Counter(seen) - Counter(sent)).values()),
                  missing_receipts=max(0, len(sent) - counts["receipts"]))
    if samples:
        samples.sort()
        for n in (50, 95, 99, 100):
            report[f"p{n}_ms"] = round(samples[math.ceil(n * len(samples) / 100) - 1], 3)
    passed = (not counts["timeouts"] and not counts["failed"] and not counts["queued"]
              and len(samples) == counts["receipts"] == COUNT and sent == seen)
    print(json.dumps({**report, "passed": passed}, sort_keys=True))
    return int(not passed)


if __name__ == "__main__":
    if os.name != "posix" or len(sys.argv) != 2:
        sys.exit("usage on Unix: python3 scripts/stress-pair.py /path/to/chat")
    with tempfile.TemporaryDirectory(prefix="pigeon-pair-") as tmp:
        sys.exit(asyncio.run(measure(Path(sys.argv[1]).resolve(strict=True), tmp)))
