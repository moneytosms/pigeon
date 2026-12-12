"""Bounded, synthetic CLI stress checks. No network traffic or existing profiles."""

import asyncio
from collections import Counter
import json
import math
from pathlib import Path
import re
import sys
import tempfile
import time


def timings(values):
    ordered = sorted(values)
    if not ordered:
        return {"samples": 0}
    return {
        "samples": len(values),
        **{label: round(ordered[math.ceil(p * len(values)) - 1], 3)
           for label, p in (("p50_ms", 0.5), ("p95_ms", 0.95), ("p99_ms", 0.99), ("max_ms", 1))},
    }


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


async def exercise(binary, root, shape, *, rounds, rows, parallel=1):
    profile = root / shape
    counts = Counter()
    saves, starts, reopens, rooms = [], [], [], set()
    failures = []

    async def one_round(index):
        nonce = f"fixture{index:04d}"
        bodies = [f"{nonce} item{i:03d}" for i in range(rows)]
        if shape == "large":
            bodies = [body.ljust(32768, "x") for body in bodies]
        start = time.monotonic()
        proc = await asyncio.create_subprocess_exec(
            binary, "local", profile, stdin=asyncio.subprocess.PIPE,
            stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.PIPE,
        )
        try:
            match = re.fullmatch(rb"Room ([0-9a-f]{32})\n", await proc.stdout.readline())
            require(match, "unexpected startup")
            room = match[1].decode()
            require(room not in rooms, "room ID reused")
            rooms.add(room)
            await proc.stdout.readuntil(b"\n#general\n")
            starts.append((time.monotonic() - start) * 1000)
            # Cross the local 10-second maintenance interval once in this run.
            if shape == "idle":
                await asyncio.sleep(10.25)
            if shape == "limits":
                # One byte too many, then a valid line in the same session.
                proc.stdin.write(b"x" * 32769 + b"\n")
                await proc.stdin.drain()
                require((await proc.stderr.readline()).startswith(b"Not applied:"),
                        "oversize input not rejected")
                counts["rejected_oversize"] += 1
            batches = [[body] for body in bodies] if shape in {"idle", "serial", "large"} else [bodies]
            for batch in batches:
                if shape == "idle":
                    await asyncio.sleep(0.1)
                payload = ("\n".join(batch) + "\n").encode()
                start = time.monotonic()
                proc.stdin.write(payload)
                await proc.stdin.drain()
                for _ in batch:
                    require(await proc.stdout.readline() == b"Saved #general\n",
                            "save confirmation missing")
                    counts["confirmed"] += 1
                saves.append((time.monotonic() - start) * 1000)
            if shape == "restart":
                proc.kill()  # only this disposable child, after its save confirmation
                require(await proc.wait() < 0, "unexpected normal exit")
            else:
                proc.stdin.write(b"/quit\n")
                await proc.stdin.drain()
                require(await proc.wait() == 0, "unclean local exit")
            require(not await proc.stderr.read(), "unexpected CLI diagnostic")
        finally:
            if proc.returncode is None:
                proc.kill()
                await proc.wait()
            proc.stdin.close()

        start = time.monotonic()
        history = await asyncio.create_subprocess_exec(
            binary, "history", profile, room, "general",
            stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.PIPE,
        )
        try:
            out, err = await history.communicate()
            require(history.returncode == 0 and not err, "history failed")
            reopens.append((time.monotonic() - start) * 1000)
        finally:
            if history.returncode is None:
                history.kill()
                await history.wait()
        expected = [f"[{i}] {body}" for i, body in enumerate(bodies, 1)]
        actual = out.decode().splitlines()
        actual_bodies = [line.partition("] ")[2] for line in actual]
        counts["checked"] += len(actual)
        counts["missing"] += sum((Counter(bodies) - Counter(actual_bodies)).values())
        counts["duplicates"] += len(actual_bodies) - len(set(actual_bodies))
        counts["unexpected"] += len(set(actual_bodies) - set(bodies))
        require(actual == expected, "contents, ordering or isolation mismatch")

    async def run(index):
        try:
            await asyncio.wait_for(one_round(index), timeout=30)
        except asyncio.TimeoutError:
            counts["timeouts"] += 1
            failures.append("timeout")
        except (OSError, ValueError, asyncio.IncompleteReadError) as exc:
            failures.append(str(exc) if type(exc) is ValueError else type(exc).__name__)

    # A single writer initializes the profile before shared-profile contention.
    await run(0)
    for start in range(1, rounds, parallel):
        if failures:
            break
        await asyncio.gather(*(run(i) for i in range(start, min(start + parallel, rounds))))
    return {
        "shape": shape, "parallel": parallel, "planned": rounds * rows,
        "failed_rounds": len(failures), "failures": sorted(set(failures)),
        **{key: counts[key] for key in ("confirmed", "checked", "missing", "duplicates",
                                        "unexpected", "timeouts", "rejected_oversize")},
        "startup": timings(starts), "history_process": timings(reopens),
        "write_to_last_save": timings(saves),
        "rows_per_write": 1 if shape in {"idle", "serial", "large"} else rows,
    }


async def main(binary, root):
    failed = False
    for shape, rounds, rows, parallel in [
        ("idle", 1, 25, 1), ("serial", 20, 50, 1), ("burst", 100, 40, 1), ("shared", 101, 20, 4),
        ("large", 4, 25, 1), ("restart", 100, 1, 1), ("limits", 20, 1, 1),
    ]:
        result = await exercise(binary, root, shape, rounds=rounds, rows=rows, parallel=parallel)
        print(json.dumps(result, sort_keys=True), flush=True)
        failed |= bool(result["failed_rounds"] or result["checked"] != result["planned"])
    return int(failed)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: python3 scripts/stress-local.py target/release/pigeon")
    exe = Path(sys.argv[1]).resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="pigeon-test-") as private:
        sys.exit(asyncio.run(main(exe, Path(private))))
