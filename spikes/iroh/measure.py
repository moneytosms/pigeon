"""Measure the loopback retry path. No credentials, outside hosts or live data."""
from math import ceil
from pathlib import Path
import platform
import re
import subprocess

HERE = Path(__file__).resolve().parent
CASES = 20
TEST = [
    "cargo", "test", "--locked", "--manifest-path", str(HERE / "Cargo.toml"),
    "--test", "processes",
]


def measure():
    subprocess.run([*TEST, "--no-run"], check=True)
    samples = []
    for _ in range(CASES):
        run = subprocess.run(
            [*TEST, "--", "--exact", "approved_retry_and_revoke", "--ignored", "--nocapture"],
            capture_output=True, text=True, timeout=90,
        )
        timings = re.findall(r"^retry_to_verified_ack_us=(\d+)$", run.stderr, re.MULTILINE)
        if run.returncode or len(timings) != 1:
            raise SystemExit(f"trial {len(samples)+1} failed; no aggregate\n{run.stderr}")
        samples.append(int(timings[0]))

    print(platform.system(), platform.machine(), "test profile, direct loopback")
    print("Retry to verified ACK (µs):", *samples)
    samples.sort()
    for percentile in (50, 95):
        value = samples[ceil(CASES * percentile / 100) - 1]
        print(f"p{percentile}: {value / 1000:.2f} ms")


if __name__ == "__main__":
    measure()
