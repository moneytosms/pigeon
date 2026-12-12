# Can the local CLI recover what it saved?

One Linux x86_64 cloud host, ext4, Rust 1.100.1 release binary from
`b7ff29165287284f51e1456dec03cf853d539557`, 12 Dec 2026. No network, peers,
GUI, live credentials or real conversations. Other builds shared this host.
These observations aren't performance guarantees.

**7,265 valid lines saved and read back exactly** in sequence across 346
disposable sessions. Zero failed rounds, timeouts, missing, duplicated or
unexpected lines. All 20 oversized lines were rejected; each session then
accepted a valid line. All 100 forced exits **after** a save confirmation
retained the line. That is not a power-loss, in-flight crash or reconnect test.

| Shape | Timed writes × lines | p50 ms | p95 ms | p99 ms | Worst ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| After 10.25 s idle, then 100 ms gaps | 25 × 1 | 2.734 | 26.724 | 29.999 | 29.999 |
| Serial | 1,000 × 1 | 1.192 | 1.935 | 3.954 | 28.236 |
| Pasted burst | 100 × 40 | 42.226 | 55.377 | 78.212 | 253.401 |
| Shared profile, separate rooms | 101 × 20 | 26.493 | 118.747 | 162.356 | 164.696 |
| 32,768 byte body | 100 × 1 | 1.535 | 5.472 | 13.001 | 14.038 |
| Save before forced exit | 100 × 1 | 1.163 | 2.460 | 4.190 | 28.408 |
| Valid line after oversized input | 20 × 1 | 1.084 | 1.474 | 3.415 | 3.415 |

Each sample times **the entire write** through its last CLI save confirmation
using a monotonic clock. No samples dropped. Nearest-rank p99 equals the maximum
for fewer than 100 observations. Shared starts with one writer, then 25 waves
of four writers to the same database. Its long tail merits rechecking on
hardware representative of users. Fresh history processes verified room
isolation, content and order. After forced exit, the history process including
startup took 3.185 / 4.159 / 4.819 ms (p50 / p95 / p99).

## Reproduce locally

On Unix with Python 3.10+ and Rust, from the checkout root:

```sh
cargo build --locked --release -p pigeon-cli
mkdir -p target/stress-temp
TMPDIR="$PWD/target/stress-temp" python3 scripts/stress-local.py target/release/pigeon
```

Use a disk-backed scratch directory to measure disk writes; a RAM-backed
system temporary directory gives very different results. The script creates
and removes its own private synthetic profiles. It prints one JSON record per
shape, including process startup, history, exceptions and timeouts (30 seconds
per round), and exits nonzero on a failed or incomplete run. A failed shape
stops launching new rounds, so its percentiles are incomplete.
