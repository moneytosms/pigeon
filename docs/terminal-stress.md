# Paired terminal check

Does the sender get a verified receipt, and does the other terminal actually
show the message? This optional check launches two disposable `chat` processes
on one Unix account, independent of the browser fixture and the
[local persistence benchmark](local-stress.md).

```sh
cargo build --locked --manifest-path spikes/iroh/Cargo.toml --bin chat
python3 scripts/stress-pair.py spikes/iroh/target/debug/chat
```

Use Python 3.10+ and the trusted binary just built (if using
`CARGO_TARGET_DIR`, use its `debug/chat`). No live contact or provider is needed.
The harness starts both peers and compares pins through their pipes for this
synthetic test only. Real users should [verify pins independently](human-chat.md).

## Observations, 12 Dec 2026

Linux x86_64 on a shared cloud host, temporary databases on tmpfs, Rust
1.100.1 dev profile with optimized curve arithmetic. Local integration commit
`fc66fb9212a060d00938b6db71964e07cc701aba`, Git tree for `spikes/iroh`:
`e82d27553102ee6c670647b5f66f6cc4e5811c4d`. Each run uses a fresh room and
60 alternating short messages (30 per side), one outstanding at a time.

| Run | Sent / delivered / displayed | p50 ms | p95 ms | p99 = max ms |
| --- | --- | ---: | ---: | ---: |
| First | 60 / 60 / 60 | 46.759 | 194.233 | 270.173 |
| Repeat, same executable | 60 / 60 / 60 | 44.793 | 278.538 | 570.816 |

Both runs: zero missing receipts, unexpected, duplicated or missing display
lines, outstanding messages, queue notices, timeouts or failures. Both
processes exited cleanly and removed the temporary room. These checks count
what the CLI displays; they do not inspect SQLite rows. The repeat simplified
the harness's end-of-output check without changing the timing path.

One monotonic clock measures from writing to the sender's stdin until its
`Delivered.` line reaches the harness. The receiver's exact text is checked
concurrently, not used as the timestamp. No startup or pin exchange in the
timings; no warm-up samples removed. Nearest-rank p99 is the maximum with
60 observations. A 110-second run deadline protects the test; an incomplete
run exits nonzero and its percentiles should not be used.

The long tail varied considerably. This measures encrypted loopback,
including process scheduling, per-message connections, database work and
receipt verification. It is **not** WAN, relay, disk durability, sustained
throughput, or a guarantee of interactive latency.

## Optimization decision

Keeping normal compiler optimization for the pinned signature dependency in
the development profile reduced a separate 40-message two-way regression
from 22.45 to 3.12 seconds on one host without changing the checks or rate
limits. Exploratory reuse of a warm connection reduced sub-burst latency
but did not improve throughput at those rate limits. It is not part of this
preview: a longer connection lifetime changes cancellation and revocation
semantics. Revisit it with loss, route migration and separate-device tests.

## Interactive terminals (optional, Linux)

With Python 3.10+ and PTYs available, use the same build as above:

```sh
python3 scripts/check-terminal.py spikes/iroh/target/debug/chat
```

Three fresh rooms exercise backspace, help, pending, retry, history and
six exits: quit, leave, Esc, Ctrl+C, SIGINT and Ctrl+D. The check verifies
terminal attributes, alternate screen exit, disabled bracketed paste and
temporary cleanup. At 15×4, input must not change or send a hidden draft.
Interactive mode must reject pipes; use the separate plain test above.

One Linux dev run (Iroh tree `4fd0d977099d9ea5a3c83ac4817d314209baea65`):
all six restores passed, both PTYs together emitted 0 bytes in 1.2 s idle,
295 bytes resizing 80×24 to 45×12 and 17,396 bytes across 20 short alternating
pastes. Median / p95 / max from input to matching **peer PTY output**:
41.824 / 57.286 / 58.398 ms. This excludes screen painting and is not an
acknowledgement measurement. A separate plain run delivered 60/60, p95
318.362 ms to verified receipt. These are local observations, not CI limits.
